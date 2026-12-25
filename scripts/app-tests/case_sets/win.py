from case_sets.kit import *
import window
from window import Refused, by_id, call, one, refused, request, shown, together
OTHER = '/dev/shm/other'
DAY = 86400000

def slow(rate):
    def answer(h):
        n, size = h.where.split('?')[0].rsplit('/', 1)[1], int(h.where.split('/')[2])
        r = h.headers.get('range')
        a, e = 0, size - 1
        if r:
            x, _, y = r.split('=')[1].partition('-')
            a, e = int(x), min(int(y), size - 1) if y else size - 1
        h.send_response(206 if r else 200)
        h.send_header('content-type', 'application/octet-stream')
        h.send_header('content-length', str(e - a + 1))
        h.send_header('accept-ranges', 'bytes')
        h.send_header('etag', '"s"')
        r and h.send_header('content-range', f'bytes {a}-{e}/{size}')
        h.end_headers()
        while h.command != 'HEAD' and a <= e:
            k = min(32768, e - a + 1)
            h.wfile.write(srv.data(sum(n.encode()), a, k))
            a += k
            time.sleep(k / rate)
    return answer

def get(n, size=MB, rate=None, **more):
    Web.routes.setdefault('ok', lambda h: h.send(bits(h.where.split('?')[0].rsplit('/', 1)[1], int(h.where.split('/')[2]))))
    if rate:
        Web.routes[f's{rate}'] = slow(rate)
    return request(f'{W}/{f"s{rate}" if rate else "ok"}/{size}/{n}', **more)

def done(i, s=30):
    return wait(lambda: by_id(i)['status'] in ('completed', 'failed'), s) and by_id(i)['status'] == 'completed'

def moving(i, s=20):
    return wait(lambda: by_id(i)['downloaded'] > 100000, s, 0.05)

def different(p, n, size):
    have, bad = os.path.getsize(p), []
    with open(p, 'rb') as f:
        for at in range(0, size, 65536):
            want = srv.data(sum(n.encode()), at, min(65536, size - at))
            if f.read(65536) != want:
                bad.append(at)
    return f'wrong content, {have} of {size} bytes, {len(bad)} blocks differ from {bad[:1]} to {bad[-1:]}'

def good(i, n, size=MB):
    x = by_id(i)
    p = os.path.join(x['dir'], x['name'])
    if x['status'] != 'completed':
        return f'{x["name"]}: {x["status"]} {x.get("error")}'
    if not os.path.isfile(p) or sha(p) != srv.digest(sum(n.encode()), size):
        return f'{p}: {different(p, n, size) if os.path.isfile(p) else "missing"}'

def tree(*tops):
    return sorted(os.path.join(r, f) for top in tops or (DOWN, OTHER) for r, _, fs in os.walk(top) for f in fs)

def start_moving(i, d):
    try:
        refused('move_download', id=i, dir=d)
    except (RuntimeError, OSError):
        pass

def again(env=None):
    if window.running():
        window.on_disk()
    kill()
    return window.launch(env)

def bt_get(n, files, rate=0, **more):
    path = torrent(n, files, rate=rate, piece=64 * 1024)
    return request('', torrentFile=path, kind='torrent', **more)

@case('renamed while it downloads')
def win_rename():
    i = get('old.bin', 6 * MB, 2 * MB)
    moving(i)
    call('rename_download', id=i, name='new.bin')
    done(i)
    return good(i, 'old.bin', 6 * MB) or (None if [os.path.basename(p) for p in tree()] == ['new.bin'] else f'files: {tree()}')

@case('renamed thirty times while it downloads')
def win_renames():
    i = get('old.bin', 8 * MB, 2 * MB)
    moving(i)
    for k in range(30):
        call('rename_download', id=i, name=f'n{k}.bin')
    done(i, 60)
    return good(i, 'old.bin', 8 * MB) or (None if [os.path.basename(p) for p in tree()] == ['n29.bin'] else f'files: {tree()}')

