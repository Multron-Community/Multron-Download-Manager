from case_sets.kit import *
from case_sets.win import OTHER, again, bt_get, done, get, start_moving, tree
from window import by_id, call, refused, request, shown, together

def has(paths, files):
    want = sorted((n, s) for n, s in files)
    got = sorted((os.path.basename(p), os.path.getsize(p)) for p in paths)
    if got != want:
        return f'files {[g for g in got if g not in want][:4]} instead of {[w for w in want if w not in got][:4]}'
    return next((f'{p}: wrong content' for p in paths for n, s in files if n == os.path.basename(p) and sha(p) != srv.digest(sum(n.encode()), s)), None)

def loading(i, s=20):
    return wait(lambda: by_id(i)['downloaded'] > 200000, s, 0.05)

THREE = [('a.bin', 5 * MB), ('b.bin', 4 * MB), ('c.txt', 777)]

@case('a torrent moved and renamed at the same moment')
def win_btboth():
    i = bt_get('duo', THREE, 2 * MB)
    loading(i)
    for r in range(6):
        bad = [a['bad'] for a in together(('move_download', {'id': i, 'dir': [OTHER, DOWN + '/q'][r % 2]}), ('rename_download', {'id': i, 'name': f'r{r}'}), ('torrent_recheck', {'id': i}) if r == 3 else ('get_global_stats', {})) if 'bad' in a]
        if bad:
            return bad[0]
    done(i, 60)
    return has(tree(), THREE) or (None if all('/r5/' in p for p in tree()) else f'places: {tree()}')

@case('a torrent paused while it is moved stays paused')
def win_btpause():
    i = bt_get('duo', THREE, 2 * MB)
    loading(i)
    together(('move_download', {'id': i, 'dir': OTHER}), ('pause_download', {'id': i}))
    time.sleep(2)
    if by_id(i)['status'] != 'paused':
        return by_id(i)['status']
    before = by_id(i)['downloaded']
    time.sleep(2)
    if by_id(i)['downloaded'] != before:
        return 'it went on although it is paused'
    call('resume_download', id=i)
    return has(tree(), THREE) if done(i, 60) else by_id(i)['status']

@case('a torrent removed while it is moved')
def win_btremove():
    for r in range(4):
        i = bt_get(f'gone{r}', [(f'g{r}-{k}.bin', 3 * MB) for k in range(4)], 6 * MB)
        loading(i)
        together(('move_download', {'id': i, 'dir': OTHER}), ('remove_download', {'id': i, 'deleteFiles': True}))
        if not wait(lambda: not tree(), 15):
            return f'left: {tree()}'
        if by_id(i):
            return 'still in the list'

@case('a torrent killed while it is moved')
def win_btkill():
    files = [(f'k{k}.bin', 6 * MB) for k in range(6)]
    i = bt_get('kill', files)
    done(i, 60)
    for k, d in enumerate((OTHER, DOWN + '/x', OTHER, DOWN)):
        threading.Thread(target=start_moving, args=(i, d), daemon=True).start()
        time.sleep(0.02 + 0.03 * k)
        again()
        if not wait(lambda: by_id(i)['status'] == 'completed', 30):
            return f'round {k}: {by_id(i)["status"]} {by_id(i).get("error")}'
        trouble = wait(lambda: has(tree(), files) is None, 15) is None and has(tree(), files)
        if trouble:
            return f'round {k}: {trouble}'

@case('files of a torrent renamed while it downloads')
def win_btfiles():
    i = bt_get('names', THREE, 2 * MB)
    loading(i)
    for r in range(5):
        for k in range(3):
            call('torrent_rename_file', id=i, index=k, name=f'sub {r}/n{k}.bin')
    if not refused('torrent_rename_file', id=i, index=1, name='sub 4/n0.bin') or not refused('torrent_rename_file', id=i, index=99, name='x'):
        return 'an impossible name was taken'
    for name in ('../../out', '/etc/x', '..'):
        refused('torrent_rename_file', id=i, index=2, name=name)
    done(i, 60)
    sizes = sorted(os.path.getsize(p) for p in tree())
    away = [p for p in ('/etc/x', HOME + '/out', DOWN + '/../out') if os.path.exists(p)]
    return away or (None if sizes == [777, 4 * MB, 5 * MB] else f'files: {tree()}')

@case('more files chosen after the end')
def win_btmore():
    path = torrent('pick', THREE, piece=65536)
    i = request('', torrentFile=path, kind='torrent', onlyFiles=[2])
    done(i)
    if any(p.endswith('a.bin') for p in tree()):
        return f'files that were not chosen: {tree()}'
    call('torrent_set_files', id=i, files=[1, 2])
    if not wait(lambda: by_id(i)['status'] == 'completed' and any(os.path.getsize(p) == 4 * MB for p in tree()), 30):
        return f'{by_id(i)["status"]}, {tree()}'
    call('torrent_set_files', id=i, files=[0, 1, 2])
    if not wait(lambda: by_id(i)['status'] == 'completed' and has(tree(), THREE) is None, 30):
        return has(tree(), THREE)
    if not refused('torrent_set_files', id=i, files=[]):
        return 'no file at all was accepted'
    again()
    return has(tree(), THREE)

