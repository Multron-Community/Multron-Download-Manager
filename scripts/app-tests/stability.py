from app import *
import contextlib, random, urllib.parse, resource, http.server, threading, socketserver
B = 'http://127.0.0.1:8099'
MB = srv.MB
GB = 1 << 30
R = random.Random(11)
os.environ['RUST_LOG'] = 'info'
which = sys.argv[1]
print('==', which)
BASE = dict(autoUpdate=False, torrentDht=False, torrentLsd=False, torrentUpnp=False)

def intact(n, size):
    p = find(n)
    return bool(p) and os.path.getsize(p) == size and sha(p) == srv.digest(sum(n.encode()), size)

def states():
    return [(x['name'][:24], x['status'], (x.get('downloaded') or 0) // MB, str(x.get('error') or '')[:80]) for x in items() or []]

def finished(n, s):
    return wait(lambda: len(items()) == n and all((x['status'] == 'completed' for x in items())), s, 0.5)

if which == 'signals':
    s = server()
    settings(**BASE)
    size = 60 * MB
    start()
    up()
    for i in range(4):
        cli('add', f'{B}/f/steady/{size}/s{i}.bin')
    for sig in (signal.SIGTERM, signal.SIGINT, signal.SIGHUP, signal.SIGTERM):
        time.sleep(3)
        before = sum((x.get('downloaded') or 0 for x in items()))
        for p in pids():
            os.kill(int(p), sig)
        gone = wait(lambda: not pids(), 20, 0.05)
        ok(f'{sig.name} closes the app', gone is not None and gone < 6, f'{gone} s')
        start()
        up()
        after = sum((x.get('downloaded') or 0 for x in items()))
        ok(f'nothing is lost after {sig.name}', len(items()) == 4 and after >= before, f'{before // MB} MB -> {after // MB} MB')
    ok('all finish afterwards', finished(4, 90) is not None, states())
    for i in range(4):
        ok(f's{i}.bin is intact', intact(f's{i}.bin', size))

if which == 'fewfiles':
    s = server()
    settings(**BASE, maxConcurrent=12)
    resource.setrlimit(resource.RLIMIT_NOFILE, (400, 400))
    start()
    resource.setrlimit(resource.RLIMIT_NOFILE, (400, 400))
    ok('starts with 400 open files allowed', up() is not None)
    for i in range(40):
        cli('add', '--connections', '16', f'{B}/f/ok/{6 * MB}/f{i}.bin')
    ok('40 downloads finish', finished(40, 150) is not None, [x for x in states() if x[1] != 'completed'][:4])
    ok('all are intact', all((intact(f'f{i}.bin', 6 * MB) for i in range(40))))

if which == 'names':
    NAMES = ['../../escape1.bin', '..\\..\\escape2.bin', '/etc/escape3.bin', 'CON', 'nul.txt', 'a' * 400 + '.bin', '雪' * 200 + '.bin', '\u202egnp.exe', '-rf.bin', '.hidden.bin', 'trailing. . ', 'tab\tnew\nline.bin', 'x;$(touch pwned)`id`.bin', '%2e%2e%2f%2e%2e%2fescape4.bin', '😀 smile.bin', 'e\u0301 combined.bin', ' ', '.', '..', 'q"uote\'s.bin']

    class H(http.server.BaseHTTPRequestHandler):

        def log_message(self, *a):
            pass

        def do_HEAD(self):
            self.do_GET()

        def do_GET(self):
            i = int(self.path.strip('/').split('/')[0])
            body = srv.data(i, 0, 5000 + i)
            self.send_response(200)
            self.send_header('content-length', str(len(body)))
            self.send_header('content-type', 'application/octet-stream')
            self.send_header('content-disposition', "attachment; filename*=UTF-8''" + urllib.parse.quote(NAMES[i], safe=''))
            self.end_headers()
            if self.command == 'GET':
                self.wfile.write(body)
    w = http.server.ThreadingHTTPServer(('127.0.0.1', 8098), H)
    threading.Thread(target=w.serve_forever, daemon=True).start()
    settings(**BASE)
    start()
    up()
    for i in range(len(NAMES)):
        cli('add', f'http://127.0.0.1:8098/{i}/file')
    d = finished(len(NAMES), 60)
    ok('every name can be saved', d is not None, [x for x in states() if x[1] != 'completed'])
    inside = {os.path.getsize(os.path.join(r, f)): os.path.join(r, f) for r, _, fs in os.walk(DOWN) for f in fs}
    missing = [NAMES[i][:30] for i in range(len(NAMES)) if 5000 + i not in inside]
    ok('every file is in the download folder', not missing, missing)
    odd = [p for p in inside.values() if any((ord(c) < 32 or c in '\u202a\u202b\u202c\u202d\u202e\u2066\u2067\u2068\u2069' for c in p))]
    ok('no control characters in file names', not odd, odd)
    hidden = [p for p in inside.values() if os.path.basename(p).startswith('.')]
    print('  hidden names:', hidden)
    strange = [p for p in ('/etc/escape3.bin', '/escape1.bin', '/escape2.bin', '/escape4.bin', HOME + '/escape1.bin', HOME + '/escape2.bin', HOME + '/escape4.bin', HOME + '/pwned', '/pwned', DOWN + '/pwned') if os.path.exists(p)]
    ok('nothing was written elsewhere or run', not strange, strange)

if which == 'huge':
    s = server()
    settings(**BASE)
    start()
    up()
    size = 4 * GB + 300 * MB + 7
    cli('add', '--connections', '8', f'{B}/f/ok/{size}/huge.bin')
    time.sleep(6)
    kill()
    start()
    up()
    d = finished(1, 400)
    ok('a file larger than 4 GB finishes after a crash', d is not None, states() if d is None else f'{d} s')
    p = find('huge.bin')
    ok('its size is right', bool(p) and os.path.getsize(p) == size, os.path.getsize(p) if p else None)
    seed = sum(b'huge.bin')
    wrong = []
    if p:
        with open(p, 'rb') as f:
            for at in [0, 4 * GB - 2 * MB, 4 * GB - 1, 4 * GB, size - MB] + [R.randrange(0, size - MB) for _ in range(300)]:
                f.seek(at)
                if f.read(65536) != srv.data(seed, at, min(65536, size - at)):
                    wrong.append(at)
    ok('305 places in it are right', bool(p) and not wrong, wrong[:4])

if which == 'closing':
    s = server()
    settings(**BASE)
    size = 40 * MB
    start()
    up()
    for i in range(6):
        cli('add', f'{B}/f/steady/{size}/c{i}.bin')
    for k in range(10):
        time.sleep(R.uniform(0.5, 1.5))
        old = pids()
        cli('quit')
        time.sleep((0, 0.02, 0.1, 0.18, 0.21, 0.25, 0.3, 0.35, 0.5, 0.8)[k])
        start()
        fresh = wait(lambda: len(pids()) == 1 and pids() != old and items() is not None, 25, 0.1)
        ok(f'starting while it closes, round {k + 1}', fresh is not None and len(items()) == 6, f'{fresh} s, {pids()}')
    ok('all finish afterwards', finished(6, 90) is not None, states())
    ok('all are intact', all((intact(f'c{i}.bin', size) for i in range(6))))

if which == 'frozen':
    s = server()
    settings(**BASE)
    size = 30 * MB

    def called(*names):
        found = []
        for p in os.listdir('/proc'):
            if p.isdigit():
                try:
                    name = open(f'/proc/{p}/comm').read().strip()
                except OSError:
                    continue
                if any(name.startswith(n[:15]) for n in names):
                    found.append(int(p))
        return found
    only = os.environ.get('ONLY')
    for k, who in enumerate([only] if only else ['dbus-daemon', 'Xvfb', 'WebKitWebProcess', 'WebKitNetworkProcess']):
        for way in ('command', 'signal'):
            start()
            up() or ok(f'starts before {who} freezes', False)
            cli('add', f'{B}/f/steady/{size}/f{k}{way}.bin')
            time.sleep(2)
            asleep = called(who)
            for p in asleep:
                os.kill(p, signal.SIGSTOP)
            early = {x['name']: x.get('downloaded') or 0 for x in items() or []}
            time.sleep(6)
            late = {x['name']: x.get('downloaded') or 0 for x in items() or []}
            name = f'f{k}{way}.bin'
            ok(f'goes on downloading while {who} is frozen ({way})', late.get(name, 0) > early.get(name, 0) or late.get(name) == size, f'{early.get(name)} -> {late.get(name)}')
            mark = os.path.getsize('/tmp/app.log')
            answer = cli('quit') if way == 'command' else [os.kill(int(p), signal.SIGTERM) for p in pids()]
            gone = wait(lambda: not pids(), 40, 0.05)
            for p in asleep:
                try:
                    os.kill(p, signal.SIGCONT)
                except ProcessLookupError:
                    pass
            ok(f'closes while {who} is frozen ({way})', bool(asleep) and gone is not None, f'{gone} s, {len(asleep)} frozen')
            if gone is None:
                with open('/tmp/app.log', errors='replace') as f:
                    f.seek(mark)
                    print(answer, f.read()[-2500:], flush=True)
            for p in pids():
                os.kill(int(p), signal.SIGKILL)
            time.sleep(1)
    start()
    up()
    ok('every download is still there', items() is not None and len(items()) == (2 if only else 8), states())
    ok('all finish afterwards', finished(2 if only else 8, 120) is not None, states())

if which == 'helpers':
    BOX = '/tmp/helper-box'
    os.makedirs(BOX, exist_ok=True)
    os.makedirs(DATA + '/tools/yt-dlp', exist_ok=True)
    fake = DATA + '/tools/yt-dlp/yt-dlp'
    with open(fake, 'w') as f:
        f.write(f"""#!/bin/sh
case "$*" in
*--version*) echo 2099.01.01; exit 0 ;;
*--flat-playlist*) echo '{{"id": "clip", "title": "clip", "webpage_url": "{B}/watch", "formats": [{{"format_id": "1", "vcodec": "h264", "acodec": "aac", "height": 720, "url": "{B}/f/ok/1000/clip.mp4"}}]}}'; exit 0 ;;
esac
mkdir {BOX}/$$
trap 'sleep 0.2; rm -rf {BOX}/'$$'; kill $! 2>/dev/null; exit 1' TERM
sleep 77.5 &
wait
""")
    os.chmod(fake, 0o755)
    for tool in ('ffmpeg', 'ffprobe', 'deno'):
        with open('/usr/local/bin/' + tool, 'w') as f:
            f.write(f'#!/bin/sh\necho {tool} version 9.9\n')
        os.chmod('/usr/local/bin/' + tool, 0o755)

    def sleepers():
        out = []
        for p in os.listdir('/proc'):
            if p.isdigit():
                with contextlib.suppress(OSError):
                    if open(f'/proc/{p}/cmdline', 'rb').read() == b'sleep\x0077.5\x00':
                        out.append(p)
        return out

    def clean():
        return not os.listdir(BOX) and not sleepers()
    s = server()
    E = 'chrome-extension://' + 'a' * 32
    settings(**{**BASE, 'mediaEnabled': True, 'ytdlpAutoUpdate': False, 'autoUpdate': False, 'trustedExtensions': [E], 'confirmBrowserDownloads': False})
    start()
    up()
    P = json.load(open(CONF + '/settings.json')).get('bridgePort', 6801)
    video = urllib.request.Request(f'http://127.0.0.1:{P}/api/download', data=json.dumps({'url': B + '/watch', 'kind': 'media', 'quality': 'best'}).encode(), headers={'content-type': 'application/json', 'origin': E})

    def taken():
        with contextlib.suppress(OSError):
            return urllib.request.urlopen(video, timeout=20).status == 200
    ok('the video is taken', wait(taken, 20) is not None)
    ok('the helper runs', wait(lambda: sleepers() and items(), 30) is not None, states())
    cli('pause', *[x['id'] for x in items()])
    ok('pausing ends it and what it unpacked', wait(clean, 8) is not None, (os.listdir(BOX), sleepers()))
    cli('resume', *[x['id'] for x in items()])
    ok('it runs again', wait(lambda: sleepers(), 30) is not None, states())
    q = quit_app()
    ok('closes', q is not None and q < 6, f'{q} s')
    ok('closing ends it and what it unpacked', wait(clean, 8) is not None, (os.listdir(BOX), sleepers()))
    start()
    up()
    wait(lambda: sleepers(), 30)
    for p in pids():
        os.kill(int(p), signal.SIGTERM)
    ok('closes on a signal', wait(lambda: not pids(), 12) is not None)
    ok('a signal leaves nothing behind either', wait(clean, 8) is not None, (os.listdir(BOX), sleepers()))

if which == 'notices':
    s = server()
    settings(**BASE)
    start()
    up()

    def pages():
        out = 0
        for p in family():
            with contextlib.suppress(OSError):
                out += open(f'/proc/{p}/comm').read().startswith('WebKitWebProces')
        return out
    alone, most = pages(), []
    for k in range(int(os.environ.get('COUNT') or 2)):
        cli('add', f'{B}/f/ok/1000/first{k}.bin')
        ok(f'a notice opens a window (round {k + 1})', wait(lambda: pages() > alone, 20) is not None, pages())
        ok('it closes when nothing happens any more', wait(lambda: pages() == alone, 90) is not None, pages())
        for p in family():
            with contextlib.suppress(OSError):
                os.sched_setaffinity(int(p), {0})
        cli('add', *[f'{B}/f/ok/{1000 + i}/n{k}-{i}.bin' for i in range(60)])
        end = time.time() + 25
        while time.time() < end:
            most.append(pages())
            time.sleep(0.25)
    ok('60 notices at once share one window', max(most) <= alone + 1, f'{max(most) - alone} windows')

if which == 'tray':
    SEEN = '/tmp/tray.txt'
    open(SEEN, 'w').close()
    host = subprocess.Popen(['python3', os.path.join(os.path.dirname(os.path.abspath(__file__)), 'tray_host.py'), SEEN])

    def seen():
        return [json.loads(line) for line in open(SEEN) if line.endswith('\n')]

    def busy(seconds):
        app = pids()
        before = {p: cpu([p]) for p in family()}
        time.sleep(seconds)
        used = {p: (cpu([p]) - c) / seconds * 100 for p, c in before.items()}
        return round(sum(v for p, v in used.items() if p in app), 1), round(sum(v for p, v in used.items() if p not in app), 1)
    ok('a system tray runs', wait(lambda: any(x['why'] == 'tray ready' for x in seen()), 15) is not None)
    s = server()
    settings(**BASE)
    start()
    up()
    ok('the app shows its icon there', wait(lambda: any(x['why'] == 'registered' and x['there'] for x in seen()), 20) is not None, seen()[-3:])
    time.sleep(6)
    calm = len(seen())
    time.sleep(4)
    ok('the icon rests when nothing happens', len(seen()) == calm, seen()[-3:])
    cli('limit', '900K')
    cli('add', *[f'{B}/f/slow/{900 * MB}/tray{i}.bin' for i in range(2)])
    ok('it moves while something is downloaded', wait(lambda: len({x['name'] for x in seen()[calm:] if x['there']}) >= 10, 20) is not None, len(seen()) - calm)
    time.sleep(12)
    first = busy(15)
    time.sleep(int(os.environ.get('COUNT') or 60))
    later = busy(15)
    print('  app and pages, % of a core: first', first, 'later', later)
    ok('the moving icon costs little', later[0] < 8, later)
    ok('and not more with time', later[0] - first[0] < 2.5, (first, later))
    gone = [x for x in seen() if 'name' in x and not x['there']]
    ok('its picture was always there', not gone, (len(gone), gone[:2]))
    cli('pause', '--all')
    ok('it rests again', wait(lambda: 'idle' in seen()[-1]['name'], 15) is not None, seen()[-1])
    q = quit_app()
    ok('closes', q is not None and q < 6, f'{q} s')
    host.kill()

if which == 'readonly':
    s = server()
    try:
        open(CONF + '/x', 'w')
        ok('the settings folder is read-only', False)
    except OSError:
        pass
    start()
    u = up()
    ok('starts without a writable settings folder', u is not None, f'{u} s')
    cli('add', f'{B}/f/ok/{5 * MB}/r.bin')
    ok('still downloads', finished(1, 30) is not None, states())
    q = quit_app()
    ok('still closes', q is not None and q < 6, f'{q} s')
if which == 'nospace':
    s = server()
    settings(**BASE)
    start()
    up()
    filler = DATA + '/filler'
    def fill():
        with open(filler, 'wb', buffering=0) as f:
            with contextlib.suppress(OSError):
                while True:
                    f.write(bytes(65536))
            with contextlib.suppress(OSError):
                while True:
                    f.write(b'x' * 512)
    def saved():
        with contextlib.suppress(OSError, ValueError):
            return [x['name'] for x in json.load(open(DATA + '/downloads.json'))]
    for i in range(3):
        cli('add', f'{B}/f/ok/{3 * MB}/a{i}.bin')
    ok('three files come in', finished(3, 30) is not None, states())
    time.sleep(6)
    before = saved()
    ok('they are in the saved list', len(before or []) == 3, before)
    for lap in range(3):
        fill()
        for i in range(4):
            cli('add', f'{B}/f/ok/{2 * MB}/full{lap}-{i}.bin')
        cli('add', f'{B}/f/steady/{30 * MB}/slow{lap}.bin')
        time.sleep(4)
        ok(f'lap {lap}: it goes on with a full disk', len(pids()) == 1 and items() is not None and sum(x['status'] == 'completed' for x in items()) >= len(before) + 4, states()[-5:])
        ok(f'lap {lap}: the saved list is whole', isinstance(saved(), list) and set(before) <= set(saved()), saved())
        kill() if lap else quit_app()
        ready = lambda: open('/tmp/app.log', errors='replace').read().count('start: ready')
        was = ready()
        start()
        ok(f'lap {lap}: the window comes with a full disk', wait(lambda: ready() > was, 20) is not None and len(pids()) == 1, pids())
        os.remove(filler)
        u = up(30)
        ok(f'lap {lap}: the command line works as soon as there is room', u is not None, f'{u} s')
        ok(f'lap {lap}: nothing of the old list is lost', set(before) <= {x['name'] for x in items() or []}, states())
        cli('add', f'{B}/f/ok/{MB}/free{lap}.bin')
        wait(lambda: any(x['name'] == f'free{lap}.bin' and x['status'] == 'completed' for x in items()), 20)
        good = wait(lambda: f'free{lap}.bin' in (saved() or []), 15)
        ok(f'lap {lap}: it saves again when there is room', good is not None, saved())
        finished(len(items()), 60)
        time.sleep(3)
        before = saved()
    ok('every finished file is right', all(intact(x['name'], x['total']) for x in items() if x['status'] == 'completed' and x.get('total')), states())
    print('  ', sorted(os.listdir(DATA))[:30])
    quit_app()
report()
