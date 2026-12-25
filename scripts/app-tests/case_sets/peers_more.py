from case_sets.kit import *
import struct

def magnet(n, **k):
    torrent(n, [(n, k.pop('size', 9 * MB))], **k)
    return f'magnet:?xt=urn:btih:{torrent.hash.hex()}&dn={urllib.parse.quote(n)}&tr={urllib.parse.quote(k.get("announce", TRACKER), safe="")}'

def sizes():
    return sorted((os.path.getsize(os.path.join(r, f)) for r, _, fs in os.walk(DOWN) for f in fs))

def files():
    return sorted((f for _, _, fs in os.walk(DOWN) for f in fs))

@case('a magnet link')
def bt_magnet():
    cli('add', magnet('m.bin'))
    return None if bt() and right('m.bin', 9 * MB) else last()

@case('a magnet link with capital letters and a short code')
def bt_magnetforms():
    a = magnet('a.bin').replace(torrent.hash.hex(), torrent.hash.hex().upper())
    b = magnet('b.bin').replace(torrent.hash.hex(), base64.b32encode(torrent.hash).decode())
    cli('add', a)
    cli('add', b)
    return None if bt(2) and right('a.bin', 9 * MB) and right('b.bin', 9 * MB) else last()

@case('killed while a magnet link looks for its file list')
def bt_magnetkill():
    link = magnet('k.bin', rate=6 * MB, size=30 * MB)
    cli('add', link)
    for i in range(6):
        time.sleep(0.15 * i)
        kill()
        start()
        up()
        if len(items()) != 1:
            return i, len(items())
    return None if bt() and right('k.bin', 30 * MB) else last()

@case('a false file list from a peer is not taken')
def bt_badinfo():
    link = magnet('f.bin', mode='badinfo')
    cli('add', link)
    return None if bt(1, 90) and right('f.bin', 9 * MB) else last()

@case('a magnet link nobody answers can be removed')
def bt_nobody():
    cli('add', 'magnet:?xt=urn:btih:' + 'ab' * 20 + '&tr=' + urllib.parse.quote('http://127.0.0.1:1/announce', safe=''))
    time.sleep(3)
    alive_one = items()[0]['status'] == 'active'
    cli('pause', items()[0]['id'])
    cli('resume', items()[0]['id'])
    cli('remove', items()[0]['id'], '--delete-files')
    time.sleep(1)
    t = quit_app()
    return None if alive_one and t is not None and t < 8 else (alive_one, t)

@case('broken magnet links are refused')
def bt_badmagnets():
    for m in ('magnet:', 'magnet:?', 'magnet:?xt=urn:btih:zz', 'magnet:?dn=x', 'magnet:?xt=urn:btih:' + 'a' * 39, 'magnet:?xt=urn:sha1:' + 'a' * 40):
        c = cli('add', m)
        if c[0] == 0:
            time.sleep(1)
            if not items()[-1].get('error'):
                return m, last()

@case('two torrents with the same name and other content')
def bt_samename():
    a = torrent('same.bin', [('same.bin', 9 * MB)], save='/tmp/a.torrent')
    b = torrent('same.bin', [('other', 7 * MB)], paths=[['same.bin']], save='/tmp/b.torrent')
    cli('add', a)
    cli('add', b)
    good = bt(2, 90)
    got = sizes()
    return None if good and got == [7 * MB, 9 * MB] else (good, got, last())

@case('two torrents that want the very same file')
def bt_samefile():
    a = torrent('one.bin', [('one.bin', 9 * MB)], save='/tmp/a.torrent')
    b = torrent('one.bin', [('one.bin', 12 * MB)], save='/tmp/b.torrent', piece=128 * 1024)
    cli('add', a)
    time.sleep(1)
    cli('add', b)
    wait(lambda: all((x['status'] in ('completed', 'failed') for x in items())), 40)
    wrong = []
    for x, size in zip(items(), (9 * MB, 12 * MB)):
        places = [os.path.join(r, f) for r, _, fs in os.walk(DOWN) for f in fs if os.path.getsize(os.path.join(r, f)) == size]
        if x['status'] == 'completed' and not any((sha(p) == srv.digest(sum(b'one.bin'), size) for p in places)):
            wrong.append((x['name'], size, files()))
    return wrong