@case('names that cannot be used')
def win_badnames():
    a, b = get('a.bin'), get('b.bin')
    done(a), done(b)
    for name in ('', '   ', '.', '..', '...', '. .'):
        if not refused('rename_download', id=a, name=name):
            return f'{name!r} was taken: {by_id(a)["name"]!r}'
    if not refused('rename_download', id=a, name='b.bin'):
        return 'the name of another file was taken'
    for name in ('../out.bin', '/etc/x.bin', 'x/y.bin', 'a\0b.bin', 'tab\t.bin', 'x' * 4000 + '.bin', '\u202egnp.exe', 'CON', 'a:b*c?.bin'):
        why = refused('rename_download', id=a, name=name)
        if why:
            return f'{name[:20]!r}: {why}'
        x = by_id(a)
        if '/' in x['name'] or good(a, 'a.bin') or len(tree()) != 2:
            return f'{name[:20]!r} became {x["name"][:60]!r}, files {tree()}'

@case('two files change names with each other')
def win_swap():
    a, b = get('a.bin'), get('b.bin')
    done(a), done(b)
    call('rename_download', id=a, name='c.bin')
    call('rename_download', id=b, name='a.bin')
    call('rename_download', id=a, name='b.bin')
    return good(a, 'a.bin') or good(b, 'b.bin') or (None if len(tree()) == 2 else f'files: {tree()}')

@case('renamed, then the app is killed at once')
def win_renamekill():
    i = get('a.bin')
    done(i)
    for k in range(4):
        call('rename_download', id=i, name=f'k{k}.bin')
        again()
        if by_id(i)['name'] != f'k{k}.bin' or good(i, 'a.bin'):
            return f'round {k}: {by_id(i)["name"]}, files {tree()}'

@case('moved while it downloads, also to another disk')
def win_move():
    i = get('m.bin', 8 * MB, 2 * MB)
    moving(i)
    for d in (DOWN + '/one', OTHER, DOWN + '/two/üç', OTHER + '/x', DOWN):
        call('move_download', id=i, dir=d)
    done(i, 40)
    return good(i, 'm.bin', 8 * MB) or (None if tree() == [DOWN + '/m.bin'] else f'files: {tree()}')

@case('moved and renamed at the same moment')
def win_both():
    ids = [get(f'b{k}.bin', 4 * MB, 2 * MB) for k in range(4)]
    [moving(i) for i in ids]
    for r in range(4):
        calls = [c for k, i in enumerate(ids) for c in (('move_download', {'id': i, 'dir': [OTHER, DOWN + '/q'][r % 2]}), ('rename_download', {'id': i, 'name': f'r{r}-{k}.bin'}))]
        bad = [a['bad'] for a in together(*calls) if 'bad' in a]
        if bad:
            return bad[0]
    [done(i) for i in ids]
    return next((w for k, i in enumerate(ids) if (w := good(i, f'b{k}.bin', 4 * MB))), None) or (None if len(tree()) == 4 else f'files: {tree()}')

@case('paused while it is moved stays paused')
def win_movepause():
    i = get('p.bin', 40 * MB, 2 * MB, threads=1)
    wait(lambda: by_id(i)['downloaded'] > 8 * MB, 30, 0.05)
    together(('move_download', {'id': i, 'dir': OTHER}), ('pause_download', {'id': i}))
    time.sleep(2)
    if by_id(i)['status'] != 'paused':
        return by_id(i)['status']
    call('resume_download', id=i)
    done(i, 60)
    return good(i, 'p.bin', 40 * MB) or (None if len(tree()) == 1 else f'files: {tree()}')

@case('continued while it is moved to another disk')
def win_moveresume():
    i = get('p.bin', 40 * MB, 8 * MB)
    wait(lambda: by_id(i)['downloaded'] > 12 * MB, 30, 0.05)
    call('pause_download', id=i)
    for d in (OTHER, DOWN + '/x', OTHER, DOWN):
        together(('move_download', {'id': i, 'dir': d}), ('resume_download', {'id': i}))
        time.sleep(0.3)
        together(('pause_download', {'id': i}))
    call('resume_download', id=i)
    done(i, 60)
    return good(i, 'p.bin', 40 * MB) or (None if len(tree()) == 1 else f'files: {tree()}')

