from app import *
import threading, random, http.server, socket, urllib.error, collections
which = sys.argv[1]
print('==', which)
R = random.Random(4)
os.environ['RUST_LOG'] = 'info'
B = 'http://127.0.0.1:8099'
MB = srv.MB
BASE = dict(autoUpdate=False, torrentDht=False, torrentLsd=False, torrentUpnp=False)

def rss_kb():
    return sum((int(l.split()[1]) for p in pids() for l in open(f'/proc/{p}/status') if l.startswith('VmRSS')))

def call(port, path, body=None, tok=None, origin=None, host=None, raw=None, t=20, method=None):
    h = {'content-type': 'application/json'}
    if tok:
        h['authorization'] = 'Bearer ' + tok
    if origin:
        h['origin'] = origin
    if host:
        h['host'] = host
    d = raw if raw is not None else json.dumps(body).encode() if body is not None else None
    try:
        r = urllib.request.urlopen(urllib.request.Request(f'http://127.0.0.1:{port}{path}', data=d, headers=h, method=method), timeout=t)
        b = r.read()
        c = r.status
    except urllib.error.HTTPError as e:
        b = e.read()
        c = e.code
    except Exception as e:
        return (0, repr(e)[:90])
    try:
        return (c, json.loads(b))
    except Exception:
        return (c, b[:200])

def garbage(port, n=60):
    for i in range(n):
        try:
            s = socket.create_connection(('127.0.0.1', port), 3)
            s.settimeout(1)
            k = i % 6
            s.sendall([os.urandom(500), b'GET / HTTP/1.1\r\n', b'POST /api/login HTTP/1.1\r\nhost: 127.0.0.1\r\ncontent-length: 999999999999\r\n\r\n{', b'GET /' + b'a' * 70000 + b' HTTP/1.1\r\n\r\n', b'POST /api/add HTTP/1.1\r\nhost: 127.0.0.1\r\ntransfer-encoding: chunked\r\n\r\nZZZ\r\n', b'\x16\x03\x01' + os.urandom(200)][k])
            if k % 2:
                s.recv(100)
            s.close()
        except OSError:
            pass

def idle(port, n=300):
    l = []
    for _ in range(n):
        try:
            l.append(socket.create_connection(('127.0.0.1', port), 2))
        except OSError:
            break
    return l

if which == 'rss':
    state = {'n': 3}

    def feed(items):
        return ("<?xml version='1.0'?><rss version='2.0'><channel><title>T</title>" + ''.join((f"<item><title>{t}</title><guid>{t}</guid><enclosure url='{B}/f/ok/200000/{t}.bin' type='application/octet-stream'/></item>" for t in items)) + '</channel></rss>').encode()
    hits = collections.Counter()

    class H(http.server.BaseHTTPRequestHandler):

        def log_message(s, *a):
            pass

        def do_GET(s):
            p = s.path.strip('/')
            hits[p] += 1
            try:
                if p == 'hang':
                    time.sleep(200)
                    return
                if p == 'gone':
                    s.send_error(404)
                    return
                b = {'good': feed([f'show{i}' for i in range(state['n'])] + ['other1']), 'html': b'<html><body>hello</body></html>', 'cut': feed(['show90', 'show91'])[:180], 'bomb': b"<?xml version='1.0'?><!DOCTYPE l [<!ENTITY a 'aaaaaaaaaa'>" + b''.join((b"<!ENTITY %c '%s'>" % (98 + i, b'&%c;' % (97 + i) * 10) for i in range(9))) + b']><rss><channel><title>&j;</title></channel></rss>', 'noise': os.urandom(100000)}.get(p)
                s.send_response(200)
                s.end_headers()
                if p == 'huge':
                    s.wfile.write(b'<rss><channel><title>x</title>')
                    while True:
                        s.wfile.write(b'<item><title>junk</title></item>' * 4000)
                s.wfile.write(b)
            except OSError:
                pass
    x = http.server.ThreadingHTTPServer(('127.0.0.1', 8098), H)
    x.daemon_threads = True
    threading.Thread(target=x.serve_forever, daemon=True).start()
    s = server()
    F = 'http://127.0.0.1:8098/'
    settings(**BASE, rssEnabled=True, rssInterval=5, rssFeeds=[dict(url=F + n, name=n, enabled=True) for n in ('hang', 'huge', 'bomb', 'noise', 'html', 'cut', 'gone', 'good')], rssRules=[dict(name='r', enabled=True, mustContain='show', mustNotContain='', useRegex=False, feeds=[], saveDir='', startPaused=False)])
    start()
    up()
    d = wait(lambda: sum((i['status'] == 'completed' and i['name'].startswith('show') for i in items())) >= 3, 30)
    ok('a good feed works beside seven bad ones, without waiting for them', d is not None and d < 20, d if d else ([(i['name'], i['status'], i.get('error')) for i in items()], dict(hits)))
    ok('only what the rule asks for', not any((i['name'].startswith('other') for i in items())), [i['name'] for i in items()])
    m = rss_kb() // 1024
    ok('memory stays low', m < 700, f'{m} MB')
    kill()
    n = len(json.load(open(DATA + '/downloads.json'))) if os.path.exists(DATA + '/downloads.json') else 0
    state['n'] = 5
    start()
    up()
    d = wait(lambda: sum((i['name'].startswith('show') for i in items())) >= 5, 40)
    time.sleep(3)
    c = collections.Counter((i['name'] for i in items()))
    ok('after a crash only new items are added', d is not None and max(c.values()) == 1, dict(c))
    time.sleep(24)
    v = json.load(open(DATA + '/rss.json'))
    print('  errors:', {k[22:]: (f.get('error') or '-')[:70] for k, f in v['feeds'].items()})

