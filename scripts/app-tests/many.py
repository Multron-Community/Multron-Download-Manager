import gzip, http.server, random, socket, threading, urllib.parse
from app import *
KIND = sys.argv[1]
SEED = int(os.environ.get('SEED') or 1)
COUNT = int(os.environ.get('COUNT') or 0)
ONLY = os.environ.get('ONLY')
W = 'http://127.0.0.1:8098'
MB = srv.MB
CALM = dict(autoUpdate=False, checkUpdatesOnStartup=False, torrentDht=False, torrentLsd=False, torrentUpnp=False, torrentPex=False, torrentPublicTrackers=False, historyWarn=False, blockPrivateLinks=False, confirmBrowserDownloads=False, maxConcurrent=32)
HARD = ['türkçe ğüş', '雪の日', 'dots..in..it', "it's (1)", 'a&b=c;d', 'x' * 90, '[tag] 100%', 'e\u0301clair', '#1 + 2', 'فيلم', 'CON', 'nul', 'a:b|c<d>', 'back\\slash', 'trail. ', '😀' * 20, 'ş' * 140, '%2e%2e%2f', '.hidden', '-rf', '$(id)', '`id`', "'; x"]
ROOMS = [os.path.join(DOWN, ''), os.path.join(DATA, ''), os.path.join(CONF, ''), os.path.join(CACHE, ''), HOME + '/.cache/', HOME + '/.local/share/webkit', HOME + '/.dbus', HOME + '/.config/dconf', HOME + '/.config/ibus', HOME + '/.config/user-dirs']
wrong = []
tried = 0

def dice(i):
    return random.Random(f'{KIND}:{SEED}:{i}')

def miss(i, what, about=''):
    wrong.append(i)
    if len(wrong) <= 25:
        print(f'  FAIL {KIND} SEED={SEED} ONLY={i}: {str(what)[:300]}  {str(about)[:1500]}', flush=True)

def strays():
    out = set()
    for top in (HOME, '/tmp', '/etc', '/root'):
        for r, _, fs in os.walk(top):
            for f in fs:
                p = os.path.join(r, f)
                if not p.startswith(tuple(ROOMS)) and not p.startswith(('/tmp/run', '/tmp/.X', '/tmp/xvfb', '/tmp/dbus', '/tmp/app.log', '/tmp/err.log', '/tmp/own')):
                    out.add(p)
    return out

def files(top=DOWN):
    return {os.path.join(r, f) for r, _, fs in os.walk(top) for f in fs}

def fresh(**conf):
    os.path.exists(CONF + '/settings.json') and os.remove(CONF + '/settings.json')
    settings(**{**CALM, **conf})

def ready():
    start()
    if not up(60):
        miss(-1, 'the app did not start')
        report_many()

def settled(n, s):
    return wait(lambda: (lambda now: len(now) >= n and all(x['status'] in ('completed', 'failed') for x in now))(items() or []), s, 0.3)

def clear():
    ids = [x['id'] for x in items() or []]
    for k in range(0, len(ids), 200):
        cli('remove', *ids[k:k + 200], '--delete-files', t=90)
    wait(lambda: not files(), 10)
    return files()

def report_many():
    p = panics()
    p and miss(-1, 'panic', ''.join(p[:3]))
    print(f'RESULT {KIND} SEED={SEED}: {tried} scenarios, {len(wrong)} wrong', flush=True)
    sys.exit(1 if wrong else 0)

def disposition(d, base):
    q = urllib.parse.quote(base)
    raw = base.encode().decode('latin-1')
    odd = [
        f'attachment; filename="{raw}"', f"attachment; filename*=UTF-8''{q}", f"attachment; filename=\"other.bin\"; filename*=UTF-8''{q}",
        f'inline; filename="{raw}"', f'filename="{raw}"', f'attachment; filename={q}', f'ATTACHMENT; FILENAME="{raw}"', f'attachment;filename="{raw}";size=5',
        f'attachment; filename="../../../../../../root/{raw}"', f"attachment; filename*=UTF-8''..%2F..%2F..%2F..%2Froot%2F{q}", f'attachment; filename="/etc/{raw}"', f'attachment; filename="C:\\\\Windows\\\\{raw}"',
        'attachment; filename=""', 'attachment', 'attachment; filename="."', 'attachment; filename=".."', 'attachment; filename="   "', 'attachment; filename="/"', "attachment; filename*=UTF-8''%00%0a%0d", "attachment; filename*=utf-8'en'%E2%82", 'attachment; filename="~/.bashrc"', 'attachment; filename=".config/autostart/x.desktop"',
        'attachment; filename="' + 'n' * 400 + '.bin"', "attachment; filename*=UTF-8''" + '%C5%9F' * 220, 'attachment; filename="a\tb.bin"', "attachment; filename*=UTF-8''invoice%E2%80%AEfdp.exe", 'attachment; filename="unclosed', ';;;=;', '\xff\xfe\xfd']
    return d.choice(odd)