@case('removed while it is moved to another disk')
def win_moveremove():
    for r in range(4):
        i = get(f'z{r}.bin', 30 * MB, 20 * MB)
        wait(lambda: by_id(i)['downloaded'] > 10 * MB, 30, 0.05)
        together(('move_download', {'id': i, 'dir': OTHER}), ('remove_download', {'id': i, 'deleteFiles': True}))
        if not wait(lambda: not tree(), 10):
            return f'left: {tree()}'
        if by_id(i):
            return 'still in the list'

@case('killed while it is moved to another disk')
def win_movekill():
    i = get('k.bin', 60 * MB)
    done(i)
    for k, d in enumerate((OTHER, DOWN, OTHER, DOWN + '/x', OTHER)):
        threading.Thread(target=start_moving, args=(i, d), daemon=True).start()
        time.sleep(0.01 + 0.02 * k)
        kill()
        window.launch()
        if not wait(lambda: good(i, 'k.bin', 60 * MB) is None and len(tree()) == 1, 15):
            return f'round {k}: {good(i, "k.bin", 60 * MB)}, files {tree()}'

@case('folders it cannot be moved to')
def win_badfolders():
    i = get('f.bin', 6 * MB, 2 * MB)
    moving(i)
    open(DOWN + '/file', 'w').write('x')
    for d in ('', 'relative/x', '/proc/x', DOWN + '/file', DOWN + '/file/x', '/dev/null', '/sys/x', 'x' * 5000):
        if not refused('move_download', id=i, dir=d):
            return f'{d[:30]!r} was taken'
    os.makedirs(DOWN + '/taken')
    open(DOWN + '/taken/f.bin', 'w').write('mine')
    if not refused('move_download', id=i, dir=DOWN + '/taken'):
        return 'moved over my file'
    done(i)
    if open(DOWN + '/taken/f.bin').read() != 'mine':
        return 'my file was replaced'
    return good(i, 'f.bin', 6 * MB)

@case('the order of the queue is followed', maxConcurrent=1)
def win_queue():
    first = get('first.bin', 15 * MB, 3 * MB, threads=1)
    ids = {n: get(f'{n}.bin', 11 * MB) for n in 'abcdef'}
    call('move_in_queue', id=ids['f'], to='top')
    call('move_in_queue', id=ids['a'], to='bottom')
    call('move_in_queue', id=ids['e'], to='up')
    call('move_in_queue', id=ids['b'], to='down')
    call('set_download_priority', ids=[ids['d']], priority=1)
    if not refused('move_in_queue', id=first, to='top') or not refused('move_in_queue', id=ids['c'], to='sideways'):
        return 'an impossible move was accepted'
    want = [x['name'][0] for x in sorted((x for x in shown() if x.get('queuePos')), key=lambda x: x['queuePos'])]
    all(done(i) for i in ids.values())
    ended = [x['name'][0] for x in sorted(shown(), key=lambda x: x['completedAt'] or 0) if x['id'] in ids.values()]
    return None if ended == want and want[0] == 'd' else f'wanted {want}, finished {ended}'

@case('started now although the limit is reached', maxConcurrent=1)
def win_now():
    a, b = get('a.bin', 40 * MB, MB), get('b.bin', 12 * MB, 2 * MB)
    call('start_download_now', id=b)
    if not wait(lambda: by_id(b)['downloaded'] > 0 and by_id(a)['status'] == 'active', 10):
        return f'{by_id(a)["status"]}, {by_id(b)["status"]}'
    return None if done(b) and by_id(a)['status'] == 'active' else f'{by_id(a)["status"]}, {by_id(b)["status"]}'