if which == 'remote':
    s = server()
    P = 6810
    settings(**BASE, remoteEnabled=True, remotePort=P, remotePassword='correct horse', remoteAllowAdd=True, remoteAllowDelete=False)
    start()
    up()
    ok('page opens', wait(lambda: call(P, '/')[0] == 200, 10) is not None)
    ok('nothing without a login', all((call(P, p, {} if p != '/api/state' else None)[0] == 401 for p in ('/api/state', '/api/add', '/api/action', '/api/all', '/api/limit'))))
    c, b = call(P, '/api/login', {'password': 'correct horse'})
    T = b.get('token') if c == 200 else None
    ok('login works', c == 200, (c, b))
    c, b = call(P, '/api/add', {'links': '\n'.join((f'{B}/f/steady/{20 * MB}/r{i}.bin' for i in range(4)))}, T)
    ok('adds links', c == 200 and wait(lambda: len(items()) == 4, 5) is not None, (c, b))
    c, b = call(P, '/api/state', tok=T)
    ok('shows them', c == 200, str(b)[:160])
    call(P, '/api/all', {'action': 'pause'}, T)
    ok('pauses all', wait(lambda: all((i['status'] == 'paused' for i in items())), 8) is not None, [i['status'] for i in items()])
    call(P, '/api/all', {'action': 'resume'}, T)
    ok('resumes all', wait(lambda: any((i['status'] == 'active' for i in items())), 8) is not None)
    I = items()[0]['id']
    c, b = call(P, '/api/action', {'ids': [I], 'action': 'delete'}, T)
    ok('deleting is refused when switched off', c == 403 and len(items()) == 4, (c, b))
    print('  odd input:', [call(P, p, r, T)[0] for p, r in (('/api/action', {'ids': ['zz'], 'action': 'pause'}), ('/api/action', {'ids': [I], 'action': 'explode'}), ('/api/limit', {'kb': -5}), ('/api/limit', {'kb': 10 ** 19}), ('/api/add', {'links': ''}), ('/api/add', {'links': '\x00\x01 javascript:1 file:///etc/passwd'}), ('/api/all', {'action': 7}))])
    ok('no local file was taken', not any(('passwd' in str(i.get('name')) for i in items())), [i['name'] for i in items()])
    ok('a huge body is refused', call(P, '/api/login', raw=b'{"password":"' + b'a' * 30000000 + b'"}')[0] in (0, 413))
    garbage(P)
    L = idle(P)
    c, b = call(P, '/api/state', tok=T, t=8)
    ok('answers with 300 idle connections and after garbage', c == 200, (c, len(L), str(b)[:80]))
    [q.close() for q in L]
    r = [call(P, '/api/login', {'password': f'wrong{i}'})[0] for i in range(14)]
    ok('guessing is stopped', 429 in r, r)
    call(P, '/api/logout', {}, T)
    ok('logged out means out', call(P, '/api/state', tok=T)[0] == 401)
    quit_app()
    start()
    up()
    ok('comes back after a restart', wait(lambda: call(P, '/')[0] == 200, 10) is not None)