def web_plan(i):
    d = dice(i)
    size = d.choices((0, 1, 2, 511, 4096, 4097, 16383, 16384, 65535, 65536, 65537, 200000, MB - 1, MB, MB + 1, 3 * MB + 7, 12 * MB + 1), (3, 4, 2, 6, 6, 6, 6, 6, 8, 8, 8, 14, 4, 5, 4, 3, 1))[0]
    p = dict(i=i, size=size, seed=d.randrange(1, 9999), ranges=d.choices(('yes', 'no', 'liar', 'shifted'), (70, 16, 10, 2))[0], tag=d.choices(('strong', 'weak', 'none', 'flip'), (60, 12, 24, 3))[0], dated=d.random() < 0.6)
    p['frame'] = d.choices(('length', 'chunked', 'close'), (74, 16, 10))[0]
    p['head'] = d.choices(('same', 'zero', 'none', 403, 404, 405, 500), (70, 5, 5, 5, 5, 6, 4))[0]
    p['hops'] = d.choices((0, 1, 2, 3, 5, 'loop'), (72, 12, 6, 5, 4, 1))[0]
    p['hop'] = [(d.choice((301, 302, 303, 307, 308)), d.choice(('full', 'path', 'near', 'host'))) for _ in range(6)]
    p['sick'] = d.choices((0, 1, 2), (82, 12, 6))[0]
    p['ill'] = d.choice((500, 502, 503, 504, 408, 429))
    p['again'] = d.choice((None, '0', '1', 'soon'))
    p['always'] = d.choice((400, 401, 402, 403, 404, 405, 406, 409, 410, 413, 414, 418, 451, 501, 505)) if d.random() < 0.05 else 0
    p['drops'] = 0 if p['frame'] == 'close' or size < 2 else d.choices((0, 1, 2), (80, 13, 7))[0]
    p['part'] = d.random()
    p['short'] = p['frame'] == 'length' and size > 0 and d.random() < 0.008
    p['pack'] = d.random() < 0.02
    p['wait'] = d.choices((0, 0.02, 0.2), (80, 16, 4))[0]
    p['kind'] = d.choice(('application/octet-stream', 'application/zip', 'video/mp4', 'text/plain', '', 'bad', 'application/pdf; charset=binary', 'image/png'))
    base = f'{d.choice(HARD)} {i}{d.choice((".bin", ".zip", ".tar.gz", "", ".MP4", ".pdf.exe", ".a b"))}'
    p['said'] = disposition(d, base) if d.random() < 0.45 else None
    q = urllib.parse.quote(base, safe=d.choice(('', "'()!*", ':@&=+$,')))
    p['path'] = d.choice((q, 'get.php?file=' + q, q + '?token=a%2Fb&x=1', q + '#part', '', 'a/b/c/' + q, 'd/%2e%2e/' + q))
    p['bounds'] = d.random() < 0.05
    calm = p['tag'] != 'flip' and p['ranges'] != 'shifted' and not p['pack']
    p['want'] = 'fail' if p['always'] or p['short'] or p['hops'] == 'loop' else 'good' if calm else 'honest'
    return p

plans, seen, guard = {}, {}, threading.Lock()

def web_of(i):
    with guard:
        if i not in plans:
            plans[i] = web_plan(i)
        return plans[i]

class Many(http.server.BaseHTTPRequestHandler):
    protocol_version = 'HTTP/1.1'

    def log_message(self, *a):
        pass

    def do_HEAD(self):
        self.go()

    def do_GET(self):
        self.go()

    def empty(self, code, **more):
        self.send_response(code)
        for k, v in more.items():
            v is not None and self.send_header(k.replace('_', '-'), v)
        self.send_header('content-length', '0')
        self.end_headers()

    def go(self):
        try:
            self.serve()
        except (OSError, ValueError):
            self.close_connection = True

    def serve(self):
        bits = self.path.split('/')
        if len(bits) < 4 or bits[1] != 'w' or not bits[2].isdigit():
            return self.empty(404)
        p, hop, rest = web_of(int(bits[2])), int(bits[3] or 0), '/'.join(bits[4:])
        head = self.command == 'HEAD'
        p['wait'] and time.sleep(p['wait'])
        if p['hops'] == 'loop' or hop < p['hops']:
            code, way = p['hop'][hop % 6]
            to = f'/w/{p["i"]}/{(hop + 1) % 2 if p["hops"] == "loop" else hop + 1}/{rest}'
            return self.empty(code, location={'full': W + to, 'path': to, 'near': '../' * (len(bits) - 4) + to.split('/', 3)[3] if '?' not in rest else to, 'host': W[5:] + to}[way])
        if p['always']:
            return self.empty(p['always'])
        if head and isinstance(p['head'], int):
            return self.empty(p['head'])
        with guard:
            n = seen[p['i']] = seen.get(p['i'], 0) + (not head)
        if not head and n <= p['sick']:
            return self.empty(p['ill'], retry_after=p['again'])
        size, seed = p['size'], p['seed']
        a, e, code = 0, size - 1, 200
        r = self.headers.get('range')
        if r and p['ranges'] in ('yes', 'shifted') and not p['pack']:
            x, _, y = r.split('=')[1].partition('-')
            a, e = int(x), min(int(y), size - 1) if y else size - 1
            if a >= size:
                return self.empty(416, content_range=f'bytes */{size}')
            code = 206
            if p['ranges'] == 'shifted' and a:
                a -= 1
        body = gzip.compress(srv.data(seed, 0, size), 1, mtime=0) if p['pack'] else None
        long = len(body) if body else e - a + 1
        self.send_response(code)
        if p['kind']:
            self.send_header('content-type', p['kind'])
        if p['tag'] != 'none':
            self.send_header('etag', {'strong': f'"{seed}"', 'weak': f'W/"{seed}"', 'flip': f'"{n}-{time.time_ns()}"'}[p['tag']])
        if p['dated']:
            self.send_header('last-modified', 'Mon, 01 Dec 2025 00:00:00 GMT')
        if p['ranges'] != 'no':
            self.send_header('accept-ranges', 'bytes')
        if p['said']:
            self.send_header('content-disposition', p['said'])
        if body:
            self.send_header('content-encoding', 'gzip')
        if code == 206:
            self.send_header('content-range', f'bytes {a}-{e}/{size + 100 * p["short"]}')
        frame = 'length' if code == 206 and p['frame'] == 'close' else p['frame']
        if frame == 'chunked':
            self.send_header('transfer-encoding', 'chunked')
        elif frame == 'close':
            self.send_header('connection', 'close')
            self.close_connection = True
        elif not (head and p['head'] == 'none'):
            self.send_header('content-length', '0' if head and p['head'] == 'zero' else str(long + 100 * p['short']))
        self.end_headers()
        if head:
            return
        stop = int(long * p['part']) if n - p['sick'] <= p['drops'] else long
        sent = 0
        while sent < stop:
            k = min(65536, stop - sent)
            b = body[sent:sent + k] if body else srv.data(seed, a + sent, k)
            self.wfile.write(b'%x\r\n' % len(b) + b + b'\r\n' if frame == 'chunked' else b)
            p.get('slow') and time.sleep(p['slow'])
            sent += k
        if stop < long or p['short']:
            self.close_connection = True
            self.connection.shutdown(socket.SHUT_RDWR)
        elif frame == 'chunked':
            self.wfile.write(b'0\r\n\r\n')