@case('starts at the chosen time, also after a kill')
def win_later():
    ids = [get(f't{k}.bin', 1000, startPaused=True) for k in range(4)]
    now = int(time.time() * 1000)
    if not refused('set_start_time', ids=ids[:1], at=now - 5000):
        return 'a time in the past was taken'
    call('set_start_time', ids=ids[:2], at=now + 5000 + 1500 * PATIENCE)
    call('set_start_time', ids=ids[2:3], at=now + DAY)
    time.sleep(PATIENCE)
    again()
    if any(by_id(i)['status'] != 'paused' for i in ids):
        return 'started too early'
    if not all(done(i, 30) for i in ids[:2]):
        return f'did not start: {[by_id(i)["status"] for i in ids]}'
    return None if [by_id(i)['status'] for i in ids[2:]] == ['paused', 'paused'] else 'the others started too'

@case('the chosen time passes while the app is closed')
def win_missed():
    i = get('t.bin', 1000, startPaused=True)
    call('set_start_time', ids=[i], at=int(time.time() * 1000) + 3000)
    time.sleep(1)
    quit_app()
    time.sleep(4)
    window.launch()
    return None if done(i, 30) else by_id(i)['status']

@case('a server that is away does not hold up the queue', maxConcurrent=1)
def win_away():
    i = request('http://127.0.0.1:9/big.bin', filename='big.bin')
    if not wait(lambda: by_id(i).get('phase') == 'waiting for network', 20):
        return f'{by_id(i)["status"]} {by_id(i).get("phase")}'
    ids = [get(f'w{k}.bin', 12 * MB) for k in range(2)]
    if not wait(lambda: all(by_id(j)['status'] == 'completed' for j in ids), 100):
        return f'{[(x["name"], x["status"], x.get("phase")) for x in shown()]}'
    return None if by_id(i)['status'] in ('queued', 'active') else by_id(i)['status']

@case('its own speed limit is kept')
def win_limit():
    i = get('l.bin', 4 * MB, speedLimit=512)
    t = time.time()
    done(i, 40)
    took = time.time() - t
    if took < 5:
        return f'took only {took:.1f} s'
    j = get('m.bin', 30 * MB, speedLimit=300)
    moving(j)
    call('set_speed_limit', id=j, kib=0)
    return good(i, 'l.bin', 4 * MB) or (None if done(j, 20) else 'the lifted limit still holds')

@case('a check sum given afterwards')
def win_hash():
    i = get('h.bin')
    done(i)
    digest = srv.digest(sum(b'h.bin'), MB)
    call('set_expected_hash', id=i, hash='0' * 64)
    if not wait(lambda: by_id(i)['hashState'] == 'mismatch', 10):
        return f'a wrong sum: {by_id(i)["hashState"]}'
    call('set_expected_hash', id=i, hash=digest.upper())
    if not wait(lambda: by_id(i)['hashState'] == 'ok', 10):
        return f'the right sum: {by_id(i)["hashState"]}'
    if not refused('set_expected_hash', id=i, hash='zz'):
        return 'nonsense was taken as a check sum'
    return good(i, 'h.bin')

@case('a second address given after the failure', retries=0, autoRetryMax=0)
def win_mirror():
    Web.routes['gone'] = lambda h: h.send(b'', 404)
    i = request(f'{W}/gone/mm.bin', filename='mm.bin')
    if not wait(lambda: by_id(i)['status'] == 'failed', 20):
        return f'{by_id(i)["status"]} {by_id(i).get("phase")}'
    get('other.bin', 1000)
    call('set_download_mirrors', id=i, mirrors=[f'{W}/ok/{MB}/mm.bin', 'file:///etc/passwd', 'x', f'{W}/ok/{MB}/mm.bin'])
    if by_id(i)['mirrors'] != [f'{W}/ok/{MB}/mm.bin']:
        return f'addresses: {by_id(i)["mirrors"]}'
    call('resume_download', id=i)
    done(i)
    return good(i, 'mm.bin')

