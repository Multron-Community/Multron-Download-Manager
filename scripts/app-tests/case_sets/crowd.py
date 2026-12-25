from case_sets.peers_more import *

def reply(peers, interval=60, **more):
    packed = b''.join((bytes(map(int, h.split('.'))) + p.to_bytes(2, 'big') for h, p in peers))
    return ben({'interval': interval, 'peers': packed, **more})

def tracker(key, peers, interval=60, **more):
    key = 'announce-' + key
    Web.routes[key] = lambda h: h.send(reply(peers() if callable(peers) else peers, interval, **more), ranges=False)
    return f'{W}/{key}'

@case('files that only fill the gaps are not wanted')
def pack_padding():
    n = [('a.bin', 300000), ('.pad-1', 224288), ('b.bin', 300000)]
    f = torrent('Padded', n, paths=[['a.bin'], ['.pad', '224288'], ['b.bin']])
    cli('add', f)
    return None if bt() and right('a.bin', 300000) and right('b.bin', 300000) else (last(), files())

@case('a link inside a torrent cannot lead outside')
def pack_symlink():
    n = [('ok.bin', 200000)]
    size = 200000
    piece = 256 * 1024
    body = bits('ok.bin', size)
    about = {'name': 'Linked', 'piece length': piece, 'pieces': hashlib.sha1(body).digest(), 'files': [{'path': ['ok.bin'], 'length': size}, {'path': ['door'], 'length': 0, 'attr': 'l', 'symlink path': ['..', '..', '..', 'etc']}, {'path': ['door', 'x'], 'length': 0}]}
    ih = hashlib.sha1(ben(about)).digest()
    S.add(ih, n, piece, 'ok', 0, ben(about))
    open('/tmp/Linked.torrent', 'wb').write(ben({'info': about, 'announce': TRACKER}))
    cli('add', '/tmp/Linked.torrent')
    bt(1, 20)
    links = [os.path.join(r, x) for r, ds, fs in os.walk(DOWN) for x in ds + fs if os.path.islink(os.path.join(r, x))]
    return None if not links and not os.path.exists('/etc/x') and up(5) is not None else links

@case('the same path twice in one torrent')
def pack_samepath():
    n = [('one.bin', 300000), ('two.bin', 400000)]
    cli('add', torrent('Doubled', n, paths=[['x.bin'], ['x.bin']]))
    got = bt(1, 30)
    told = items()[0]['status'] == 'failed' and 'duplicate' in (items()[0].get('error') or '') and items()[0]['name'].startswith('Doubled')
    return None if (got and sizes() == [300000, 400000]) or told else (last(), files(), sizes())

@case('a file and a folder with one name in one torrent')
def pack_fileisfolder():
    n = [('one.bin', 300000), ('two.bin', 400000)]
    cli('add', torrent('Mixed', n, paths=[['x'], ['x', 'y.bin']]))
    got = bt(1, 30)
    return None if (got and sizes() == [300000, 400000]) or (items() and items()[-1].get('error')) or not items() else (last(), files(), sizes())

@case('ten thousand addresses, two of them real')
def pack_manypeers():
    far = [(f'127.{R.randrange(1, 200)}.{R.randrange(256)}.{R.randrange(1, 255)}', 7300 + i % 900) for i in range(9998)]
    where = far[:6000] + [('127.0.0.1', 7001)] + far[6000:]
    cli('add', torrent('crowd.bin', [('crowd.bin', 20 * MB)], announce=tracker('tmany', where)))
    before = memory()
    return None if bt(1, 90) and right('crowd.bin', 20 * MB) and memory() < before + 250 else (last(), before, memory())

@case('a tracker that names this app itself')
def pack_self():
    mine = lambda: [('127.0.0.1', p) for p in ports()] + [('127.0.0.1', 7001)]
    cli('add', torrent('self.bin', [('self.bin', 10 * MB)], announce=tracker('tself', mine, 5)))
    return None if bt(1, 60) and right('self.bin', 10 * MB) else last()

def ports():
    out = []
    for line in open('/proc/net/tcp').read().splitlines()[1:]:
        x = line.split()
        if x[3] == '0A':
            p = int(x[1].split(':')[1], 16)
            if p not in (7001, 7002, 8097, 8098, 8099):
                out.append(p)
    return out

@case('a tracker that wants to be asked all the time is not flooded')
def pack_hurry():
    cli('add', torrent('hurry.bin', [('hurry.bin', 3 * MB)], seeds=False, announce=tracker('thurry', [], 0)))
    time.sleep(12)
    n = sum((x[1].startswith('/announce-thurry') for x in Web.seen))
    return None if 1 <= n <= 30 else f'{n} questions in 12 s'