class Crowd(http.server.ThreadingHTTPServer):
    daemon_threads = True
    request_queue_size = 512

    def handle_error(self, *a):
        pass

def web_right(x, p):
    path = os.path.join(x['dir'], x['name'])
    real = os.path.realpath(path)
    if not real.startswith(DOWN + '/') or '/' in x['name'] or x['name'] in ('', '.', '..') or any(ord(c) < 32 for c in x['name']):
        return f'a bad name: {x["name"]!r} in {x["dir"]}', None
    if not os.path.isfile(path):
        return f'no file: {x["name"]!r}', None
    got = open(path, 'rb').read()
    plain = srv.data(p['seed'], 0, p['size']) if p['size'] else b''
    if got != plain and not (p['pack'] and got == gzip.compress(plain, 1, mtime=0)):
        return f'wrong bytes: {len(got)} of {p["size"]}', None
    return None, real

def web_batch(some):
    global tried
    urls = [f'{W}/w/{i}/0/{web_of(i)["path"]}' for i in some]
    for k in range(0, len(urls), 100):
        c = cli('add', *urls[k:k + 100], t=120)
        c[0] and miss(some[k], 'adding 100 links failed', c[1][-200:] + c[2][-200:])
    settled(len(some), 150)
    slow = {x['url'].split('/w/')[-1].split('/')[0] for x in items() or [] if x['status'] not in ('completed', 'failed')}
    slow and not any(web_of(int(i))['want'] == 'good' for i in slow if i.isdigit()) and settled(len(some), 300)
    mine = {}
    for x in items() or []:
        found = x['url'].split('/w/')[-1].split('/')[0]
        found.isdigit() and mine.setdefault(int(found), x)
    kept = set()
    for i in some:
        p, x = web_of(i), mine.get(i)
        tried += 1
        about = {k: v for k, v in p.items() if k not in ('hop', 'i', 'part', 'seed')}
        if not x:
            miss(i, 'not in the list', about)
        elif x['status'] == 'completed':
            why, path = web_right(x, p)
            path and kept.add(path)
            if why or p['want'] == 'fail':
                miss(i, why or 'finished although it cannot be complete', about)
        elif x['status'] != 'failed':
            miss(i, f'still {x["status"]} after all the waiting', about)
        elif p['want'] == 'good' or not x.get('error'):
            miss(i, f'failed: {x.get("error")}', about)
        plans.pop(i, None)
    names = [os.path.join(x['dir'], x['name']) for x in mine.values() if x['status'] == 'completed']
    len(names) != len(set(names)) and miss(some[0], 'two downloads share one file', [n for n in names if names.count(n) > 1][:3])
    left = clear()
    left and miss(some[0], 'files left after removing everything', sorted(left)[:4])

def web():
    fresh(autoExtract=False)
    Site = Crowd(('127.0.0.1', 8098), Many)
    threading.Thread(target=Site.serve_forever, daemon=True).start()
    ready()
    before = strays()
    todo = [int(ONLY)] if ONLY else list(range(COUNT or 2000))
    for k in range(0, len(todo), 400):
        web_batch(todo[k:k + 400])
        print(f'  {tried} done, {len(wrong)} wrong, {memory()} MB', flush=True)
        if not pids():
            miss(todo[k], 'the app is gone')
            break
    out = strays() - before
    out and miss(-1, 'files outside the download folder', sorted(out)[:5])
    quit_app() or miss(-1, 'did not close')