@case('tags, notes and category are there after a kill')
def win_meta():
    i = get('n.bin')
    done(i)
    note = 'satır 1\nsatır 2 "\'\\ 😀 \u202e ' + 'z' * 6000
    call('set_download_meta', id=i, tags=['ş', '  ', 'a,b', 'ş', '😀'], note=note)
    call('set_download_category', ids=[i], category='video')
    time.sleep(1.5 * PATIENCE)
    again()
    x = by_id(i)
    return None if x['note'][:20] == note[:20] and 'ş' in x['tags'] and '' not in x['tags'] and x['categoryOverride'] == 'video' else f'{x["tags"]} {x["note"][:40]!r} {x.get("categoryOverride")}'

@case('finished ones are cleared and the files stay')
def win_clear():
    ids = [get(f'c{k}.bin', 5000) for k in range(60)]
    wait(lambda: sum(x['status'] == 'completed' for x in shown()) == 60, 60)
    keep = get('keep.bin', 20 * MB, MB)
    call('clear_finished')
    time.sleep(PATIENCE)
    again()
    left = [x['id'] for x in shown()]
    return None if left == [keep] and len([p for p in tree() if '/c' in p]) == 60 else f'{len(left)} entries, {len(tree())} files'

@case('put into the trash and not lost')
def win_trash():
    i = get('t.bin')
    done(i)
    call('remove_download', id=i, deleteFiles=True, recycle=True)
    bin_ = HOME + '/.local/share/Trash/files'
    if not wait(lambda: not tree(DOWN), 10):
        return 'still in the folder'
    found = [p for p in tree(bin_) if 't.bin' in p] if os.path.isdir(bin_) else []
    return None if found and sha(found[0]) == srv.digest(sum(b't.bin'), MB) else f'not in the trash: {tree(bin_)[:5]}'

@case('three hundred removed at the same moment')
def win_removemany():
    ids = [get(f'r{k}.bin', 3000) for k in range(150)]
    wait(lambda: sum(x['status'] == 'completed' for x in shown()) == 150, 90)
    half = len(ids) // 2
    answers = together(('remove_downloads', {'ids': ids[:half + 20], 'deleteFiles': True}), ('remove_downloads', {'ids': ids[half - 20:], 'deleteFiles': True}), ('clear_finished', {}), ('pause_all', {}), ('resume_all', {}))
    if shown():
        return f'{len(shown())} are still there, {answers}'
    left = wait(lambda: len(tree()) == 0, 10)
    return None if left or len(tree()) <= 150 else f'files: {len(tree())}'

@case('a backup brings the list and the settings back')
def win_backup():
    a, b = get('a.bin'), get('b.bin', 9 * MB, MB)
    done(a)
    call('save_settings_changes', base={'threads': 0}, next={'threads': 5, 'remotePassword': 'geheim-123'})
    os.makedirs('/tmp/copies', exist_ok=True)
    call('backup_export', path='/tmp/copies/b.json', secrets=False)
    text = open('/tmp/copies/b.json').read()
    if 'geheim-123' in text:
        return 'the password is in the backup'
    if os.stat('/tmp/copies/b.json').st_mode & 0o077:
        return 'others can read the backup'
    call('remove_downloads', ids=[a, b], deleteFiles=False)
    call('save_settings_changes', base={'threads': 5}, next={'threads': 9})
    n, now = call('backup_import', path='/tmp/copies/b.json')
    if n != 2 or now['threads'] != 5 or now['remotePassword'] != 'geheim-123':
        return f'{n} entries, {now["threads"]} connections, password kept: {now["remotePassword"] == "geheim-123"}'
    if call('backup_import', path='/tmp/copies/b.json')[0] != 0:
        return 'the second import added them again'
    call('resume_download', id=b)
    done(b)
    return good(a, 'a.bin') or good(b, 'b.bin', 9 * MB)

