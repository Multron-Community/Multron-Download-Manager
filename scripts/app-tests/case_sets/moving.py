from case_sets.kit import *
OTHER = '/dev/shm/other'

def rule(target, action='move', pattern='mv', **more):
    return dict(enabled=True, field='ext', pattern=pattern, action=action, target=target, appliesTo='downloads', **more)

def inside(d):
    return sorted((os.path.join(r, f) for r, _, fs in os.walk(d) for f in fs))

def clean():
    shutil.rmtree(OTHER, ignore_errors=True)
    os.makedirs(OTHER)
    Web.routes['ok'] = lambda h: h.send(bits(h.where.rsplit('/', 1)[1], int(h.where.split('/')[2])))

def same(p, n, size):
    return os.path.exists(p) and os.path.getsize(p) == size and sha(p) == srv.digest(sum(n.encode()), size)

def fill(free):
    s = os.statvfs('/dev/shm')
    with open(OTHER + '/filler', 'wb') as f:
        os.posix_fallocate(f.fileno(), 0, max(1, s.f_bavail * s.f_frsize - free))

@case('thirty files get the same new name at once', maxConcurrent=30, quickSmallFiles=True, fileRules=[rule('same.mv', 'rename')])
def mov_samename():
    clean()
    sizes = [200000 + 7 * i for i in range(30)]
    cli('add', *[f'{W}/ok/{s}/n{i}.mv' for i, s in enumerate(sizes)])
    end(30, 40)
    got = inside(DOWN)
    want = {srv.digest(sum(f'n{i}.mv'.encode()), s) for i, s in enumerate(sizes)}
    places = {os.path.join(x['dir'], x['name']) for x in items()}
    return None if {sha(p) for p in got} == want and len(got) == 30 and places == set(got) else (len(got), len(want & {sha(p) for p in got}), len(places))

@case('thirty files of the same name go to one folder', maxConcurrent=30, fileRules=[rule('/tmp/copies')])
def mov_onefolder():
    Web.routes['v'] = lambda h: h.send(bits('s' + h.where.split('/')[2], 100000 + int(h.where.split('/')[2])))
    cli('add', *[f'{W}/v/{i}/same.mv' for i in range(30)])
    end(30, 40)
    got = inside('/tmp/copies')
    return None if sorted((os.path.getsize(p) for p in got)) == [100000 + i for i in range(30)] and not inside(DOWN) else (len(got), inside(DOWN)[:3])

@case('a rule moves to another disk', fileRules=[rule(OTHER)])
def mov_disk():
    clean()
    n = [(f'd{i}.mv', 20 * MB + i) for i in range(8)]
    cli('add', *[f'{W}/ok/{s}/{x}' for x, s in n])
    end(8, 60)
    wait(lambda: not inside(DOWN) and len(inside(OTHER)) == 8, 10)
    good = all((same(f'{OTHER}/{x}', x, s) for x, s in n))
    return None if good and len(inside(OTHER)) == 8 and not inside(DOWN) else (inside(OTHER)[:9], inside(DOWN)[:3], last())

@case('killed while a rule moves to another disk', fileRules=[rule(OTHER)])
def mov_diskkill():
    clean()
    size, met = 90 * MB, 0
    for i in range(4):
        cli('add', f'{W}/ok/{size}/k{i}.mv')
        met += wait(lambda: any((p.endswith('.moving') for p in inside(OTHER))), 20, 0.0005) is not None
        kill()
        start()
        if up() is None:
            return 'it does not start', i
        end(i + 1, 40)
    wait(lambda: not inside(DOWN) and not any(p.endswith('.moving') for p in inside(OTHER)), 10)
    good = all((same(f'{OTHER}/k{i}.mv', f'k{i}.mv', size) for i in range(4)))
    got = inside(OTHER) + inside(DOWN)
    clean()
    return None if good and len(got) == 4 and met else (good, met, got[:6], last())