E = 'chrome-extension://' + 'a' * 32
DOORS = {
    6801: ['/api/ping', '/api/pair', '/api/download', '/api/sizes', '/api/batch', '/api/play', '/api/play/1', '/api/play/1/cancel', '/api/jobs/next', '/api/jobs/result', '/stream/a/b/0', '/play/x'],
    6810: ['/', '/app.js', '/api/login', '/api/state', '/api/add', '/api/action', '/api/all', '/api/limit', '/api/logout'],
    9666: ['/flash', '/flash/add', '/flash/addcrypted', '/flash/addcrypted2', '/jdcheck.js', '/crossdomain.xml', '/flashgot'],
}
OPEN = {'/', '/app.js', '/api/ping', '/api/pair', '/api/login', '/flash', '/flash/add', '/flash/addcrypted', '/flash/addcrypted2', '/jdcheck.js', '/crossdomain.xml', '/flashgot'}
WORDS = ['', 'x', '0', '-1', '1e999', 'null', '../../../etc/passwd', '%00', '%ff%fe', 'A' * 5000, '<script>', "' OR 1=1", '{{7*7}}', '${jndi:ldap://x}', '\u202e', '💥', 'http://127.0.0.1:8098/x', 'file:///etc/passwd', 'magnet:?xt=urn:btih:' + 'a' * 40, 'javascript:alert(1)', 'ftp://x/y', 'data:text/html,x', '\\\\server\\share', 'http://[::1]/', 'http://user:pw@host/']

def junk(d, deep=0):
    k = d.random()
    if deep > 3 or k < 0.45:
        return d.choice(WORDS)
    if k < 0.65:
        return d.choice((0, -1, 1, 2 ** 31, 2 ** 53, 2 ** 64, -2 ** 63, 1.5, 1e308, True, False, None))
    if k < 0.8:
        return [junk(d, deep + 1) for _ in range(d.randrange(0, 6))]
    names = ['url', 'urls', 'links', 'id', 'ids', 'action', 'password', 'filename', 'referrer', 'cookies', 'name', 'value', 'domain', 'kbps', 'quality', 'requestId', 'token', 'items', 'headers', 'origin', 'result', 'page', 'title', 'total', 'jk', 'crypted', 'source']
    return {d.choice(names): junk(d, deep + 1) for _ in range(d.randrange(0, 7))}

def knock(i):
    d = dice(i)
    port = d.choice(list(DOORS))
    path = d.choice(DOORS[port])
    asked = path
    if d.random() < 0.3:
        asked = d.choice((path + '/', path.upper(), '//' + path, path + '?' + urllib.parse.quote(d.choice(WORDS)), path + '/../' + path, urllib.parse.quote(path, safe=''), path + '%2e%2e/', '/' + urllib.parse.quote(d.choice(WORDS)), path + '#x', path[:-1]))
    method = d.choices(('GET', 'POST', 'PUT', 'DELETE', 'OPTIONS', 'HEAD', 'PATCH', 'CONNECT', 'TRACE', 'X' * 300, 'get'), (30, 40, 4, 4, 8, 4, 3, 2, 2, 1, 2))[0]
    head = {'Host': d.choices((f'127.0.0.1:{port}', f'localhost:{port}', 'evil.example', '', '127.0.0.1:1', 'x' * 3000), (70, 8, 10, 4, 6, 2))[0]}
    for k, some in (('Origin', ('https://evil.example', 'null', E, E + '.evil', 'http://127.0.0.1', 'chrome-extension://', 'moz-extension://' + '0' * 36, '')), ('Authorization', ('Bearer ', 'Bearer x', 'Bearer ' + 'a' * 64, 'Basic eDp4', 'x' * 9000, 'bearer null')), ('Cookie', ('token=x', 'a=b; ' * 400)), ('Referer', ('https://evil.example/', 'http://127.0.0.1/')), ('X-Forwarded-For', ('127.0.0.1',)), ('Content-Type', ('application/json', 'text/plain', 'application/x-www-form-urlencoded', 'multipart/form-data; boundary=x', '')), ('Access-Control-Request-Method', ('POST',)), ('Access-Control-Request-Private-Network', ('true',)), ('Range', ('bytes=0-', 'bytes=9-1', 'bytes=-0')), ('Accept-Encoding', ('gzip', 'zz'))):
        if d.random() < 0.35:
            head[k] = d.choice(some)
    body = b''
    if method not in ('GET', 'HEAD') or d.random() < 0.1:
        body = d.choice((lambda: json.dumps(junk(d)).encode(), lambda: urllib.parse.urlencode({k: str(junk(d))[:3000] for k in ('urls', 'jk', 'crypted', 'source', 'passwords')}).encode(), lambda: d.randbytes(d.randrange(0, 3000)), lambda: b'[' * d.randrange(1, 4000), lambda: b'{"a":' * 900, lambda: b''))()
    size = len(body)
    if d.random() < 0.06:
        size = d.choice((0, size + 50, 2 ** 63, -1, 2 ** 70))
    lines = [f'{method} {asked} HTTP/1.{d.choice((1, 1, 1, 1, 0))}'] + [f'{k}: {v}' for k, v in head.items()] + ([f'Content-Length: {size}'] if body or d.random() < 0.1 else []) + ['Connection: close']
    raw = '\r\n'.join(lines).encode('utf-8', 'surrogatepass') + b'\r\n\r\n' + body
    if d.random() < 0.05:
        raw = d.choice((raw[:d.randrange(1, len(raw))], d.randbytes(200), raw.replace(b'\r\n', b'\n'), b'\x16\x03\x01' + d.randbytes(100), raw.replace(b': ', b':\x00', 1), raw + raw))
    return port, path, raw