@case('the same torrent added twice')
def bt_twice():
    p = torrent('t.bin', [('t.bin', 9 * MB)])
    a, b = cli('add', p), cli('add', p)
    return None if a[0] == 0 and b[0] != 0 and bt() and len(items()) == 1 and right('t.bin', 9 * MB) else (a, b, last())

@case('a .torrent file from a web address')
def bt_link():
    b = open(torrent('w.bin', [('w.bin', 9 * MB)]), 'rb').read()
    Web.routes['t'] = lambda h: h.send(b, content_type='application/x-bittorrent')
    cli('add', W + '/t/w.torrent')
    good = wait(lambda: right('w.bin', 9 * MB), 40)
    return None if good is not None or (right('w.torrent', len(b), None) or find('w.torrent')) else last()

@case('empty files in a torrent')
def bt_empty():
    cli('add', torrent('holes', [('a', 0), ('b.bin', 3 * MB), ('c', 0), ('d.bin', 5), ('e', 0)]))
    return None if bt() and right('b.bin', 3 * MB) and right('d.bin', 5) and all((find(n) and os.path.getsize(find(n)) == 0 for n in 'ace')) else (last(), files())

@case('two groups of trackers, the first is dead')
def bt_tiers():
    cli('add', torrent('g.bin', [('g.bin', 9 * MB)], announce='http://127.0.0.1:1/announce', more={'announce-list': [['http://127.0.0.1:1/announce', 'udp://127.0.0.1:2/announce'], ['http://nothing.invalid/announce'], [TRACKER]]}))
    return None if bt(1, 60) and right('g.bin', 9 * MB) else last()

@case('a tracker that writes out every peer')
def bt_dictpeers():
    b = b'd8:intervali60e5:peersld2:ip9:127.0.0.14:porti7001eed2:ip7:bad one4:porti5eed2:ip9:127.0.0.14:porti99999eeee'
    Web.routes['announce-dict'] = lambda h: h.send(b, ranges=False)
    cli('add', torrent('d.bin', [('d.bin', 9 * MB)], announce=W + '/announce-dict'))
    return None if bt() and right('d.bin', 9 * MB) else last()

@case('a tracker behind a redirect')
def bt_trackerhop():
    Web.routes['announce-hop'] = lambda h: h.send(b'', 302, location=TRACKER + '?' + h.where.split('?', 1)[1])
    cli('add', torrent('h.bin', [('h.bin', 9 * MB)], announce=W + '/announce-hop'))
    return None if bt() and right('h.bin', 9 * MB) else last()

@case('pieces of an unusual size')
def bt_oddpiece():
    for i, piece in enumerate((100000, 16384, 49152, 1)):
        n = f'o{i}.bin'
        cli('add', torrent(n, [(n, 3 * MB if piece > 1 else 40)], piece=piece))
    good = wait(lambda: right('o0.bin', 3 * MB) and right('o1.bin', 3 * MB) and right('o2.bin', 3 * MB), 40)
    return None if good is not None and len(pids()) == 1 else (files(), last())

@case('thirty folders deep')
def bt_deep():
    deep = [f'd{i}' for i in range(30)] + ['end.bin']
    cli('add', torrent('deep', [('end.bin', MB), ('x' * 250, 100)], paths=[deep, ['y' * 200, 'x' * 250]]))
    return None if bt() and right('end.bin', MB) and right('x' * 250, 100) else (last(), files())