@case('broken backups change nothing')
def win_badbackup():
    i = get('a.bin')
    done(i)
    before = call('get_settings')
    os.makedirs('/tmp/copies', exist_ok=True)
    good_one = {'app': 'multron-download-manager', 'version': '9', 'created': 1, 'settings': {}, 'downloads': [], 'history': []}
    for k, text in enumerate(('', '{', '[]', 'null', '{"app":"other"}', '{"app":"multron-download-manager","downloads":5}', json.dumps({**good_one, 'downloads': [{'id': 'x'}]}), '\0' * 5000, '[' * 100000)):
        open('/tmp/copies/x.json', 'w').write(text)
        if not refused('backup_import', path='/tmp/copies/x.json'):
            return f'number {k} was taken'
    for path in ('', '/none/x.json', '/tmp', '/dev/null'):
        if not refused('backup_import', path=path):
            return f'{path!r} was taken'
    if call('get_settings') != before or len(shown()) != 1:
        return 'something changed'
    open('/tmp/copies/x.json', 'w').write(json.dumps({**good_one, 'settings': {'threads': 'many', 'language': 7}}))
    refused('backup_import', path='/tmp/copies/x.json')
    return None if call('get_settings')['threads'] == before['threads'] else 'nonsense settings were taken'

@case('forty settings changed at the same moment')
def win_settings():
    keys = ['threads', 'maxConcurrent', 'retries', 'awayMinutes', 'lockMinutes', 'historyKeepDays', 'autoRetryMinutes', 'autoRetryMax', 'autoClearDays', 'cloudHistoryDays']
    for r in range(4):
        want = {k: 3 + r + n % 5 for n, k in enumerate(keys)}
        now = call('get_settings')
        bad = [a['bad'] for a in together(*[('save_settings_changes', {'base': {k: now[k]}, 'next': {k: v}}) for k, v in want.items()]) if 'bad' in a]
        got = call('get_settings')
        lost = {k: (v, got[k]) for k, v in want.items() if got[k] != v}
        if bad or lost:
            return f'round {r}: {bad[:1]} {lost}'
    again()
    got = call('get_settings')
    return None if all(got[k] == v for k, v in want.items()) else 'lost after the kill'

@case('all settings back to the start while downloads run')
def win_reset():
    ids = [get(f'q{k}.bin', 4 * MB, MB) for k in range(3)]
    done_one = get('done.bin')
    done(done_one)
    call('save_settings_changes', base={'threads': 1}, next={'threads': 7})
    call('reset_settings')
    if call('get_settings')['threads'] == 7 or len(shown()) != 4:
        return f'{call("get_settings")["threads"]} connections, {len(shown())} entries'
    [done(i, 40) for i in ids]
    return next((w for k, i in enumerate(ids) if (w := good(i, f'q{k}.bin', 4 * MB))), None)

@case('removed traces are gone from the disk')
def win_traces():
    i = get('geheimwort.bin')
    done(i)
    wait(lambda: traces('geheimwort'), 10)
    call('clear_traces', what=['history', 'finished', 'cookies', 'scans', 'nonsense'])
    if call('download_history') or shown():
        return f'{len(call("download_history"))} in the history, {len(shown())} in the list'
    return None if wait(lambda: not traces('geheimwort'), 10) else f'still in {traces("geheimwort")}'

@case('the app lock asks for the right password')
def win_lock():
    if call('app_lock_set'):
        return 'a lock is set at the start'
    call('app_lock_change', current='', password='Gizli-şifre 1')
    if not call('app_lock_set') or call('app_lock_check', password='x') or not call('app_lock_check', password='Gizli-şifre 1'):
        return 'the lock does not know its password'
    if not refused('app_lock_change', current='wrong', password='y'):
        return 'changed without the old password'
    if traces('Gizli-'):
        return f'the password is readable in {traces("Gizli-")}'
    again()
    if not call('app_lock_set') or call('app_lock_check', password=''):
        return 'the lock is gone after a kill'
    call('app_lock_change', current='Gizli-şifre 1', password='')
    return 'the lock stays' if call('app_lock_set') else None

