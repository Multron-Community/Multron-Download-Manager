from case_sets.kit import *
import hashlib
LIST = DATA + '/downloads.json'

def partly(n='p.bin', size=60 * MB, have=15 * MB):
    cli('limit', '10M' if PATIENCE == 1 else '3M')
    add(n, size)
    wait(lambda: (items()[0].get('downloaded') or 0) > have, 20)
    cli('pause', items()[0]['id'])
    wait(lambda: items()[0]['status'] == 'paused', 5)
    time.sleep(0.5 * PATIENCE)
    assert (items()[0].get('downloaded') or 0) < size, 'it was over before the pause'
    cli('limit', 'off')
    return next((os.path.join(r, f) for r, _, fs in os.walk(DOWN) for f in fs if f != n), None)

def goes_on(n='p.bin', size=60 * MB, s=40):
    cli('resume', items()[0]['id'])
    return None if end(1, s) == 'completed' and right(n, size) else last()

def many_starts(env):
    kill()
    for _ in range(6):
        start(env)
    up()
    time.sleep(4)
    n = len(pids())
    add('one.bin', 5000)
    good = end() == 'completed'
    q = quit_app()
    return None if n == 1 and good and q is not None else (n, 'copies', last(), q)

@case('six starts at the same moment make one app')
def heal_sixstarts():
    return many_starts({})

@case('six starts without a session bus make one app')
def heal_nobus():
    os.environ['DBUS_SESSION_BUS_ADDRESS'], old = 'unix:path=/tmp/nothing', os.environ['DBUS_SESSION_BUS_ADDRESS']
    try:
        return many_starts({})
    finally:
        os.environ['DBUS_SESSION_BUS_ADDRESS'] = old

@case('killed twelve times while it starts')
def heal_startkill():
    for i in range(5):
        add(f'k{i}.bin', 5000)
    end(5)
    time.sleep(1)
    for i in range(12):
        kill()
        start()
        time.sleep(i * 0.06)
    kill()
    start()
    up()
    return None if len(items()) == 5 and all((x['status'] == 'completed' for x in items())) else (len(items()), last())

@case('closed with twelve running downloads', maxConcurrent=12)
def heal_quitmany():
    cli('limit', '20M')
    for i in range(12):
        add(f'q{i}.bin', 9 * MB)
    time.sleep(1.5)
    t = quit_app()
    start()
    up()
    cli('limit', 'off')
    good = end(12, 60) == 'completed' and all((right(f'q{i}.bin', 9 * MB) for i in range(12)))
    return None if good and t is not None and t < 8 else (t, last())

@case('the unfinished file is deleted during a pause')
def heal_partgone():
    p = partly()
    os.remove(p)
    return goes_on()

@case('the unfinished file is cut shorter during a pause')
def heal_partcut():
    p = partly()
    os.truncate(p, 3 * MB)
    return goes_on()

@case('a folder with the name of the unfinished file')
def heal_partdir():
    p = partly()
    os.remove(p)
    os.makedirs(p + '/x')
    cli('resume', items()[0]['id'])
    got = end(1, 40)
    return None if got == 'failed' and items()[0].get('error') or right('p.bin', 60 * MB) else last()

@case('the download folder is a link to another place')
def heal_symlink():
    os.rmdir(DOWN)
    shutil.rmtree('/tmp/real place', ignore_errors=True)
    os.makedirs('/tmp/real place')
    os.symlink('/tmp/real place', DOWN)
    try:
        add('l.bin', 9 * MB)
        p = '/tmp/real place/l.bin'
        return None if end() == 'completed' and sha(p) == srv.digest(sum(b'l.bin'), 9 * MB) else last()
    finally:
        os.remove(DOWN)
        os.makedirs(DOWN)

@case('a file stands where the download folder should be')
def heal_dirfile():
    os.rmdir(DOWN)
    open(DOWN, 'w').write('mine')
    try:
        add('l.bin', MB)
        got = end(1, 40)
        return None if got == 'failed' and items()[0].get('error') and open(DOWN).read() == 'mine' else (got, last())
    finally:
        os.remove(DOWN)
        os.makedirs(DOWN)

