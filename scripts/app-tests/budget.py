from app import *
import contextlib, socket, stat, urllib.error
B = 'http://127.0.0.1:8099'
MB = srv.MB
os.environ['RUST_LOG'] = 'info'
which = sys.argv[1]
print('==', which)
BASE = dict(autoUpdate=False, torrentDht=False, torrentLsd=False, torrentUpnp=False, historyWarn=False)

def finished(n, s):
    return wait(lambda: len(items()) == n and all((x['status'] == 'completed' for x in items())), s, 0.2)

def under(name, value, most, unit):
    ok(f'{name}: at most {most} {unit}', value is not None and value <= most, f'{value if value is None else round(value, 2)} {unit}')

def settled(name, longest=120):
    began = time.time()
    calm, last = 0, written(family())
    while calm < 7 and time.time() - began < longest:
        time.sleep(1)
        now = written(family())
        calm = calm + 1 if now - last < 40000 else 0
        last = now
    print(f'  {name}: calm after {round(time.time() - began)} s')

def rests(name, seconds=20, most_cpu=3.0, most_kb=200):
    settled(name)
    ps = family()
    a, w = cpu(ps), written(ps)
    time.sleep(seconds)
    under(f'{name}, processor', (cpu(ps) - a) / seconds * 100, most_cpu, '% of a core')
    under(f'{name}, written', (written(ps) - w) / 1024, most_kb, 'KB')

if which == 'idle':
    s = server()
    settings(**BASE, mediaEnabled=False)
    start()
    up()
    rests('an empty list at rest')
    empty = memory()
    for i in range(10):
        cli('add', f'{B}/f/ok/20000/i{i}.bin')
    finished(10, 30)
    quit_app()
    f = DATA + '/downloads.json'
    saved = json.load(open(f))
    rows = saved['downloads'] if isinstance(saved, dict) else saved
    many = []
    for i in range(10000):
        row = json.loads(json.dumps(rows[i % 10]))
        row['id'] = f'{i:08x}-0000-4000-8000-{i:012x}'
        row['name'] = f'old file {i}.bin'
        many.append(row)
    if isinstance(saved, dict):
        saved['downloads'] = many
    else:
        saved = many
    json.dump(saved, open(f, 'w'))
    t = time.time()
    start()
    up(60)
    under('start with 10,000 downloads', time.time() - t, 8, 's')
    ok('the whole list is there', len(items()) == 10000, len(items() or []))
    rests('10,000 downloads at rest')
    under('memory for 10,000 downloads', memory() - empty, 160, 'MB')
    t = time.time()
    for _ in range(5):
        items()
    under('listing 10,000 downloads', (time.time() - t) / 5, 2, 's')
    t = time.time()
    cli('add', f'{B}/f/ok/20000/new.bin')
    wait(lambda: any((x['name'] == 'new.bin' and x['status'] == 'completed' for x in items())), 20)
    under('a small download beside 10,000 others', time.time() - t, 6, 's')
    under('closing with 10,000 downloads', quit_app(), 5, 's')

if which == 'limit':
    s = server()
    for limit, size in ((2048, 24), (8192, 96)):
        settings(**BASE, speedLimit=limit)
        start()
        up()
        n = f'l{limit}.bin'
        t = time.time()
        cli('add', '--connections', '8', f'{B}/f/ok/{size * MB}/{n}')
        wait(lambda: any((x['name'] == n and x['status'] == 'completed' for x in items())), 90, 0.05)
        rate = size * 1024 / (time.time() - t)
        ok(f'a limit of {limit} KB/s is kept', limit * 0.8 <= rate <= limit * 1.12, f'{round(rate)} KB/s')
        quit_app()

