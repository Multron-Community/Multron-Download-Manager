#!/usr/bin/env node
import { spawnSync } from 'node:child_process';
import { readFileSync, readdirSync } from 'node:fs';
import path from 'node:path';
import { root } from './lib.mjs';

const REQUIRED = [
  'a_public_site_cannot_redirect_to_a_name_that_leads_home',
  'a_public_list_cannot_send_the_app_into_the_home_network',
  'hostile_servers_cannot_hold_the_lookup_up_or_fill_the_memory',
  'a_cookie_cannot_smuggle_in_another_line',
  'names_never_become_part_of_the_command_text',
  'hostile_names_do_not_run_anything',
  'passwords_tried_at_the_same_time_are_all_counted',
  'only_devices_nearby_reach_the_remote_control',
  'only_ip_and_localhost_hosts_are_served',
  'logins_never_reach_the_server_a_redirect_leads_to',
  'logins_stay_on_their_own_site',
  'redirects_never_lead_into_the_own_network',
  'refuses_paths_that_leave_the_folder',
  'the_browser_cannot_name_files_on_this_computer',
  'pages_inside_torrents_are_never_shown_as_pages',
  'addresses_are_checked_without_their_secrets',
  'endless_pages_are_not_kept_in_memory',
  'damaged_country_lists_never_crash',
  'udp_trackers_are_not_asked_around_a_proxy',
  'a_proxy_turns_off_everything_that_would_show_the_own_address',
  'a_second_address_gets_no_secrets_of_the_first',
  'only_web_links_and_magnets_of_a_feed_are_used',
  'a_file_is_never_moved_over_another_one',
  'a_torrent_cannot_send_commands_into_the_local_network',
  'wrong_data_from_the_web_never_ends_as_done',
  'requests_outside_the_torrent_are_refused',
];
const GROUPS = [
  'command_tests', 'remote::', 'bridge::', 'clicknload', 'engine::tests::logins', 'redirects_never', 'unpack::tests',
  'cloudscan::', 'protection::', 'util::', 'security::', 'selfupdate::', 'toolsig::', 'nativehost::', 'saved_data',
  'hostile', 'tracker_server', 'geoip::', 'app_lock::', 'around_a_proxy', 'a_proxy_turns_off',
  'home_guard::', 'measure::', 'a_cookie_cannot', 'a_second_address', 'rss::',
  'into_the_local_network', 'wrong_data_from_the_web', 'requests_outside_the_torrent',
];
const RULES = [
  { name: 'certificate checks switched off', files: /^src-tauri\/src\/.*\.rs$/, bad: /danger_accept_invalid_(certs|hostnames)\(true\)/ },
  { name: 'text run as code', files: /^(extension|frontend\/src)\/.*\.(js|ts|svelte)$/, bad: /\beval\(|new Function\(/ },
  { name: 'raw HTML', files: /^(extension|frontend\/src)\/.*\.(js|ts|svelte)$/, bad: /\{@html (?!own\.remoteQr\.svg\})|insertAdjacentHTML|\.(inner|outer)HTML\s*=(?!=)/ },
  { name: 'private key', files: /\.(rs|js|mjs|ts|svelte|py|sh|ps1|yml|yaml|json|toml|ini)$/, bad: /-----BEGIN (RSA |EC |OPENSSH |PGP )?PRIVATE KEY( BLOCK)?-----\s*(\\n)?[A-Za-z0-9+/=]{40}/ },
  { name: 'action without a fixed commit', files: /^\.github\/workflows\/.*\.yml$/, bad: /uses: (?!\.\/)[^\s@]+@(?![0-9a-f]{40}\b)/ },
];
const SKIP = new Set(['node_modules', 'target', 'dist', 'out', '.git', 'patches', 'extension-build', 'gen', 'corpus']);

function* sources(dir) {
  for (const entry of readdirSync(path.join(root, dir), { withFileTypes: true })) {
    const file = dir ? `${dir}/${entry.name}` : entry.name;
    if (entry.isDirectory()) {
      if (!SKIP.has(entry.name)) yield* sources(file);
    } else if (entry.isFile() && file !== 'scripts/security-tests.mjs') {
      yield file;
    }
  }
}

let problems = 0;
let checked = 0;
for (const file of sources('')) {
  const rules = RULES.filter((r) => r.files.test(file));
  if (!rules.length) continue;
  checked += 1;
  const text = readFileSync(path.join(root, file), 'utf8');
  for (const rule of rules) {
    const found = rule.bad.exec(text);
    if (!found) continue;
    problems += 1;
    console.error(`${file}:${text.slice(0, found.index).split('\n').length}: ${rule.name}`);
  }
}
console.log(`${checked} source files checked, ${problems} problems`);
if (process.argv.includes('--source-only')) process.exit(problems ? 1 : 0);

const run = spawnSync('cargo', ['test', '--locked', '--lib', '--', ...GROUPS], {
  cwd: path.join(root, 'src-tauri'),
  encoding: 'utf8',
  maxBuffer: 1 << 28,
  stdio: ['ignore', 'pipe', 'inherit'],
});
const out = run.stdout ?? '';
process.stdout.write(out);
const passed = new Set([...out.matchAll(/^test (\S+)(?: - should panic)? \.\.\. ok$/gm)].map((m) => m[1].split('::').pop()));
const missing = REQUIRED.filter((name) => !passed.has(name));
if (missing.length) console.error(`Not run or not passed: ${missing.join(', ')}`);
console.log(`${passed.size} attack tests passed`);
process.exit(run.status || problems || missing.length ? 1 : 0);