@case('names that differ only in capital letters')
def bt_capitals():
    cli('add', torrent('caps', [('Read.txt', 5000), ('READ.TXT', 6000), ('read.txt', 7000)]))
    sizes = lambda: sorted((os.path.getsize(os.path.join(r, f)) for r, _, fs in os.walk(DOWN) for f in fs))
    return None if bt() and sizes() == [5000, 6000, 7000] else (sizes(), files(), last())

@case('sixty torrents at once', torrentMaxActiveDownloads=0)
def bt_sixty():
    ps = [torrent(f's{i}.bin', [(f's{i}.bin', MB + i)]) for i in range(60)]
    cli('add', *ps, t=60)
    return None if bt(60, 90) and all((right(f's{i}.bin', MB + i) for i in range(60))) else (len(items()), last())

@case('two torrents at a time', torrentMaxActiveDownloads=2)
def bt_queue():
    for i in range(5):
        cli('add', torrent(f'q{i}.bin', [(f'q{i}.bin', 12 * MB)], rate=5 * MB))
    time.sleep(3)
    most, t = 0, time.time()
    while time.time() - t < 60 and not all((x['status'] == 'completed' for x in items())):
        most = max(most, sum((x['status'] == 'active' for x in items())))
        time.sleep(0.1)
    return None if most <= 2 and all((right(f'q{i}.bin', 12 * MB) for i in range(5))) else (most, last())

@case('a copy of finished torrents goes to another folder', torrentFinishedCopyDir='/tmp/copies')
def bt_finishcopy():
    p = torrent('fc.bin', [('fc.bin', MB)])
    cli('add', p)
    bt()
    t = wait(lambda: os.listdir('/tmp/copies'), 10)
    return None if t is not None and sha('/tmp/copies/' + os.listdir('/tmp/copies')[0]) == sha(p) else last()

@case('added .torrent files leave the watched folder', watchFolderEnabled=True, watchFolder='/tmp/watch', torrentDeleteWatched=True)
def bt_deletewatched():
    os.makedirs('/tmp/watch', exist_ok=True)
    torrent('dw.bin', [('dw.bin', MB)], save='/tmp/watch/dw.torrent')
    good = wait(lambda: right('dw.bin', MB), 40)
    t = wait(lambda: not [f for f in os.listdir('/tmp/watch') if f.endswith('.torrent')], 10)
    return None if good is not None and t is not None else (last(), os.listdir('/tmp/watch'))

@case('removing a torrent keeps files you put beside it')
def bt_removekeeps():
    cli('add', torrent('pack', [('a.bin', MB), ('b.bin', MB)]))
    bt()
    folder = os.path.dirname(find('a.bin'))
    open(folder + '/my notes.txt', 'w').write('mine')
    cli('remove', items()[0]['id'], '--delete-files')
    gone = wait(lambda: not find('a.bin') and not find('b.bin'), 10)
    return None if gone is not None and open(folder + '/my notes.txt').read() == 'mine' else files()

@case('removed from the list, but the files stay')
def bt_removeonly():
    cli('add', torrent('stay.bin', [('stay.bin', 3 * MB)]))
    bt()
    cli('remove', items()[0]['id'])
    time.sleep(1.5)
    quit_app()
    start()
    up()
    time.sleep(1)
    return None if not items() and right('stay.bin', 3 * MB) else (len(items()), files())

def leech(ih, piece, size, port=22155):
    c = socket.create_connection(('127.0.0.1', port), 5)
    c.settimeout(15)

    def rx(n):
        b = b''
        while len(b) < n:
            d = c.recv(n - len(b))
            if not d:
                raise EOFError
            b += d
        return b
    c.sendall(b'\x13BitTorrent protocol' + bytes(8) + ih + b'-LL0001-' + os.urandom(12))
    rx(68)
    c.sendall(b'\x00\x00\x00\x01\x02')
    out, asked = {}, False
    t = time.time()
    while time.time() - t < 15:
        k = int.from_bytes(rx(4), 'big')
        m = rx(k) if k else b'\xff'
        if m[0] == 1 and not asked:
            asked = True
            for b in range(0, piece, 16384):
                c.sendall(b'\x00\x00\x00\x0d\x06' + bytes(4) + b.to_bytes(4, 'big') + (16384).to_bytes(4, 'big'))
        if m[0] == 7:
            out[int.from_bytes(m[5:9], 'big')] = m[9:]
            if len(out) == piece // 16384:
                return b''.join((out[b] for b in sorted(out)))
    return b''

