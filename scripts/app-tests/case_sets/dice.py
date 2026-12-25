from case_sets.kit import *
SEED = int(os.environ.get('SEED') or 7)
ODD = ['plain', 'türkçe ğüş', '雪の日', 'dots..in..it', "it's (1)", 'a&b=c;d', 'x' * 90, '[tag] 100%', 'e\u0301clair', '#1 + 2', 'فيلم']

def odd_server(d, size, seed):
    ranged, tag, chunked = d.random() < 0.7, d.choice(('"a"', None, 'W/"x"')), d.random() < 0.25
    cut, sick, slow = d.choice((0, 0, 0.3)), d.choice((0, 0, 0.25)), d.choice((0, 0, 0.004))
    most, now, lock = d.choice((0, 0, 2, 5)), [0], threading.Lock()
    dice = random.Random(seed)
    about = f'{size} bytes ranges={ranged} tag={tag} chunked={chunked} cut={cut} sick={sick} slow={slow} most={most}'

    def go(h):
        with lock:
            now[0] += 1
            full = most and now[0] > most
            ill, ends = dice.random() < sick, dice.random() < cut
        try:
            if full or ill:
                return h.send(b'', 503 if ill else 429, retry_after='1')
            a, e, code = 0, size - 1, 200
            r = h.headers.get('range')
            if r and ranged and size:
                x, _, y = r.split('=')[1].partition('-')
                a, e, code = int(x), min(int(y), size - 1) if y else size - 1, 206
                if a >= size:
                    return h.send(b'', 416)
            h.send_response(code)
            tag and h.send_header('etag', tag)
            code == 206 and h.send_header('content-range', f'bytes {a}-{e}/{size}')
            loose = chunked and code == 200
            h.send_header(*(('transfer-encoding', 'chunked') if loose else ('content-length', str(e - a + 1))))
            h.end_headers()
            if h.command == 'HEAD':
                return
            stop = a + (e - a) // 2 if ends else e + 1
            while a <= e:
                if a >= stop:
                    h.close_connection = True
                    return h.connection.shutdown(socket.SHUT_RDWR)
                b = srv.data(seed, a, min(262144, e - a + 1))
                h.wfile.write(b'%x\r\n' % len(b) + b + b'\r\n' if loose else b)
                a += len(b)
                slow and time.sleep(slow)
            loose and h.wfile.write(b'0\r\n\r\n')
        finally:
            with lock:
                now[0] -= 1
    return go, about

def throw(turn, count, actions):
    d = random.Random(f'web{SEED}-{turn}')
    plan = {}
    for i in range(count):
        n = f'{d.choice(ODD)} {turn}-{i}.bin'
        size, seed = d.choice((0, 1, 5000, MB, 3 * MB + 7, 9 * MB, 24 * MB + 1)), d.randrange(1, 9999)
        go, about = odd_server(d, size, seed)
        hops = d.choice((0, 0, 1, 3))
        Web.routes[f'z{i}'] = go
        for k in range(hops):
            Web.routes[f'h{i}-{k}'] = lambda h, i=i, k=k, n=n, hops=hops: h.send(b'', 302, location=f'/h{i}-{k + 1}/x' if k + 1 < hops else f'/z{i}/{urllib.parse.quote(n)}')
        plan[n] = size, seed, about
        cli('add', '--name', n, W + (f'/h{i}-0/x' if hops else f'/z{i}/{urllib.parse.quote(n)}'), t=60)
    t = time.time()
    while actions and time.time() - t < actions:
        what = d.choice(('pause', 'resume', 'limit', 'kill', 'freeze', 'quit', 'wait'))
        some = [x['id'] for x in items() or [] if d.random() < 0.4]
        if what in ('pause', 'resume') and some:
            cli(what, *some)
        elif what == 'limit':
            cli('limit', d.choice(('1M', '9M', 'off')))
        elif what == 'freeze':
            freeze(d.random() * 2)
        elif what in ('kill', 'quit'):
            kill() if what == 'kill' else quit_app()
            start()
            up()
        time.sleep(d.random())
    cli('limit', 'off')
    cli('resume', '--all')
    for _ in range(3):
        end(count, 40)
        again = [x['id'] for x in items() if x['status'] in ('failed', 'paused')]
        if not again:
            break
        cli('resume', *again)
    found = {x['name']: x for x in items()}
    wrong = []
    for n, (size, seed, about) in plan.items():
        x = found.get(n) or {}
        good = os.path.isfile(f'{DOWN}/{n}') and os.path.getsize(f'{DOWN}/{n}') == size and sha(f'{DOWN}/{n}') == srv.digest(seed, size)
        if x.get('status') != 'completed' or not good:
            wrong.append((n[:20], x.get('status'), (x.get('error') or '')[:80], about))
    left = [f for f in os.listdir(DOWN) if f not in plan]
    return (f'SEED={SEED}', len(wrong), wrong[:2], left[:3]) if wrong or left else None

