from case_sets.kit import *
import gzip, struct
LISTEN = [0]

def raw(h, head, body=b''):
    h.wfile.write(head.encode('latin-1') + body)
    h.close_connection = True

def named(value, fits):
    def go(h):
        b = bits('x.bin', MB)
        h.send_response(200)
        h.send_header('content-length', str(len(b)))
        h._headers_buffer.append(b'content-disposition: ' + value + b'\r\n')
        h.end_headers()
        h.command != 'HEAD' and h.wfile.write(b)

    def check():
        got = [os.path.join(r, f) for r, _, fs in os.walk(DOWN) for f in fs]
        if len(got) != 1 or sha(got[0]) != srv.digest(sum(b'x.bin'), MB):
            return f'{got}, {last()}'
        return None if fits(os.path.basename(got[0]), os.path.dirname(got[0])) else got
    return fetch(go, n='get.php', check=check)

@case('a compressed answer nobody asked for')
def web_gzip():
    b = b'text ' * 200000
    z = gzip.compress(b)
    ends = lambda: None if find('t.txt') and open(find('t.txt'), 'rb').read() in (b, z) else last()
    return fetch(lambda h: h.send(z, ranges=False, etag=None, content_encoding='gzip', content_type='text/plain'), n='t.txt', check=ends)

@case('a file name in the new style wins')
def web_starname():
    return named(b"attachment; filename=\"plain.bin\"; filename*=UTF-8''g%C3%BCzel%20%E9%9B%AA.bin", lambda n, d: n == 'güzel 雪.bin')

@case('a file name cannot leave the folder')
def web_evilname():
    for v in (b'attachment; filename="../../../../tmp/evil.bin"', b'attachment; filename="/etc/evil.bin"', b"attachment; filename*=UTF-8''..%2F..%2Fevil.bin", b'attachment; filename="..\\..\\evil.bin"'):
        p = named(v, lambda n, d: d == DOWN or d.startswith(DOWN + '/'))
        if p:
            return v, p
        cli('remove', items()[0]['id'], '--delete-files')
        wait(lambda: not items(), 5)
    return [f for f in ('/tmp/evil.bin', '/etc/evil.bin', HOME + '/evil.bin', '/evil.bin') if os.path.exists(f)]

@case('names of only dots, spaces or nothing')
def web_dotname():
    for v in (b'attachment; filename=".."', b'attachment; filename="   "', b'attachment; filename=""', b'attachment; filename=".bashrc"', b'attachment'):
        p = named(v, lambda n, d: n.strip(' .') and not n.startswith('.'))
        if p:
            return v, p
        cli('remove', items()[0]['id'], '--delete-files')
        wait(lambda: not items(), 5)

@case('a file name of 600 letters')
def web_longname():
    return named(b'attachment; filename="' + b'long' * 150 + b'.bin"', lambda n, d: len(n.encode()) <= 255 and n.endswith('.bin'))

@case('a file name of 200 foreign letters')
def web_longforeign():
    return named(b"attachment; filename*=UTF-8''" + b'%E9%9B%AA' * 200 + b'.bin', lambda n, d: len(n.encode()) <= 255 and n.endswith('.bin'))

@case('control characters and a turned-around name')
def web_ctrlname():
    return named(b"attachment; filename*=UTF-8''a%00b%0Ac%1B%5B31m%E2%80%AEgpj.bin", lambda n, d: not any((ord(c) < 32 or c == '\u202e' for c in n)))

@case('HEAD tells another size than GET')
def web_headlies():
    return fetch(lambda h: h.send(b'', length=999) if h.command == 'HEAD' else h.send(bits('x.bin', 20 * MB)), size=20 * MB)

@case('weak version tags')
def web_weaktag():
    return fetch(lambda h: h.send(bits('x.bin', 30 * MB), etag='W/"abc"'), size=30 * MB)

@case('parts wrapped in a multipart answer never end up in the file')
def web_multipart():
    def go(h):
        b = bits('x.bin', 12 * MB)
        r = h.headers.get('range')
        if not r or h.command == 'HEAD':
            return h.send(b)
        a, _, e = r.split('=')[1].partition('-')
        a, e = int(a), min(int(e), len(b) - 1) if e else len(b) - 1
        part = f'--zz\r\ncontent-type: a/b\r\ncontent-range: bytes {a}-{e}/{len(b)}\r\n\r\n'.encode() + b[a:e + 1] + b'\r\n--zz--\r\n'
        h.send_response(206)
        h.send_header('content-type', 'multipart/byteranges; boundary=zz')
        h.send_header('content-length', str(len(part)))
        h.end_headers()
        h.wfile.write(part)
    return fetch(go, size=12 * MB, s=60)