@case('closed while a rule moves to another disk', fileRules=[rule(OTHER)])
def mov_diskquit():
    clean()
    size = 150 * MB
    cli('add', f'{W}/ok/{size}/q.mv')
    wait(lambda: any((p.endswith('.moving') for p in inside(OTHER))), 20, 0.0005)
    quit_app()
    start()
    up()
    end(1, 40)
    good = same(f'{OTHER}/q.mv', 'q.mv', size)
    got = inside(OTHER) + inside(DOWN)
    clean()
    return None if good and len(got) == 1 else (good, got[:4], last())

@case('the other disk is full', fileRules=[rule(OTHER)])
def mov_diskfull():
    clean()
    fill(10 * MB)
    got = add('f.mv', 60 * MB)
    state = end(1, 40)
    left = [p for p in inside(OTHER) if not p.endswith('filler')]
    clean()
    return None if state == 'completed' and right('f.mv', 60 * MB) and not left else (got[0], state, left, last())

@case('the folder of a rule is a file', fileRules=[rule('/tmp/copies')])
def mov_isfile():
    with open('/tmp/copies', 'w') as f:
        f.write('mine')
    add('a.mv', MB)
    state = end()
    kept = open('/tmp/copies').read()
    os.remove('/tmp/copies')
    return None if state == 'completed' and right('a.mv', MB) and kept == 'mine' else (state, kept, last())

@case('rules without a folder or a name', fileRules=[rule('  ', pattern='aa'), rule('', 'rename', 'bb'), rule('../../up.x', 'rename', 'cc'), rule('/', 'rename', 'dd')])
def mov_empty():
    names = ['x.aa', 'x.bb', 'x.cc', 'x.dd']
    for n in names:
        add(n, 5000)
    end(4)
    got = inside(DOWN)
    return None if len(got) == 4 and all((x['status'] == 'completed' and os.path.exists(os.path.join(x['dir'], x['name'])) for x in items())) else (got, last())

@case('a folder with spaces and many scripts', fileRules=[rule('/tmp/copies/ğüş 日本 (1)/a b/')])
def mov_script():
    add('ş.mv', MB)
    end()
    p = '/tmp/copies/ğüş 日本 (1)/a b/ş.mv'
    wait(lambda: os.path.exists(p), 5)
    return None if same(p, 'ş.mv', MB) or len(inside('/tmp/copies/ğüş 日本 (1)/a b')) == 1 else (inside('/tmp/copies'), last())

@case('the first rule that fits counts', fileRules=[dict(rule('/tmp/copies/off'), enabled=False), rule('/tmp/copies/one'), rule('/tmp/copies/two')])
def mov_first():
    add('a.mv', 5000)
    end()
    return None if inside('/tmp/copies') == ['/tmp/copies/one/a.mv'] else inside('/tmp/copies')

@case('the command after a download gets the new place', fileRules=[rule(OTHER)], onCompleteCommand='printf "%s\\n" {file} >> /tmp/moved.txt')
def mov_command():
    clean()
    for i in range(3):
        add(f'c{i}.mv', MB)
    end(3)
    wait(lambda: len(open('/tmp/moved.txt').read().split()) == 3, 10)
    said = sorted(open('/tmp/moved.txt').read().split())
    os.remove('/tmp/moved.txt')
    return None if said == [f'{OTHER}/c{i}.mv' for i in range(3)] else said

@case('an archive is moved and then unpacked', autoExtract=True, fileRules=[rule('/tmp/copies', pattern='zip')])
def mov_unpack():
    body = archive([('in/a.txt', b'one'), ('in/b.txt', b'two')])
    Web.routes['z'] = lambda h: h.send(body)
    cli('add', W + '/z/pack.zip')
    end()
    found = wait(lambda: sum((p.endswith('.txt') for p in inside('/tmp/copies'))) == 2, 15)
    return None if found is not None and '/tmp/copies/pack.zip' in inside('/tmp/copies') and not inside(DOWN) else (inside('/tmp/copies'), inside(DOWN))