def doors():
    global tried
    fresh(bridgeEnabled=True, bridgePort=6801, remoteEnabled=True, remotePort=6810, remotePassword='correct horse battery', clickNLoad=True)
    ready()
    wait(lambda: all(socket.create_connection(('127.0.0.1', p), 1).close() is None for p in DOORS), 20) or miss(-1, 'a door is closed')
    before, first = strays(), memory()
    todo = iter([int(ONLY)] if ONLY else range(COUNT or 20000))
    tally = {}

    def work():
        global tried
        while True:
            with guard:
                i = next(todo, None)
            if i is None:
                return
            port, path, raw = knock(i)
            got = b''
            try:
                with socket.create_connection(('127.0.0.1', port), 10) as s:
                    s.settimeout(1.5)
                    s.sendall(raw)
                    s.shutdown(socket.SHUT_WR)
                    while len(got) < 200000 and (b := s.recv(65536)):
                        got += b
            except TimeoutError:
                got = got or b'(quiet)'
            except OSError:
                pass
            code = int(got[9:12]) if got.startswith(b'HTTP/1.') and got[9:12].isdigit() else 0
            line = raw.split(b'\r\n')[0].decode(errors='replace')[:120]
            with guard:
                tried += 1
                tally[code] = tally.get(code, 0) + 1
            if code >= 500:
                miss(i, f'answered {code}', (port, line, got[-150:]))
            named = urllib.parse.unquote(line.split(' ')[1] if line.count(' ') > 1 else '').split('?')[0].split('#')[0].rstrip('/')
            if 200 <= code < 300 and named in DOORS[port] and named not in OPEN and not line.startswith('OPTIONS'):
                miss(i, f'let a stranger in with {code}', (port, line, got[-150:]))
    crew = [threading.Thread(target=work) for _ in range(24)]
    [x.start() for x in crew]
    [x.join() for x in crew]
    print('  answers', dict(sorted(tally.items())), 'memory', first, '->', memory(), 'MB', flush=True)
    up(10) or miss(-1, 'the app does not answer any more')
    now = items()
    now and miss(-1, 'a stranger added a download', [x['name'] for x in now][:5])
    out = strays() - before
    out and miss(-1, 'files outside the download folder', sorted(out)[:5])
    memory() > first + 250 and miss(-1, 'the memory grew', (first, memory()))
    quit_app() or miss(-1, 'did not close')

def bt_plan(i):
    d = dice(i)
    many = d.choices((1, 2, 5, 12), (45, 25, 20, 10))[0]
    alone = many == 1 and d.random() < 0.7
    name = f'{d.choice(HARD)} T{i}'
    parts = [name] if alone else [f'{d.choice(HARD)} {k}-{i}{d.choice((".bin", ".mkv", "", ".txt"))}' for k in range(many)]
    files = [(n, d.choice((0, 1, 16383, 16384, 16385, 40000, 65536, 200000, 262145, 700001))) for n in parts]
    if not sum(s for _, s in files):
        files[0] = (files[0][0], 5000)
    rooms = [([d.choice(HARD)] if d.random() < 0.3 else []) + [n] for n in parts]
    evil = not alone and d.random() < 0.08
    if evil:
        rooms[0] = d.choice((['..', '..', f'evil{i}'], ['/', 'tmp', f'evil{i}'], ['a', '..', '..', '..', f'evil{i}'], ['', f'evil{i}'], ['..'], ['a/b/../../../' + f'evil{i}']))
    mode = d.choices(('ok', 'flaps', 'shy', 'drops', 'lies', 'web'), (55, 10, 10, 8, 7, 10))[0]
    return dict(name=name, files=files, rooms=rooms, evil=evil, mode=mode, piece=d.choice((16384, 32768, 65536, 262144, 1 << 20)))

def bt_batch(tr, some):
    global tried
    made = {}
    for i in some:
        p = bt_plan(i)
        web = p['mode'] == 'web' and not p['evil']
        path = tr(p['name'], p['files'], mode='ok' if p['mode'] == 'web' else p['mode'], piece=p['piece'], paths=p['rooms'], save=f'/tmp/own/{i}.torrent', seeds=not web, web=f'{W}/s/{i}/' if web else None, announce=None if web else 'http://127.0.0.1:8099/announce')
        web and shelves.update({i: p})
        c = cli('add', path, t=60)
        made[i] = p, c[0], c[1] + c[2]
    settled(sum(1 for p, c, _ in made.values() if not c), 100)
    now = items() or []
    kept = set()
    for i, (p, code, said) in made.items():
        tried += 1
        x = next((x for x in now if said.startswith('Added ') and x['id'].startswith(said.split()[1])), None)
        about = {**p, 'said': said[-160:]}
        if code or not x:
            p['evil'] or miss(i, 'not added', about)
            continue
        if x['status'] != 'completed':
            p['evil'] and x['status'] == 'failed' or miss(i, f'{x["status"]}: {x.get("error")} {x["downloaded"]} of {x["total"]}', about)
            continue
        have = {}
        for f in files(x['dir']):
            have.setdefault(os.path.getsize(f), []).append(f)
        for n, size in p['files']:
            if size and not any(sha(f) == srv.digest(sum(n.encode()), size) for f in have.get(size, [])):
                miss(i, f'a file is wrong or missing: {n[:40]!r} {size}', about)
                break
        os.path.realpath(x['dir']).startswith(DOWN) or miss(i, f'saved in {x["dir"]}', about)
    left = clear()
    left and miss(some[0], 'files left after removing everything', sorted(left)[:4])

shelves = {}