@case('others can fetch from this app')
def bt_upload():
    cli('add', torrent('up.bin', [('up.bin', 3 * MB)]))
    ih = torrent.hash
    if not bt():
        return last()
    got = leech(ih, 256 * 1024, 3 * MB)
    return None if got == bits('up.bin', 256 * 1024) else (len(got), last())

@case('nothing is given away after finishing when that is off', seedAfterComplete=False)
def bt_noseed():
    cli('add', torrent('ns.bin', [('ns.bin', 3 * MB)]))
    ih = torrent.hash
    if not bt():
        return last()
    time.sleep(2)
    try:
        got = leech(ih, 256 * 1024, 3 * MB)
    except (OSError, EOFError):
        got = b''
    return None if not got else f'{len(got)} bytes were given'

@case('peers that change their mind all the time')
def bt_flaps():
    cli('add', torrent('fl.bin', [('fl.bin', 20 * MB)], mode='flaps'))
    return None if bt(1, 70) and right('fl.bin', 20 * MB) else last()

@case('hostile visitors on the torrent port')
def bt_visitors():
    cli('add', torrent('v.bin', [('v.bin', 30 * MB)], rate=8 * MB))
    ih = torrent.hash
    time.sleep(1)
    hello = b'\x13BitTorrent protocol' + bytes(5) + b'\x10\x00\x05' + ih + b'-EV0001-' + os.urandom(12)
    junk = [struct.pack('>IB', 0x7fffffff, 7), struct.pack('>IB', 13, 6) + b'\xff' * 12, struct.pack('>IB', 9, 7) + bytes(8), struct.pack('>IB', 5, 4) + b'\xff\xff\xff\xff', struct.pack('>IBB', 3, 20, 0) + b'x', struct.pack('>IB', 400000, 5) + b'\xff' * 399999, struct.pack('>IBB', 60, 20, 0) + b'd1:md11:ut_metadatai-1ee13:metadata_sizei99999999999ee'.ljust(58), os.urandom(5000)]
    for j in junk * 3:
        try:
            c = socket.create_connection(('127.0.0.1', 22155), 3)
            c.sendall(hello + j)
            c.settimeout(0.2)
            try:
                c.recv(5000)
            except OSError:
                pass
            c.close()
        except OSError:
            pass
    return None if bt() and right('v.bin', 30 * MB) and len(pids()) == 1 else last()

@case('closed and opened five times in one torrent')
def bt_reopen():
    cli('add', torrent('ro.bin', [('ro.bin', 40 * MB)], rate=6 * MB))
    ih, had = torrent.hash, 0
    for _ in range(5):
        time.sleep(1.2)
        t = quit_app()
        if t is None or t > 8:
            return 'closing took', t
        start()
        up()
        now = wait(lambda: (items()[0].get('downloaded') or 0) >= had, 10)
        if now is None:
            return had, last()
        had = max(0, (items()[0].get('downloaded') or 0) - 2 * MB)
    return None if bt() and right('ro.bin', 40 * MB) else last()

@case('only encrypted peers, and there are none', torrentEncryption='require')
def bt_encrypt():
    cli('add', torrent('en.bin', [('en.bin', 3 * MB)]))
    time.sleep(8)
    x = items()[0]
    return None if not (x.get('downloaded') or 0) and x['status'] != 'completed' else last()

