#!/usr/bin/env node
import { readFileSync, readdirSync, statSync } from 'node:fs';
import { join, relative, dirname, sep } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const verbose = process.argv.includes('--verbose');
const rustDir = join(root, 'src-tauri', 'src');
const injected = /^&?\s*(Mgr|State|tauri::State|AppHandle|tauri::AppHandle|Window|tauri::Window|WebviewWindow|tauri::WebviewWindow|Webview|tauri::Webview|tauri::ipc::Request|Request)\b/;

function walk(dir, exts, out = []) {
  for (const name of readdirSync(dir)) {
    if (name === 'node_modules' || name.startsWith('.')) continue;
    const path = join(dir, name);
    if (statSync(path).isDirectory()) walk(path, exts, out);
    else if (exts.some((e) => name.endsWith(e))) out.push(path);
  }
  return out;
}

function skipString(text, i) {
  const q = text[i];
  for (let j = i + 1; j < text.length; j++) {
    if (text[j] === '\\') j++;
    else if (text[j] === q) return j;
  }
  return text.length;
}

function closing(text, start, open, close, quotes) {
  let depth = 0;
  for (let i = start; i < text.length; i++) {
    const c = text[i];
    if (quotes.includes(c)) {
      i = skipString(text, i);
      continue;
    }
    if (c === open) depth++;
    else if (c === close && !(close === '>' && text[i - 1] === '=')) {
      depth--;
      if (depth === 0) return i;
    }
  }
  return -1;
}

function splitTop(text, sepChar, quotes) {
  const parts = [];
  let depth = 0;
  let cur = '';
  for (let i = 0; i < text.length; i++) {
    const c = text[i];
    if (quotes.includes(c)) {
      const end = skipString(text, i);
      cur += text.slice(i, end + 1);
      i = end;
      continue;
    }
    if ('<([{'.includes(c)) depth++;
    if ('>)]}'.includes(c) && !(c === '>' && text[i - 1] === '=')) depth--;
    if (c === sepChar && depth === 0) {
      parts.push(cur);
      cur = '';
    } else cur += c;
  }
  if (cur.trim()) parts.push(cur);
  return parts.map((p) => p.trim()).filter(Boolean);
}

const camel = (s) => s.replace(/^_+/, '').replace(/_([a-z0-9])/g, (_, c) => c.toUpperCase());
const words = (s) => s.replace(/([a-z0-9])([A-Z])/g, '$1_$2').toLowerCase().split('_').filter(Boolean);
const renamers = {
  camelCase: (s) => camel(s.toLowerCase() === s ? s : words(s).join('_')),
  snake_case: (s) => words(s).join('_'),
  lowercase: (s) => s.toLowerCase(),
  UPPERCASE: (s) => s.toUpperCase(),
  PascalCase: (s) => words(s).map((w) => w[0].toUpperCase() + w.slice(1)).join(''),
  'kebab-case': (s) => words(s).join('-'),
  SCREAMING_SNAKE_CASE: (s) => words(s).join('_').toUpperCase(),
};

function serdeAttrs(attrs) {
  const out = {};
  for (const a of attrs) {
    const m = a.match(/^#\[serde\(([\s\S]*)\)\]$/);
    if (!m) continue;
    for (const part of splitTop(m[1], ',', '"')) {
      const kv = part.match(/^(\w+)\s*(?:=\s*"([^"]*)")?/);
      if (!kv) continue;
      if (kv[1] === 'rename_all' && part.includes('(')) {
        const ser = part.match(/serialize\s*=\s*"([^"]*)"/);
        out.rename_all = ser ? ser[1] : undefined;
        continue;
      }
      if (kv[1] === 'rename' && part.includes('(')) {
        const ser = part.match(/serialize\s*=\s*"([^"]*)"/);
        out.rename = ser ? ser[1] : undefined;
        continue;
      }
      out[kv[1]] = kv[2] ?? true;
    }
  }
  return out;
}