@case('damaged files are repaired by a check')
def win_btrepair():
    i = bt_get('fix', THREE)
    done(i)
    spot = [p for p in tree() if p.endswith('a.bin')][0]
    with open(spot, 'r+b') as f:
        f.seek(2 * MB)
        f.write(b'x' * 100)
    os.remove([p for p in tree() if p.endswith('c.txt')][0])
    call('torrent_recheck', id=i)
    return None if wait(lambda: by_id(i)['status'] == 'completed' and has(tree(), THREE) is None, 40) else f'{by_id(i)["status"]}: {has(tree(), THREE)}'

@case('paused during a check stays paused')
def win_btcheckpause():
    i = bt_get('chk', [('c1.bin', 90 * MB)])
    done(i, 90)
    together(('torrent_recheck', {'id': i}), ('pause_download', {'id': i}))
    time.sleep(6)
    if by_id(i)['status'] not in ('paused', 'completed'):
        return by_id(i)['status']
    call('resume_download', id=i)
    return has(tree(), [('c1.bin', 90 * MB)]) if done(i, 60) else by_id(i)['status']

@case('trackers added, changed and taken away')
def win_bttrackers():
    i = bt_get('tr', THREE, MB)
    call('torrent_add_trackers', id=i, trackers=['http://127.0.0.1:9/a', 'http://127.0.0.1:9/a', 'javascript:x', '', 'udp://127.0.0.1:9/b'])
    call('torrent_edit_tracker', id=i, old='http://127.0.0.1:9/a', new='http://127.0.0.1:9/c')
    call('torrent_edit_tracker', id=i, old='udp://127.0.0.1:9/b', new=None)
    if not refused('torrent_edit_tracker', id=i, old='', new='x'):
        return 'an empty address was taken'
    time.sleep(1.5 * PATIENCE)
    again()
    t = by_id(i)['torrent']['trackers']
    bad = [x for x in t if x.endswith('/a') or x.endswith('/b') or 'javascript' in x]
    return None if not bad and any(x.endswith('/c') for x in t) else f'{t}'

@case('a new torrent is made, saved and shared')
def win_btmake():
    os.makedirs(DOWN + '/mine/in')
    open(DOWN + '/mine/one.bin', 'wb').write(bits('one.bin', 3 * MB))
    open(DOWN + '/mine/in/ş 2.txt', 'w').write('two')
    open(DOWN + '/mine/empty', 'w').close()
    os.makedirs('/tmp/copies', exist_ok=True)
    call('create_torrent', source=DOWN + '/mine', trackers=[' http://127.0.0.1:8099/announce ', ''], pieceKib=64, saveTo='/tmp/copies/m.torrent', seed=True)
    look = call('torrent_inspect', source='', file='/tmp/copies/m.torrent')
    if look['name'] != 'mine' or len(look['files']) != 3 or look['total'] != 3 * MB + 3 or look['trackers'] != ['http://127.0.0.1:8099/announce']:
        return f'{look["name"]} {look["files"]} {look["trackers"]}'
    if not wait(lambda: shown() and shown()[0]['status'] == 'completed', 20):
        return f'not shared: {[(x["status"], x.get("error")) for x in shown()]}'
    for source, to in (('/none', '/tmp/copies/x'), ('', ''), (DOWN + '/mine', '/proc/x.torrent'), ('/proc/self', '/tmp/copies/y')):
        why = refused('create_torrent', source=source, trackers=[], pieceKib=None, saveTo=to, seed=False)
        if not why:
            return f'{source!r} to {to!r} was made'
    return None if len(tree(DOWN)) == 3 else f'files: {tree(DOWN)}'

@case('a torrent file is saved again and can be read')
def win_btexport():
    i = bt_get('exp', THREE)
    done(i)
    os.makedirs('/tmp/copies', exist_ok=True)
    call('torrent_export', id=i, dest='/tmp/copies/e.torrent')
    a, b = (call('torrent_inspect', source='', file=p) for p in ('/tmp/copies/e.torrent', '/tmp/exp.torrent'))
    if a['infoHash'] != b['infoHash']:
        return 'another torrent was saved'
    own = [os.path.join(r, f) for r, _, fs in os.walk(DATA) for f in fs if f.endswith('.torrent')]
    refused('torrent_export', id=i, dest=own[0])
    if not os.path.getsize(own[0]):
        return 'saving over the own copy emptied it'
    return None if refused('torrent_export', id=i, dest='/none/x') else 'saved into a folder that is not there'