@case('added paused, started later', torrentStartPaused=True)
def bt_startpaused():
    cli('add', torrent('sp.bin', [('sp.bin', 3 * MB)]))
    time.sleep(3)
    still = not right('sp.bin', 3 * MB)
    cli('resume', items()[0]['id'])
    return None if still and bt() and right('sp.bin', 3 * MB) else (still, last())

@case('its content in one folder or in none')
def bt_layout():
    for i, (kind, where) in enumerate((('subfolder', 1), ('none', 0), ('original', 0))):
        quit_app()
        settings(torrentContentLayout=kind)
        start()
        up()
        n = f'ly{i}.bin'
        cli('add', torrent(n, [(n, MB)]))
        if wait(lambda: right(n, MB), 30) is None:
            return kind, last()

def waits(n, size=9 * MB, **k):
    cli('add', magnet(n, mode='late', size=size, **k))
    time.sleep(1.5)
    return items()[0]['id']

@case('a peer that hangs up the first time is asked again')
def bt_shy():
    cli('add', magnet('shy.bin', mode='shy'))
    return None if bt(1, 60) and right('shy.bin', 9 * MB) else last()

@case('paused while its file list is on the way')
def bt_waitpause():
    i = waits('wp.bin')
    cli('pause', i)
    time.sleep(9)
    x = items()[0]
    if x['status'] != 'paused' or right('wp.bin', 9 * MB):
        return last()
    cli('resume', i)
    return None if bt(1, 60) and right('wp.bin', 9 * MB) else last()

@case('paused and resumed while its file list is on the way')
def bt_waittoggle():
    i = waits('wt.bin')
    for _ in range(4):
        cli('pause', i)
        cli('resume', i)
    return None if bt(1, 60) and right('wt.bin', 9 * MB) and len(items()) == 1 else last()

@case('removed while its file list is on the way')
def bt_waitgone():
    i = waits('wg.bin')
    cli('remove', i)
    time.sleep(9)
    kill()
    start()
    up()
    time.sleep(3)
    return (items(), files()) if items() or files() else None

@case('removed and added again while its file list is on the way')
def bt_waitagain():
    link = magnet('wa.bin', mode='late')
    cli('add', link)
    time.sleep(1)
    cli('remove', items()[0]['id'])
    cli('add', link)
    return None if bt(1, 60) and right('wa.bin', 9 * MB) and len(items()) == 1 else last()

@case('closed properly while its file list is on the way')
def bt_waitclose():
    waits('wc.bin')
    if quit_app(10) is None:
        return 'it does not close'
    start()
    up()
    return None if bt(1, 60) and right('wc.bin', 9 * MB) else last()

@case('paused while it waits, then killed')
def bt_waitpausekill():
    i = waits('wk.bin')
    cli('pause', i)
    time.sleep(PATIENCE)
    kill()
    start()
    up()
    time.sleep(8)
    x = items()[0]
    if x['status'] != 'paused':
        return last()
    cli('resume', i)
    return None if bt(1, 60) and right('wk.bin', 9 * MB) else last()

@case('others go on while one magnet link waits after a restart')
def bt_waitothers():
    cli('add', 'magnet:?xt=urn:btih:' + 'cd' * 20 + '&tr=' + urllib.parse.quote('http://127.0.0.1:1/announce', safe=''))
    cli('add', torrent('ot.bin', [('ot.bin', 24 * MB)], rate=6 * MB))
    time.sleep(1)
    kill()
    start()
    up()
    return None if wait(lambda: right('ot.bin', 24 * MB), 40) is not None and len(items()) == 2 else last()

@case('killed at every moment of the first two seconds')
def bt_early():
    for i in range(10):
        n = f'ea{i}.bin'
        cli('add', torrent(n, [(n, 2 * MB)]) if i % 2 else magnet(n, size=2 * MB))
        time.sleep(0.05 * i)
        kill()
        start()
        up()
    good = bt(10, 90)
    wrong = [n for n in (f'ea{i}.bin' for i in range(10)) if not right(n, 2 * MB)]
    return None if good and not wrong and len(items()) == 10 else (wrong, len(items()), last())

