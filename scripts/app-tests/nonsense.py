import json, os, random, re, sys, time
import app, window
from app import *
from window import call, refused, request, together
KIND = sys.argv[1]
SEED = int(os.environ.get('SEED') or 1)
COUNT = int(os.environ.get('COUNT') or 0)
R = random.Random(SEED)
COMMANDS = '''
    add_download app_lock_change app_lock_check app_lock_set app_update_ready appearance_support apply_appearance apply_category_language
    approve_extension archive_list ask_confirm ask_progress ask_request ask_started auto_backup_now auto_backups background_data background_store
    backup_export backup_import bridge_status browser_list captcha_dismiss captcha_list captcha_open check_app_update check_component check_link
    check_updates clear_cookies clear_finished clear_traces cloud_history cloud_history_clear cloud_report_wrong cloud_scan_all cloud_scan_download
    cloud_scan_paths cloud_scan_report cloud_scan_stop cloud_scan_with_password cloud_status create_torrent discover_feeds disk_space display_info
    display_ready dns_presets dns_test download_app_update download_history download_history_clear download_history_remove drag_out drag_out_supported
    extension_dir extract_download extract_with_password fastest_trackers find_duplicate find_sha256 get_bootstrap get_downloads get_global_stats
    get_settings i2p_status install_deno install_ffmpeg install_firefox_xpi ip_filter_status language_folder language_list language_reload
    language_strings login_test mandatory_update_later mandatory_update_status media_probe move_download move_in_queue network_adapters notice_dismiss
    notice_layout notice_list notice_show_download open_confirm_window open_file open_path open_url pause_all pause_download playback_cancel
    playback_open playback_reveal playback_start playback_status podcast_search probe_url proxy_test qr_svg quarantine_delete quarantine_list
    quarantine_restore reload_ip_filter remote_new_password remote_status remove_download remove_downloads remove_extension
    remove_extension_everywhere rename_download reset_settings resume_all resume_download retry_mandatory_update reveal_downloaded_file rss_download
    rss_feeds rss_mark rss_refresh rss_resolve save_settings save_settings_changes scan_page search_sites set_download_category set_download_login
    set_download_meta set_download_mirrors set_download_priority set_expected_hash set_speed_limit set_start_time set_threads set_torrent_upload_limit
    setup_extension show_in_folder site_rule_test smartscreen_status start_download_now start_reached start_torrent_engine starting_steps stop_all
    take_pending tools_status tor_check tor_detect torrent_add_peers torrent_add_trackers torrent_ask_again torrent_auto_manage torrent_certificate
    torrent_details torrent_edit_tracker torrent_export torrent_file_priority torrent_force_start torrent_inspect torrent_merge_trackers
    torrent_piece_order torrent_recheck torrent_rename_file torrent_search torrent_session_status torrent_set_files torrent_sharing torrent_sources
    torrent_stream_url tracker_access tracker_check tracker_open tracker_status tracker_torrent update_ytdlp virustotal_check virustotal_open
    web_picture
'''.split()
CALM = dict(autoUpdate=False, checkUpdatesOnStartup=False, torrentDht=False, torrentLsd=False, torrentUpnp=False, torrentPublicTrackers=False)
MINE = '/tmp/mine'
LONG = 'x' * 70000
IDS = []
TEXTS = ['', ' ', '.', '..', '/', '-', '--help', '%s%n', '\0', '\n', "'; DROP", '$(id)', '`id`', '../../etc/passwd', '/etc/passwd', '/dev/zero', '/dev/tty', '/proc/self/mem', '/tmp', DOWN, DOWN + '/x',
         'http://', 'http://127.0.0.1:9/x', 'https://[::1', 'http://a@b:c@d/', 'magnet:?xt=urn:btih:' + 'a' * 40, 'file:///etc/passwd', 'javascript:1', 'en', 'tr', '../en', '<b>x</b>', '\u202egnp.exe', '\ud83d\ude00', LONG,
         '0' * 64, 'null', '[]', '{}', 'NaN', '-1', '1e999', '2026-99-99', 'image/png', '*', '(((((', '[a-', '\\\\server\\x', 'C:\\x', 'CON']
NUMBERS = [0, 1, -1, 2, 7, 255, 256, 65535, 65536, 2**31, 2**32, 2**53, -2**53, 1e30, 0.5, -0.0]
wrong = []

def miss(what, *more):
    wrong.append(what)
    print('  FAIL', f'{KIND} SEED={SEED}:', what, *[str(m)[:600] for m in more], flush=True)

def any_value(deep=0):
    k = R.randrange(9 if deep < 3 else 6)
    if k < 2:
        return R.choice(TEXTS)
    if k == 2:
        return R.choice(NUMBERS)
    if k == 3:
        return R.choice([True, False, None])
    if k < 6:
        return R.choice(IDS or TEXTS)
    if k == 6:
        return [any_value(deep + 1) for _ in range(R.choice([0, 1, 3, 40]))]
    return {R.choice(['id', 'url', 'dir', 'kind', 'name', 'path', 'threads', 'x']): any_value(deep + 1) for _ in range(R.choice([0, 2, 5]))}