@case('the server forgets how to continue after a pause')
def web_resume200():
    b = bits('x.bin', 50 * MB)
    ranges = [True]
    Web.routes['r'] = lambda h: h.send(b, ranges=ranges[0])
    cli('limit', '8M')
    cli('add', W + '/r/x.bin')
    wait(lambda: (items()[0].get('downloaded') or 0) > 10 * MB, 20)
    cli('pause', items()[0]['id'])
    time.sleep(1)
    ranges[0] = False
    cli('limit', 'off')
    cli('resume', items()[0]['id'])
    return None if end() == 'completed' and right('x.bin', 50 * MB) else last()

@case('the file grows while the download is paused')
def web_grows():
    size = [40 * MB]
    Web.routes['g'] = lambda h: h.send(bits('x.bin', size[0]), etag=None)
    cli('limit', '8M')
    cli('add', W + '/g/x.bin')
    wait(lambda: (items()[0].get('downloaded') or 0) > 10 * MB, 20)
    cli('pause', items()[0]['id'])
    time.sleep(1)
    size[0] = 55 * MB
    cli('limit', 'off')
    cli('resume', items()[0]['id'])
    got = end(1, 40)
    return None if got == 'failed' or right('x.bin', 55 * MB) or right('x.bin', 40 * MB) else (last(), os.path.getsize(find('x.bin')))

@case('a refusal behind a redirect is told')
def web_cookiehop():
    Web.routes['real'] = lambda h: h.send(bits('x.bin', 3 * MB)) if 'pass=1' in h.headers.get('cookie', '') else h.send(b'no', 403)
    return fetch(lambda h: h.send(b'', 302, set_cookie='pass=1; Path=/', location='/real/x.bin'), want='failed')

@case('a password is not given to another server')
def web_authleak():
    got = []
    site(8093, '127.0.0.2')
    Web.routes['far'] = lambda h: (got.append(h.headers.get('authorization')), h.send(bits('x.bin', MB)))
    Web.routes['near'] = lambda h: h.send(b'', 302, location='http://127.0.0.2:8093/far/x.bin')
    cli('add', 'http://anna:secret@127.0.0.1:8098/near/x.bin')
    return None if end() == 'completed' and right('x.bin', MB) and got and not any(got) else (last(), got[:2])

@case('three hundred small files')
def web_manysmall():
    names = [f's{i}.bin' for i in range(300)]
    Web.routes['ok'] = lambda h: h.send(bits(h.where.rsplit('/', 1)[1], 3000 + int(h.where.split('/')[2])))
    for k in range(0, 300, 100):
        cli('add', *[f'{W}/ok/{i}/{names[i]}' for i in range(k, k + 100)], t=60)
    got = end(300, 90)
    wrong = [n for i, n in enumerate(names) if not right(n, 3000 + i)]
    return None if got == 'completed' and not wrong else (last(), len(wrong), wrong[:4])

@case('headers that arrive letter by letter')
def web_slowhead():
    def go(h):
        b = bits('x.bin', MB)
        for c in f'HTTP/1.1 200 OK\r\ncontent-length: {len(b)}\r\n\r\n':
            h.wfile.write(c.encode())
            time.sleep(0.03)
        h.command != 'HEAD' and h.wfile.write(b)
    return fetch(go, size=MB, s=40)

@case('early hints before the answer')
def web_hints():
    def go(h):
        h.wfile.write(b'HTTP/1.1 103 Early Hints\r\nlink: </a>; rel=preload\r\n\r\n')
        h.send(bits('x.bin', 3 * MB))
    return fetch(go)

@case('the server closes after every answer')
def web_close():
    def go(h):
        h.close_connection = True
        h.send(bits('x.bin', 30 * MB), connection='close')
    return fetch(go, size=30 * MB)

@case('two different lengths in one answer', retries=1)
def web_conflict():
    b = bits('x.bin', MB)
    return fetch(lambda h: raw(h, f'HTTP/1.1 200 OK\r\ncontent-length: {MB}\r\ncontent-length: {MB // 2}\r\n\r\n', b), size=MB, want='honest', s=130)

