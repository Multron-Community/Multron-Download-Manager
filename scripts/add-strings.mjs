#!/usr/bin/env node
import fs from 'node:fs';
import path from 'node:path';
import { root } from './lib.mjs';

const file = process.argv[2];
if (!file) {
  console.error('usage: node scripts/add-strings.mjs <texts.json>   {"English text": {"tr": "...", "de": "..."}}');
  process.exit(2);
}
const texts = JSON.parse(fs.readFileSync(file, 'utf8'));
const folder = path.join(root, 'lang');
const codes = fs.readdirSync(folder).filter((f) => f.endsWith('.ini')).map((f) => f.slice(0, -4));
const left = (text) => text.replaceAll('\\', '\\\\').replaceAll('=', '\\=');

const missing = Object.entries(texts).flatMap(([english, by]) => codes.filter((c) => c !== 'en' && !by[c]?.trim()).map((c) => `${c}: ${english}`));
const holes = (text) => [...text.matchAll(/\{\w+\}/g)].map(String).sort().join();
const broken = Object.entries(texts).flatMap(([english, by]) => Object.entries(by).filter(([, text]) => holes(text) !== holes(english)).map(([c]) => `${c}: other {placeholders} than "${english}"`));
if (missing.length || broken.length) {
  console.error([...missing.map((m) => `missing ${m}`), ...broken].join('\n'));
  process.exit(1);
}

let added = 0;
for (const code of codes) {
  const at = path.join(folder, `${code}.ini`);
  const raw = fs.readFileSync(at, 'utf8');
  const end = raw.includes('\r\n') ? '\r\n' : '\n';
  const known = new Set(raw.split(/\r?\n/));
  const lines = Object.entries(texts).map(([english, by]) => [`${left(english)}=`, code === 'en' ? english : by[code]]);
  const fresh = lines.filter(([key]) => ![...known].some((l) => l.startsWith(key)));
  if (!fresh.length) continue;
  fs.writeFileSync(at, raw.replace(/\s*$/, end) + fresh.map(([key, text]) => key + text + end).join(''));
  added += fresh.length;
}
console.log(`${added} lines added to ${codes.length} languages`);