if which == 'bridge':
    s = server()
    E = 'chrome-extension://' + 'a' * 32
    settings(**BASE, trustedExtensions=[E], confirmBrowserDownloads=False)
    start()
    up()
    f = json.load(open(CONF + '/settings.json'))
    P = f.get('bridgePort', 6801)
    wait(lambda: call(P, '/api/ping', origin=E)[0] == 200, 10)
    c, b = call(P, '/api/ping', origin=E)
    ok('a trusted extension is known', c == 200 and b.get('paired'), (c, P, str(b)[:80]))
    ok('web pages are refused', call(P, '/api/ping', origin='https://evil.example')[0] == 403)
    ok('another host name is refused', call(P, '/api/ping', origin=E, host='evil.example')[0] == 403)
    ok('an unknown extension must ask first', call(P, '/api/download', {'url': B + '/f/ok/1000/x.bin'}, origin='chrome-extension://' + 'b' * 32)[0] == 401)
    ok('no origin must ask first', call(P, '/api/download', {'url': B + '/f/ok/1000/x.bin'})[0] == 401)
    f.update({k: False for k in f if k.lower().startswith('ask') and isinstance(f[k], bool)})
    r = [call(P, '/api/download', {'url': f'{B}/f/ok/300000/b{i}.bin'}, origin=E) for i in range(5)]
    time.sleep(3)
    print('  answers', r[0], 'list', [(i['name'], i['status']) for i in items()])
    print('  odd input:', [call(P, '/api/download', x, origin=E)[0] for x in ({}, {'url': ''}, {'url': 5}, {'url': 'javascript:alert(1)'}, {'url': 'file:///etc/passwd'}, {'url': 'http://' + 'a' * 90000})], call(P, '/api/batch', {'items': [{'url': 'x'}] * 30000}, origin=E)[0], call(P, '/api/jobs/result', raw=b'[', origin=E)[0])
    garbage(P)
    time.sleep(1)
    print('  list', [(i['name'][:40], i['status'], str(i.get('error') or '')[:70]) for i in items()])
    T = [threading.Thread(target=lambda: [call(P, '/api/ping', origin=E) for _ in range(60)]) for _ in range(12)]
    t = time.time()
    [x.start() for x in T]
    [x.join() for x in T]
    ok('720 questions at once', call(P, '/api/ping', origin=E)[0] == 200, f'{time.time() - t:.1f} s')
    L = idle(P)
    ok('answers with 300 idle connections', call(P, '/api/ping', origin=E, t=8)[0] == 200, len(L))
    ok('still running', items() is not None)

if which == 'clitest':
    s = server()
    settings(**BASE)
    c, o, e = cli('list', '--no-start')
    ok('says when the app is closed', c == 3, (c, e[:90]))
    start()
    up()
    for a, want in ((('add',), 2), (('info', 'zzzz'), 1), (('limit', 'fast'), 2), (('limit', '2M'), 0), (('limit', 'off'), 0), (('pause',), 2), (('remove', 'zzzz'), 1), (('add', '--connections', '9999', B + '/f/ok/1000/c1.bin'), None), (('add', '--folder', '/proc/nope', B + '/f/ok/1000/c2.bin'), None), (('add', '--name', '../../etc/x', B + '/f/ok/1000/c3.bin'), None), (('add', '--name', 'ü 雪 \' " $(x).bin', B + '/f/ok/1000/c4.bin'), 0), (('add', 'notalink'), None), (('status', '--json'), 0), (('list', '--status', 'wrong'), 2), (('version',), 0), (('help',), 0)):
        c, o, e = cli(*a)
        ok(' '.join(a)[:44], c == want, (c, (e or o)[:110].strip())) if want is not None else print('  ..  ', ' '.join(a)[:44], c, (e or o)[:150].strip())
    time.sleep(2)
    print('  ', [(i['name'], i['status'], str(i.get('error') or '')[:60]) for i in items()])
    ok('no file outside the folder', not os.path.exists('/etc/x') and (not os.path.exists(HOME + '/etc/x')))
    a = [f'{B}/f/ok/20000/m{i}.bin' for i in range(400)]
    t = time.time()
    c, o, e = cli('add', *a, t=60)
    ok('400 links at once', c == 0, f'{time.time() - t:.1f} s {e[:80]}')
    d = wait(lambda: sum((i['status'] == 'completed' for i in items())) >= 400, 60, 0.5)
    ok('all finish', d is not None, collections.Counter((i['status'] for i in items())))
    T = [threading.Thread(target=lambda: cli('list', '--json')) for _ in range(40)]
    t = time.time()
    [x.start() for x in T]
    [x.join() for x in T]
    ok('40 commands at once', time.time() - t < 15, f'{time.time() - t:.1f} s')
    i = items()[0]['id']
    ok('short ids work', cli('info', i[:8])[0] == 0)
    c, o, e = cli('add', B + '/f/ok/20000/m1.bin')
    ok('the same link is told', c == 1 and 'already' in e + o, (e + o)[:100])