@case('the download folder is renamed while it is written to')
def heal_moved():
    shutil.rmtree('/tmp/moved', ignore_errors=True)
    cli('limit', '10M')
    add('m.bin', 40 * MB)
    time.sleep(2)
    os.rename(DOWN, '/tmp/moved')
    cli('limit', 'off')
    got = end(1, 40)
    if got == 'failed':
        cli('resume', items()[0]['id'])
        got = end(1, 40)
    return None if right('m.bin', 40 * MB) else (got, last(), os.listdir('/tmp/moved'))

@case('forty command lines at the same moment')
def heal_flood():
    Web.routes['ok'] = lambda h: h.send(bits(h.where.rsplit('/', 1)[1], 5000))
    ts = [threading.Thread(target=lambda i=i: cli('add', f'{W}/ok/5000/c{i}.bin', t=60)) for i in range(40)]
    [t.start() for t in ts]
    [t.join() for t in ts]
    got = end(40, 60)
    names = [x['name'] for x in items()]
    return None if got == 'completed' and len(set(names)) == len(names) == 40 and all((right(n, 5000) for n in names)) else (got, len(set(names)), len(names))

@case('pause, resume and remove from many sides at once')
def heal_crossfire():
    cli('limit', '20M')
    for i in range(6):
        add(f'x{i}.bin', 12 * MB)
    ids = [x['id'] for x in items()]
    stop = time.time() + 8

    def shoot(seed):
        r = random.Random(seed)
        while time.time() < stop:
            cli(r.choice(('pause', 'resume', 'resume')), r.choice(ids[1:]))
    ts = [threading.Thread(target=shoot, args=(i,)) for i in range(8)]
    [t.start() for t in ts]
    for _ in range(4):
        cli('remove', ids[0], '--delete-files')
    [t.join() for t in ts]
    cli('limit', 'off')
    cli('resume', *ids[1:])
    good = end(5, 60) == 'completed' and all((right(f'x{i}.bin', 12 * MB) for i in range(1, 6)))
    return None if good and len(items()) == 5 and not find('x0.bin') else (len(items()), last())

def rewrite(change):
    quit_app()
    d = json.load(open(LIST))
    d = change(d) or d
    json.dump(d, open(LIST, 'w'))
    start()
    return up()

@case('one broken entry does not take the others with it')
def heal_badentry():
    for i in range(4):
        add(f'e{i}.bin', 5000)
    end(4)

    def change(d):
        d[1] = {'id': 5, 'nonsense': True}
        d.append('text')
        d.append(None)
    rewrite(change)
    names = {x['name'] for x in items() or []}
    return None if len(names) == 3 and names < {f'e{i}.bin' for i in range(4)} else names

@case('entries written by a newer version')
def heal_newer():
    add('n.bin', 5000)
    end()

    def change(d):
        d[0]['fromTheFuture'] = {'a': 1}
        d[0]['kind2'] = 'x'
    rewrite(change)
    return None if [x['name'] for x in items()] == ['n.bin'] else items()

@case('impossible progress in the saved list')
def heal_badsegments():
    for k, junk in enumerate(([dict(start=0, end=10 ** 15, pos=10 ** 14)], [dict(start=50, end=10, pos=99)], [dict(start=0, end=60 * MB, pos=0)] * 3)):
        n = f'z{k}.bin'
        cli('limit', '10M')
        add(n, 30 * MB)
        wait(lambda: (items()[-1].get('downloaded') or 0) > 8 * MB, 15)

        def change(d):
            keys = d[-1]['segments'][0].keys() if d[-1].get('segments') else ('start', 'end', 'pos')
            d[-1]['segments'] = [{q: list(j.values())[i % 3] for i, q in enumerate(keys)} for j in junk]
            d[-1]['downloaded'] = 10 ** 12
        if rewrite(change) is None:
            return k, 'the app does not start'
        cli('limit', 'off')
        cli('resume', items()[-1]['id'])
        got = end(k + 1, 40)
        if got == 'completed' and not right(n, 30 * MB):
            return k, 'a wrong file was called finished', last()