@case('a negative or silly length')
def web_silly():
    for v in ('-5', 'abc', '99999999999999999999999', str(1 << 62)):
        k = f'silly{len(Web.routes)}'
        Web.routes[k] = lambda h, v=v: raw(h, f'HTTP/1.1 200 OK\r\ncontent-length: {v}\r\n\r\n', bytes(5000))
        cli('add', f'{W}/{k}/{k}.bin', t=60)
        time.sleep(2)
        if items() is None or len(pids()) != 1:
            return v, 'the app is gone'
    time.sleep(3)
    wrong = [(x['name'], x['status']) for x in items() if x['status'] == 'completed' and os.path.getsize(find(x['name'])) != 5000]
    return wrong

@case('a broken piece length', retries=1)
def web_badchunk():
    return fetch(lambda h: raw(h, 'HTTP/1.1 200 OK\r\ntransfer-encoding: chunked\r\n\r\n', b'5\r\nhello\r\nZZZ\r\nxx'), want='failed', s=130)

@case('pieces with extras and endings')
def web_trailer():
    def go(h):
        b = bits('x.bin', MB)
        h.wfile.write(b'HTTP/1.1 200 OK\r\ntransfer-encoding: chunked\r\ntrailer: x-sum\r\n\r\n')
        if h.command != 'HEAD':
            h.wfile.write(b'%x;name="a;b"\r\n' % len(b) + b + b'\r\n0\r\nx-sum: 5\r\n\r\n')
        h.close_connection = True
    return fetch(go, size=MB)

@case('ninety headers')
def web_headers():
    return fetch(lambda h: h.send(bits('x.bin', MB), **{f'x_{i}': 'v' * 100 for i in range(90)}), size=MB)

@case('the name is only in the question part')
def web_queryname():
    Web.routes['dl'] = lambda h: h.send(bits('x.bin', MB))
    cli('add', W + '/dl/get.php?file=report%202026.bin&x=1')
    got = end()
    names = [f for _, _, fs in os.walk(DOWN) for f in fs]
    return None if got == 'completed' and len(names) == 1 and os.path.getsize(find(names[0])) == MB else (last(), names)

@case('a redirect without an address')
def web_nolocation():
    return fetch(lambda h: h.send(b'', 302), want='failed', s=60)

@case('answers without a file')
def web_nocontent():
    for code in (204, 205, 304, 202):
        p = fetch(lambda h, code=code: raw(h, f'HTTP/1.1 {code} X\r\ncontent-length: 0\r\n\r\n'), n=f'n{code}.bin', want='honest', s=60, check=lambda: None)
        if p:
            return code, p

@case('the connection closes three times before a word')
def web_aborts():
    def go(h):
        if h.count <= 3:
            h.close_connection = True
            return h.connection.shutdown(socket.SHUT_RDWR)
        h.send(bits('x.bin', 3 * MB))
    return fetch(go, s=60)

@case('too many requests, wait two seconds')
def web_429():
    return fetch(lambda h: h.send(b'', 429, retry_after='2') if h.count <= 2 else h.send(bits('x.bin', 3 * MB)), s=60)

@case('too many requests in the middle of the parts')
def web_429middle():
    gate = threading.Semaphore(2)

    def go(h):
        if not gate.acquire(blocking=False):
            return h.send(b'', 429, retry_after='1')
        try:
            h.send(bits('x.bin', 40 * MB))
            time.sleep(0.05)
        finally:
            gate.release()
    return fetch(go, size=40 * MB, s=90)

@case('an address of 7000 letters')
def web_longurl():
    Web.routes['long'] = lambda h: h.send(bits('x.bin', MB))
    cli('add', f'{W}/long/x.bin?token={"ab1" * 2300}')
    return None if end() == 'completed' and right('x.bin', MB) else last()

@case('the server starts a few seconds later')
def web_closedport():
    Web.routes['later'] = lambda h: h.send(bits('x.bin', 3 * MB))
    c = cli('add', 'http://127.0.0.1:8092/later/x.bin', t=60)
    time.sleep(3)
    site(8092)
    if c[0]:
        return None if not items() else (c, last())
    return None if end(1, 60) == 'completed' and right('x.bin', 3 * MB) else last()

@case('a server name that does not exist')
def web_nodns():
    c = cli('add', 'http://nothing.invalid/x.bin', t=60)
    if c[0]:
        return None
    time.sleep(5)
    x = items()[0]
    cli('remove', x['id'])
    return None if x['status'] in ('active', 'failed') and not find('x.bin') and quit_app() is not None else last()