@case('twenty random servers')
def dice_web():
    return throw(1, 20, 0)

@case('twenty random servers while things happen')
def dice_webbusy():
    return throw(2, 20, 12)

@case('twenty more random servers while things happen', maxConcurrent=3)
def dice_webqueue():
    return throw(3, 20, 12)

def swarm(turn, count, actions):
    d = random.Random(f'bt{SEED}-{turn}')
    plan = {}
    for i in range(count):
        n = f'{d.choice(ODD)} t{turn}-{i}'
        many = d.choice((1, 1, 2, 9, 40))
        files = [(f'{turn}-{i}-{k} {d.choice(ODD)}.dat', d.choice((0, 1, 16384, 90000, MB, 4 * MB + 3))) for k in range(many)]
        if not sum((s for _, s in files)):
            files[0] = files[0][0], MB
        paths = [[d.choice(('a', 'b b', 'ç', 'Deep')) for _ in range(d.randrange(4))] + [f] for f, _ in files]
        mode, rate = d.choice(('ok', 'ok', 'ok', 'flaps')), d.choice((0, 0, 6 * MB))
        p = torrent(n, files, mode=mode, rate=rate, piece=d.choice((16384, 65536, 100000, 262144, MB)), paths=paths, save=f'/tmp/{turn}-{i}.torrent')
        by_magnet = d.random() < 0.3
        plan[n] = files, f'{many} files {mode} rate={rate} magnet={by_magnet}'
        cli('add', f'magnet:?xt=urn:btih:{torrent.hash.hex()}&tr={urllib.parse.quote(TRACKER, safe="")}' if by_magnet else p, t=60)
    t = time.time()
    while actions and time.time() - t < actions:
        what = d.choice(('pause', 'resume', 'limit', 'kill', 'freeze', 'quit'))
        some = [x['id'] for x in items() or [] if d.random() < 0.4]
        if what in ('pause', 'resume') and some:
            cli(what, *some)
        elif what == 'limit':
            cli('limit', d.choice(('2M', '9M', 'off')))
        elif what == 'freeze':
            freeze(d.random() * 2)
        elif what in ('kill', 'quit'):
            kill() if what == 'kill' else quit_app()
            start()
            up()
        time.sleep(d.random())
    cli('limit', 'off')
    cli('resume', '--all')
    bt(count, 90)
    wait(lambda: not any((fs for _, _, fs in os.walk('/tmp/unfinished'))), 15)
    found = {x['name']: x for x in items()}
    wrong = []
    for n, (files, about) in plan.items():
        x = found.get(n) or {}
        bad = [(f[:20], s) for f, s in files if not right(f, s)]
        if x.get('status') != 'completed' or bad:
            parked = sum((len(fs) for _, _, fs in os.walk('/tmp/unfinished')))
            wrong.append((n[:20], x.get('status'), (x.get('error') or '')[:80], about, bad[:2], len(bad), f'{parked} files wait, in {x.get("dir")}'))
    return (f'SEED={SEED}', len(wrong), wrong[:2], len(found)) if wrong else None

@case('ten random torrents')
def dice_bt():
    return swarm(1, 10, 0)

@case('ten random torrents while things happen')
def dice_btbusy():
    return swarm(2, 10, 12)

@case('ten random torrents with an unfinished folder', torrentIncompleteDir='/tmp/unfinished', torrentMaxActiveDownloads=4)
def dice_btqueue():
    return swarm(3, 10, 8)