@case('names as long as the file system allows')
def heal_fullname():
    for n in ('n' * 251 + '.bin', 'ü' * 125 + '.bin', '雪' * 83 + '.bin'):
        c = add('x.bin', 5000, None, '--name', n, '--again')
        if c[0]:
            return len(n), c
    got = end(3, 40)
    return None if got == 'completed' and len([f for f in os.listdir(DOWN)]) == 3 else (got, last(), [len(f) for f in os.listdir(DOWN)])

@case('saved while the list is being read a hundred times')
def heal_reading():
    stop = []

    def read():
        while not stop:
            cli('list', '--json')
    ts = [threading.Thread(target=read) for _ in range(6)]
    [t.start() for t in ts]
    for i in range(40):
        add(f'r{i}.bin', 90000)
    got = end(40, 60)
    stop.append(1)
    [t.join() for t in ts]
    return None if got == 'completed' and all((right(f'r{i}.bin', 90000) for i in range(40))) else last()

@case('stopped by the terminal and continued')
def heal_jobcontrol():
    cli('limit', '20M')
    add('t.bin', 60 * MB)
    for _ in range(4):
        time.sleep(0.4)
        freeze(1.5)
    cli('limit', 'off')
    return None if end(1, 40) == 'completed' and right('t.bin', 60 * MB) else last()

@case('the temporary folder is emptied while the app runs')
def heal_notmp():
    add('a.bin', 5000)
    end()
    shutil.rmtree(CACHE, ignore_errors=True)
    add('b.bin', 9 * MB)
    return None if end(2) == 'completed' and right('b.bin', 9 * MB) else last()

@case('the list file is replaced by a folder')
def heal_listfolder():
    add('a.bin', 5000)
    end()
    quit_app()
    os.remove(LIST)
    os.makedirs(LIST)
    start()
    if up() is None:
        return 'the app does not start'
    add('b.bin', 5000)
    return None if wait(lambda: right('b.bin', 5000), 15) is not None else last()

def tell(sig):
    for p in pids():
        os.kill(int(p), sig)

@case('asked to stop at every moment of the start')
def heal_termstart():
    Web.routes['slowly'] = lambda h: h.send(bits('x', 60 * MB))
    cli('limit', '1M')
    cli('add', W + '/slowly/x.bin')
    for i in range(8):
        tell(15)
        if wait(lambda: not pids(), 12, 0.05) is None:
            return i, 'it does not stop'
        start()
        time.sleep(0.12 * i)
    return None if up() is not None and len(items()) == 1 else last()

@case('its cache folder is a file')
def heal_cachefile():
    quit_app()
    cache = HOME + '/.cache'
    shutil.rmtree(cache, ignore_errors=True)
    open(cache, 'w').write('x')
    start()
    good = up() is not None
    kill()
    os.remove(cache)
    return None if good else 'it does not start'

@case('impossible dates in the saved list')
def heal_dates():
    quit_app()
    p = DATA + '/downloads.json'
    Web.routes['d'] = lambda h: h.send(bits('d.bin', MB))
    start()
    up()
    cli('add', W + '/d/d.bin')
    end()
    quit_app()
    d = json.load(open(p))
    for value in (0, -5, 9 * 10 ** 15, 253402300800000):
        for x in d:
            x['createdAt'] = x['completedAt'] = value
        json.dump(d, open(p, 'w'))
        start()
        if up() is None or len(items()) != 1:
            return value, items()
        quit_app()
    return None

@case('fifteen hundred links at once, then killed')
def heal_manylinks():
    Web.routes['m'] = lambda h: h.send(b'x' * 10)
    f = '/tmp/links.txt'
    open(f, 'w').write('\n'.join((f'{W}/m/{i}.txt' for i in range(1500))))
    code, told, _ = cli('add', *open(f).read().split(), t=90)
    if code or told.count('Added ') != 1500:
        return 'told', code, told.count('Added ')
    kill()
    start()
    up()
    done = wait(lambda: all_are(1500, 'completed'), 90, 1)
    return None if done is not None and len(os.listdir(DOWN)) >= 1500 else (len(items()), collections.Counter((x['status'] for x in items())))