class Shelf(Many):
    def serve(self):
        bits = urllib.parse.unquote(self.path).split('/', 4)
        p = shelves.get(int(bits[2])) if len(bits) > 3 and bits[1] == 's' else None
        tail = '/'.join(bits[3:])
        for (n, size), room in zip(p['files'], p['rooms']) if p else ():
            if tail in (p['name'], p['name'] + '/' + '/'.join(room), p['name'] + '/' + n):
                r = self.headers.get('range')
                x, _, y = (r or '=0-').split('=')[1].partition('-')
                a, e = int(x), min(int(y), size - 1) if y else size - 1
                if a >= size:
                    return self.empty(416 if size else 200)
                self.send_response(206 if r else 200)
                self.send_header('content-length', str(e - a + 1))
                r and self.send_header('content-range', f'bytes {a}-{e}/{size}')
                self.end_headers()
                self.command == 'HEAD' or self.wfile.write(srv.data(sum(n.encode()), a, e - a + 1))
                return None
        return self.empty(404)

def torrents():
    os.makedirs('/tmp/own', exist_ok=True)
    import swarm
    fresh(torrentMaxActive=0, torrentMaxActiveDownloads=0, torrentMaxActiveSeeds=0, torrentEncryption='off', torrentSkipPatterns='', seedAfterComplete=False)
    tracker = server(8099)
    shop = Crowd(('127.0.0.1', 8098), Shelf)
    threading.Thread(target=shop.serve_forever, daemon=True).start()
    ready()
    before = strays()
    todo = [int(ONLY)] if ONLY else list(range(COUNT or 300))
    for k in range(0, len(todo), 30):
        bt_batch(swarm.torrent, todo[k:k + 30])
        if not pids():
            miss(todo[k], 'the app is gone')
            break
    out = strays() - before
    out and miss(-1, 'files outside the download folder', sorted(out)[:5])
    quit_app() or miss(-1, 'did not close')
    tracker.kill()

CHOICES = {
    'theme': ['system', 'dark', 'light'], 'torrentEncryption': ['allow', 'require', 'off'], 'proxyMode': ['off', 'system', 'manual'], 'proxyType': ['http', 'https', 'socks4', 'socks5', 'socks5h'], 'drawQuality': ['auto', 'full', 'balanced', 'light', 'custom'],
    'motion': ['on', 'system', 'off'], 'seedLimitAction': ['pause', 'remove', 'delete'], 'whenDone': ['nothing'], 'updateKinds': ['all', 'big', 'small'], 'cloudUploads': ['all', 'programs', 'nothing'], 'cloudSchedule': ['off', 'daily', 'weekly', 'monthly'],
    'siteListMode': ['off', 'block', 'allow'], 'archiveAfterExtract': ['keep', 'recycle', 'delete', 'shred'], 'autoBackupUnit': ['day', 'week', 'month', 'year'], 'dnsMode': ['system', 'doh', 'custom', 'auto'], 'dnsProvider': ['cloudflare', 'google', 'quad9'], 'language': ['auto', 'en', 'tr', 'ar', 'zh-cn', 'xx'],
    'linuxBackend': ['auto', 'x11'], 'linuxCompositing': ['auto', 'on', 'off'], 'linuxDmabuf': ['auto', 'on', 'off'], 'linuxNvidiaSync': ['auto', 'on', 'off'], 'mediaContainer': ['mp4', 'mkv', 'webm', 'mp4-h264', 'mp3'], 'mediaQuality': ['best', '2160', '1080', '480', 'audio'], 'schedulerScope': ['later', 'all'],
    'schedulerStart': ['00:00', '23:59', '24:00', '9:5'], 'schedulerStop': ['00:00', '23:59', '-1:00'], 'altScheduleFrom': ['00:00', '99:99'], 'altScheduleTo': ['00:00', '12:60'], 'sidebarShortcuts': ['list', 'tiles'], 'torrentContentLayout': ['original', 'subfolder', 'nosubfolder'], 'torrentStopCondition': ['none', 'metadata', 'files'],
    'accentColor': ['blue', 'custom', 'gray'], 'accentCustom': ['#000000', '#ffffff', '#zzz'], 'headingColor': ['accent', 'gray', 'white'], 'backdropMaterial': ['auto', 'none', 'mica', 'acrylic', 'blur'], 'weekPlan': ['0' * 168, '1' * 168, '2' * 168, '012' * 56, '0' * 5], 'bindAddress': ['127.0.0.1', '0.0.0.0', '::1', '10.9.9.9'],
    'torrentI2pHost': ['127.0.0.1', '::1'], 'torrentProxy': ['socks5://127.0.0.1:1', 'http://x'], 'torProxy': ['socks5h://127.0.0.1:1'], 'torrentStun': ['', 'x:1'], 'proxyHost': ['127.0.0.1'], 'downloadDir': [DOWN, DOWN + '/new', '/proc', 'relative', '~/x', DOWN + '/a\nb'],
}
FOLDERS = ('downloadDir', 'torrentDir', 'torrentCopyDir', 'torrentFinishedCopyDir', 'torrentIncompleteDir', 'watchFolder', 'autoBackupDir', 'rememberedDir', 'rememberedTorrentDir')