@case('torrent files that are broken are explained')
def win_btbroken():
    whole = open(torrent('ok.bin', [('ok.bin', MB)]), 'rb').read()
    for k, data in enumerate((b'', b'd', b'le', b'<html>', whole[:-40], whole[: len(whole) // 2], b'd4:infod6:lengthi-5e4:name1:a12:piece lengthi0e6:pieces0:ee', b'd4:infod6:lengthi99999999999999999999999e4:name1:a12:piece lengthi1e6:pieces0:ee', b'l' * 200000, b'd4:info' * 40000, os.urandom(4000))):
        open('/tmp/bad.torrent', 'wb').write(data)
        if not refused('torrent_inspect', source='', file='/tmp/bad.torrent') and k != 7:
            return f'number {k} was read'
        if not refused('add_download', request={'url': '', 'kind': 'torrent', 'torrentFile': '/tmp/bad.torrent'}) and not wait(lambda: all(x['status'] == 'failed' for x in shown()), 10):
            return f'number {k}: {[x["status"] for x in shown()]}'
    for source in ('', 'magnet:', 'magnet:?xt=urn:btih:zz', 'http://127.0.0.1:9/x.torrent', 'file:///etc/passwd', '/tmp/ok.bin.torrent\0'):
        if not refused('torrent_inspect', source=source):
            return f'{source!r} was read'

@case('all torrent choices are kept after a kill')
def win_btchoices():
    i = bt_get('keep', THREE, MB // 2)
    loading(i)
    call('torrent_piece_order', id=i, sequential=True, firstLast=True)
    call('set_torrent_upload_limit', id=i, kib=77)
    call('torrent_file_priority', id=i, files=[1], rank=7)
    call('torrent_sharing', id=i, slots=3, superSeed=False, share={'ratio': 1.5, 'minutes': 9, 'inactiveMinutes': 0})
    call('torrent_sources', id=i, noDht=True, noPex=True, noLsd=False, webSeeds=[W + '/x'])
    call('torrent_force_start', id=i, on=True)
    was = {k: v for k, v in by_id(i)['torrent'].items() if k not in ('uploaded', 'files', 'peersSeen')}
    time.sleep(1.5 * PATIENCE)
    again()
    now = by_id(i)['torrent']
    lost = {k: (v, now.get(k)) for k, v in was.items() if now.get(k) != v and not isinstance(v, (int, float)) or k in ('uploadLimit', 'uploadSlots') and now.get(k) != v}
    return lost or None

@case('pressing pause and continue very fast')
def win_bttoggle():
    i = bt_get('tog', THREE, 2 * MB)
    loading(i)
    for r in range(25):
        together(('pause_download', {'id': i}), ('resume_download', {'id': i}), ('pause_download', {'id': i}))
    call('resume_download', id=i)
    return has(tree(), THREE) if done(i, 60) else f'{by_id(i)["status"]} {by_id(i)["phase"]}'

@case('the peers and the state can be looked at all the time')
def win_btdetails():
    i = bt_get('look', THREE, 2 * MB)
    loading(i)
    for r in range(60):
        a = together(*[('torrent_details', {'id': i})] * 4, ('torrent_add_peers', {'id': i, 'peers': ['127.0.0.1:9', 'x', '[::1]:9', '999.1.1.1:5']}))
        if r == 20:
            call('torrent_recheck', id=i)
        if r == 40:
            call('move_download', id=i, dir=OTHER)
        bad = [x['bad'] for x in a if 'bad' in x and 'metadata' not in x['bad'] and 'not' not in x['bad']]
        if bad:
            return bad[0]
    return has(tree(), THREE) if done(i, 60) else by_id(i)['status']

@case('the same torrent added twice at the same moment')
def win_bttwice():
    path = torrent('dup', THREE, piece=65536)
    answers = together(*[('add_download', {'request': {'url': '', 'kind': 'torrent', 'torrentFile': path}})] * 5)
    if len(shown()) != 1 or sum('ok' in a for a in answers) != 1:
        return f'{len(shown())} entries, {answers}'
    return has(tree(), THREE) if done(shown()[0]['id'], 60) else shown()[0]['status']

@case('a torrent removed and added again at once')
def win_btreturn():
    path = torrent('ret', THREE, piece=65536)
    i = request('', torrentFile=path, kind='torrent')
    for r in range(8):
        time.sleep(0.05 * r)
        call('remove_download', id=i, deleteFiles=True)
        i = request('', torrentFile=path, kind='torrent')
    return has(tree(), THREE) if done(i, 60) else f'{by_id(i)["status"]} {by_id(i).get("error")}'

@case('torrents and other downloads change places in the queue', maxConcurrent=1, torrentMaxActive=1)
def win_btqueue():
    a = [bt_get(f'q{k}', [(f'q{k}.bin', 2 * MB)], 4 * MB) for k in range(4)]
    b = [get(f'h{k}.bin', 2 * MB, MB) for k in range(4)]
    for k in range(3):
        for i in a + b:
            refused('move_in_queue', id=i, to=['top', 'up', 'down', 'bottom'][(k + len(i)) % 4])
        refused('set_download_priority', ids=[a[k], b[k]], priority=[-1, 1, 0][k])
    return None if wait(lambda: all_are(8, 'completed'), 90) else [(x['name'], x['status'], x.get('error')) for x in shown() if x['status'] != 'completed']