@case('unfinished torrents on another disk', torrentIncompleteDir=OTHER)
def mov_btdisk():
    clean()
    for i in range(3):
        cli('add', torrent(f'Disk {i}', [(f'e{i}-{j}.bin', 700000) for j in range(30)]))
    done = bt(3, 90)
    wait(lambda: not inside(OTHER), 20)
    good = all((right(f'e{i}-{j}.bin', 700000) for i in range(3) for j in range(30)))
    return None if done and good and not inside(OTHER) and len(inside(DOWN)) == 90 else (done, good, inside(OTHER)[:3], len(inside(DOWN)))

@case('killed while a torrent moves to another disk', torrentIncompleteDir=OTHER)
def mov_btkill():
    clean()
    met = 0
    for i in range(3):
        cli('add', torrent(f'Cut {i}', [(f'g{i}-{j}.bin', 20 * MB) for j in range(3)]))
        met += wait(lambda: any((p.endswith('.moving') for p in inside(DOWN))), 40, 0.0005) is not None
        kill()
        start()
        if up() is None:
            return 'it does not start', i
        bt(i + 1, 60)
    wait(lambda: not inside(OTHER), 20)
    good = all((right(f'g{i}-{j}.bin', 20 * MB) for i in range(3) for j in range(3)))
    return None if met and good and not inside(OTHER) and len(inside(DOWN)) == 9 else (met, good, inside(OTHER)[:4], inside(DOWN)[:10], last())

@case('another file already has the name of a finished torrent', torrentIncompleteDir='/tmp/unfinished')
def mov_btexists():
    os.makedirs(DOWN + '/Torrents')
    with open(DOWN + '/Torrents/taken.bin', 'w') as f:
        f.write('mine')
    cli('add', torrent('taken.bin', [('taken.bin', 3 * MB)]))
    bt(1, 20)
    time.sleep(3)
    mine = open(DOWN + '/Torrents/taken.bin', 'rb').read(9)
    whole = [p for p in inside('/tmp/unfinished') + inside(DOWN) if os.path.getsize(p) == 3 * MB and sha(p) == srv.digest(sum(b'taken.bin'), 3 * MB)]
    return None if mine == b'mine' and len(whole) == 1 else (mine, whole, last())

@case('removed while a rule moves it to another disk', fileRules=[rule(OTHER)])
def mov_remove():
    for k in range(6):
        clean()
        cli('add', f'{W}/ok/{200 * MB}/r.mv')
        met = wait(lambda: any((p.endswith('.moving') for p in inside(OTHER))), 20, 0.0005)
        time.sleep(0.04 * k)
        cli('remove', items()[0]['id'], '--delete-files')
        time.sleep(1)
        wait(lambda: not inside(OTHER) and not inside(DOWN), 15)
        left = inside(OTHER) + inside(DOWN)
        if left or items():
            return k, met, left, last()
    clean()

@case('taken off the list while a rule moves it, the file stays', fileRules=[rule(OTHER)])
def mov_removekeep():
    clean()
    cli('add', f'{W}/ok/{200 * MB}/rk.mv')
    wait(lambda: any((p.endswith('.moving') for p in inside(OTHER))), 20, 0.0005)
    cli('remove', items()[0]['id'])
    kept = wait(lambda: same(f'{OTHER}/rk.mv', 'rk.mv', 200 * MB) and not inside(DOWN), 15)
    got = inside(OTHER) + inside(DOWN)
    clean()
    return None if kept is not None and len(got) == 1 and not items() else got

@case('paused and resumed while rules move files', maxConcurrent=6, fileRules=[rule(OTHER)])
def mov_pause():
    clean()
    n = [(f'p{i}.mv', 25 * MB + i) for i in range(10)]
    cli('add', *[f'{W}/ok/{s}/{x}' for x, s in n])
    for _ in range(12):
        cli('pause', '--all')
        time.sleep(0.15)
        cli('resume', '--all')
        time.sleep(0.25)
    end(10, 60)
    wait(lambda: not inside(DOWN) and not any(p.endswith('.moving') for p in inside(OTHER)), 10)
    good = [x for x, s in n if same(f'{OTHER}/{x}', x, s)]
    got = inside(OTHER) + inside(DOWN)
    clean()
    return None if len(good) == 10 and len(got) == 10 else (len(good), got[:12], last())
