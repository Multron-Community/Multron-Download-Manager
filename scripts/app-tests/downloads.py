from app import *
import collections
B = 'http://127.0.0.1:8099'
MB = srv.MB
os.environ['RUST_LOG'] = 'info'
which = sys.argv[1]
print('==', which)

def name(x):
    return x['name']

def of(n):
    for x in items() or []:
        if name(x) == n or x.get('url', '').endswith('/' + n):
            return x

def want(n, size, shift=0):
    return srv.digest(sum(n.encode()) + shift, size)

def intact(n, size, shift=0):
    p = find(n)
    return bool(p) and os.path.getsize(p) == size and (sha(p) == want(n, size, shift))

def said(n):
    x = of(n) or {}
    return f"{x.get('status')}: {x.get('error') or x.get('message') or ''}"[:160]
s = server()
settings(autoUpdate=False, maxConcurrent=20)
start()
up()

if which == 'servers':
    size = 24 * MB
    good = ['ok', 'norange', 'cut', 'busy', 'limit', 'redirect', 'nolen', 'noetag', 'steady', 'stall', 'slow', 'goneafter', 'loginlater', 'changes', 'gone']
    sizes = {'slow': 8 * MB}
    for m in good:
        cli('add', f'{B}/f/{m}/{sizes.get(m, size)}/{m}.bin')
    done = wait(lambda: all(((of(m + '.bin') or {}).get('status') in ('completed', 'failed') for m in good)), 170, 1)
    for m in good:
        z = sizes.get(m, size)
        st = (of(m + '.bin') or {}).get('status')
        if m in ('gone',):
            ok(m + ' ends with a clear error', st == 'failed', said(m + '.bin'))
        elif m in ('changes',):
            ok(m + ': no mixed file', st == 'completed' and (intact(m + '.bin', z) or intact(m + '.bin', z, 1)) or st != 'completed', said(m + '.bin'))
        elif m in ('goneafter', 'loginlater'):
            ok(m + ': right file or an error', intact(m + '.bin', z) if st == 'completed' else True, said(m + '.bin'))
        else:
            ok(m, st == 'completed' and intact(m + '.bin', z), said(m + '.bin'))

if which == 'kills':
    size = 60 * MB
    n = 6
    for i in range(n):
        said_add = cli('add', f'{B}/f/steady/{size}/k{i}.bin')
        ok(f'k{i}.bin is accepted', wait(lambda: len(items()) == i + 1, 3) is not None, said_add)
    r = __import__('random').Random(3)
    for k in range(8):
        time.sleep(r.uniform(0.3, 3.5))
        kill()
        start()
        ok(f'starts again after kill {k + 1}', up(30) is not None and len(items()) == n, len(items() or []))
    d = wait(lambda: all((x['status'] == 'completed' for x in items())), 120, 0.5)
    ok('all finished', d is not None, [said(f'k{i}.bin') for i in range(n)] if d is None else f'{d} s')
    for i in range(n):
        ok(f'k{i}.bin is intact', intact(f'k{i}.bin', size))
    left = [f for r_, _, fs in os.walk(DOWN) for f in fs if not f.startswith('k')]
    ok('no leftovers in the folder', not left, left[:4])

if which == 'disk':
    import app
    app.DOWN = '/small'
    open('/small/filler', 'wb').write(bytes(60 * MB))
    cli('add', '--folder', '/small', f'{B}/f/steady/{50 * MB}/big.bin')
    t = wait(lambda: of('big.bin')['status'] in ('failed', 'paused'), 60)
    ok('a full disk is reported', t is not None, said('big.bin'))
    ok('the app still answers', items() is not None)
    os.remove('/small/filler')
    cli('resume', of('big.bin')['id'])
    t = wait(lambda: of('big.bin')['status'] == 'completed', 60)
    ok('goes on once there is room', t is not None and intact('big.bin', 50 * MB), said('big.bin'))
    cli('add', '--folder', '/ro', f'{B}/f/ok/{MB}/ro.bin')
    t = wait(lambda: of('ro.bin')['status'] == 'failed', 40)
    ok('a folder that cannot be written is reported', t is not None, said('ro.bin'))

