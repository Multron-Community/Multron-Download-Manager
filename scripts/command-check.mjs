#!/usr/bin/env node
import { readFileSync, readdirSync, statSync } from 'node:fs';
import { join, relative, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const verbose = process.argv.includes('--verbose');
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

function closing(text, start, open, close, quotes = '"\'`') {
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

function skipString(text, i) {
  const q = text[i];
  for (let j = i + 1; j < text.length; j++) {
    if (text[j] === '\\') j++;
    else if (text[j] === q) return j;
  }
  return text.length;
}

function splitTop(text, quotes = '"\'`') {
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
    if (c === ',' && depth === 0) {
      parts.push(cur);
      cur = '';
    } else cur += c;
  }
  if (cur.trim()) parts.push(cur);
  return parts.map((p) => p.trim()).filter(Boolean);
}

const camel = (s) => s.replace(/^_+/, '').replace(/_([a-z0-9])/g, (_, c) => c.toUpperCase());

const commands = new Map();
for (const file of walk(join(root, 'src-tauri', 'src'), ['.rs'])) {
  const text = readFileSync(file, 'utf8');
  const re = /#\[tauri::command(\([^)]*\))?\]\s*(?:#\[[^\]]*\]\s*)*pub\s+(?:async\s+)?fn\s+(\w+)\s*(?:<[^>]*>)?\s*\(/g;
  let m;
  while ((m = re.exec(text))) {
    if (m[1] && /rename_all/.test(m[1])) throw new Error(`${m[2]}: rename_all on a command is not handled by this check`);
    const open = m.index + m[0].length - 1;
    const end = closing(text, open, '(', ')', '"');
    const params = new Map();
    for (const p of splitTop(text.slice(open + 1, end), '"')) {
      const at = p.indexOf(':');
      const name = p.slice(0, at).replace(/^mut\s+/, '').trim();
      const type = p.slice(at + 1).trim();
      if (injected.test(type)) continue;
      params.set(camel(name), { rust: name, type, optional: /^Option\s*</.test(type) });
    }
    commands.set(m[2], { file: relative(root, file), params });
  }
}

const lib = readFileSync(join(root, 'src-tauri', 'src', 'lib.rs'), 'utf8');
const handler = lib.match(/generate_handler!\s*\[([\s\S]*?)\]/);
if (!handler) throw new Error('generate_handler! not found in lib.rs');
const registered = new Set(handler[1].split(',').map((s) => s.trim().split('::').pop()).filter(Boolean));

function nullableParams(text, before) {
  const start = Math.max(text.lastIndexOf('\n', before - 1), 0);
  let lineStart = start;
  for (let back = 0; back < 3 && lineStart > 0; back++) {
    const line = text.slice(lineStart, before);
    if (/=>\s*$/.test(line.replace(/\s+$/, '')) || /\)\s*=>/.test(line)) break;
    lineStart = text.lastIndexOf('\n', lineStart - 1);
  }
  const head = text.slice(Math.max(lineStart, 0), before);
  const arrow = head.lastIndexOf('=>');
  if (arrow < 0) return new Set();
  const close = head.lastIndexOf(')', arrow);
  if (close < 0) return new Set();
  let depth = 0;
  let open = -1;
  for (let i = close; i >= 0; i--) {
    if (head[i] === ')') depth++;
    else if (head[i] === '(') {
      depth--;
      if (depth === 0) {
        open = i;
        break;
      }
    }
  }
  if (open < 0) return new Set();
  const out = new Set();
  for (const p of splitTop(head.slice(open + 1, close))) {
    const m = p.match(/^(\w+)(\?)?\s*(?::\s*([\s\S]*?))?(\s*=\s*[\s\S]*)?$/);
    if (!m) continue;
    const [, name, question, type, def] = m;
    if (def) continue;
    if (question || (type && /\b(null|undefined)\b/.test(type))) out.add(name);
  }
  return out;
}

