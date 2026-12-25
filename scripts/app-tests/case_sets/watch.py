from case_sets.peers_more import *
from case_sets.doors import ask, open_door, bridge, KNOWN, E
import urllib.error, urllib.request

def watch(source, s=40, **more):
    if not open_door(bridge(), '/api/ping', origin=E):
        return 'no answer', {}
    c, b = ask(bridge(), '/api/play', {'source': source, 'mode': 'browser', **more}, origin=E)
    if c != 200:
        return b[:200], {}
    job = json.loads(b)['id']
    state = {}

    def ready():
        state.update(json.loads(ask(bridge(), f'/api/play/{job}', origin=E)[1]))
        return state.get('url') or state.get('error') or (state.get('files') and state.get('state') == 'choose')
    wait(ready, s, 0.2)
    return None, state

def piece(url, a, b, t=40):
    r = urllib.request.urlopen(urllib.request.Request(url, headers={'range': f'bytes={a}-{b}'}), timeout=t)
    return r.status, r.read()

FILM = ('film.mp4', 60 * MB)

@case('watched while it downloads, with jumps', **KNOWN)
def see_jumps():
    trouble, s = watch(magnet(FILM[0], size=FILM[1], rate=12 * MB))
    if trouble or not s.get('url'):
        return trouble, s
    whole = bits(*FILM)
    for a, n in ((0, 200000), (FILM[1] - 300000, 300000), (31 * MB + 7, 500000), (5 * MB, 1), (44 * MB, 900000), (FILM[1] - 1, 1)):
        code, got = piece(s['url'], a, a + n - 1)
        if code != 206 or got != whole[a:a + n]:
            return a, code, len(got)

@case('watched from the first to the last byte', **KNOWN)
def see_whole():
    trouble, s = watch(magnet(FILM[0], size=FILM[1], rate=30 * MB))
    if trouble or not s.get('url'):
        return trouble, s
    got = urllib.request.urlopen(s['url'], timeout=60).read()
    return None if got == bits(*FILM) else len(got)

@case('six viewers in one film', **KNOWN)
def see_many():
    trouble, s = watch(magnet(FILM[0], size=FILM[1], rate=20 * MB))
    if trouble or not s.get('url'):
        return trouble, s
    whole, bad = bits(*FILM), []

    def one(k):
        q = random.Random(k)
        for _ in range(12):
            a = q.randrange(FILM[1] - 200000)
            n = q.randrange(1, 200000)
            try:
                code, got = piece(s['url'], a, a + n - 1)
                got != whole[a:a + n] and bad.append((a, n, len(got)))
            except Exception as e:
                bad.append((a, n, repr(e)[:80]))
    T = [threading.Thread(target=one, args=(k,)) for k in range(6)]
    [x.start() for x in T]
    [x.join() for x in T]
    return bad[:3] or None

@case('viewers that leave in the middle, two hundred times', **KNOWN)
def see_leave():
    trouble, s = watch(magnet(FILM[0], size=FILM[1], rate=20 * MB))
    if trouble or not s.get('url'):
        return trouble, s
    before = memory()
    u = urllib.parse.urlparse(s['url'])
    for i in range(200):
        c = socket.create_connection((u.hostname, u.port), timeout=5)
        c.sendall(f'GET {u.path} HTTP/1.1\r\nhost: {u.netloc}\r\nrange: bytes={i * 250000}-\r\n\r\n'.encode())
        i % 3 or c.recv(1000)
        c.close()
    time.sleep(2)
    code, got = piece(s['url'], 1000, 1999)
    open_files = len(os.listdir(f'/proc/{pids()[0]}/fd'))
    return None if got == bits(*FILM)[1000:2000] and memory() < before + 200 and open_files < 400 else (code, len(got), before, memory(), open_files)

@case('odd ranges while watching', **KNOWN)
def see_ranges():
    trouble, s = watch(magnet('small.mp4', size=3 * MB))
    if trouble or not s.get('url'):
        return trouble, s
    codes = []
    for r in ('bytes=0-0', 'bytes=-5', 'bytes=3145727-', 'bytes=3145728-', 'bytes=9-1', 'bytes=abc', 'bytes=0-1,5-6', 'bytes=-0', 'bytes=99999999999999999999999-', 'items=0-5', 'bytes=-99999999999'):
        try:
            x = urllib.request.urlopen(urllib.request.Request(s['url'], headers={'range': r}), timeout=20)
            codes.append((x.status, len(x.read())))
        except urllib.error.HTTPError as e:
            codes.append((e.code, 0))
    good = codes[0] == (206, 1) and codes[1] == (206, 5) and codes[2] == (206, 1) and codes[3][0] == 416 and codes[4][0] == 416 and all((c[0] in (200, 206, 416) for c in codes))
    return None if good else codes

@case('a film chosen from a pack of files', **KNOWN)
def see_pack():
    n = [('readme.txt', 3000), ('one.mkv', 9 * MB), ('two.mkv', 11 * MB)]
    torrent('Pack', n)
    link = f'magnet:?xt=urn:btih:{torrent.hash.hex()}&dn=Pack&tr={urllib.parse.quote(TRACKER, safe="")}'
    trouble, s = watch(link, file=2)
    if trouble or not s.get('url'):
        return trouble, s
    code, got = piece(s['url'], 100, 5099)
    return None if got == bits('two.mkv', 11 * MB)[100:5100] else (code, len(got))

@case('the film is never taken by a stranger', **KNOWN)
def see_strange():
    trouble, s = watch(magnet('mine.mp4', size=3 * MB))
    if trouble or not s.get('url'):
        return trouble, s
    head, _, tail = s['url'].rpartition('/')
    got = [ask(bridge(), p)[0] for p in ('/play/', '/play/' + 'a' * 32, '/play/' + tail[:-1], '/play/../play/x', f'/stream/x/{torrent.hash.hex()}/0', f'/stream//{torrent.hash.hex()}/0')]
    return None if all((c in (400, 404) for c in got)) else got

@case('watched and stopped, nothing stays on the disk', **KNOWN)
def see_clean():
    trouble, s = watch(magnet(FILM[0], size=FILM[1], rate=20 * MB))
    if trouble or not s.get('url'):
        return trouble, s
    piece(s['url'], 0, 99999)
    kept = len(items())
    ask(bridge(), f'/api/play/{s["id"]}/cancel', {}, origin=E)
    quit_app()
    tools = os.path.join(DATA, 'tools')
    left = [os.path.join(r, f) for d in (DATA, CACHE, DOWN) for r, _, fs in os.walk(d) if r != tools and not r.startswith(tools + os.sep)
            for f in fs if 'film' in f or os.path.getsize(os.path.join(r, f)) > 5 * MB]
    return None if kept or not left else left[:4]