@case('killed while the check sum of a finished file is built')
def heal_sumkill():
    size = 700 * MB
    body = bits('sum.bin', MB) * 700
    Web.routes['sum'] = lambda h: h.send(body)
    good = hashlib.sha256(body).hexdigest()
    cli('add', '--sha256', good, W + '/sum/sum.bin')
    p = DOWN + '/sum.bin'
    if wait(lambda: os.path.exists(p), 60, 0.01) is None:
        return last()
    kill()
    asked = len(Web.seen)
    start()
    up()
    done = end(1, 60)
    names = [f for _, _, fs in os.walk(DOWN) for f in fs]
    return None if done == 'completed' and names == ['sum.bin'] and os.path.getsize(p) == size and len(Web.seen) == asked else (done, names, len(Web.seen) - asked, last())

@case('killed thirty times in the moment a file gets its name')
def heal_namekill():
    Web.routes['nk'] = lambda h: h.send(bits(h.where.rsplit('/', 1)[1], 300000))
    for i in range(30):
        cli('add', f'{W}/nk/nk{i}.bin')
        wait(lambda: os.path.exists(f'{DOWN}/nk{i}.bin'), 10, 0.0005)
        time.sleep(0.001 * (i % 4))
        kill()
        start()
        if up() is None:
            return 'it does not start', i
    end(30, 60)
    names = sorted((f for _, _, fs in os.walk(DOWN) for f in fs))
    bad = [n for n in names if '(' in n or not right(n, 300000)]
    return None if len(names) == 30 and not bad and len(items()) == 30 else (len(names), len(items()), bad[:4])

@case('killed after a rule moved the finished file', fileRules=[dict(enabled=True, field='ext', pattern='mv', action='move', target='/tmp/copies')])
def heal_rulekill():
    Web.routes['mv'] = lambda h: h.send(bits(h.where.rsplit('/', 1)[1], 300000))
    for i in range(12):
        cli('add', f'{W}/mv/a{i}.mv')
        wait(lambda: os.path.exists(f'/tmp/copies/a{i}.mv'), 10, 0.0005)
        kill()
        start()
        up()
    end(12, 60)
    names = sorted((f for d in (DOWN, '/tmp/copies') for _, _, fs in os.walk(d) for f in fs))
    return None if len(names) == 12 and not any(('(' in n for n in names)) else names[:5]

@case('killed right after a download was removed', maxConcurrent=8)
def heal_removekill():
    for i in range(15):
        cli('limit', '4M')
        add(f'rk{i}.bin', 40 * MB)
        wait(lambda: any(n.startswith(f'rk{i}.bin') for n in os.listdir(DOWN)), 10, 0.01)
        cli('remove', items()[0]['id'])
        kill()
        start()
        if up() is None:
            return 'it does not start', i
    time.sleep(1)
    left = os.listdir(DOWN)
    return None if not left and not items() else (left[:5], last())

@case('shredded and added again at once', shredDownloads=True, shredPasses=3)
def heal_shredagain():
    for k in range(3):
        add('s.bin', 90 * MB)
        if end(1, 40) != 'completed':
            return k, last()
        cli('remove', items()[0]['id'], '--delete-files')
    add('s.bin', 90 * MB)
    got = end(1, 60)
    wait(lambda: len(os.listdir(DOWN)) == 1, 20)
    names = os.listdir(DOWN)
    return None if got == 'completed' and len(names) == 1 and right(names[0], 90 * MB, sum(b's.bin')) else (last(), names)

@case('three hundred finished files deleted with one command', maxConcurrent=10)
def heal_removemany():
    for i in range(300):
        add(f'd{i}.bin', 20000)
    if end(300, 60) != 'completed':
        return last()
    t = time.time()
    code, out, err = cli('remove', *[x['id'] for x in items()], '--delete-files', t=60)
    took = time.time() - t
    wait(lambda: not os.listdir(DOWN), 10)
    kill()
    start()
    up()
    left = len(items()), len(os.listdir(DOWN))
    return None if code == 0 and took < 5 * PATIENCE and left == (0, 0) else (code, round(took, 1), left, err[-200:])