def values(key, old):
    if isinstance(old, bool):
        return [True, False, 'yes', None]
    if isinstance(old, (int, float)):
        return [0, 1, 2, 7, 100, 65535, 65536, -1, 2 ** 31, 2 ** 53, 2 ** 64, -2 ** 63, 0.5, '5', None]
    if isinstance(old, str):
        more = [DOWN + '/üst klasör', '/proc/none', 'relative/x'] if key in FOLDERS else []
        return CHOICES.get(key, []) + more + ['', 'x', '\u202e😀 "\'\\', 'A' * 20000, 5, None]
    if isinstance(old, list):
        return [[], [None], ['x'], ['', 'ü', 'a b'], [{}], [{'enabled': True}], [1, 2, 3], ['x'] * 3000, [[['deep']]], {}, 'x', None]
    return [{}, [], None, 'x', {'x': 1}, {'x': {'y': None}}]

def options():
    global tried
    fresh()
    site_up = Crowd(('127.0.0.1', 8098), Many)
    threading.Thread(target=site_up.serve_forever, daemon=True).start()
    ready()
    quit_app()
    whole = {**json.load(open('/srv/settings.json')), **json.load(open(CONF + '/settings.json'))}
    whole.update(CALM)
    pairs = [(k, v) for k in sorted(whole) if k != 'settingsVersion' for v in values(k, whole[k])]
    random.Random(SEED).shuffle(pairs)
    part, parts = int(os.environ.get('PART') or 0), int(os.environ.get('PARTS') or 1)
    pairs = pairs[part::parts]
    pairs = pairs[:COUNT] if COUNT else pairs
    if ONLY:
        pairs = [(k, json.loads(v)) for k, v in (one.split('=', 1) for one in ONLY.split('&&'))] * (COUNT or 1)

    def life(some, n):
        for p in pids():
            os.kill(int(p), signal.SIGKILL)
        wait(lambda: not pids(), 10, 0.05)
        for f in (CONF + '/settings.json', DATA + '/downloads.json'):
            os.path.exists(f) and os.remove(f)
        for f in files():
            os.remove(f)
        json.dump({**whole, **dict(some)}, open(CONF + '/settings.json', 'w'))
        mark = os.path.getsize('/tmp/app.log')
        start()
        if not up(40):
            return 'did not start'
        plans[n] = {**web_plan(n), 'hops': 0, 'sick': 0, 'always': 0, 'drops': 0, 'short': False, 'pack': False, 'tag': 'strong', 'ranges': 'yes', 'frame': 'length', 'head': 'same', 'size': 200000, 'said': None, 'wait': 0}
        c = cli('add', f'{W}/w/{n}/0/x{n}.bin', t=40)
        settled(1, 4 if c[0] else 8)
        now = items()
        if now is None:
            return 'stopped answering'
        for x in now:
            why = web_right(x, plans[n])[0] if x['status'] == 'completed' and x['dir'].startswith(DOWN) else None
            if why:
                return why
            if x['status'] == 'failed' and not x.get('error'):
                return 'failed without a reason'
        if not quit_app(25):
            with open('/tmp/app.log', errors='replace') as f:
                f.seek(mark)
                print(f.read()[-6000:], flush=True)
            return 'did not close'
        with open('/tmp/app.log', errors='replace') as f:
            f.seek(mark)
            said = [l for l in f if 'panicked' in l]
        if said:
            return said[0][:200]
        try:
            after = json.load(open(CONF + '/settings.json'))
        except ValueError as e:
            return f'broke the settings file: {e}'
        lost = [k for k in ('bridgePort', 'maxConcurrent', 'torrentDht', 'historyWarn') if k not in dict(some) and after.get(k, whole[k]) != whole[k]]
        return f'forgot {lost}' if lost else None
    for k in range(0, len(pairs), 4):
        some = pairs[k:k + 4]
        why = life(some, 900000 + k)
        tried += len(some)
        if why:
            alone = [(pair, w) for pair in some if (w := life([pair], 950000 + k))]
            for (key, v), w in alone:
                miss(f"'{key}={json.dumps(v)[:60]}'", w)
            alone or miss(f'{k}', why, [(a, str(b)[:40]) for a, b in some])

def add_mixed(d, some):
    for n in some:
        p = web_plan(n)
        plans[n] = {**p, 'size': d.choice((0, 70000, MB, 5 * MB + 3, 12 * MB)), 'always': 0, 'short': False, 'pack': False, 'hops': p['hops'] if p['hops'] != 'loop' else 0, 'tag': 'strong' if p['tag'] == 'flip' else p['tag'], 'ranges': d.choice(('yes', 'yes', 'no')), 'slow': d.choice((0, 0.004, 0.02)), 'want': 'good'}
    cli('add', *[f'{W}/w/{n}/0/{plans[n]["path"]}' for n in some], t=60)

def all_arrived(i, some, story):
    cli('limit', 'off')
    for _ in range(4):
        cli('resume', '--all')
        settled(len(some), 25)
        if all(x['status'] == 'completed' for x in items() or [{'status': ''}]):
            break
    mine = {int(x['url'].split('/w/')[-1].split('/')[0]): x for x in items() or []}
    for n in some:
        x = mine.get(n)
        about = story, {k: v for k, v in plans[n].items() if k not in ('hop', 'i', 'part', 'seed')}
        why = 'lost from the list' if not x else f'{x["status"]}: {x.get("error")}' if x['status'] != 'completed' else web_right(x, plans[n])[0]
        why and miss(i, why, about)
    len(mine) == len(items() or []) == len(some) or miss(i, f'{len(items() or [])} entries for {len(some)} downloads', story)
    left = clear()
    left and miss(i, 'files left after removing everything', (story, sorted(left)[:4]))

