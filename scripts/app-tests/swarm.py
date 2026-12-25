import hashlib
import seeder, server as srv
TRACKER = 'http://127.0.0.1:8099/announce'
MB = srv.MB
S = seeder.Seeder()
H = seeder.Seeder(7002)

def ben(x):
    if isinstance(x, int):
        return b'i%de' % x
    if isinstance(x, bytes):
        return b'%d:' % len(x) + x
    if isinstance(x, str):
        return ben(x.encode())
    if isinstance(x, list):
        return b'l' + b''.join(map(ben, x)) + b'e'
    return b'd' + b''.join((ben(k) + ben(v) for k, v in sorted(x.items()))) + b'e'

def torrent(name, files, mode='ok', rate=0, piece=256 * 1024, web=None, announce=TRACKER, paths=None, info={}, seeds=True, save=None, more={}):
    h = hashlib.sha1
    out = b''
    buf = b''
    for n, size in files:
        o = 0
        while o < size:
            k = min(piece - len(buf), size - o)
            buf += srv.data(sum(n.encode()), o, k)
            o += k
            if len(buf) == piece:
                out += h(buf).digest()
                buf = b''
    if buf:
        out += h(buf).digest()
    about = {'name': name, 'piece length': piece, 'pieces': out, **info}
    if len(files) == 1 and files[0][0] == name:
        about['length'] = files[0][1]
    else:
        about['files'] = [{'path': paths[i] if paths else [n], 'length': s} for i, (n, s) in enumerate(files)]
    ih = h(ben(about)).digest()
    if seeds:
        S.add(ih, files, piece, mode, rate, ben(about))
        mode not in ('ok', 'flaps', 'shy', 'late') and H.add(ih, files, piece, 'ok', MB // 2, ben(about))
    torrent.hash = ih
    t = {'info': about, **more}
    if announce:
        t['announce'] = announce
    if web:
        t['url-list'] = [web]
    p = save or f'/tmp/{name}.torrent'
    open(p, 'wb').write(ben(t))
    return p