if which == 'outage':
    size = 60 * MB
    for i in range(4):
        cli('add', f'{B}/f/steady/{size}/o{i}.bin')
    time.sleep(4)
    s.kill()
    s.wait()
    time.sleep(20)
    print('  during the outage:', said('o0.bin'))
    s = server()
    d = wait(lambda: all((x['status'] == 'completed' for x in items())), 150, 0.5)
    ok('goes on by itself after 20 s without a server', d is not None, [said(f'o{i}.bin') for i in range(4)] if d is None else f'{d} s')
    for i in range(4):
        ok(f'o{i}.bin is intact', intact(f'o{i}.bin', size))

if which == 'many':
    t = time.time()
    urls = [f'{B}/f/ok/{30000 + i}/m{i}.dat' for i in range(600)]
    for i in range(0, 600, 50):
        cli('add', *urls[i:i + 50], t=60)
    print('  added in', round(time.time() - t, 1))
    d = wait(lambda: len(items()) == 600 and all((x['status'] == 'completed' for x in items())), 120, 1)
    ok('600 small files finish', d is not None, (collections.Counter((x['status'] for x in items())), [said(x['name']) for x in items() if x['status'] == 'failed'][:4]) if d is None else f'{d} s')
    wrong = [i for i in range(600) if not intact(f'm{i}.dat', 30000 + i)]
    ok('all intact', not wrong, wrong[:5])
    rss = lambda: int(open(f'/proc/{pids()[0]}/statm').read().split()[1]) * 4 // 1024
    print('  memory MB', rss())
    ok('quits quickly', (quit_app() or 99) < 5)
    t0 = time.time()
    start()
    up()
    ok('opens again with the whole list', len(items()) == 600, f'{round(time.time() - t0, 1)} s')

if which == 'hammer':
    size = 40 * MB
    r = __import__('random').Random(4)
    for i in range(5):
        cli('add', f'{B}/f/steady/{size}/h{i}.bin')
    ids = [x['id'] for x in items()]
    t = time.time()
    while time.time() - t < 30:
        cli(r.choice(['pause', 'resume']), r.choice(ids))
    for i in ids:
        cli('resume', i)
    d = wait(lambda: all((x['status'] == 'completed' for x in items())), 90, 0.5)
    ok('30 s of pausing and resuming does no harm', d is not None, [said(f'h{i}.bin') for i in range(5)] if d is None else f'{d} s')
    for i in range(5):
        ok(f'h{i}.bin is intact', intact(f'h{i}.bin', size))

if which == 'damaged':
    size = 60 * MB
    for i in range(3):
        cli('add', f'{B}/f/steady/{size}/x{i}.bin')
    time.sleep(6)
    print('  before the pause:', [(x['name'], x['status'], x.get('downloaded', 0) // MB) for x in items()])
    for x in items():
        cli('pause', x['id'])
    time.sleep(1.5)
    fs = [os.path.join(r_, f) for r_, _, g in os.walk(DOWN) for f in g]
    print('  files while paused:', [(os.path.basename(f), os.path.getsize(f) // 1024) for f in fs])
    part = lambda k: [f for f in fs if f'x{k}.bin' in f][:1]
    quit_app()
    for f in part(0):
        os.remove(f)
    for f in part(1):
        os.truncate(f, MB)
    start()
    up()
    for x in items():
        cli('resume', x['id'])
    d = wait(lambda: all((x['status'] in ('completed', 'failed') for x in items())), 90, 0.5)
    for i, what in enumerate(['deleted', 'cut short', 'untouched']):
        ok(f'part file {what}', intact(f'x{i}.bin', size) or (of(f'x{i}.bin')['status'] == 'failed' and i < 2), said(f'x{i}.bin'))
report()
