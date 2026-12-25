from app import *
from swarm import *
import collections
B = 'http://127.0.0.1:8099'
MB = srv.MB
os.environ['RUST_LOG'] = 'info'
which = sys.argv[1]
print('==', which)
def intact(n, size):
    p = find(n)
    return bool(p) and os.path.getsize(p) == size and (sha(p) == srv.digest(sum(n.encode()), size))

def st():
    return [(x['name'][:20], x['status'], (x.get('downloaded') or 0) // MB, str(x.get('error') or '')[:120]) for x in items() or []]

def one():
    return items()[0]

def done(s=100):
    return wait(lambda: items() and all((x['status'] == 'completed' for x in items())), s, 0.5)
s = server()
settings(autoUpdate=False, torrentDht=False, torrentLsd=False, torrentUpnp=False, torrentPex=False, torrentEncryption='off', torrentMaxActive=0)
start()
up()

if which == 'basic':
    f = torrent('one.bin', [('one.bin', 40 * MB)])
    cli('add', f)
    d = done()
    ok('a torrent finishes', d is not None, st() if d is None else f'{d} s')
    ok('one.bin is intact', intact('one.bin', 40 * MB))
    c, o, e = cli('add', f)
    time.sleep(1)
    ok('adding it twice makes no second copy', len(items()) == 1, (c, o[:80], e[:120]))
    open('/tmp/broken.torrent', 'wb').write(b'd4:infod6:lengthi-5e4:name1:xee')
    c, o, e = cli('add', '/tmp/broken.torrent')
    time.sleep(2)
    ok('a broken .torrent gives an error', c != 0 or any((x['status'] == 'failed' for x in items())), (c, o[:100], e[:140]))
    ok('still running', items() is not None)

if which == 'tkills':
    size = 100 * MB
    f = torrent('k.bin', [('k.bin', size)], rate=4 * MB)
    cli('add', f)
    r = __import__('random').Random(5)
    best = 0
    for k in range(7):
        time.sleep(r.uniform(0.3, 6))
        kill()
        start()
        ok(f'starts again after kill {k + 1}', up(30) is not None and len(items()) == 1, st())
    d = done(120)
    ok('finishes', d is not None, st())
    ok('k.bin is intact', intact('k.bin', size))
    ok('little is fetched twice', S.uploaded < size * 1.6, f'{S.uploaded // MB} MB sent for {size // MB}')

if which == 'tdamage':
    size = 60 * MB
    f = torrent('d.bin', [('d.bin', size)])
    cli('add', f)
    ok('finishes', done() is not None)
    quit_app()
    p = find('d.bin')
    with open(p, 'r+b') as h:
        h.seek(10 * MB)
        h.write(bytes(3 * MB))
    start()
    up()
    time.sleep(8)
    print('  after damage:', st(), 'sent again MB', (S.uploaded - size) // MB, 'intact', intact('d.bin', size))
    print('  ', cli('info', one()['id'])[1][:400].replace('\n', ' | '))
    quit_app()
    os.remove(p)
    start()
    up()
    time.sleep(8)
    print('  after deleting the file:', st(), 'sent MB', S.uploaded // MB, 'there', find('d.bin'))
    before = S.uploaded
    ok('a deleted file is told and not fetched again', bool(one().get('error')) and find('d.bin') is None, st())
    c = cli('resume', one()['id'])
    d = wait(lambda: intact('d.bin', size), 40)
    ok('resuming fetches it again', d is not None, (c, st()))

if which == 'tmany':
    n = 80
    for i in range(n):
        cli('add', torrent(f't{i}.bin', [(f't{i}.bin', 2 * MB)], piece=65536))
    d = done(120)
    ok(f'{n} torrents finish', d is not None, collections.Counter((x['status'] for x in items())) if d is None else f'{d} s')
    wrong = [i for i in range(n) if not intact(f't{i}.bin', 2 * MB)]
    ok('all intact', not wrong, wrong[:6])
    t = quit_app()
    ok('quits', t is not None and t < 8, t)
    a = time.time()
    start()
    up()
    time.sleep(3)
    ok('all come back', len(items()) == n and all((x['status'] == 'completed' for x in items())), (round(time.time() - a, 1), collections.Counter((x['status'] for x in items()))))
    for x in items()[:30]:
        cli('remove', x['id'])
    ok('removing keeps the others', len(items()) == n - 30, len(items()))
    kill()
    start()
    up()
    time.sleep(3)
    ok('removed ones stay away after a crash', len(items()) == n - 30, len(items()))

if which == 'tfull':
    import app
    app.DOWN = '/small'
    open('/small/filler', 'wb').write(bytes(60 * MB))
    size = 50 * MB
    f = torrent('f.bin', [('f.bin', size)])
    cli('add', '--folder', '/small', f)
    t = wait(lambda: one().get('error') or one()['status'] in ('failed', 'paused'), 60)
    ok('a full disk is reported', t is not None, st())
    os.remove('/small/filler')
    cli('resume', one()['id'])
    d = done(60)
    ok('goes on once there is room', d is not None, st())
    ok('f.bin is intact', intact('f.bin', size))

if which == 'tpeers':
    size = 40 * MB
    for m in ('drops', 'lies', 'stalls'):
        cli('add', torrent(m + '.bin', [(m + '.bin', size)], mode=m))
    cli('add', torrent('folder', [('a.txt', 0), ('b.bin', 7 * MB + 13), ('c.bin', 5)]))
    wanted = ('drops.bin', 'lies.bin', 'folder')
    d = wait(lambda: all((x['status'] == 'completed' for x in items() if x['name'] in wanted)), 200, 1)
    print('  ', st())
    for m in ('drops', 'lies'):
        ok(f'a peer that {m}', intact(m + '.bin', size))
    ok('a folder with an empty and a tiny file', intact('b.bin', 7 * MB + 13) and intact('c.bin', 5) and (find('a.txt') is not None))
    ok('nothing wrong is called finished', all((intact(x['name'], size) for x in items() if x['status'] == 'completed' and x['name'].endswith('.bin'))), st())

if which == 'tasleep':
    size = 80 * MB
    cli('add', torrent('z.bin', [('z.bin', size)], rate=4 * MB))
    time.sleep(5)
    freeze(40)
    ok('answers again after 40 s of sleep', up(10) is not None, st())
    d = done(90)
    ok('goes on by itself', d is not None, st() if d is None else f'{d} s')
    ok('z.bin is intact', intact('z.bin', size))
    ok('little is fetched twice', S.uploaded < size * 1.3, f'{S.uploaded // MB} MB sent for {size // MB}')

if which == 'tsame':
    a = torrent('same.bin', [('same.bin', 12 * MB)])
    os.rename(a, '/tmp/first.torrent')
    b = torrent('same.bin', [('same.bin', 12 * MB)], piece=65536)
    c = torrent('pair', [('one.bin', 5 * MB), ('two.bin', 3 * MB)])
    cli('add', '/tmp/first.torrent')
    cli('add', b)
    cli('add', c)
    d = done(60)
    print('  ', st())
    ok('two torrents with the same file name do no harm', d is not None or any((x.get('error') for x in items())), st())
    ok('the file is right', intact('same.bin', 12 * MB))
    ok('the other torrent is right', intact('one.bin', 5 * MB) and intact('two.bin', 3 * MB))

if which == 'tagain':
    size = 40 * MB
    f = torrent('again.bin', [('again.bin', size)], rate=12 * MB)
    for k in range(8):
        c = cli('add', f)
        time.sleep((0, 0.05, 0.2, 0.5, 1, 1.5, 2, 0.3)[k])
        x = items()
        if x:
            cli('remove', x[0]['id'], *(['--delete-files'] if k % 2 else []))
        ok(f'added and removed, round {k + 1}', wait(lambda: items() == [], 8) is not None, (c, st()))
    cli('add', f)
    d = done(60)
    ok('the last one finishes', d is not None and len(items()) == 1, st() if d is None else f'{d} s')
    ok('again.bin is intact', intact('again.bin', size))

if which == 'tmixed':
    web = server(8097)
    n = 8
    for i in range(n):
        cli('add', torrent(f'm{i}.bin', [(f'm{i}.bin', 20 * MB)]))
        cli('add', f'http://127.0.0.1:8097/f/ok/{20 * MB}/d{i}.bin')
    d = done(120)
    ok('torrents and downloads finish side by side', d is not None, st() if d is None else f'{d} s')
    wrong = [x for x in [f'm{i}.bin' for i in range(n)] + [f'd{i}.bin' for i in range(n)] if not intact(x, 20 * MB)]
    ok('all are intact', not wrong, wrong)
    cli('remove', *[x['id'] for x in items()], '--delete-files')
    cli('limit', '6M')
    a = torrent('lim.bin', [('lim.bin', 40 * MB)])
    t = time.time()
    cli('add', a)
    cli('add', f'http://127.0.0.1:8097/f/ok/{40 * MB}/limd.bin')
    d = done(120)
    took = time.time() - t
    rate = 80 / took
    ok('one speed limit holds for both kinds together', d is not None and rate < 7.2, f'{round(rate, 1)} MB/s with a limit of 6')

if which == 'tfolder':
    size = 80 * MB
    os.makedirs('/tmp/away')
    cli('add', '--folder', '/tmp/away', torrent('w.bin', [('w.bin', size)], rate=6 * MB))
    wait(lambda: (one().get('downloaded') or 0) > 10 * MB, 30)
    shutil.rmtree('/tmp/away')
    t = wait(lambda: one().get('error') or one()['status'] != 'active', 60)
    p = '/tmp/away/w.bin'
    right = lambda: os.path.exists(p) and os.path.getsize(p) == size and sha(p) == srv.digest(sum(b'w.bin'), size)
    print('  after the folder is gone:', t, st(), 'right', right())
    ok('never called finished without the file', one()['status'] != 'completed' or right(), st())
    if not right():
        ok('it says that the folder or file is gone', bool(one().get('error')), st())
        cli('resume', one()['id'])
        d = wait(right, 60)
        ok('resuming fetches it again', d is not None, st())
report()