PLACES = ('/tmp/copies/one', '/tmp/copies/two words', '/dev/shm/other', '/tmp/copies/one/deeper')

def random_rules(d):
    out = []
    for ext in ('r1', 'r2', 'r3', 'r4', 'r5'):
        if d.random() < 0.6:
            out.append(dict(enabled=True, field='ext', pattern=ext, action='move', target=d.choice(PLACES), appliesTo='downloads'))
        else:
            out.append(dict(enabled=True, field='ext', pattern=ext, action='rename', target=d.choice(('same', '{host}', '{category} {date}', 'a-{name}')), appliesTo='downloads'))
    return out

@case('forty random files, rules and crashes', maxConcurrent=12, fileRules=random_rules(random.Random(f'rules{SEED}')))
def dice_moves():
    d = random.Random(f'moves{SEED}')
    roots = (DOWN, '/tmp/copies', '/dev/shm/other')
    shutil.rmtree('/dev/shm/other', ignore_errors=True)
    Web.routes['m'] = lambda h: h.send(srv.data(int(h.where.split('/')[3]), 0, int(h.where.split('/')[2])))
    want = collections.Counter()
    for i in range(40):
        size, seed = d.choice((1, 5000, MB, 5 * MB + 3, 14 * MB)), 1000 + i
        n = f"{d.choice(('same', 'same', 'other', ODD[i % len(ODD)]))}.{d.choice(('r1', 'r2', 'r3', 'r4', 'r5', 'bin'))}"
        cli('add', f'{W}/m/{size}/{seed}/{urllib.parse.quote(n)}')
        want[srv.digest(seed, size)] += 1
        x = d.random()
        if x < 0.2:
            time.sleep(d.uniform(0, 0.25))
            kill()
            start()
            if up() is None:
                return f'SEED={SEED}', 'it does not start', i
        elif x < 0.3:
            quit_app()
            start()
            up()
        elif x < 0.45:
            cli('pause', '--all')
            cli('resume', '--all')
    end(40, 90)
    files = [os.path.join(r, f) for root in roots for r, _, fs in os.walk(root) for f in fs]
    have = collections.Counter(sha(p) for p in files)
    named = collections.Counter(os.path.join(x['dir'], x['name']) for x in items())
    lost = [p for p in named if not os.path.exists(p)]
    twice = [p for p, c in named.items() if c > 1]
    states = collections.Counter(x['status'] for x in items())
    shutil.rmtree('/dev/shm/other', ignore_errors=True)
    good = have == want and not lost and not twice and len(files) == 40
    return None if good else (f'SEED={SEED}', dict(states), len(files), 'missing', sum((want - have).values()), 'too many', sum((have - want).values()), lost[:3], twice[:3])

@case('random torrents that move to another disk, and crashes', torrentIncompleteDir='/dev/shm/unfinished')
def dice_btmoves():
    d = random.Random(f'btmoves{SEED}')
    shutil.rmtree('/dev/shm/unfinished', ignore_errors=True)
    want = {}
    for i in range(10):
        n = [(f'bm{i}-{k}.bin', d.choice((1, 40000, 700000, 6 * MB))) for k in range(d.choice((1, 3, 25)))]
        want.update(n)
        cli('add', torrent(f'{d.choice(ODD)} m{i}' if len(n) > 1 else n[0][0], n))
        time.sleep(d.uniform(0, 1.2))
        x = d.random()
        if x < 0.45:
            kill()
        elif x < 0.6:
            quit_app()
        if x < 0.6:
            start()
            if up() is None:
                return f'SEED={SEED}', 'it does not start', i
    done = bt(10, 90)
    wait(lambda: not [f for _, _, fs in os.walk('/dev/shm/unfinished') for f in fs], 30)
    left = [f for _, _, fs in os.walk('/dev/shm/unfinished') for f in fs]
    wrong = [n for n, z in want.items() if not right(n, z)]
    extra = sum(len(fs) for _, _, fs in os.walk(DOWN)) - len(want)
    shutil.rmtree('/dev/shm/unfinished', ignore_errors=True)
    return None if done and not left and not wrong and not extra else (f'SEED={SEED}', done, left[:3], wrong[:3], extra, last())
