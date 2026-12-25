from case_sets.kit import *

@case('a private torrent')
def bt_private():
    cli('add', torrent('p.bin', [('p.bin', 9 * MB)], info={'private': 1}))
    return None if bt() and right('p.bin', 9 * MB) else last()

@case('a torrent of one byte')
def bt_onebyte():
    cli('add', torrent('b.bin', [('b.bin', 1)]))
    return None if bt() and right('b.bin', 1) else last()

@case('a torrent with 3000 files')
def bt_manyfiles():
    fs = [(f'f{i}.dat', 1000 + i) for i in range(3000)]
    cli('add', torrent('lots', fs, piece=65536))
    if not bt(1, 90):
        return last()
    wrong = [n for n, z in R.sample(fs, 200) if not right(n, z)]
    return wrong[:4] or None

@case('file names that try to leave the folder')
def bt_escape():
    bad_paths = [['..', '..', 'esc1.bin'], ['/etc', 'esc2.bin'], ['a/../../esc3.bin'], ['..'], ['CON', 'esc4.bin'], ['good', 'esc5.bin']]
    cli('add', torrent('tricky', [(f'e{i}', 30000 + i) for i in range(6)], paths=bad_paths))
    end(1, 20)
    out = [p for p in ('/etc/esc2.bin', HOME + '/esc1.bin', HOME + '/esc3.bin', '/esc1.bin', DOWN + '/esc1.bin', DOWN + '/esc3.bin') if os.path.exists(p)]
    return out or (None if items() is not None else 'the app is gone')

@case('a torrent name with foreign letters')
def bt_names():
    cli('add', torrent('Şarkı 雪 😀', [('ä ö.bin', 3 * MB), ('ну.bin', 77)], save='/tmp/n.torrent'))
    return None if bt() and right('ä ö.bin', 3 * MB) and right('ну.bin', 77) else (last(), os.listdir(DOWN))

@case('pieces of 16 MB')
def bt_bigpieces():
    cli('add', torrent('big.bin', [('big.bin', 40 * MB + 5)], piece=16 * MB))
    return None if bt() and right('big.bin', 40 * MB + 5) else last()

@case('the tracker is away at first')
def bt_latetracker():
    up_now = []
    peers = b'd8:intervali5e5:peers6:' + bytes([127, 0, 0, 1]) + (7001).to_bytes(2, 'big') + b'e'
    Web.routes['announce-late'] = lambda h: h.send(peers, ranges=False) if up_now else h.send(b'', 503)
    cli('add', torrent('late.bin', [('late.bin', 9 * MB)], announce=W + '/announce-late'))
    time.sleep(6)
    up_now.append(1)
    cli('pause', items()[0]['id'])
    time.sleep(1)
    cli('resume', items()[0]['id'])
    return None if bt(1, 90) and right('late.bin', 9 * MB) else last()

@case('trackers that answer nonsense')
def bt_badtracker():
    k = iter(range(1 << 30))
    odd = [b'', b'<html>', b'd8:intervali-5e5:peers3:abce', b'd14:failure reason9:go away!!e', b'd5:peersi5ee', os.urandom(900), b'd8:intervali9999999999999999999e5:peers0:e', b'l' * 50000]
    Web.routes['announce-mad'] = lambda h: h.send(odd[next(k) % len(odd)], ranges=False)
    for i in range(8):
        cli('add', torrent(f'mad{i}.bin', [(f'mad{i}.bin', MB)], announce=f'{W}/announce-mad?{i}'))
    time.sleep(8)
    return None if len(items() or []) == 8 and len(pids()) == 1 else last()

@case('only a web source and no people')
def bt_websource():
    Web.routes['src'] = lambda h: h.send(bits('ws.bin', 20 * MB))
    cli('add', torrent('ws.bin', [('ws.bin', 20 * MB)], announce=None, seeds=False, web=W + '/src/ws.bin'))
    begun = time.time()
    done = bt(1, 140)
    if done and right('ws.bin', 20 * MB):
        return None
    p = find('ws.bin')
    return last(), f'done {done} after {int(time.time() - begun)} s', p, os.path.getsize(p) if p else None, right('ws.bin', 20 * MB)

@case('its own folder for torrents', torrentDir='/tmp/torrents here')
def bt_folder():
    cli('add', torrent('own.bin', [('own.bin', 3 * MB)]))
    p = '/tmp/torrents here/own.bin'
    return None if bt() and os.path.exists(p) and sha(p) == srv.digest(sum(b'own.bin'), 3 * MB) else (last(), os.path.exists(p))

@case('unfinished torrents in another folder', torrentIncompleteDir='/tmp/unfinished')
def bt_incomplete():
    cli('add', torrent('i.bin', [('i.bin', 30 * MB)], rate=10 * MB))
    seen = wait(lambda: any((f for _, _, f in os.walk('/tmp/unfinished'))), 10)
    good = bt() and wait(lambda: right('i.bin', 30 * MB), 15) is not None
    left = [f for _, _, fs in os.walk('/tmp/unfinished') for f in fs]
    return None if seen is not None and good and not left else (seen, last(), left)