function readAttrs(text, i) {
  const attrs = [];
  for (;;) {
    while (/\s/.test(text[i] ?? '')) i++;
    if (text.startsWith('#[', i)) {
      const end = closing(text, i + 1, '[', ']', '"');
      attrs.push(text.slice(i, end + 1).replace(/\s+/g, ' ').replace(/^#\[ /, '#['));
      i = end + 1;
    } else return { attrs, i };
  }
}

function moduleOf(file) {
  const rel = relative(rustDir, file).split(sep).join('/').replace(/\.rs$/, '');
  if (rel === 'lib' || rel === 'main') return 'crate';
  return 'crate::' + rel.replace(/\/mod$/, '').replaceAll('/', '::');
}

function parseUses(text) {
  const map = new Map();
  const add = (prefix, body) => {
    for (const part of splitTop(body, ',', '"')) {
      const brace = part.indexOf('{');
      if (brace >= 0) {
        const head = part.slice(0, brace).replace(/::\s*$/, '');
        add(prefix ? `${prefix}::${head}` : head, part.slice(brace + 1, part.lastIndexOf('}')));
        continue;
      }
      const as = part.match(/^([\w:]+)\s+as\s+(\w+)$/);
      const path = (as ? as[1] : part).trim();
      const name = as ? as[2] : path.split('::').pop();
      if (name === 'self' || name === '*') continue;
      map.set(name, prefix ? `${prefix}::${path}` : path);
    }
  };
  const re = /^\s*(?:pub(?:\([^)]*\))?\s+)?use\s+([^;]+);/gm;
  let m;
  while ((m = re.exec(text))) add('', m[1].replace(/\s+/g, ''));
  return map;
}

const rustTypes = new Map();
const rustFiles = new Map();
const aliases = new Map();

function parseRustType(s) {
  s = s.trim().replace(/^&\s*(?:'\w+\s+)?(?:mut\s+)?/, '').replace(/^dyn\s+/, '');
  if (s.startsWith('(')) {
    const inner = s.slice(1, s.lastIndexOf(')'));
    const items = splitTop(inner, ',', '"').map(parseRustType);
    if (items.length === 1 && !inner.trim().endsWith(',')) return items[0];
    return items.length ? { k: 'tuple', items } : { k: 'null' };
  }
  if (s.startsWith('[')) {
    const inner = s.slice(1, s.lastIndexOf(']'));
    return { k: 'array', of: parseRustType(splitTop(inner, ';', '"')[0]) };
  }
  const lt = s.indexOf('<');
  const path = (lt >= 0 ? s.slice(0, lt) : s).trim();
  const args = lt >= 0 ? splitTop(s.slice(lt + 1, s.lastIndexOf('>')), ',', '"').filter((a) => !/^'\w+$/.test(a)) : [];
  const name = path.split('::').pop();
  const qual = path.includes('::') ? path.split('::').slice(0, -1).join('::') : '';
  if (['String', 'str', 'PathBuf', 'Path', 'OsString', 'OsStr', 'Url', 'char', 'IpAddr', 'Ipv4Addr', 'Ipv6Addr', 'SocketAddr', 'Uuid', 'Utf8PathBuf'].includes(name)) return { k: 'string' };
  if (name === 'Cow') return args.length && args[args.length - 1] !== 'str' ? parseRustType(args[args.length - 1]) : { k: 'string' };
  if (/^(u8|u16|u32|u64|u128|usize|i8|i16|i32|i64|i128|isize|f32|f64|NonZero\w*)$/.test(name)) return { k: 'number' };
  if (name === 'bool') return { k: 'boolean' };
  if (name === 'Option') return { k: 'option', of: parseRustType(args[0]) };
  if (['Vec', 'VecDeque', 'HashSet', 'BTreeSet', 'IndexSet', 'SmallVec'].includes(name)) return { k: 'array', of: parseRustType(args[0] ?? '_') };
  if (['HashMap', 'BTreeMap', 'IndexMap'].includes(name)) return { k: 'map', of: parseRustType(args[1] ?? '_') };
  if (['Box', 'Arc', 'Rc'].includes(name)) return parseRustType(args[0]);
  if (name === 'Value' || name === 'Map' || name === '_') return { k: 'any' };
  if (name === 'Result') return parseRustType(args[0]);
  return { k: 'ref', name, qual, args: args.map(parseRustType) };
}

for (const file of walk(rustDir, ['.rs'])) {
  const text = readFileSync(file, 'utf8');
  const mod = moduleOf(file);
  const uses = parseUses(text);
  rustFiles.set(file, { mod, uses, text });
  const aliasRe = /^\s*(?:pub(?:\([^)]*\))?\s+)?type\s+(\w+)\s*(?:<([^>]*)>)?\s*=\s*([^;]+);/gm;
  let a;
  while ((a = aliasRe.exec(text))) aliases.set(`${mod}::${a[1]}`, { params: (a[2] ?? '').split(',').map((s) => s.trim()).filter(Boolean), body: a[3] });
  const re = /(?:^|\n)([ \t]*)((?:#\[[^\[\]]*(?:\[[^\[\]]*\][^\[\]]*)*\]\s*)*)(?:pub(?:\([^)]*\))?\s+)?(struct|enum)\s+(\w+)\s*(<[^{(;]*>)?\s*(?:where[^{]*)?([{(;])/g;
  let m;
  while ((m = re.exec(text))) {
    const attrText = m[2];
    const { attrs } = readAttrs(attrText, 0);
    const derive = attrs.filter((x) => x.startsWith('#[derive')).join(' ');
    const ser = /\b(serde::)?Serialize\b/.test(derive);
    const de = /\b(serde::)?Deserialize\b/.test(derive);
    if (!ser && !de) continue;
    const container = serdeAttrs(attrs);
    const kind = m[3];
    const name = m[4];
    const start = m.index + m[0].length - 1;
    const item = { name, kind, mod, file, ser, de, container, generics: m[5] ? splitTop(m[5].slice(1, -1), ',', '"').map((g) => g.split(':')[0].trim()) : [] };
    if (m[6] === ';') item.unit = true;
    else if (m[6] === '(') {
      const end = closing(text, start, '(', ')', '"');
      item.tuple = splitTop(text.slice(start + 1, end), ',', '"').map((f) => parseRustType(f.replace(/^(?:#\[[^\]]*\]\s*)*(?:pub(?:\([^)]*\))?\s+)?/, '')));
    } else {
      const end = closing(text, start, '{', '}', '"');
      const body = text.slice(start + 1, end);
      if (kind === 'struct') {
        item.fields = [];
        for (const raw of splitTop(body, ',', '"')) {
          const { attrs: fa, i } = readAttrs(raw, 0);
          const rest = raw.slice(i).replace(/^pub(?:\([^)]*\))?\s+/, '');
          const colon = rest.indexOf(':');
          if (colon < 0) continue;
          item.fields.push({ rust: rest.slice(0, colon).trim(), type: parseRustType(rest.slice(colon + 1)), serde: serdeAttrs(fa) });
        }
      } else {
        item.variants = [];
        for (const raw of splitTop(body, ',', '"')) {
          const { attrs: va, i } = readAttrs(raw, 0);
          const rest = raw.slice(i).trim();
          const vm = rest.match(/^(\w+)\s*([({])?/);
          if (!vm) continue;
          item.variants.push({ rust: vm[1], unit: !vm[2] && !/=/.test(rest.slice(vm[1].length)) ? true : !vm[2], serde: serdeAttrs(va) });
        }
      }
    }
    if (!rustTypes.has(name)) rustTypes.set(name, []);
    rustTypes.get(name).push(item);
  }
}

function withParents(file) {
  const chain = [];
  let info = rustFiles.get(file);
  while (info) {
    chain.push(info);
    if (!/^use super::\*;/m.test(info.text)) break;
    const above = info.mod.split('::').slice(0, -1).join('::');
    info = [...rustFiles.values()].find((f) => f.mod === above);
  }
  return chain;
}

function resolveRust(ref, file) {
  const list = rustTypes.get(ref.name) ?? [];
  const info = rustFiles.get(file);
  const fromMod = info?.mod;
  if (ref.qual) {
    let q = ref.qual.replace(/^crate::/, '');
    if (q === 'super' && fromMod) q = fromMod.split('::').slice(1, -1).join('::');
    const hit = list.filter((t) => t.mod === `crate::${q}` || t.mod.endsWith(`::${q}`));
    if (hit.length === 1) return hit[0];
  }
  const local = list.filter((t) => t.file === file);
  if (local.length === 1) return local[0];
  const user = withParents(file).find((f) => f.uses.has(ref.name));
  if (user) {
    let path = user.uses.get(ref.name).replace(/^self::/, `${user.mod}::`);
    if (path.startsWith('super::')) path = `${user.mod.split('::').slice(0, -1).join('::')}::${path.slice(7)}`;
    const want = path.split('::').slice(0, -1).join('::').replace(/^crate::/, '');
    const hit = list.filter((t) => t.mod === `crate::${want}` || t.mod.replace(/^crate::/, '') === want || t.mod.endsWith(`::${want}`));
    if (hit.length === 1) return hit[0];
  }
  const same = list.filter((t) => t.mod === fromMod);
  if (same.length === 1) return same[0];
  if (list.length === 1) return list[0];
  return list.length ? 'ambiguous' : undefined;
}

function expandAlias(t, file) {
  if (t.k !== 'ref') return t;
  const alias = withParents(file).map((f) => aliases.get(`${f.mod}::${t.name}`)).find(Boolean);
  if (!alias) return t;
  let body = alias.body;
  alias.params.forEach((p, i) => {
    body = body.replace(new RegExp(`\\b${p}\\b`, 'g'), `(${typeText(t.args[i])})`);
  });
  return parseRustType(body.replace(/\(\(([^()]*)\)\)/g, '($1)'));
}

function typeText(t) {
  if (!t) return '_';
  switch (t.k) {
    case 'string':
      return 'String';
    case 'number':
      return 'u64';
    case 'boolean':
      return 'bool';
    case 'null':
      return '()';
    case 'any':
      return 'Value';
    case 'option':
      return `Option<${typeText(t.of)}>`;
    case 'array':
      return `Vec<${typeText(t.of)}>`;
    case 'map':
      return `HashMap<String,${typeText(t.of)}>`;
    case 'tuple':
      return `(${t.items.map(typeText).join(',')})`;
    default:
      return `${t.qual ? t.qual + '::' : ''}${t.name}${t.args?.length ? `<${t.args.map(typeText).join(',')}>` : ''}`;
  }
}

const tsDecls = new Map();
const sharedTypes = join(root, 'frontend', 'src', 'types');

function declare(name, decl) {
  if (!tsDecls.has(name)) tsDecls.set(name, []);
  tsDecls.get(name).push(decl);
}

function tsDecl(name, from) {
  const list = tsDecls.get(name) ?? [];
  return list.find((d) => d.file === from) ?? list.find((d) => d.file.startsWith(sharedTypes)) ?? (list.length === 1 ? list[0] : undefined);
}

function parseTsType(s, from) {
  s = s.trim();
  while (s.startsWith('(') && closing(s, 0, '(', ')', '\'"`') === s.length - 1) s = s.slice(1, -1).trim();
  const union = splitTop(s.replace(/^\|/, ''), '|', '\'"`');
  if (union.length > 1) return { k: 'union', of: union.map((u) => parseTsType(u, from)) };
  if (s.endsWith('[]')) return { k: 'array', of: parseTsType(s.slice(0, -2), from) };
  if (/^readonly\s/.test(s)) return parseTsType(s.replace(/^readonly\s+/, ''), from);
  if (/^'[^']*'$|^"[^"]*"$/.test(s)) return { k: 'lit', v: s.slice(1, -1) };
  if (s.startsWith('`')) return { k: 'string' };
  if (/^-?\d/.test(s)) return { k: 'number' };
  if (s === 'true' || s === 'false') return { k: 'boolean' };
  if (['string', 'number', 'boolean', 'null', 'undefined'].includes(s)) return { k: s };
  if (['any', 'unknown', 'object', 'never'].includes(s)) return { k: 'any' };
  if (s === 'void') return { k: 'null' };
  if (s.startsWith('[')) return { k: 'tuple', items: splitTop(s.slice(1, -1), ',', '\'"`').map((u) => parseTsType(u, from)) };
  if (s.startsWith('{')) {
    const body = s.slice(1, s.lastIndexOf('}'));
    const index = body.match(/^\s*\[\s*\w+\s*:\s*string\s*\]\s*:\s*([\s\S]+?);?\s*$/);
    if (index) return { k: 'map', of: parseTsType(index[1], from) };
    return { k: 'object', fields: tsFields(body, from) };
  }
  const g = s.match(/^([\w.]+)\s*<([\s\S]*)>$/);
  if (g) {
    const args = splitTop(g[2], ',', '\'"`');
    if (g[1] === 'Array' || g[1] === 'ReadonlyArray') return { k: 'array', of: parseTsType(args[0], from) };
    if (g[1] === 'Record') return { k: 'map', of: parseTsType(args[1], from) };
    return { k: 'any' };
  }
  if (/^[A-Za-z_]\w*$/.test(s)) return { k: 'ref', name: s, from };
  return { k: 'any' };
}

function tsFields(body, from) {
  const fields = new Map();
  const parts = [];
  for (const line of splitTop(body, ';', '\'"`')) parts.push(...splitTop(line, ',', '\'"`'));
  for (const p of parts) {
    const m = p.match(/^(?:readonly\s+)?['"]?([\w$]+)['"]?(\?)?\s*:\s*([\s\S]+)$/);
    if (m) fields.set(m[1], { optional: !!m[2], type: parseTsType(m[3], from) });
  }
  return fields;
}

for (const file of walk(join(root, 'frontend', 'src'), ['.ts', '.svelte'])) {
  const text = readFileSync(file, 'utf8');
  const re = /(?:^|\n)\s*(?:export\s+)?(interface|type)\s+(\w+)\s*(?:<[^>]*>)?\s*(?:extends\s+([\w\s,]+?)\s*)?(=|\{)/g;
  let m;
  while ((m = re.exec(text))) {
    const name = m[2];
    if (m[1] === 'interface') {
      const start = m.index + m[0].length - 1;
      const end = closing(text, start, '{', '}', '\'"`');
      declare(name, { k: 'object', fields: tsFields(text.slice(start + 1, end), file), extends: (m[3] ?? '').split(',').map((s) => s.trim()).filter(Boolean), file });
    } else {
      let i = m.index + m[0].length;
      let depth = 0;
      let j = i;
      for (; j < text.length; j++) {
        const c = text[j];
        if ('\'"`'.includes(c)) {
          j = skipString(text, j);
          continue;
        }
        if ('<([{'.includes(c)) depth++;
        if ('>)]}'.includes(c) && !(c === '>' && text[j - 1] === '=')) depth--;
        if (depth === 0 && (c === ';' || (c === '\n' && !/^\s*[|&]/.test(text.slice(j + 1, j + 40)) && !/[|&=]\s*$/.test(text.slice(i, j))))) break;
      }
      declare(name, { ...parseTsType(text.slice(i, j), file), file });
    }
  }
}

function tsResolve(t, seen = new Set()) {
  if (t.k !== 'ref') return t;
  if (seen.has(t.name)) return { k: 'any' };
  seen.add(t.name);
  const d = tsDecl(t.name, t.from);
  if (!d) return { k: 'unknown-ref', name: t.name };
  if (d.k === 'object' && d.extends?.length) {
    const fields = new Map();
    for (const base of d.extends) {
      const b = tsResolve({ k: 'ref', name: base, from: d.file }, seen);
      if (b.k === 'object') for (const [k, v] of b.fields) fields.set(k, v);
    }
    for (const [k, v] of d.fields) fields.set(k, v);
    return { k: 'object', fields, name: t.name };
  }
  return { ...tsResolve(d, seen), name: t.name };
}

function tsMembers(t) {
  t = tsResolve(t);
  if (t.k === 'union') return t.of.flatMap(tsMembers);
  return [t];
}

const problems = [];
const notes = [];
const compared = new Set();
let pairs = 0;

function serName(field, container) {
  if (field.serde.rename !== undefined) return field.serde.rename;
  const r = container.rename_all && renamers[container.rename_all];
  return r ? r(field.rust) : field.rust;
}

function rustFields(item, seen = new Set()) {
  const out = [];
  if (seen.has(item)) return out;
  seen.add(item);
  for (const f of item.fields ?? []) {
    if (f.serde.skip || f.serde.skip_serializing) continue;
    if (f.serde.flatten) {
      const t = f.type.k === 'option' ? f.type.of : f.type;
      const inner = t.k === 'ref' ? resolveRust(t, item.file) : undefined;
      if (inner && inner !== 'ambiguous' && inner.fields) {
        for (const g of rustFields(inner, seen)) out.push({ ...g, maybeAbsent: g.maybeAbsent || f.type.k === 'option' });
      } else out.push({ name: '*', any: true });
      continue;
    }
    const absent = f.serde.skip_serializing_if !== undefined;
    out.push({ name: serName(f, item.container), type: f.type, maybeAbsent: absent, file: item.file, custom: !!(f.serde.with || f.serde.serialize_with) });
  }
  return out;
}

function variantName(v, item) {
  if (v.serde.rename !== undefined) return v.serde.rename;
  const r = item.container.rename_all && renamers[item.container.rename_all];
  return r ? r(v.rust) : v.rust;
}

function kindOf(t) {
  return { string: 'string', lit: 'string', number: 'number', boolean: 'boolean', array: 'array', tuple: 'array', map: 'object', object: 'object', null: 'null', undefined: 'undefined' }[t.k] ?? t.k;
}

function describe(t) {
  if (!t) return '?';
  if (t.name && t.k !== 'ref') return t.name;
  switch (t.k) {
    case 'lit':
      return `'${t.v}'`;
    case 'array':
      return `${describe(t.of)}[]`;
    case 'union':
      return t.of.map(describe).join(' | ');
    case 'ref':
      return t.name;
    case 'map':
      return `Record<string, ${describe(t.of)}>`;
    case 'object':
      return '{…}';
    case 'tuple':
      return `[${t.items.map(describe).join(', ')}]`;
    default:
      return t.k;
  }
}

function compare(rt, ts, where, file) {
  rt = expandAlias(rt, file);
  if (rt.k === 'any') return;
  const members = tsMembers(ts);
  if (members.some((m) => m.k === 'any' || m.k === 'unknown-ref')) {
    const unknown = members.find((m) => m.k === 'unknown-ref');
    if (unknown) notes.push(`${where}: the TypeScript type ${unknown.name} is not found, not compared`);
    return;
  }
  if (rt.k === 'option') {
    if (!members.some((m) => m.k === 'null')) problems.push(`${where}: Rust can send null here (${typeText(rt)}) but the TypeScript type (${describe(ts)}) does not allow null`);
    const rest = members.filter((m) => m.k !== 'null' && m.k !== 'undefined');
    if (rest.length) compare(rt.of, rest.length === 1 ? rest[0] : { k: 'union', of: rest }, where, file);
    return;
  }
  const real = members.filter((m) => m.k !== 'null' && m.k !== 'undefined');
  if (!real.length) {
    if (rt.k !== 'null') problems.push(`${where}: Rust sends ${typeText(rt)} but the TypeScript type is ${describe(ts)}`);
    return;
  }
  if (rt.k === 'null') return;
  if (rt.k === 'ref') {
    const item = resolveRust(rt, file);
    if (item === 'ambiguous') {
      notes.push(`${where}: more than one Rust type is called ${rt.name}, not compared`);
      return;
    }
    if (!item) {
      notes.push(`${where}: the Rust type ${typeText(rt)} is not a serde type in src-tauri/src, not compared`);
      return;
    }
    return compareItem(item, real, where, ts);
  }
  const want = kindOf(rt);
  const fits = real.filter((m) => kindOf(m) === want);
  if (!fits.length) {
    problems.push(`${where}: Rust sends ${typeText(rt)} but the TypeScript type is ${describe(ts)}`);
    return;
  }
  if (rt.k === 'array') {
    const arr = fits.find((m) => m.k === 'array');
    if (arr) compare(rt.of, arr.of, `${where}[]`, file);
    else {
      const tup = fits.find((m) => m.k === 'tuple');
      tup.items.forEach((it, i) => compare(rt.of, it, `${where}[${i}]`, file));
    }
  } else if (rt.k === 'map') {
    const map = fits.find((m) => m.k === 'map');
    if (map) compare(rt.of, map.of, `${where}{}`, file);
  } else if (rt.k === 'tuple') {
    const tup = fits.find((m) => m.k === 'tuple' && m.items.length === rt.items.length);
    if (!tup) {
      problems.push(`${where}: Rust sends a tuple of ${rt.items.length} but the TypeScript type is ${describe(ts)}`);
      return;
    }
    rt.items.forEach((it, i) => compare(it, tup.items[i], `${where}[${i}]`, file));
  }
}

function compareItem(item, real, where, ts) {
  const key = `${item.mod}::${item.name}|${describe(ts)}`;
  if (compared.has(key)) return;
  compared.add(key);
  pairs++;
  const label = `${where} (${item.name} ↔ ${describe(ts)})`;
  if (item.tuple) {
    if (item.tuple.length === 1) return compare(item.tuple[0], { k: 'union', of: real }, where, item.file);
    return compare({ k: 'tuple', items: item.tuple }, { k: 'union', of: real }, where, item.file);
  }
  if (item.container.transparent && item.fields?.length === 1) return compare(item.fields[0].type, { k: 'union', of: real }, where, item.file);
  if (item.kind === 'enum') {
    const unit = item.variants.every((v) => v.unit);
    if (!unit || item.container.untagged || item.container.tag) {
      notes.push(`${label}: an enum with data, not compared`);
      return;
    }
    const sent = item.variants.filter((v) => !v.serde.skip && !v.serde.skip_serializing).map((v) => variantName(v, item));
    if (real.some((m) => m.k === 'string')) return;
    const lits = new Set(real.filter((m) => m.k === 'lit').map((m) => m.v));
    if (!lits.size) {
      problems.push(`${label}: Rust sends a string here but the TypeScript type is ${describe(ts)}`);
      return;
    }
    for (const v of sent) if (!lits.has(v)) problems.push(`${label}: Rust can send '${v}', which the TypeScript type does not list`);
    for (const v of lits) if (!sent.includes(v)) notes.push(`${label}: the TypeScript type lists '${v}', which Rust never sends`);
    return;
  }
  const obj = real.find((m) => m.k === 'object');
  if (!obj) {
    problems.push(`${label}: Rust sends an object but the TypeScript type is ${describe(ts)}`);
    return;
  }
  const fields = rustFields(item);
  if (fields.some((f) => f.any)) {
    notes.push(`${label}: has a flattened field this check cannot follow, only the known fields are compared`);
  }
  const byName = new Map(fields.filter((f) => !f.any).map((f) => [f.name, f]));
  for (const [name, tf] of obj.fields) {
    const rf = byName.get(name);
    if (!rf) {
      if (!fields.some((f) => f.any)) problems.push(`${label}: the interface reads '${name}', which Rust never sends`);
      continue;
    }
    if (rf.maybeAbsent && !tf.optional && !tsMembers(tf.type).some((m) => m.k === 'undefined')) {
      problems.push(`${label}: Rust leaves '${name}' out when it is empty, but the TypeScript type says it is always there; make it '${name}?:'`);
    }
    if (rf.custom) continue;
    compare(rf.type, tf.type, `${where}.${name}`, rf.file);
  }
  for (const [name] of byName) if (!obj.fields.has(name)) notes.push(`${label}: Rust sends '${name}', which the TypeScript type does not declare`);
}

const commands = new Map();
for (const [file, info] of rustFiles) {
  const text = info.text;
  const re = /#\[tauri::command(\([^)]*\))?\]\s*(?:#\[[^\]]*\]\s*)*pub\s+(?:async\s+)?fn\s+(\w+)\s*(?:<[^>]*>)?\s*\(/g;
  let m;
  while ((m = re.exec(text))) {
    const open = m.index + m[0].length - 1;
    const end = closing(text, open, '(', ')', '"');
    const params = new Map();
    for (const p of splitTop(text.slice(open + 1, end), ',', '"')) {
      const at = p.indexOf(':');
      const type = p.slice(at + 1).trim();
      if (injected.test(type)) continue;
      params.set(camel(p.slice(0, at).replace(/^mut\s+/, '').trim()), parseRustType(type));
    }
    const after = text.slice(end + 1, text.indexOf('{', end));
    const ret = after.match(/->\s*([\s\S]+?)\s*(?:where\b|$)/);
    commands.set(m[2], { file, params, ret: ret ? parseRustType(ret[1]) : { k: 'null' } });
  }
}

function arrowParams(text, before, file) {
  const lineStart = text.lastIndexOf('\n', text.lastIndexOf('=>', before)) + 1;
  const head = text.slice(lineStart, before);
  const arrow = head.lastIndexOf('=>');
  if (arrow < 0) return new Map();
  const close = head.lastIndexOf(')', arrow);
  const open = close >= 0 ? head.lastIndexOf('(', close) : -1;
  const out = new Map();
  if (open < 0) return out;
  for (const p of splitTop(head.slice(open + 1, close), ',', '\'"`')) {
    const m = p.match(/^(\w+)\??\s*:\s*([\s\S]+?)(?:\s*=\s*[\s\S]*)?$/);
    if (m) out.set(m[1], parseTsType(m[2], file));
  }
  return out;
}

let calls = 0;
for (const file of walk(join(root, 'frontend', 'src'), ['.ts', '.svelte'])) {
  const text = readFileSync(file, 'utf8');
  const rel = relative(root, file).replaceAll('\\', '/');
  const re = /\binvoke\s*</g;
  let m;
  while ((m = re.exec(text))) {
    if (/[\w.$]/.test(text[m.index - 1] ?? '')) continue;
    const lt = m.index + m[0].length - 1;
    const gt = closing(text, lt, '<', '>', '\'"`');
    let i = gt + 1;
    while (/\s/.test(text[i])) i++;
    if (text[i] !== '(') continue;
    const end = closing(text, i, '(', ')', '\'"`');
    const args = splitTop(text.slice(i + 1, end), ',', '\'"`');
    const name = args[0]?.match(/^['"`](\w+)['"`]$/)?.[1];
    const cmd = name && commands.get(name);
    if (!cmd) continue;
    calls++;
    const line = text.slice(0, m.index).split('\n').length;
    const where = `${rel}:${line} ${name}`;
    compare(cmd.ret, parseTsType(text.slice(lt + 1, gt), file), `${where} result`, cmd.file);
    if (args[1]?.startsWith('{')) {
      const params = arrowParams(text, m.index, file);
      for (const entry of splitTop(args[1].slice(1, args[1].lastIndexOf('}')), ',', '\'"`')) {
        const km = entry.match(/^(\w+)(?:\s*:\s*(\w+))?$/);
        if (!km) continue;
        const ts = params.get(km[2] ?? km[1]);
        const rt = cmd.params.get(km[1]);
        if (!ts || !rt) continue;
        compareSent(rt, ts, `${where} argument ${km[1]}`, cmd.file);
      }
    }
  }
}

function compareSent(rt, ts, where, file) {
  rt = expandAlias(rt, file);
  if (rt.k === 'option') {
    const rest = tsMembers(ts).filter((m) => m.k !== 'null' && m.k !== 'undefined');
    if (rest.length) compareSent(rt.of, rest.length === 1 ? rest[0] : { k: 'union', of: rest }, where, file);
    return;
  }
  const real = tsMembers(ts).filter((m) => m.k !== 'null' && m.k !== 'undefined');
  if (rt.k === 'array') {
    const arr = real.find((m) => m.k === 'array');
    if (arr) compareSent(rt.of, arr.of, `${where}[]`, file);
    return;
  }
  if (rt.k !== 'ref') return;
  const item = resolveRust(rt, file);
  if (!item || item === 'ambiguous' || !item.fields) return;
  const obj = real.find((m) => m.k === 'object');
  if (!obj) return;
  const key = `sent:${item.mod}::${item.name}|${describe(ts)}`;
  if (compared.has(key)) return;
  compared.add(key);
  pairs++;
  const label = `${where} (${describe(ts)} → ${item.name})`;
  const defaults = item.container.default !== undefined;
  const names = new Map();
  for (const f of item.fields) {
    if (f.serde.skip || f.serde.skip_deserializing) continue;
    if (f.serde.flatten) return;
    names.set(f.serde.rename ?? (item.container.rename_all && renamers[item.container.rename_all] ? renamers[item.container.rename_all](f.rust) : f.rust), f);
    if (f.serde.alias) names.set(f.serde.alias, f);
  }
  for (const [name, f] of names) {
    const required = !defaults && f.serde.default === undefined && f.type.k !== 'option';
    const tf = obj.fields.get(name);
    if (required && (!tf || tf.optional)) problems.push(`${label}: Rust needs '${name}' to read it, but the TypeScript type ${tf ? 'may leave it out' : 'does not have it'}`);
  }
  for (const [name] of obj.fields) if (!names.has(name)) problems.push(`${label}: the interface sends '${name}', which Rust does not read, so it is lost`);
  for (const [name, tf] of obj.fields) {
    const f = names.get(name);
    if (f) compareSent(f.type, tf.type, `${where}.${name}`, item.file);
  }
}

console.log(`Type check: ${calls} typed calls, ${pairs} Rust and TypeScript type pairs compared`);
if (verbose) for (const n of [...new Set(notes)]) console.log(`  note ${n}`);
for (const p of [...new Set(problems)]) console.log(`  FAIL ${p}`);
if (problems.length) {
  console.log(`${new Set(problems).size} problem(s)`);
  process.exit(1);
}
console.log('The interface reads every value the way the app sends it');