if which == 'cost':
    s = server()
    settings(**BASE)
    start()
    up()
    ps = family()
    a = cpu(ps)
    size = 1024
    t = time.time()
    cli('add', '--connections', '8', f'{B}/f/ok/{size * MB}/big.bin')
    d = finished(1, 200)
    took = time.time() - t
    ok('1 GB finishes', d is not None)
    print('  speed', round(size / took), 'MB/s')
    under('processor time for 1 GB', cpu(family()) - a, 14, 's')
    under('memory after 1 GB', memory(), 420, 'MB')
    for k in range(3):
        a = cpu(family())
        urls = [f'{B}/f/ok/20000/t{k}-{i}.bin' for i in range(500)]
        t = time.time()
        for i in range(0, 500, 100):
            cli('add', *urls[i:i + 100], t=60)
        finished(1 + 500 * (k + 1), 60)
        under(f'500 small files, group {k + 1}', time.time() - t, 20, 's')
        under(f'processor time for group {k + 1}', cpu(family()) - a, 25, 's')

def used():
    app = pids()[0]
    web = [p for p in family() if open(f'/proc/{p}/comm').read().startswith('WebKitWebProces')]
    each = [sum(int(l.split()[1]) for l in open(f'/proc/{p}/status') if l.startswith(('VmRSS', 'VmSwap'))) // 1024 for p in sorted(web, key=int)]
    return {'app MB': memory(), 'page MB': sum(each), 'each page': each, 'pages': len(web), 'open files': len(os.listdir(f'/proc/{app}/fd')), 'threads': len(os.listdir(f'/proc/{app}/task'))}

if which == 'leaks':
    from swarm import torrent
    minutes = int(os.environ.get('COUNT') or 5)
    s = server()
    without = [k for k in (os.environ.get('ONLY') or '').split(',') if k]
    settings(**{**BASE, **{k: 'off' if k in ('motion', 'drawQuality') else False for k in without}})
    start()
    up()

    def cycle(k):
        cli('add', *[f'{B}/f/ok/{20000 + i}/k{k}-{i}.bin' for i in range(30)], f'{B}/f/ok/{8 * MB}/k{k}-big.bin')
        for i in range(2):
            cli('add', torrent(f'k{k}-{i}', [(f'k{k}-{i}-{f}.bin', 700000) for f in range(3)], piece=65536))
        arrived = finished(33, 60) is not None
        ids = [x['id'] for x in items() or []]
        cli('remove', *ids, '--delete-files', t=60)
        empty = wait(lambda: items() == [], 20) is not None
        return arrived and empty
    time.sleep(3)
    print('  at the start:', used(), flush=True)
    began, seen, k, bad = time.time(), [], 0, []
    while time.time() - began < minutes * 60:
        cycle(k) or bad.append(k)
        k += 1
        if time.time() - began >= (len(seen) + 1) * minutes * 6:
            seen.append(used())
            print('  after', round((time.time() - began) / 60, 1), 'minutes and', k * 33, 'downloads:', seen[-1], flush=True)
    ok('every round arrives and is removed', not bad, bad[:8])
    page = 90 if 'motion' in without else max(90, k * 33 * 0.035)
    for what, most in (('app MB', 60), ('page MB', page), ('open files', 16), ('threads', 90)):
        first, last = min(x[what] for x in seen[1:4]), min(x[what] for x in seen[-3:])
        under(f'growth of {what} over {k * 33} downloads', last - first, most, f'({first} to {last})')

if which == 'quiet':
    minutes = int(os.environ.get('COUNT') or 6)
    s = server()
    without = [k for k in (os.environ.get('ONLY') or '').split(',') if k]
    settings(**{**BASE, **{k: 'off' if k in ('motion', 'drawQuality') else False for k in without}})
    start()
    up()
    cli('limit', '900K')
    cli('add', *[f'{B}/f/slow/{3000 * MB}/quiet{i}.bin' for i in range(3)])
    began, seen = time.time(), []
    while time.time() - began < minutes * 60:
        time.sleep(minutes * 6)
        seen.append(used())
        print('  after', round((time.time() - began) / 60, 1), 'minutes:', seen[-1], flush=True)
    ok('all three still run', [x['status'] for x in items()].count('active') == 3)
    for what, most in (('app MB', 30), ('page MB', 40), ('open files', 8), ('threads', 8)):
        first, last = min(x[what] for x in seen[2:5]), min(x[what] for x in seen[-3:])
        under(f'growth of {what} in {minutes} quiet minutes', last - first, most, f'({first} to {last})')

if which == 'waiting':
    TRAY = os.path.join(os.environ.get('XDG_RUNTIME_DIR') or '/tmp', 'tray-icon')

    def folders():
        return sorted(os.listdir(TRAY)) if os.path.isdir(TRAY) else []

    def cost(seconds):
        before = {p: cpu([p]) for p in family()}
        time.sleep(seconds)
        app = pids()
        out = {'app': 0, 'pages': 0}
        for p in family():
            if p in before:
                out['app' if p in app else 'pages'] += cpu([p]) - before[p]
        return {k: round(v / seconds * 100, 1) for k, v in out.items()}
    os.makedirs(TRAY, exist_ok=True)
    os.makedirs(TRAY + '/multron-3999999-0', exist_ok=True)
    os.makedirs(TRAY + '/someone-else', exist_ok=True)
    s = server()
    settings(**BASE)
    start()
    up()
    time.sleep(8)
    cli('add', 'http://127.0.0.1:1/far.bin')
    ok('it waits for the network', wait(lambda: any(x.get('phase') == 'waiting for network' for x in items()), 40) is not None, [(x['status'], x.get('phase')) for x in items()])
    time.sleep(10)
    early = cost(20)
    names = folders()
    print('  early', early, names)
    time.sleep(int(os.environ.get('COUNT') or 60))
    late = cost(20)
    print('  late', late, folders())
    under('the app while a download waits', late['app'], 4, '% of a core')
    under('the page while a download waits', late['pages'], 4, '% of a core')
    under('growth of the app meanwhile', late['app'] - early['app'], 1.5, '% of a core')
    ours = [n for n in folders() if n.startswith('multron-')]
    ok('the tray pictures live in one folder of this run', len(ours) == 1 and '3999999' not in ours[0] and ours == [n for n in names if n.startswith('multron-')], folders())
    ok('folders of other programs stay', 'someone-else' in folders())
    cli('pause', '--all')
    time.sleep(3)
    quit_app()
    ok('closing removes the tray pictures', not [n for n in folders() if n.startswith('multron-')], folders())

if which == 'leftovers':
    def files():
        out = {}
        for root in (DATA, CONF, CACHE, DOWN, '/tmp'):
            for r, _, fs in os.walk(root):
                for f in fs:
                    p = os.path.join(r, f)
                    if any((x in p for x in ('countries.mmdb', 'window.json', 'tray-icon', '.bak', 'yt-dlp', 'WebKit', 'webkit', 'mesa', 'fontconfig', 'app.log', 'err.log', '.X', 'xvfb', 'storage', 'gstreamer', 'hsts', 'CacheStorage'))):
                        continue
                    try:
                        out[p] = os.path.getsize(p)
                    except OSError:
                        pass
        return out
    s = server()
    settings(**BASE)
    start()
    up()
    for i in range(3):
        cli('add', f'{B}/f/ok/20000/w{i}.bin')
    finished(3, 20)
    cli('remove', *[x['id'] for x in items()], '--delete-files')
    time.sleep(3)
    quit_app()
    before = files()
    start()
    up()
    for k in range(3):
        n = 30
        cli('add', *[f"{B}/f/{('ok', 'steady', 'cut', 'gone')[i % 4]}/{(i + 1) * 100000}/q{k}-{i}.bin" for i in range(n)])
        time.sleep(3)
        cli('pause', *[x['id'] for x in items()][:10])
        cli('remove', *[x['id'] for x in items()], '--delete-files')
        wait(lambda: not items(), 20)
    time.sleep(4)
    quit_app()
    after = files()
    fresh = [p for p in after if p not in before]
    ok('90 removed downloads leave no file behind', not fresh, fresh[:6])
    under('the saved files stay small', (sum(after.values()) - sum(before.values())) / 1024, 300, 'KB')
    print('  in the download folder:', os.listdir(DOWN)[:10])

if which == 'exposed':
    SECRET = 'S3cretSessionValue'
    s = server()
    E = 'chrome-extension://' + 'a' * 32
    settings(**BASE, trustedExtensions=[E], confirmBrowserDownloads=False)
    start()
    up()
    P = json.load(open(CONF + '/settings.json')).get('bridgePort', 6801)

    def listens():
        with contextlib.suppress(OSError):
            socket.create_connection(('127.0.0.1', P), 1).close()
            return True
    ok('the extension can reach the app', wait(listens, 20, 0.1) is not None)

    def send(body):
        q = urllib.request.Request(f'http://127.0.0.1:{P}/api/download', data=json.dumps(body).encode(), headers={'content-type': 'application/json', 'origin': E})
        try:
            return urllib.request.urlopen(q, timeout=20).status
        except urllib.error.HTTPError as e:
            return e.code
    cookie = [{'name': 'session', 'value': SECRET, 'domain': '127.0.0.1', 'path': '/', 'secure': False, 'httpOnly': True, 'expirationDate': int(time.time()) + 9999}]
    c = [send({'url': f'{B}/f/slow/{20 * MB}/secret{i}.bin', 'cookies': cookie, 'referrer': B + '/'}) for i in range(2)]
    c.append(send({'url': B + '/watch', 'kind': 'media', 'cookies': cookie, 'quality': 'best'}))
    print('  answers', c)
    seen = set()
    for _ in range(60):
        for p in os.listdir('/proc'):
            if p.isdigit():
                try:
                    if SECRET.encode() in open(f'/proc/{p}/cmdline', 'rb').read():
                        seen.add(open(f'/proc/{p}/comm').read().strip())
                except OSError:
                    pass
        time.sleep(0.1)
    ok('no cookie in the command line of a program', not seen, seen)
    log = open('/tmp/app.log', errors='replace').read()
    ok('no cookie in the log', SECRET not in log)
    loose = []
    for root in (DATA, CONF, CACHE):
        if os.path.isdir(root) and os.stat(root).st_mode & 0o077 and root != CACHE:
            loose.append(root)
    holds = []
    for root in (DATA, CONF, CACHE, '/tmp', DOWN):
        for r, _, fs in os.walk(root):
            for f in fs:
                p = os.path.join(r, f)
                try:
                    if stat.S_ISREG(os.stat(p).st_mode) and os.path.getsize(p) < 30 * MB and SECRET.encode() in open(p, 'rb').read():
                        holds.append(p)
                except OSError:
                    pass
    print('  files that hold it:', holds)
    open_to_all = [p for p in holds if os.stat(p).st_mode & 0o077 and not (os.stat(os.path.dirname(p)).st_mode & 0o077 == 0 or any((p.startswith(d) and not os.stat(d).st_mode & 0o077 for d in (DATA, CONF))))]
    ok('others cannot read a file with a cookie', not open_to_all, open_to_all)
    ok('the data and settings folders are private', not loose, loose)
    doors = []
    for name, v6 in (('tcp', False), ('tcp6', True)):
        own = {os.readlink(f'/proc/{p}/fd/{f}')[8:-1] for p in family() for f in os.listdir(f'/proc/{p}/fd') if os.path.islink(f'/proc/{p}/fd/{f}') and os.readlink(f'/proc/{p}/fd/{f}').startswith('socket:[')}
        for l in open(f'/proc/net/{name}').read().splitlines()[1:]:
            w = l.split()
            if w[3] != '0A' or w[9] not in own:
                continue
            a, port = w[1].split(':')
            home = a == '0100007F' if not v6 else a in ('00000000000000000000000001000000', '0000000000000000FFFF00000100007F')
            doors.append((int(port, 16), 'this computer only' if home else 'everyone'))
    print('  open doors:', sorted(set(doors)))
    wide = {p for p, who in doors if who == 'everyone'}
    listen = json.load(open(CONF + '/settings.json')).get('torrentPort')
    ok('only the torrent port is open to other computers', len(wide) <= 1 and P not in wide, (wide, listen))
report()