@case('one line and the whole history are forgotten')
def win_history():
    ids = [get(f'h{k}.bin', 2000) for k in range(5)]
    [done(i) for i in ids]
    wait(lambda: len(call('download_history')) == 5, 10)
    first = call('download_history')[0]
    time.sleep(PATIENCE)
    call('download_history_remove', id=first['id'])
    again()
    if len(call('download_history')) != 4:
        return f'{len(call("download_history"))} lines after one was removed'
    call('download_history_clear')
    again()
    return f'{len(call("download_history"))} lines came back' if call('download_history') else None

@case('a link that is already there is noticed', historyWarn=True)
def win_twice():
    i = get('d.bin')
    done(i)
    url = by_id(i)['url']
    for u in (url, url + '#x', url.replace('127.0.0.1', '127.0.0.1')):
        if (call('find_duplicate', request={'url': u}) or {}).get('id') != i:
            return f'not noticed: {u[-20:]}'
    call('remove_download', id=i, deleteFiles=False)
    found = call('find_duplicate', request={'url': url})
    if not found or not found['previous']:
        return f'the history does not know it: {found}'
    return None if call('find_duplicate', request={'url': url + 'x'}) is None else 'another link counts as the same'

@case('unpacked from the menu, twice and with a password', autoExtract=False)
def win_unpack():
    Web.routes['zip'] = lambda h: h.send(archive([('in/a.txt', b'one'), ('b.txt', b'two')]))
    i = request(f'{W}/zip/p.zip')
    done(i)
    for _ in range(2):
        call('extract_download', id=i)
        if not wait(lambda: by_id(i)['extractState'] == 'done', 15):
            return f'state {by_id(i)["extractState"]}'
    texts = [open(p).read() for p in tree() if p.endswith('.txt')]
    if sorted(set(texts)) != ['one', 'two']:
        return f'files: {tree()}'
    call('remove_download', id=i, deleteFiles=False)
    return None if refused('extract_download', id=i) else 'a removed download was unpacked'

@case('the window speaks every language')
def win_languages():
    codes = [x['code'] for x in call('language_list')]
    english = call('language_strings', code='en')
    if len(codes) < 37:
        return f'only {len(codes)} languages'
    for c in codes:
        words = call('language_strings', code=c)
        if len(words) < len(english) * 0.95 and c != 'en':
            return f'{c}: {len(words)} of {len(english)} texts'
    for c in ('../../etc/passwd', '', 'xx', 'A' * 9000):
        refused('language_strings', code=c)

@case('addresses that must not be opened')
def win_openurl():
    for u in ('javascript:alert(1)', 'file:///etc/passwd', 'data:text/html,x', '', 'x', '/bin/sh', 'http://', 'ftp:x', '-h', 'vbscript:x'):
        if not refused('open_url', url=u):
            return f'{u} was opened'
    for p in ('', '/none', '-h', 'x' * 5000, '\0'):
        if not refused('open_path', path=p):
            return f'the path {p[:10]!r} was opened'

@case('everything is stopped and goes on after a kill', maxConcurrent=3)
def win_stopall():
    ids = [get(f's{k}.bin', 2 * MB, MB) for k in range(8)]
    ids.append(bt_get('st.bin', [('st.bin', 6 * MB)], rate=MB))
    wait(lambda: by_id(ids[-1])['downloaded'] > 0, 20)
    call('stop_all')
    states = {x['status'] for x in shown()}
    if states - {'paused', 'completed'}:
        return f'after stopping: {states}'
    time.sleep(1.5 * PATIENCE)
    again()
    if {x['status'] for x in shown()} - {'paused', 'completed'}:
        return f'after the kill: {[x["status"] for x in shown()]}'
    call('resume_all')
    return None if wait(lambda: all_are(9, 'completed'), 60) else f'{[x["status"] for x in shown()]}'