@case('two torrents that share a folder but no file')
def bt_merge():
    for part in ('m1', 'm2'):
        cli('add', torrent('Show', [(f'{part}a.bin', 2 * MB), (f'{part}b.bin', MB)], save=f'/tmp/{part}.torrent'))
    good = bt(2) and {os.path.basename(os.path.dirname(find(f) or '')) for f in ('m1a.bin', 'm1b.bin', 'm2a.bin', 'm2b.bin')} == {'Show'}
    return None if good else (last(), files(), [find(f) for f in files()])

@case('the same content in a second torrent')
def bt_cross():
    for i in range(2):
        cli('add', torrent('cs.bin', [('cs.bin', 9 * MB)], info={'source': f's{i}'}, save=f'/tmp/cs{i}.torrent'))
        if not bt(i + 1):
            return last()
    return None if right('cs.bin', 9 * MB) and files() == ['cs.bin'] else (last(), files())

@case('one torrent of two that share a file is removed with its files')
def bt_crossgone():
    for i in range(2):
        cli('add', torrent('cg.bin', [('cg.bin', 4 * MB)], info={'source': f's{i}'}, save=f'/tmp/cg{i}.torrent'))
        bt(i + 1)
    cli('remove', '--delete-files', items()[0]['id'])
    time.sleep(2)
    return None if len(items()) == 1 and right('cg.bin', 4 * MB) else (last(), files())

@case('three torrents want the same name at once')
def bt_three():
    want = [3 * MB, 4 * MB, 5 * MB]
    for i, size in enumerate(want):
        cli('add', torrent('th.bin', [('th.bin', size)], save=f'/tmp/th{i}.torrent'))
    good = bt(3)
    got = sizes()
    time.sleep(2 * (PATIENCE - 1))
    kill()
    start()
    up()
    time.sleep(2)
    return None if good and got == want and bt(3) and len(files()) == 3 else (last(), got, files())

@case('a normal download already has this name')
def bt_samedownload():
    Web.routes['sd'] = lambda h: h.send(bits('sd.bin', 3 * MB))
    cli('add', W + '/sd/sd.bin')
    end()
    cli('add', torrent('sd.bin', [('sd.bin', 5 * MB)]))
    good = bt(2) and wait(lambda: sizes() == [3 * MB, 5 * MB], 20)
    return None if good else (last(), sizes(), files())

@case('the same names with a folder for unfinished torrents', torrentIncompleteDir='/tmp/unfinished')
def bt_samepark():
    for i, size in enumerate((3 * MB, 5 * MB)):
        cli('add', torrent('sp.bin', [('sp.bin', size)], rate=2 * MB, save=f'/tmp/sp{i}.torrent'))
    good = bt(2) and wait(lambda: sizes() == [3 * MB, 5 * MB], 20)
    return None if good else (last(), sizes(), files())

@case('killed in the moment finished files are moved', torrentIncompleteDir='/tmp/unfinished')
def bt_parkkill():
    for i in range(6):
        n = [(f'pk{i}-{k}.bin', 300000) for k in range(60)]
        cli('add', torrent(f'Pack{i}', n, save=f'/tmp/pk{i}.torrent'))
        wait(lambda: len(items()) > i and any((x['name'] == f'Pack{i}' and x['status'] == 'completed' for x in items())), 30, 0.02)
        time.sleep(0.03 * i)
        kill()
        start()
        up()
    done = wait(lambda: sum((f.startswith('pk') for f in files())) == 360, 40)
    wrong = [f'pk{i}-{k}.bin' for i in range(6) for k in range(60) if not right(f'pk{i}-{k}.bin', 300000)]
    left = sum((len(fs) for _, _, fs in os.walk('/tmp/unfinished')))
    return None if done is not None and not wrong and not left and len(items()) == 6 else (len(wrong), wrong[:2], left, last())