@case('addresses the app must not take')
def web_schemes():
    for u in ('file:///etc/passwd', 'javascript:alert(1)', 'data:text/plain,hi', 'ftp://127.0.0.1/x', 'http://', 'https://[::', 'http:///x', '', ' ', 'about:blank'):
        c = cli('add', u)
        if c[0] == 0:
            time.sleep(1)
            if any((x['status'] == 'completed' for x in items())):
                return u, last()
    return None if not find('passwd') else 'a file of this computer was copied'

@case('the server gives at most one megabyte per request')
def web_capped():
    def go(h):
        b = bits('x.bin', 24 * MB)
        r = h.headers.get('range')
        if not r:
            return h.send(b)
        a, _, e = r.split('=')[1].partition('-')
        a = int(a)
        e = min(int(e) if e else len(b) - 1, a + MB - 1, len(b) - 1)
        h.send_response(206)
        h.send_header('content-length', str(e - a + 1))
        h.send_header('content-range', f'bytes {a}-{e}/{len(b)}')
        h.end_headers()
        h.command != 'HEAD' and h.wfile.write(b[a:e + 1])
    return fetch(go, size=24 * MB, want='honest', s=60)

@case('the same address three times')
def web_twice():
    Web.routes['ok'] = lambda h: h.send(bits('x.bin', 20 * MB))
    codes = [cli('add', *extra, W + '/ok/x.bin')[0] for extra in ((), (), ('--again',))]
    got = end(2, 40)
    files = [f for _, _, fs in os.walk(DOWN) for f in fs]
    good = all((sha(os.path.join(DOWN, f)) == srv.digest(sum(b'x.bin'), 20 * MB) for f in files))
    return None if codes[1] != 0 and len(items()) == 2 == len(files) and good and got == 'completed' else (codes, files, last())

@case('one connection is far slower than the others')
def web_lame():
    def go(h):
        b = bits('x.bin', 48 * MB)
        r = h.headers.get('range') or 'bytes=0-'
        a, _, e = r.split('=')[1].partition('-')
        a, e = int(a), min(int(e), len(b) - 1) if e else len(b) - 1
        h.send_response(206)
        h.send_header('content-length', str(e - a + 1))
        h.send_header('content-range', f'bytes {a}-{e}/{len(b)}')
        h.send_header('etag', '"a"')
        h.end_headers()
        if h.command == 'HEAD':
            return
        step, nap = (4096, 0.1) if h.count == 4 else (262144, 0.02)
        while a <= e:
            h.wfile.write(b[a:min(a + step, e + 1)])
            a += step
            time.sleep(nap)
    return fetch(go, size=48 * MB, s=60)

@case('a file of 700 MB')
def web_large():
    Web.routes['big'] = lambda h: big(h, 700 * MB)
    cli('add', W + '/big/x.bin')
    return None if end(1, 80) == 'completed' and right('x.bin', 700 * MB) else last()

def big(h, size):
    a, e, code = 0, size - 1, 200
    r = h.headers.get('range')
    if r:
        x, _, y = r.split('=')[1].partition('-')
        a, e, code = int(x), min(int(y), size - 1) if y else size - 1, 206
    h.send_response(code)
    h.send_header('accept-ranges', 'bytes')
    h.send_header('etag', '"b"')
    h.send_header('content-length', str(e - a + 1))
    if code == 206:
        h.send_header('content-range', f'bytes {a}-{e}/{size}')
    h.end_headers()
    while h.command != 'HEAD' and a <= e:
        k = min(MB, e - a + 1)
        h.wfile.write(srv.data(sum(b'x.bin'), a, k))
        a += k

@case('pieces without a stated size stop in the middle')
def web_chunkcut():
    body = bits('cc.bin', 6 * MB)
    tries = []

    def answer(h):
        tries.append(1)
        h.send_response(200)
        h.send_header('transfer-encoding', 'chunked')
        h.end_headers()
        for k in range(0, len(body), 65536):
            if len(tries) < 3 and k > 2 * MB:
                h.close_connection = True
                h.connection.shutdown(socket.SHUT_RDWR)
                return
            piece = body[k:k + 65536]
            h.wfile.write(b'%x\r\n' % len(piece) + piece + b'\r\n')
        h.wfile.write(b'0\r\n\r\n')
    return fetch(answer, 'cc.bin', 6 * MB, 60)