@case('two hundred trackers in one torrent')
def pack_trackers():
    many = [[f'{W}/dead{i}/announce'] for i in range(120)] + [[f'udp://127.0.0.1:{20000 + i}/announce'] for i in range(79)] + [[TRACKER]]
    cli('add', torrent('tr.bin', [('tr.bin', 6 * MB)], announce=many[0][0], more={'announce-list': many}))
    return None if bt(1, 60) and right('tr.bin', 6 * MB) else last()

@case('a web source with wrong data beside good people')
def pack_badweb():
    Web.routes['bad'] = lambda h: h.send(bits('else.bin', 20 * MB))
    cli('add', torrent('bw.bin', [('bw.bin', 20 * MB)], web=W + '/bad/bw.bin', rate=6 * MB))
    return None if bt(1, 90) and right('bw.bin', 20 * MB) else last()

@case('only a web source with wrong data never ends as done')
def pack_onlybadweb():
    Web.routes['bad'] = lambda h: h.send(bits('else.bin', 5 * MB))
    cli('add', torrent('ob.bin', [('ob.bin', 5 * MB)], web=W + '/bad/ob.bin', announce=None, seeds=False))
    time.sleep(15)
    asked = sum((x[1].startswith('/bad') for x in Web.seen))
    return None if items()[0]['status'] != 'completed' and 0 < asked < 400 else (last(), asked)

@case('a web source for a folder of files')
def pack_webfolder():
    n = [(f'w{i} ü&#.bin', 700000 + i) for i in range(12)]
    Web.routes['src'] = lambda h: h.send(bits(urllib.parse.unquote(h.where.rsplit('/', 1)[1]), dict(n)[urllib.parse.unquote(h.where.rsplit('/', 1)[1])]))
    cli('add', torrent('Web Pack', n, announce=None, seeds=False, web=W + '/src/'))
    return None if bt(1, 150) and all((right(x, s) for x, s in n)) else (last(), [x[1] for x in Web.seen][:3])

@case('a finished torrent is not fetched again after three starts')
def pack_again():
    n = [(f'fa{i}.bin', 2 * MB) for i in range(8)]
    cli('add', torrent('Again', n))
    if not bt():
        return last()
    S.sent = 0
    for _ in range(3):
        quit_app()
        start()
        up()
        time.sleep(2)
    return None if items()[0]['status'] == 'completed' and all((right(x, s) for x, s in n)) else last()

@case('files change on the disk before the next start')
def pack_changed():
    n = [(f'ch{i}.bin', 2 * MB) for i in range(4)]
    cli('add', torrent('Changed', n, rate=3 * MB))
    time.sleep(1.5)
    quit_app()
    for r, _, fs in os.walk(DOWN):
        for f in fs:
            with open(os.path.join(r, f), 'r+b') as h:
                h.seek(100)
                h.write(b'damaged')
    start()
    up()
    good = wait(lambda: all((right(x, s) for x, s in n)), 60) is not None
    return None if good else (last(), [x for x, s in n if not right(x, s)])

@case('forty torrents, all paused and all resumed ten times', torrentMaxActiveDownloads=0)
def pack_waves():
    for i in range(40):
        cli('add', torrent(f'wv{i}.bin', [(f'wv{i}.bin', 2 * MB)], rate=MB))
    for i in range(10):
        cli('pause', '--all')
        time.sleep(0.2 * (i % 3))
        cli('resume', '--all')
    good = bt(40, 90)
    bad = [i for i in range(40) if not right(f'wv{i}.bin', 2 * MB)]
    return None if good and not bad else (bad[:5], collections.Counter((x['status'] for x in items())), last())

@case('the speed limit is lowered and lifted while a torrent runs')
def pack_limit():
    cli('add', torrent('lim.bin', [('lim.bin', 60 * MB)]))
    cli('limit', '1M')
    time.sleep(3)
    a = items()[0].get('downloaded', 0)
    time.sleep(4)
    b = items()[0].get('downloaded', 0)
    cli('limit', 'off')
    return None if (b - a) / 4 < 1.6 * MB and bt(1, 60) and right('lim.bin', 60 * MB) else ((b - a) / 4 / MB, last())

@case('a torrent and a normal download write to one folder at once')
def pack_both():
    n = [(f'tb{i}.bin', 3 * MB) for i in range(6)]
    cli('add', torrent('Both', n, rate=9 * MB))
    for i in range(6):
        add(f'nb{i}.bin', 3 * MB)
    good = bt(7, 60)
    return None if good and all((right(x, s) for x, s in n)) and all((right(f'nb{i}.bin', 3 * MB) for i in range(6))) else last()