if which == 'saved':
    s = server()
    settings(**BASE, maxConcurrent=7)
    start()
    up()
    [cli('add', f'{B}/f/ok/9000/s{i}.bin') for i in range(6)]
    wait(lambda: sum((i['status'] == 'completed' for i in items())) == 6, 20)
    quit_app()
    start()
    up()
    quit_app()
    W = {'settings.json': CONF + '/settings.json', 'downloads.json': DATA + '/downloads.json'}
    good = {f: open(p, 'rb').read() for f, p in W.items() if os.path.exists(p)}
    ok('both files exist', len(good) == 2, list(good))
    print('  files', sorted(os.listdir(DATA)))
    for f, b in good.items():
        for name, x in (('empty', b''), ('cut', b[:len(b) // 2]), ('zeros', bytes(len(b))), ('noise', os.urandom(4000)), ('wrong kind', b'"hello"'), ('wrong values', b.replace(b':7', b':"x"').replace(b'true', b'"maybe"'))):
            open(W[f], 'wb').write(x)
            start()
            u = up(20)
            n = len(items() or [])
            q = json.load(open(CONF + '/settings.json')).get('maxConcurrent')
            ok(f'{f} {name}', u is not None and n == 6 and (q == 7), f'{n} downloads, limit {q}, up in {u} s')
            quit_app()
            for g, y in good.items():
                open(W[g], 'wb').write(y)

if which == 'starts':
    s = server()
    settings(**BASE)
    for k in range(4):
        for _ in range(4):
            start()
        up(20)
        time.sleep(1.5)
        n = len(pids())
        ok(f'four starts at once give one app, round {k + 1}', n == 1, n)
        kill() if k % 2 else quit_app()
    cli('add', f'{B}/f/ok/9000/z.bin')
    up(20)
    for k in range(10):
        kill()
        start()
        time.sleep(R.uniform(0.05, 1.6))
    kill()
    start()
    ok('starts after ten kills while starting', up(20) is not None and len(items()) == 1, len(items() or []))
    quit_app()
    T = []
    for k in range(8):
        t = time.time()
        start()
        up(20)
        a = time.time() - t
        q = quit_app()
        T.append((round(a, 1), q))
    ok('eight starts and closes', all((q is not None and q < 6 for _, q in T)), T)

if which == 'resumes':
    s = server()
    settings(**BASE)
    start()
    up()
    size = 60 * MB
    for i in range(3):
        cli('add', f'{B}/f/steady/{size}/r{i}.bin')
    cli('add', f'{B}/f/steady/{size}/held.bin')
    wait(lambda: len(items()) == 4 and all((i['status'] == 'active' for i in items())), 15)
    held = [i['id'] for i in items() if i['name'] == 'held.bin'][0]
    cli('pause', held)
    time.sleep(2)
    q = quit_app()
    ok('closing with running downloads is quick', q is not None and q < 6, q)
    start()
    up()
    d = wait(lambda: sum((i['status'] == 'completed' for i in items())) == 3, 60)
    ok('they go on by themselves after the next start', d is not None, [(i['name'], i['status']) for i in items()])
    for i in range(3):
        p = find(f'r{i}.bin')
        ok(f'r{i}.bin is intact', bool(p) and sha(p) == srv.digest(sum(f'r{i}.bin'.encode()), size))
    ok('a download you paused stays paused', [i['status'] for i in items() if i['id'] == held] == ['paused'])

if which == 'plan':
    s = server()
    settings(**BASE, weekPlanEnabled=True, weekPlan='2' * 168)
    start()
    up()
    for i in range(3):
        cli('add', f'{B}/f/ok/300000/p{i}.bin')
    time.sleep(6)
    ok('nothing starts while the plan says wait', all((i['status'] == 'queued' for i in items())), [(i['name'], i['status']) for i in items()])
    quit_app()
    settings(weekPlan='0' * 168)
    start()
    up()
    ok('they start when the plan allows it', wait(lambda: all((i['status'] == 'completed' for i in items())), 20) is not None, [(i['name'], i['status']) for i in items()])
    quit_app()
    settings(weekPlan='1' * 168, altDownloadLimit=300)
    start()
    up()
    cli('add', f'{B}/f/ok/{3 * MB}/slow.bin')
    d = wait(lambda: all((i['status'] == 'completed' for i in items())), 40)
    ok('slow hours use the alternative limit', d is not None and d > 5, d)
    quit_app()
    settings(weekPlan='2' * 168, scheduleHoldUntil=int(time.time() * 1000) + 3600000)
    start()
    up()
    cli('add', f'{B}/f/ok/300000/skip.bin')
    ok('skipping the schedule lets downloads run', wait(lambda: all((i['status'] == 'completed' for i in items())), 20) is not None, [(i['name'], i['status']) for i in items()])

if which == 'lists':
    s = server()
    settings(**BASE, blockedExtensions=['exe'], siteListMode='block', siteList=['127.0.0.1'])
    start()
    up()
    c, o, e = cli('add', f'{B}/f/ok/3000/a.bin')
    ok('a blocked site is refused', c != 0 and 'blocked sites' in o + e, (c, (o + e)[:120]))
    quit_app()
    settings(siteListMode='allow', siteList=['example.com'])
    start()
    up()
    c, o, e = cli('add', f'{B}/f/ok/3000/a.bin')
    ok('only listed sites are allowed', c != 0 and 'allowed sites' in o + e, (c, (o + e)[:120]))
    quit_app()
    settings(siteListMode='off')
    start()
    up()
    c, o, e = cli('add', f'{B}/f/ok/3000/a.EXE')
    ok('a blocked file type is refused', c != 0 and '.exe' in o + e, (c, (o + e)[:120]))
    c, o, e = cli('add', f'{B}/f/ok/3000/a.zip')
    ok('everything else still downloads', wait(lambda: find('a.zip'), 15) is not None, (o + e)[:120])
    ok('no blocked file reached the disk', find('a.EXE') is None and find('a.bin') is None)

if which == 'long':
    s = server()
    settings(**BASE, maxConcurrent=8, historyWarn=False)
    start()
    up()
    time.sleep(4)
    m0 = rss_kb()
    n = 0
    t = time.time()
    seen = []
    opened = []
    while time.time() - t < 75:
        cli('add', *[f"{B}/f/{R.choice(['ok', 'cut', 'norange', 'busy', 'redirect', 'gone'])}/{R.randint(1, 600000)}/l{n + i}.bin" for i in range(25)])
        n += 25
        I = [i['id'] for i in items()]
        cli('pause', *R.sample(I, min(6, len(I))))
        cli('resume', '--all')
        I = [i['id'] for i in items() if i['status'] in ('completed', 'failed')]
        len(I) > 120 and cli('remove', *I[:len(I) - 60], '--delete-files')
        seen.append(rss_kb() // 1024)
        opened.append(sum(len(os.listdir(f'/proc/{p}/fd')) for p in pids()))
    I = [i['id'] for i in items()]
    cli('remove', *I, '--delete-files')
    time.sleep(5)
    m1 = rss_kb()
    ok(f'{n} downloads added, paused, resumed and removed', items() == [], len(items() or []))
    print('  memory MB', m0 // 1024, '->', seen[::max(1, len(seen) // 10)], '->', m1 // 1024)
    ok('few files stay open while the list changes all the time', max(opened) < 700, max(opened))
    ok('memory comes back', m1 < m0 + 150000, (m1 - m0) // 1024)
    c0 = sum((sum(map(int, open(f'/proc/{p}/stat').read().rsplit(')', 1)[1].split()[11:13])) for p in pids()))
    time.sleep(10)
    c1 = sum((sum(map(int, open(f'/proc/{p}/stat').read().rsplit(')', 1)[1].split()[11:13])) for p in pids()))
    ok('rests when there is nothing to do', c1 - c0 < 60, f'{(c1 - c0) / 10} % of a core')
report()
