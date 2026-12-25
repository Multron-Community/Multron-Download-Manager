import os, sys
which = sys.argv[1]
if which == 'home':
    os.environ['HOME'] = '/tmp/ev ü 雪 #1%20 \'x\''
    os.makedirs(os.environ['HOME'], exist_ok=True)
from app import *
import collections, http.server, random, socket, subprocess, threading
B = 'http://127.0.0.1:8099'
MB = srv.MB
os.environ['RUST_LOG'] = 'info'
print('==', which)
BASE = dict(autoUpdate=False, torrentDht=False, torrentLsd=False, torrentUpnp=False, historyWarn=False)

def intact(n, size):
    p = find(n)
    return bool(p) and os.path.getsize(p) == size and sha(p) == srv.digest(sum(n.encode()), size)

def states():
    return [(x['name'][:24], x['status'], (x.get('downloaded') or 0) // MB, str(x.get('error') or '')[:100]) for x in items() or []]

def finished(n, s):
    return wait(lambda: len(items()) == n and all((x['status'] == 'completed' for x in items())), s, 0.5)

def ended(n, s):
    return wait(lambda: len(items()) == n and all((x['status'] in ('completed', 'failed') for x in items())), s, 0.5)

def of(n):
    return next((x for x in items() or [] if x['name'] == n or x.get('url', '').endswith('/' + n)), {})

def said(n):
    x = of(n)
    return f"{x.get('status')}: {x.get('error') or ''}"[:160]

if which == 'asleep':
    size = 60 * MB
    s = server()
    settings(**BASE)
    start()
    up()
    for i in range(4):
        cli('add', f'{B}/f/steady/{size}/a{i}.bin')
    time.sleep(3)
    freeze(35)
    ok('answers again after 35 s of sleep', up(10) is not None and len(items()) == 4, states())
    time.sleep(2)

    def restart():
        global s
        s.kill()
        s.wait()
        s = server()
    freeze(30, restart)
    ok('answers again after the connections were lost in its sleep', up(10) is not None and len(items()) == 4, states())
    d = finished(4, 90)
    ok('all go on by themselves', d is not None, states() if d is None else f'{d} s')
    ok('all are intact', all((intact(f'a{i}.bin', size) for i in range(4))))
    q = quit_app()
    ok('still closes', q is not None and q < 6, f'{q} s')

if which == 'together':
    s = server()
    settings(**BASE)

    def run(jobs):
        ps = [subprocess.Popen([M, *a], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True) for a in jobs]
        out = []
        for p in ps:
            try:
                out.append((p.wait(60), p.stdout.read()[-160:]))
            except subprocess.TimeoutExpired:
                p.kill()
                out.append((99, 'timeout'))
        return out
    r = run([('add', f'{B}/f/ok/{50000 + i}/g{i}.bin') for i in range(40)])
    wrong = [x for x in r if x[0]]
    ok('40 links sent at once while the app is closed are accepted', not wrong, wrong[:3])
    ok('that gives one app', len(pids()) == 1, pids())
    d = finished(40, 40)
    ok('all 40 finish', d is not None, (len(items() or []), states()[:3]) if d is None else f'{d} s')
    ok('all are intact', all((intact(f'g{i}.bin', 50000 + i) for i in range(40))))
    for i in range(6):
        cli('add', f'{B}/f/steady/{30 * MB}/t{i}.bin')
    ids = [x['id'] for x in items() if x['name'].startswith('t')]
    R = random.Random(8)
    jobs = []
    for i in range(120):
        jobs.append(R.choice([('list', '--json'), ('status', '--json'), ('pause', R.choice(ids)), ('resume', R.choice(ids)), ('info', R.choice(ids)), ('limit', '500M'), ('open',)]))
    t = time.time()
    r = run(jobs)
    lost = [(jobs[i], x) for i, x in enumerate(r) if x[0] not in (0, 1)]
    ok('120 commands at the same time are all answered', not lost, lost[:3])
    print('  took', round(time.time() - t, 1), 's; refused:', collections.Counter((x[1].strip()[:80] for x in r if x[0])).most_common(3))
    cli('limit', 'off')
    cli('resume', '--all')
    d = finished(46, 60)
    ok('everything finishes', d is not None, states()[-6:])
    ok('t files are intact', all((intact(f't{i}.bin', 30 * MB) for i in range(6))))

if which == 'weak':
    s = server()
    settings(**BASE, maxConcurrent=10)
    t = time.time()
    start()
    ok('starts on half a core with 900 MB', up(90) is not None, f'{round(time.time() - t, 1)} s')
    for k in range(3):
        cli('add', *[f'{B}/f/{("ok", "cut", "norange")[i % 3]}/{2 * MB + i}/w{k * 40 + i}.bin' for i in range(40)], t=90)
    cli('add', '--connections', '32', f'{B}/f/ok/{300 * MB}/wide.bin', t=60)
    d = wait(lambda: len(items()) == 121 and all((x['status'] == 'completed' for x in items())), 300, 2)
    ok('121 downloads finish', d is not None, collections.Counter((x['status'] for x in items() or [])) if d is None else f'{d} s')
    wrong = [i for i in range(120) if not intact(f'w{i}.bin', 2 * MB + i % 40)]
    ok('all are intact', not wrong and intact('wide.bin', 300 * MB), wrong[:5])
    print('  memory of the app', memory(), 'MB')
    q = quit_app(60)
    ok('closes', q is not None and q < 20, f'{q} s')

if which == 'samename':

    class H(http.server.BaseHTTPRequestHandler):
        protocol_version = 'HTTP/1.1'

        def log_message(self, *a):
            pass

        def do_HEAD(self):
            self.do_GET()

        def do_GET(self):
            i = int(self.path.strip('/').split('/')[0])
            size = 400000 + i
            a = 0
            r = self.headers.get('range')
            if r:
                a, _, e = r.split('=')[1].partition('-')
                a, e = int(a), min(int(e), size - 1) if e else size - 1
            else:
                e = size - 1
            self.send_response(206 if r else 200)
            self.send_header('content-type', 'application/pdf')
            self.send_header('accept-ranges', 'bytes')
            self.send_header('etag', f'"{i}"')
            r and self.send_header('content-range', f'bytes {a}-{e}/{size}')
            self.send_header('content-length', str(e - a + 1))
            self.end_headers()
            if self.command == 'GET':
                time.sleep(0.05)
                self.wfile.write(srv.data(i, a, e - a + 1))
    w = http.server.ThreadingHTTPServer(('127.0.0.1', 8098), H)
    w.daemon_threads = True
    threading.Thread(target=w.serve_forever, daemon=True).start()
    settings(**BASE, maxConcurrent=20)
    start()
    up()
    n = 60
    cli('add', '--paused', *[f'http://127.0.0.1:8098/{i}/report.pdf' for i in range(30)], t=60)
    cli('resume', '--all')
    cli('add', *[f'http://127.0.0.1:8098/{i}/report.pdf' for i in range(30, n)], t=60)
    d = finished(n, 60)
    ok('60 downloads with the same name finish', d is not None, states()[:4] if d is None else f'{d} s')
    found = collections.Counter()
    for r, _, fs in os.walk(DOWN):
        for f in fs:
            found[sha(os.path.join(r, f))] += 1
    want = [srv.digest(i, 400000 + i) for i in range(n)]
    lost = [i for i in range(n) if not found[want[i]]]
    ok('each has its own file with the right content', not lost, lost[:8])
    ok('and there is no other file', sum(found.values()) == n, sum(found.values()))
    where = [x.get('path') or x.get('file') or x.get('filePath') for x in items()]
    if where and where[0]:
        ok('no two entries point to the same file', len(set(where)) == n, len(set(where)))

if which == 'folders':
    size = 40 * MB
    s = server()
    settings(**BASE)
    start()
    up()
    os.makedirs('/tmp/gone')
    cli('add', '--folder', '/tmp/gone', f'{B}/f/steady/{size}/gone.bin')
    os.makedirs('/tmp/moved')
    cli('add', '--folder', '/tmp/moved', f'{B}/f/steady/{size}/moved.bin')
    wait(lambda: all((of(n).get('downloaded') for n in ('gone.bin', 'moved.bin'))), 15)
    time.sleep(2)
    shutil.rmtree('/tmp/gone')
    os.rename('/tmp/moved', '/tmp/moved-away')
    for n, folder in (('gone.bin', '/tmp/gone'), ('moved.bin', '/tmp/moved')):
        t = wait(lambda: of(n)['status'] in ('completed', 'failed', 'paused'), 60)
        x = of(n)
        p = os.path.join(folder, n)
        right = os.path.exists(p) and os.path.getsize(p) == size and sha(p) == srv.digest(sum(n.encode()), size)
        ok(f'{folder} disappears while it downloads: right file or a clear error', t is not None and (right if x['status'] == 'completed' else bool(x.get('error'))), f'{said(n)}, file {right}')
        if x['status'] != 'completed':
            cli('resume', x['id'])
            t = wait(lambda: of(n)['status'] == 'completed', 60)
            right = os.path.exists(p) and sha(p) == srv.digest(sum(n.encode()), size)
            ok('and resuming brings it back', t is not None and right, said(n))
    os.symlink('/tmp/loop', '/tmp/loop')
    open('/tmp/afile', 'w').write('x')
    os.makedirs('/tmp/real')
    os.symlink('/tmp/real', '/tmp/link')
    for i, (what, folder, good) in enumerate((('a link that points to itself', '/tmp/loop/x', False), ('a file instead of a folder', '/tmp/afile/x', False), ('a path that is much too long', '/tmp/' + '/'.join(['d' * 200] * 25), False), ('a new folder with odd characters', '/tmp/yeni klasör 雪 #%20 😀/a\'b', True), ('a link to another folder', '/tmp/link', True))):
        n = f'f{i}.bin'
        c = cli('add', '--folder', folder, f'{B}/f/ok/{MB}/{n}')
        t = wait(lambda: of(n).get('status') in ('completed', 'failed'), 30)
        if good:
            p = os.path.join(folder, n)
            ok(what, os.path.exists(p) and sha(p) == srv.digest(sum(n.encode()), MB), (said(n), c[2][:100]))
        else:
            ok(what + ' gives an error', c[0] != 0 or of(n).get('status') == 'failed' and bool(of(n).get('error')), (said(n), c[2][:100]))
    ok('still running', items() is not None and len(pids()) == 1)

if which == 'language':
    s = server()
    settings(**BASE)
    for i, env in enumerate(({'LC_ALL': 'tr_TR.UTF-8', 'LANG': 'tr_TR.UTF-8'}, {'LC_ALL': 'C', 'LANG': 'C'}, {'LC_ALL': 'xx_YY.nonsense'}, {'TZ': 'Pacific/Kiritimati'}, {'TZ': ':/no/such/zone'}, {'LC_ALL': 'ar_EG.UTF-8', 'TZ': 'America/St_Johns'}, {'DBUS_SESSION_BUS_ADDRESS': 'unix:path=/tmp/nothing'}, {'XDG_DOWNLOAD_DIR': '/no/such', 'XDG_CACHE_HOME': '/proc/none'})):
        start(env)
        u = up(40)
        n = f'{i}-İIıi 雪 ß.bin'
        c = cli('add', '--name', n, f'{B}/f/ok/{MB + i}/l{i}.bin')
        t = wait(lambda: any((x['status'] == 'completed' and x['name'] == n for x in items())), 25)
        p = find(n)
        ok(' '.join((f'{k}={v}' for k, v in env.items())), u is not None and t is not None and bool(p) and sha(p) == srv.digest(sum(f'l{i}.bin'.encode()), MB + i), (u, c[2][:80], states()[-1:]))
        q = quit_app()
        ok('  and it closes', q is not None and q < 8, f'{q} s')
        kill()

if which == 'home':
    s = server()
    settings(**BASE)
    print('  home', HOME)
    start()
    ok('starts', up() is not None)
    cli('add', f'{B}/f/ok/{5 * MB}/h.bin', f'{B}/f/steady/{30 * MB}/h2.bin')
    ok('downloads', finished(2, 60) is not None, states())
    ok('the files are in this home', intact('h.bin', 5 * MB) and intact('h2.bin', 30 * MB), DOWN)
    ok('the list is saved there', os.path.exists(DATA + '/downloads.json'))
    kill()
    start()
    up()
    ok('opens again', len(items()) == 2, states())

if which == 'ports':
    s = server()
    held = []
    for port in (6801, 6802, 4240, 6881):
        try:
            k = socket.socket()
            k.bind(('0.0.0.0', port))
            k.listen()
            held.append(k)
        except OSError as e:
            print('  ', port, e)
    settings(**BASE)
    start()
    ok('starts while other programs use its ports', up() is not None)
    cli('add', f'{B}/f/ok/{5 * MB}/p.bin')
    ok('downloads', finished(1, 30) is not None and intact('p.bin', 5 * MB), states())
    ok('one app', len(pids()) == 1)
    q = quit_app()
    ok('closes', q is not None and q < 6, f'{q} s')

if which == 'offline':
    s = server()
    settings(**{**BASE, 'autoUpdate': True, 'torrentDht': True, 'torrentLsd': True, 'torrentUpnp': True})
    t = time.time()
    start()
    ok('starts without any network', up() is not None and time.time() - t < 8, f'{round(time.time() - t, 1)} s')
    cli('add', 'https://example.com/far.bin')
    cli('add', 'magnet:?xt=urn:btih:' + 'ab' * 20 + '&tr=udp%3A%2F%2Ftracker.example.com%3A80')
    cli('add', f'{B}/f/ok/{5 * MB}/near.bin')
    ok('a download from this computer works', wait(lambda: of('near.bin').get('status') == 'completed', 30) is not None and intact('near.bin', 5 * MB), states())
    time.sleep(12)
    far = next((x for x in items() if 'far' in x['name']), {})
    ok('the others say why they wait', bool(far.get('error')) or far.get('status') in ('active', 'queued', 'failed'), states())
    before = {p: cpu([p]) for p in family()}
    time.sleep(15)
    cost = {p: round((cpu([p]) - before.get(p, 0)) / 15 * 100, 1) for p in family()}
    names = {p: open(f'/proc/{p}/comm').read().strip() for p in cost if os.path.exists(f'/proc/{p}/comm')}
    ok('waiting costs little', sum(cost.values()) < 6, ', '.join(f'{names.get(p, p)} {c} %' for p, c in cost.items() if c) + ' of a core')
    print('  ', {names.get(p, p): c for p, c in cost.items()}, states())
    q = quit_app()
    ok('closes', q is not None and q < 8, f'{q} s')

if which == 'webcrash':
    s = server()
    settings(**BASE)

    def helpers(word):
        out = []
        for p in family():
            try:
                if word in open(f'/proc/{p}/cmdline').read().split('\0')[0]:
                    out.append(p)
            except OSError:
                pass
        return out
    start()
    up()
    size = 80 * MB
    for i in range(3):
        cli('add', f'{B}/f/steady/{size}/v{i}.bin')
    ok('the window has its own process', wait(lambda: helpers('WebKitWebProcess'), 20) is not None)
    for k, word in enumerate(('WebKitWebProcess', 'WebKitNetworkProcess', 'WebKitWebProcess')):
        time.sleep(3)
        old = helpers(word)
        for p in old:
            os.kill(int(p), signal.SIGKILL)
        time.sleep(1)
        ok(f'the app survives the end of {word}, round {k + 1}', items() is not None and len(items()) == 3, (old, states()))
        back = wait(lambda: [p for p in helpers('WebKitWebProcess') if p not in old] if word == 'WebKitWebProcess' else helpers('WebKitWebProcess'), 15, 0.3)
        ok('and the window comes back', back is not None, f'{back} s, {helpers("WebKit")}')
    ok('the downloads never stopped', finished(3, 90) is not None and all((intact(f'v{i}.bin', size) for i in range(3))), states())
    q = quit_app()
    ok('closes', q is not None and q < 6, f'{q} s')

if which == 'screen':
    settings(**BASE)

    def started(**env):
        t = time.time()
        p = start({'DISPLAY': '', 'WAYLAND_DISPLAY': '', **env})
        return p, t

    def said():
        return open('/tmp/app.log', errors='replace').read()
    p, t = started()
    code = wait(lambda: p.poll() is not None, 20) is not None and p.returncode
    ok('without a screen it ends at once with a reason', code == 1 and time.time() - t < 6 and 'DISPLAY nor WAYLAND_DISPLAY' in said(), (code, round(time.time() - t), said()[-200:]))
    p, t = started(DISPLAY=':77')
    time.sleep(3)
    waits = p.poll()
    x = subprocess.Popen(['Xvfb', ':77', '-screen', '0', '1280x1024x24', '-nolisten', 'tcp', '-noreset'], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    ok('it waits for a screen that is not there yet', waits is None, (waits, said()[-200:]))
    ok('and starts when the screen comes', wait(lambda: 'start: ready' in said(), 30) is not None and up(10) is not None and p.poll() is None, (p.poll(), said()[-200:]))
    quit_app()
    x.kill()
    p, t = started(DISPLAY=':78')
    code = wait(lambda: p.poll() is not None, 40) is not None and p.returncode
    ok('a screen that never answers ends with a reason', code == 1 and 'does not answer' in said(), (code, said()[-200:]))

if which == 'chaos':
    seed = int(os.environ.get('SEED') or random.randrange(1 << 30))
    print('  seed', seed)
    R = random.Random(seed)
    s = server(SEED=seed)
    settings(**BASE, maxConcurrent=6)
    start()
    up()
    sizes = {}
    ways = {}
    said_so = collections.Counter()
    diary = []
    t = time.time()

    def note(*what):
        diary.append(f'{time.time() - t:.1f} ' + ' '.join(str(w) for w in what))
    while time.time() - t < 150:
        what = R.choices(('add', 'pause', 'resume', 'remove', 'kill', 'close', 'outage', 'sleep', 'limit', 'wait'), (30, 14, 16, 5, 3, 3, 3, 3, 5, 18))[0]
        said_so[what] += 1
        now = items()
        if now is None:
            ok(f'answers after {round(time.time() - t)} s', False, what)
            break
        ids = [x['id'] for x in now]
        if what == 'add' and len(ids) < 60:
            n = f'{"x" * (said_so["add"] % 40)}c{said_so["add"]}.bin'
            size = R.randint(1, 12 * MB)
            how = R.choice(('ok', 'steady', 'cut', 'norange', 'busy', 'redirect', 'nolen', 'noetag'))
            said = cli('add', f'{B}/f/{how}/{size}/{n}')
            note('add', n, how, said)
            if said[0] == 0:
                sizes[n] = size
                ways[n] = how
                time.sleep(0.3)
        elif what in ('pause', 'resume') and ids:
            cli(what, *R.sample(ids, min(3, len(ids))))
        elif what == 'remove' and ids:
            x = R.choice(now)
            note('remove', x['name'], x['status'], cli('remove', x['id'], '--delete-files'))
            sizes = {k: v for k, v in sizes.items() if k != x['name'] and (not x.get('url', '').endswith('/' + k))}
        elif what in ('kill', 'close'):
            note(what)
            kill() if what == 'kill' else quit_app()
            start()
            note('back', up())
        elif what == 'outage':
            note('outage')
            s.kill()
            s.wait()
            time.sleep(R.uniform(0.5, 6))
            s = server(SEED=seed)
        elif what == 'sleep':
            note('sleep')
            freeze(R.uniform(0.5, 5))
        elif what == 'limit':
            cli('limit', R.choice(('2M', '20M', 'off')))
        else:
            time.sleep(R.uniform(0.1, 2))
    print('  did', dict(said_so))
    cli('limit', 'off')
    for _ in range(4):
        cli('resume', '--all')
        for x in items():
            x['status'] == 'failed' and cli('resume', x['id'])
        if ended(len(items()), 60) is not None and all((x['status'] == 'completed' for x in items())):
            break
    left = [x for x in items() if x['status'] != 'completed']
    ok('everything finishes in the end', not left, [(x['name'], x['status'], x.get('error')) for x in left][:5])
    ok('no download was lost', len(items()) == len(sizes), (len(items()), len(sizes), [n for n in sizes if not of(n)][:4]))
    odd = {x['name'] for x in items()} ^ set(sizes)
    if odd:
        near = [i for i, line in enumerate(diary) if any(n in line.split() for n in odd)]
        print('  about', odd)
        for i, line in enumerate(diary):
            if any(abs(i - k) < 4 for k in near):
                print('   ', line[:200])
    wrong = [n for n, z in sizes.items() if not intact(n, z)]
    cut_off = [n for n in wrong if ways[n] == 'nolen' and find(n) and intact(n, os.path.getsize(find(n)))]
    wrong = [n for n in wrong if n not in cut_off]
    print('  cut off by an outage without a stated size:', cut_off)
    ok('every file is intact', not wrong, [(n, ways[n], sizes[n], find(n) and os.path.getsize(find(n))) for n in wrong][:4])
    here = [f for r, _, fs in os.walk(DOWN) for f in fs]
    ok('no other files are left', len(here) == len(sizes), [f for f in here if f not in sizes][:5])
    ok('one app', len(pids()) == 1, pids())
report()