def fitting(expected):
    e = expected.lower()
    if 'sequence' in e or 'array' in e:
        return R.choice([[], [R.choice(IDS or TEXTS)], [R.choice(TEXTS) for _ in range(30)], [R.choice(NUMBERS[:8]) for _ in range(5)]])
    if 'bool' in e:
        return R.random() < 0.5
    if 'string' in e or 'identifier' in e:
        return R.choice(TEXTS + IDS * 8)
    if re.search(r'\b[iuf](8|16|32|64|size)\b|integer|float', e):
        return R.choice(NUMBERS)
    if 'struct' in e or 'map' in e or 'object' in e:
        return R.choice([{}, any_value(1) or {}, {'url': R.choice(TEXTS), 'kind': R.choice([None, 'http', 'media', 'torrent', 'x']), 'startPaused': True}])
    return any_value()

KNOWN = {}

def learn(name):
    args = {}
    for _ in range(40):
        why = refused(name, **args)
        if why is None:
            break
        m = re.search(r'missing required key (\w+)', why)
        if m:
            args[m.group(1)] = 'x'
            continue
        m = re.search(r'invalid args `(\w+)`.*?expected (.*)$', why, re.S)
        if not m:
            break
        KNOWN.setdefault(name, {})[m.group(1)] = m.group(2)
        args[m.group(1)] = fitting(m.group(2))
    kinds = KNOWN.setdefault(name, {})
    for k in args:
        kinds.setdefault(k, 'a string')

def draw(name):
    args = {k: fitting(e) if R.random() < 0.85 else any_value() for k, e in KNOWN.get(name, {}).items()}
    if args and R.random() < 0.05:
        args.pop(R.choice(list(args)))
    return name, args

def crashes():
    text = open('/tmp/app.log', errors='replace').read()
    return [l[:300] for l in text.splitlines() if 'panicked at' in l or 'stack overflow' in l]

def told(calls):
    return ' | '.join(f'{n}({json.dumps(a)[:160]})' for n, a in calls)

def alive(calls):
    if len(pids()) != 1:
        miss('the app is gone', told(calls))
        return False
    t = time.time()
    try:
        call('get_global_stats')
    except Exception as e:
        miss(f'the window no longer answers: {e}', told(calls))
        return False
    if time.time() - t > 5:
        miss(f'the window answered after {time.time() - t:.0f} s', told(calls))
    return True

def begin():
    os.makedirs(DOWN, exist_ok=True)
    os.makedirs(MINE)
    for i in range(20):
        open(f'{MINE}/keep{i}.txt', 'w').write(f'mine {i}')
        open(f'{HOME}/keep{i}.txt', 'w').write(f'mine {i}')
    settings(**CALM)
    if window.launch() is None:
        raise SystemExit('the app does not start')
    for i in range(4):
        IDS.append(request(f'http://127.0.0.1:9/n{i}.bin', filename=f'n{i}.bin', startPaused=True))
    IDS.append(request('magnet:?xt=urn:btih:' + 'b' * 40, startPaused=True))

def untouched():
    lost = [p for d in (MINE, HOME) for i in range(20) if not os.path.exists(p := f'{d}/keep{i}.txt') or open(p).read() != f'mine {i}']
    lost and miss('files of the user were changed', lost[:5])
    for p in ('/etc/passwd', '/etc/hosts'):
        os.path.getsize(p) or miss(f'{p} is empty')

def commands():
    begin()
    for name in COMMANDS:
        try:
            learn(name)
        except RuntimeError as e:
            miss(f'{name}: {e}')
        if not alive([(name, KNOWN.get(name, {}))]):
            return
    print('  ', len(KNOWN), 'commands,', sum(map(len, KNOWN.values())), 'values', flush=True)
    seen = 0
    for i in range(COUNT or 300):
        calls = [draw(R.choice(COMMANDS)) for _ in range(R.choice([1, 4, 12]))]
        t = time.time()
        try:
            together(*calls)
        except (RuntimeError, OSError) as e:
            miss(f'batch {i}: {type(e).__name__} {e}', told(calls))
            return
        if time.time() - t > 45:
            miss(f'batch {i} took {time.time() - t:.0f} s', told(calls))
        if not alive(calls):
            return
        bad = crashes()
        if len(bad) > seen:
            seen = len(bad)
            miss(f'batch {i}: {bad[-1]}', told(calls))
        if i % 25 == 24:
            untouched()
            now = [x['id'] for x in window.shown()]
            IDS[:] = (now or IDS)[:8]
            if len(now) > 60:
                call('remove_downloads', ids=now[30:], deleteFiles=False)
    untouched()
    quit_app()

if __name__ == '__main__':
    {'commands': commands}[KIND]()
    print(f'RESULT {KIND} SEED={SEED}: {COUNT or 300} batches, {len(wrong)} wrong')
    sys.exit(1 if wrong else 0)