@case('the folder for finished torrents is missing when one is done', torrentIncompleteDir='/tmp/unfinished', torrentDir='/tmp/copies/deep/down')
def bt_parkgone():
    cli('add', torrent('pg.bin', [('pg.bin', 9 * MB)], rate=3 * MB))
    time.sleep(1)
    shutil.rmtree('/tmp/copies', ignore_errors=True)
    p = '/tmp/copies/deep/down/pg.bin'
    return None if wait(lambda: os.path.exists(p) and os.path.getsize(p) == 9 * MB, 40) is not None else (last(), os.path.exists('/tmp/unfinished/pg.bin'))

@case('killed while finished torrents leave the unfinished folder', torrentIncompleteDir='/tmp/unfinished')
def bt_parkcut():
    n = 8
    for i in range(n):
        cli('add', torrent(f'Park {i}', [(f'p{i}-{j}.bin', 300000) for j in range(40)]))
        moving = wait(lambda: os.path.isdir(f'{DOWN}/Torrents/Park {i}') and os.listdir(f'{DOWN}/Torrents/Park {i}'), 20, 0.0005)
        if moving is None:
            return 'never moved', i, last()
        kill()
        start()
        if up() is None:
            return 'it does not start', i
    done = bt(n, 90)
    count = lambda d: sum(len(fs) for _, _, fs in os.walk(d))
    wait(lambda: not count('/tmp/unfinished'), 20)
    here, parked = count(DOWN), count('/tmp/unfinished')
    good = all(right(f'p{i}-{j}.bin', 300000) for i in range(n) for j in range(40))
    return None if done and here == 40 * n and not parked and good else (done, here, parked, good, last())


@case('a paused torrent keeps its pieces when the app is killed')
def bt_pausekill():
    size = 60 * MB
    cli('add', torrent('pausekill.bin', [('pausekill.bin', size)], rate=4 * MB, piece=4 * MB))
    loaded = lambda: (items()[0].get('downloaded') or 0) // MB
    wait(lambda: loaded() >= 14, 30)
    cli('pause', items()[0]['id'])
    wait(lambda: items()[0]['status'] == 'paused', 10)
    time.sleep(1.5)
    had, sent = loaded(), S.uploaded
    kill()
    start()
    up()
    time.sleep(1)
    kept = loaded()
    cli('resume', items()[0]['id'])
    done = bt(1, 60)
    again = (S.uploaded - sent) // MB - (size // MB - had)
    return None if done and right('pausekill.bin', size) and kept >= had - 1 and again <= 5 else (had, kept, again, last())

@case('a slow torrent keeps the pieces of the last minute when the app is killed')
def bt_slowkill():
    size = 40 * MB
    cli('add', torrent('slowkill.bin', [('slowkill.bin', size)], rate=512 * 1024, piece=256 * 1024))
    loaded = lambda: (items()[0].get('downloaded') or 0) // MB
    time.sleep(22)
    had = loaded()
    kill()
    start()
    up()
    time.sleep(1)
    kept = loaded()
    return None if had >= 6 and kept >= had - 9 and kept > 0 else (had, kept, last())

@case('a torrent deleted while it loads and added again at once')
def bt_readd():
    cli('limit', '20M')
    file = torrent('again', [('a.bin', 30 * MB), ('b.bin', 9 * MB)])
    for k in range(5):
        cli('add', file)
        wait(lambda: (items()[0].get('downloaded') or 0) > MB, 30)
        time.sleep(0.2 * k)
        cli('remove', items()[0]['id'], '--delete-files')
    cli('limit', 'off')
    cli('add', file)
    done = bt(1, 60) and right('a.bin', 30 * MB) and right('b.bin', 9 * MB)
    tops = os.listdir(DOWN)
    return None if done and len(items()) == 1 and len(tops) == 1 else (last(), tops)
