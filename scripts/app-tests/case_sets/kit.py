from app import *
from swarm import *
import base64, collections, http.server, io, random, socket, threading, urllib.parse, zipfile
W = 'http://127.0.0.1:8098'
os.environ['RUST_LOG'] = 'info'
BASE = dict(autoUpdate=False, checkUpdatesOnStartup=False, torrentDht=False, torrentLsd=False, torrentUpnp=False, torrentPex=False, torrentEncryption='off', torrentPublicTrackers=False, historyWarn=False)
CASES = collections.defaultdict(list)
R = random.Random(21)
PDF = 'application/pdf'

def case(title, **conf):
    def keep(f):
        CASES[f.__name__.split('_')[0]].append((title, conf, f))
        return f
    return keep

def bits(n, size):
    return srv.data(sum(n.encode()), 0, size)

def right(n, size, seed=None):
    p = find(n)
    return bool(p) and os.path.getsize(p) == size and sha(p) == srv.digest(sum(n.encode()) if seed is None else seed, size)

def last():
    x = (items() or [{}])[-1]
    return f"{x.get('name')}: {x.get('status')} {x.get('error') or ''}"[:200]

def all_are(n, *states):
    now = items() or []
    return len(now) >= n and all((x['status'] in states for x in now))

def end(n=1, s=30):
    return wait(lambda: all_are(n, 'completed', 'failed'), s) is not None and items()[-1]['status']

class Web(http.server.BaseHTTPRequestHandler):
    protocol_version = 'HTTP/1.1'
    routes = {}
    seen = []

    def log_message(self, *a):
        pass

    def do_HEAD(self):
        self.go()

    def do_GET(self):
        self.go()

    def do_POST(self):
        self.go()

    def go(self):
        whole = self.path
        self.proxied = whole.startswith('http://')
        if self.proxied:
            whole = '/' + whole.split('/', 3)[3]
        self.where = whole
        Web.seen.append((self.command, whole, {k.lower(): v for k, v in self.headers.items()}, self.proxied))
        self.count = sum((1 for x in Web.seen if x[1] == whole))
        key = whole.strip('/').split('/')[0].split('?')[0]
        try:
            f = Web.routes.get(key)
            f(self) if f else self.send(b'no', 404)
        except OSError:
            self.close_connection = True

    def send(self, body, code=200, ranges=True, length=None, etag='"a"', **headers):
        a, e, size = 0, len(body) - 1, len(body)
        r = self.headers.get('range')
        if r and ranges and code == 200 and size:
            x, _, y = r.split('=')[1].partition('-')
            a, e = int(x or 0), min(int(y), size - 1) if y else size - 1
            if a >= size:
                a, e, code = 0, -1, 416
            else:
                code = 206
        self.send_response(code)
        head = {'content_type': 'application/octet-stream', 'content_length': str(e - a + 1 if length is None else length)}
        if ranges:
            head['accept_ranges'] = 'bytes'
        if etag:
            head['etag'] = etag
        if code == 206:
            head['content_range'] = f'bytes {a}-{e}/{size}'
        head.update(headers)
        for k, v in head.items():
            v is not None and self.send_header(k.replace('_', '-'), v)
        self.end_headers()
        if self.command != 'HEAD':
            self.wfile.write(body[a:e + 1])

class Site(http.server.ThreadingHTTPServer):
    daemon_threads = True
    request_queue_size = 256

    def handle_error(self, *a):
        pass

def site(port=8098, host='127.0.0.1'):
    w = Site((host, port), Web)
    threading.Thread(target=w.serve_forever, daemon=True).start()
    return w

def fetch(answer, n='x.bin', size=3 * MB, s=30, path=None, extra=(), want='completed', check=None):
    key = path or 'r' + str(len(Web.routes))
    Web.routes[key.split('/')[0]] = answer
    before = len(items() or [])
    c = cli('add', *extra, f'{W}/{key}/{n}' if path is None else f'{W}/{path}', t=60)
    if c[0]:
        return None if want == 'refused' else f'not accepted: {(c[1] + c[2])[:160]}'
    if want == 'refused':
        return f'was accepted: {last()}' if end(before + 1, s) != 'failed' else None
    got = end(before + 1, s)
    if want == 'failed':
        return None if got == 'failed' and items()[-1].get('error') else f'{got}: {last()}'
    if want == 'honest' and got == 'failed':
        return None if items()[-1].get('error') else 'failed without a reason'
    if got != 'completed':
        return f'{got}: {last()}'
    if check:
        return check()
    return None if right(n, size) else f'wrong file: {find(n) and os.path.getsize(find(n))} of {size}, {last()}'

def sized(answer, n, size, **k):
    return fetch(answer, n, size, **k)

def add(n, size=MB, route=None, *extra):
    Web.routes.setdefault('ok', lambda h: h.send(bits(h.where.split('?')[0].rsplit('/', 1)[1], int(h.where.split('/')[2]))))
    return cli('add', *extra, f'{W}/{route or "ok"}/{size}/{n}')

def traces(word):
    return [os.path.relpath(os.path.join(r, f), HOME) for root in (DATA, CONF, CACHE) for r, _, fs in os.walk(root) for f in fs if word.encode() in open(os.path.join(r, f), 'rb').read()]

def archive(entries):
    b = io.BytesIO()
    with zipfile.ZipFile(b, 'w', zipfile.ZIP_DEFLATED) as z:
        for n, d in entries:
            z.writestr(n, d)
    return b.getvalue()

def bt(n=1, s=60):
    return wait(lambda: all_are(n, 'completed'), s) is not None
