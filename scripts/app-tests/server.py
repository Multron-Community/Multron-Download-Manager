import http.server, socketserver, threading, time, random, hashlib, struct, json, sys, os, socket, collections
MB = 1 << 20
BLOCK = random.Random(5).randbytes(MB)

def data(seed, off, n):
    out = bytearray()
    while n > 0:
        b = off // MB
        i = off % MB
        head = struct.pack('>QQ', seed, b)
        blk = head + BLOCK[16:]
        part = blk[i:i + n]
        out += part
        off += len(part)
        n -= len(part)
    return bytes(out)

def digest(seed, size):
    h = hashlib.sha256()
    o = 0
    while o < size:
        n = min(MB, size - o)
        h.update(data(seed, o, n))
        o += n
    return h.hexdigest()
hits = collections.Counter()
state = {}
R = random.Random(int(os.environ.get('SEED') or 7))
FILES = os.environ.get('FILES', '/srv/files')

class H(http.server.BaseHTTPRequestHandler):
    protocol_version = 'HTTP/1.1'

    def log_message(self, *a):
        pass

    def do_HEAD(self):
        self.serve(True)

    def do_GET(self):
        self.serve(False)

    def text(self, code, body, kind='text/html', extra={}):
        b = body.encode()
        self.send_response(code)
        self.send_header('content-type', kind)
        self.send_header('content-length', str(len(b)))
        for k, v in extra.items():
            self.send_header(k, v)
        self.end_headers()
        if self.command != 'HEAD':
            self.wfile.write(b)

    def serve(self, head):
        p = self.path.split('?')[0].strip('/').split('/')
        if p[0] == 'hits':
            return self.text(200, json.dumps(hits), 'application/json')
        if p[0] == 'announce':
            hits['announce'] += 1
            b = b'd8:intervali60e5:peers12:' + bytes([127, 0, 0, 1]) + 7001 .to_bytes(2, 'big') + bytes([127, 0, 0, 1]) + 7002 .to_bytes(2, 'big') + b'e'
            self.send_response(200)
            self.send_header('content-length', str(len(b)))
            self.end_headers()
            self.wfile.write(b)
            return
        if p[0] == 'static':
            return self.static('/'.join(p[1:]), head)
        if p[0] != 'f':
            return self.text(404, 'no')
        mode, size, name = (p[1], int(p[2]), p[3])
        hits[mode + '/' + name] += 1
        n = hits[mode + '/' + name]
        seed = sum(name.encode())
        if mode == 'redirect':
            self.send_response(302)
            self.send_header('location', f'/f/ok/{size}/{name}')
            self.send_header('content-length', '0')
            self.end_headers()
            return
        if mode == 'gone' or (mode == 'goneafter' and n > 3):
            return self.text(404, 'gone')
        if mode == 'busy' and R.random() < 0.4:
            return self.text(503, 'busy', extra={'retry-after': '1'})
        if mode == 'limit':
            with lock:
                state[name] = state.get(name, 0) + 1
                over = state[name] > 2
            try:
                if over:
                    return self.text(429, 'too many', extra={'retry-after': '1'})
                return self.body(mode, size, name, seed, n, head)
            finally:
                with lock:
                    state[name] -= 1
        if mode == 'loginlater' and n > 4 and (n % 3 == 0):
            return self.text(200, '<html><body>Please sign in</body></html>')
        self.body(mode, size, name, seed, n, head)

    def body(self, mode, size, name, seed, n, head):
        rng = self.headers.get('range')
        a, b = (0, size - 1)
        part = False
        ranges = mode not in ('norange', 'nolen')
        if rng and ranges:
            s, _, e = rng.split('=')[1].partition('-')
            if s == '':
                a = size - int(e)
            else:
                a = int(s)
                b = min(int(e), size - 1) if e else size - 1
            if a >= size:
                return self.text(416, '', extra={'content-range': f'bytes */{size}'})
            part = True
        etag = f'"{seed}"'
        modified = 'Mon, 01 Dec 2025 00:00:00 GMT'
        if mode == 'changes' and n > 6:
            seed += 1
            etag = f'"{seed}"'
            modified = 'Tue, 22 Dec 2026 00:00:00 GMT'
        self.send_response(206 if part else 200)
        self.send_header('content-type', 'application/octet-stream')
        if mode != 'noetag':
            self.send_header('etag', etag)
            self.send_header('last-modified', modified)
        if ranges:
            self.send_header('accept-ranges', 'bytes')
        if part:
            self.send_header('content-range', f'bytes {a}-{b}/{size}')
        left = b - a + 1
        if mode == 'nolen':
            self.send_header('connection', 'close')
            self.close_connection = True
        else:
            self.send_header('content-length', str(left))
        self.end_headers()
        if head:
            return
        sent = 0
        limit = None
        if mode == 'cut':
            limit = R.randint(200000, 3 * MB)
        if mode == 'stall':
            limit = R.randint(200000, 3 * MB)
        rate = {'slow': 600000}.get(mode)
        shared = {'steady': 4 * MB, 'changes': 4 * MB}.get(mode)
        try:
            while left > 0:
                k = min(65536, left)
                if limit is not None and sent + k > limit:
                    if mode == 'stall':
                        time.sleep(45)
                    self.close_connection = True
                    self.connection.shutdown(socket.SHUT_RDWR)
                    return
                self.wfile.write(data(seed, a, k))
                a += k
                left -= k
                sent += k
                if rate:
                    time.sleep(k / rate)
                if shared:
                    with lock:
                        now = time.time()
                        free = max(pace.get(name, 0), now) + k / shared
                        pace[name] = free
                    time.sleep(max(0, free - now))
        except OSError:
            self.close_connection = True

    def static(self, name, head):
        path = os.path.join(FILES, name)
        if not os.path.isfile(path):
            return self.text(404, 'no')
        size = os.path.getsize(path)
        a = 0
        rng = self.headers.get('range')
        if rng:
            a = int(rng.split('=')[1].split('-')[0])
        hits['static/' + name] += 1
        self.send_response(206 if rng else 200)
        self.send_header('content-length', str(size - a))
        if rng:
            self.send_header('content-range', f'bytes {a}-{size - 1}/{size}')
        self.end_headers()
        if head:
            return
        cut = int(float(os.environ.get('CUT', '0')))
        rate = float(os.environ.get('RATE', '0'))
        sent = 0
        with open(path, 'rb') as f:
            f.seek(a)
            try:
                while True:
                    b = f.read(65536)
                    if not b:
                        return
                    if cut and size > MB and (sent + len(b) > cut):
                        self.close_connection = True
                        self.connection.shutdown(socket.SHUT_RDWR)
                        return
                    self.wfile.write(b)
                    sent += len(b)
                    if rate and size > MB:
                        time.sleep(len(b) / rate)
            except OSError:
                self.close_connection = True
lock = threading.Lock()
pace = {}

class S(socketserver.ThreadingMixIn, http.server.HTTPServer):

    def handle_error(self, *a):
        pass
    daemon_threads = True
    request_queue_size = 256
    allow_reuse_address = True
if __name__ == '__main__':
    S(('127.0.0.1', int(sys.argv[1])), H).serve_forever()