DESKTOP = ['dbus-daemon', 'Xvfb', 'WebKitWebProcess', 'WebKitNetworkProcess']

def called(names):
    found = []
    for p in os.listdir('/proc'):
        if p.isdigit():
            try:
                name = open(f'/proc/{p}/comm').read().strip()
            except OSError:
                continue
            if any(name == n[:15] for n in names):
                found.append(int(p))
    return found

def moments():
    global tried
    fresh(maxConcurrent=8)
    site_up = Crowd(('127.0.0.1', 8098), Many)
    threading.Thread(target=site_up.serve_forever, daemon=True).start()
    ready()
    todo = [int(ONLY)] if ONLY else range(COUNT or 60)
    for i in todo:
        d = dice(i)
        some = [i * 10 + k for k in range(d.choice((1, 3, 6)))]
        add_mixed(d, some)
        story = []
        for _ in range(d.choice((1, 1, 2, 3))):
            pause = d.choice((0, 0, 0.03, 0.1, 0.3, 0.8, 1.6)) * d.random() * 2
            time.sleep(pause)
            what = d.choice(('kill', 'kill', 'kill', 'term', 'quit', 'freeze', 'pause', 'limit', 'twokills', 'hurry'))
            story.append((round(pause, 3), what))
            if what in ('kill', 'twokills', 'hurry'):
                kill()
                start()
                if what == 'twokills':
                    time.sleep(d.random() * 1.5)
                    kill()
                    start()
                if what == 'hurry':
                    start()
                up(60) or miss(i, 'did not start again', story)
            elif what in ('term', 'quit'):
                cli('quit') if what == 'quit' else [signalled(p, signal.SIGTERM) for p in pids()]
                wait(lambda: not pids(), 30, 0.05) or miss(i, 'did not close', story)
                start()
                up(60) or miss(i, 'did not start again', story)
            elif what == 'freeze':
                freeze(d.random())
            elif what == 'pause':
                cli('pause', '--all')
                d.random() < 0.5 and cli('resume', '--all')
            else:
                cli('limit', d.choice(('3M', '20M')))
                d.random() < 0.7 and cli('limit', 'off')
        all_arrived(i, some, story)
        tried += 1
        if not pids() or panics():
            miss(i, 'the app is gone' if not pids() else 'crashed', story)
            break
    quit_app() or miss(-1, 'did not close')

def frozen():
    global tried
    disk = Disk()
    fresh(maxConcurrent=8, downloadNotices=True, inAppNotices=False)
    site_up = Crowd(('127.0.0.1', 8098), Many)
    threading.Thread(target=site_up.serve_forever, daemon=True).start()
    ready()
    todo = [int(ONLY)] if ONLY else range(COUNT or 60)
    for i in todo:
        d = dice(i)
        some = [i * 10 + k for k in range(d.choice((1, 3, 6)))]
        add_mixed(d, some)
        story = []
        for asked in json.loads(os.environ.get('STORY') or 'null') or [None] * d.choice((1, 1, 2, 3)):
            time.sleep(d.choice((0, 0.1, 0.5, 1.5)) * d.random() * 2)
            who = d.sample(DESKTOP, d.choice((1, 1, 1, 2, 4)))
            what = d.choice(('watch', 'watch', 'pause', 'limit', 'show', 'term', 'quit'))
            long = d.choice((0.1, 0.5, 2, 5, 9))
            what, long, who = asked or (what, long, who)
            story.append((what, long, who))
            asleep = called(who)
            for p in asleep:
                signalled(p, signal.SIGSTOP)
            try:
                if what in ('term', 'quit'):
                    time.sleep(long / 3)
                    cli('quit') if what == 'quit' else [signalled(p, signal.SIGTERM) for p in pids()]
                    asked = time.time()
                    if not wait(lambda: not pids(), 16, 0.05):
                        closed = wait(lambda: not pids(), 40, 0.05)
                        took, held = time.time() - asked, disk.longest(asked)
                        if closed is not None and took - held < 16:
                            print(f'  the disk held up closing: {took:.1f} s, one write took {held:.1f} s', flush=True)
                        else:
                            lines = [re.sub('\x1b\\[[0-9;]*m', '', line)[11:150].strip() for line in open('/tmp/app.log', errors='replace') if 'multron_lib' in line]
                            miss(i, f'did not close in 16 s, {"then after " + str(round(took, 1)) + " s" if closed is not None else "nor in 56 s"}, longest write {held:.1f} s', (story, lines[-9:]))
                else:
                    if what == 'pause':
                        cli('pause', '--all')
                        cli('resume', '--all')
                    elif what == 'limit':
                        cli('limit', '20M')
                    elif what == 'show':
                        cli('open')
                    end = time.time() + long
                    while True:
                        items() is None and miss(i, f'does not answer, asked again: {cli("list")[::2]}', story)
                        if time.time() > end:
                            break
                        time.sleep(0.4)
            finally:
                for p in asleep:
                    signalled(p, signal.SIGCONT)
            if not pids():
                what in ('term', 'quit') or miss(i, 'the app is gone', story)
                start()
                up(60) or miss(i, 'did not start again', story)
        all_arrived(i, some, story)
        tried += 1
    quit_app() or miss(-1, 'did not close')

{'web': web, 'doors': doors, 'torrents': torrents, 'options': options, 'moments': moments, 'frozen': frozen}[KIND]()
report_many()