@case('a copy of every .torrent file', torrentCopyDir='/tmp/copies')
def bt_copies():
    f = torrent('c.bin', [('c.bin', MB)])
    cli('add', f)
    bt()
    got = os.listdir('/tmp/copies') if os.path.isdir('/tmp/copies') else []
    return None if len(got) == 1 and sha('/tmp/copies/' + got[0]) == sha(f) else got

@case('torrents from a watched folder', watchFolderEnabled=True, watchFolder='/tmp/watch')
def bt_watch():
    os.makedirs('/tmp/watch', exist_ok=True)
    for i in range(3):
        torrent(f'w{i}.bin', [(f'w{i}.bin', MB)], save=f'/tmp/watch/w{i}.torrent')
    good = wait(lambda: all_are(3, 'completed'), 60)
    time.sleep(6)
    return None if good is not None and len(items()) == 3 and all((right(f'w{i}.bin', MB) for i in range(3))) else (len(items()), last())

@case('an ending for unfinished files', torrentPartExtension=True)
def bt_part():
    cli('add', torrent('e.bin', [('e.bin', 9 * MB)]))
    good = bt() and wait(lambda: right('e.bin', 9 * MB), 10) is not None
    return None if good and [f for _, _, fs in os.walk(DOWN) for f in fs] == ['e.bin'] else (last(), [f for _, _, fs in os.walk(DOWN) for f in fs])

@case('space is reserved first', torrentPreallocate=True)
def bt_reserve():
    cli('add', torrent('r.bin', [('r.bin', 30 * MB)], rate=8 * MB))
    t = wait(lambda: find('r.bin') and os.path.getsize(find('r.bin')) == 30 * MB, 3)
    return None if t is not None and bt() and right('r.bin', 30 * MB) else (t, last())

@case('a torrent speed limit', torrentDownloadLimit=2048)
def bt_limit():
    t = time.time()
    cli('add', torrent('l.bin', [('l.bin', 16 * MB)]))
    good = bt() and right('l.bin', 16 * MB)
    rate = 16 / (time.time() - t)
    return None if good and rate < 2.6 else (last(), f'{rate:.1f} MB/s')

@case('torrents are switched off', torrentEnabled=False)
def bt_off():
    c = cli('add', torrent('off.bin', [('off.bin', MB)]))
    time.sleep(3)
    return None if not find('off.bin') and (c[0] or not items() or items()[0].get('error')) else (c, last())

@case('files that are already there are only checked')
def bt_there():
    os.makedirs(DOWN + '/Torrents', exist_ok=True)
    f = torrent('there.bin', [('there.bin', 20 * MB)])
    for d in (DOWN, DOWN + '/Torrents'):
        open(d + '/there.bin', 'wb').write(bits('there.bin', 20 * MB))
    before = S.uploaded
    cli('add', f)
    return None if bt() and right('there.bin', 20 * MB) and S.uploaded - before < MB else (last(), (S.uploaded - before) // MB)

@case('half of the file is already there')
def bt_half():
    os.makedirs(DOWN + '/Torrents', exist_ok=True)
    f = torrent('half.bin', [('half.bin', 40 * MB)])
    b = bits('half.bin', 40 * MB)
    open(DOWN + '/Torrents/half.bin', 'wb').write(b[:20 * MB] + os.urandom(5 * MB) + b[25 * MB:30 * MB])
    before = S.uploaded
    cli('add', f)
    good = bt() and right('half.bin', 40 * MB)
    sent = (S.uploaded - before) // MB
    return None if good and 14 <= sent <= 18 else (last(), f'{sent} MB fetched, 15 were missing')

@case('twenty quick pauses of a torrent')
def bt_pauses():
    cli('add', torrent('tp.bin', [('tp.bin', 30 * MB)], rate=15 * MB))
    for _ in range(20):
        i = items()[0]['id']
        cli('pause', i)
        cli('resume', i)
    return None if bt() and right('tp.bin', 30 * MB) else last()

@case('forty broken .torrent files')
def bt_broken():
    good = open(torrent('g.bin', [('g.bin', MB)]), 'rb').read()
    for i in range(40):
        b = bytearray(good)
        for _ in range(R.randint(1, 40)):
            b[R.randrange(len(b))] = R.randrange(256)
        if i % 4 == 0:
            b = b[:R.randrange(len(b))]
        open(f'/tmp/b{i}.torrent', 'wb').write(b)
        cli('add', f'/tmp/b{i}.torrent')
    cli('add', '/tmp/g.bin.torrent')
    return None if len(pids()) == 1 and wait(lambda: right('g.bin', MB), 30) is not None else last()