const problems = [];
const notes = [];
const used = new Set();
let calls = 0;
for (const file of walk(join(root, 'frontend', 'src'), ['.ts', '.svelte'])) {
  const text = readFileSync(file, 'utf8');
  const rel = relative(root, file).replaceAll('\\', '/');
  const re = /\binvoke\s*/g;
  let m;
  while ((m = re.exec(text))) {
    if (/[\w.$]/.test(text[m.index - 1] ?? '')) continue;
    let i = m.index + m[0].length;
    if (text[i] === '<') {
      const end = closing(text, i, '<', '>');
      if (end < 0) continue;
      i = end + 1;
      while (/\s/.test(text[i])) i++;
    }
    if (text[i] !== '(') continue;
    const end = closing(text, i, '(', ')');
    const args = splitTop(text.slice(i + 1, end));
    const line = text.slice(0, m.index).split('\n').length;
    const where = `${rel}:${line}`;
    const nameMatch = args[0]?.match(/^['"`]([\w]+)['"`]$/);
    if (!nameMatch) {
      if (args[0] && !/^plugin:/.test(args[0])) notes.push(`${where}: command name is not a plain string (${args[0].slice(0, 40)}), not checked`);
      continue;
    }
    const name = nameMatch[1];
    if (name.startsWith('plugin:')) continue;
    calls++;
    used.add(name);
    const cmd = commands.get(name);
    if (!cmd) {
      problems.push(`${where}: '${name}' is not a #[tauri::command] in src-tauri/src`);
      continue;
    }
    if (!registered.has(name)) problems.push(`${where}: '${name}' is not listed in generate_handler! in lib.rs`);
    const arg = args[1];
    if (arg === undefined) {
      for (const [key, p] of cmd.params) if (!p.optional) problems.push(`${where}: '${name}' needs '${key}' (${p.type}) but is called with no arguments`);
      continue;
    }
    if (!arg.startsWith('{')) {
      notes.push(`${where}: '${name}' gets ${arg.slice(0, 40)}, not an object literal, not checked`);
      continue;
    }
    const body = arg.slice(1, arg.lastIndexOf('}'));
    const keys = new Map();
    let spread = false;
    for (const entry of splitTop(body)) {
      if (entry.startsWith('...')) {
        spread = true;
        continue;
      }
      const km = entry.match(/^['"]?(\w+)['"]?\s*(?::\s*([\s\S]*))?$/);
      if (!km) {
        notes.push(`${where}: '${name}' has an entry this check cannot read: ${entry.slice(0, 40)}`);
        continue;
      }
      keys.set(km[1], (km[2] ?? km[1]).trim());
    }
    const nullable = nullableParams(text, m.index);
    for (const [key, value] of keys) {
      const p = cmd.params.get(key);
      if (!p) {
        const near = [...cmd.params.keys()].join(', ') || 'none';
        problems.push(`${where}: '${name}' gets '${key}', which the command does not take (it takes: ${near})`);
        continue;
      }
      const maybeEmpty = value === 'null' || value === 'undefined' || /\?\?\s*null$/.test(value) || nullable.has(value);
      if (maybeEmpty && !p.optional) problems.push(`${where}: '${name}' may send '${key}' as null or leave it out, but the command needs it (${p.type}); make it Option<…> or always send a value`);
    }
    if (!spread) {
      for (const [key, p] of cmd.params) if (!p.optional && !keys.has(key)) problems.push(`${where}: '${name}' does not send '${key}' (${p.type}), which the command needs`);
    }
  }
}

const unused = [...registered].filter((n) => !used.has(n)).sort();
console.log(`Command check: ${commands.size} commands in Rust, ${registered.size} registered, ${calls} calls from the interface`);
if (verbose) for (const n of notes) console.log(`  note ${n}`);
if (unused.length) console.log(`  not called by the interface (other windows or the browser bridge may use them): ${unused.join(', ')}`);
for (const p of problems) console.log(`  FAIL ${p}`);
if (problems.length) {
  console.log(`${problems.length} problem(s)`);
  process.exit(1);
}
console.log('Every call sends the arguments its command takes');
