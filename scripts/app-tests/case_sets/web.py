from case_sets.kit import *

@case('an answer in pieces without a length')
def web_chunked():
    def go(h):
        b = bits('x.bin', 3 * MB)
        h.send_response(200)
        h.send_header('transfer-encoding', 'chunked')
        h.end_headers()
        if h.command != 'HEAD':
            for i in range(0, len(b), 70000):
                k = b[i:i + 70000]
                h.wfile.write(b'%x\r\n' % len(k) + k + b'\r\n')
            h.wfile.write(b'0\r\n\r\n')
    return fetch(go)

@case('an answer in pieces that breaks off is never called finished')
def web_chunkcut():
    def go(h):
        h.send_response(200)
        h.send_header('transfer-encoding', 'chunked')
        h.end_headers()
        if h.command != 'HEAD':
            h.wfile.write(b'11170\r\n' + bytes(70000) + b'\r\n')
            h.close_connection = True
            h.connection.shutdown(socket.SHUT_RDWR)
    p = fetch(go, want='failed', s=60)
    return p if p and p.startswith('completed') else None

@case('a server that starts at the wrong place')
def web_wrongstart():
    def go(h):
        b = bits('x.bin', 24 * MB)
        r = h.headers.get('range')
        if not r:
            return h.send(b)
        a = int(r.split('=')[1].split('-')[0])
        a = max(0, a - 1000)
        h.send_response(206)
        h.send_header('content-length', str(len(b) - a))
        h.send_header('content-range', f'bytes {a}-{len(b) - 1}/{len(b)}')
        h.end_headers()
        h.command != 'HEAD' and h.wfile.write(b[a:])
    return fetch(go, size=24 * MB, want='honest', s=60)

@case('a file shorter than the server says is never called finished')
def web_short():
    def go(h):
        h.send(bits('x.bin', MB), length=2 * MB, ranges=False)
        h.close_connection = True
    p = fetch(go, want='failed', s=70)
    return p if p and p.startswith('completed') else None

@case('more bytes than announced are cut off')
def web_more():
    def go(h):
        h.send(bits('x.bin', MB) + b'extra' * 9000, length=MB, ranges=False)
        h.close_connection = True
    return fetch(go, size=MB)

@case('eight redirects in a row')
def web_redirects():
    def go(h):
        k = int(h.where.split('k=')[1]) if 'k=' in h.where else 0
        if k == 8:
            return h.send(bits('x.bin', 3 * MB))
        h.send(b'', 302, location=f'{h.where.split("?")[0]}?k={k + 1}')
    return fetch(go)

@case('redirects in a circle end with an error')
def web_circle():
    return fetch(lambda h: h.send(b'', 302, location=h.where), want='failed')

@case('a redirect with only a part of the address')
def web_relative():
    Web.routes['real'] = lambda h: h.send(bits('x.bin', 3 * MB))
    return fetch(lambda h: h.send(b'', 307, location='../real/x.bin'))

@case('a redirect to a program address is refused')
def web_badscheme():
    return fetch(lambda h: h.send(b'', 302, location='file:///etc/passwd'), want='failed')

@case('a server that does not know HEAD')
def web_nohead():
    return fetch(lambda h: h.send(b'', 405) if h.command == 'HEAD' else h.send(bits('x.bin', 3 * MB)))

@case('a server that never answers HEAD')
def web_hanghead():
    def go(h):
        if h.command == 'HEAD':
            time.sleep(60)
        h.send(bits('x.bin', 3 * MB))
    return fetch(go, s=60)

@case('a server that refuses parts of a file')
def web_norange():
    return fetch(lambda h: h.send(b'no', 403) if h.headers.get('range') else h.send(bits('x.bin', 30 * MB), ranges=False), size=30 * MB, s=60)

@case('a new version tag in every answer')
def web_tags():
    return fetch(lambda h: h.send(bits('x.bin', 30 * MB), etag=f'"{time.time()}"'), size=30 * MB, s=60)

@case('no version tag at all')
def web_notag():
    return fetch(lambda h: h.send(bits('x.bin', 30 * MB), etag=None), size=30 * MB)

@case('an empty file')
def web_empty():
    return fetch(lambda h: h.send(b''), size=0)

@case('a file of one byte')
def web_onebyte():
    return fetch(lambda h: h.send(bits('x.bin', 1)), size=1)

@case('sizes just around the edges of the parts', threads=8)
def web_edges():
    for i, size in enumerate((8 * MB, 8 * MB - 1, 8 * MB + 1, 32 * MB, 32 * MB + 7, 64 * MB - 1)):
        n = f'e{i}.bin'
        p = sized(lambda h, n=n, size=size: h.send(bits(n, size)), n, size)
        if p:
            return f'{size}: {p}'

@case('an answer that begins after eight seconds')
def web_late():
    def go(h):
        time.sleep(8)
        h.send(bits('x.bin', 3 * MB))
    return fetch(go, s=70)

@case('an answer that drips and then flows')
def web_drip():
    def go(h):
        b = bits('x.bin', 3 * MB)
        h.send(b[:0], length=len(b), ranges=False)
        if h.command != 'HEAD':
            for i in range(30):
                h.wfile.write(b[i:i + 1])
                time.sleep(0.1)
            h.wfile.write(b[30:])
    return fetch(go, s=40)

@case('two server errors and then the file')
def web_errors():
    return fetch(lambda h: h.send(b'oops', 500) if h.count < 3 else h.send(bits('x.bin', 3 * MB)), s=60)

@case('come back later, with a date')
def web_retrydate():
    from email.utils import formatdate
    return fetch(lambda h: h.send(b'wait', 503, retry_after=formatdate(time.time() + 3, usegmt=True)) if h.count < 3 else h.send(bits('x.bin', 3 * MB)), s=60)

@case('a server that turns browsers away')
def web_nobrowser():
    return fetch(lambda h: h.send(b'no', 403) if 'Mozilla' in h.headers.get('user-agent', '') else h.send(bits('x.bin', 3 * MB)), s=60)

@case('a very old server')
def web_old():
    def go(h):
        h.protocol_version = 'HTTP/1.0'
        h.send(bits('x.bin', 3 * MB), ranges=False)
        h.close_connection = True
    return fetch(go)

@case('every third connection is dropped')
def web_drops():
    def go(h):
        if h.count % 3 == 2:
            h.close_connection = True
            return h.connection.shutdown(socket.SHUT_RDWR)
        h.send(bits('x.bin', 40 * MB))
    return fetch(go, size=40 * MB, s=60)

@case('only one connection at a time')
def web_single():
    gate = threading.Semaphore(1)

    def go(h):
        if not gate.acquire(blocking=False):
            h.close_connection = True
            return h.connection.shutdown(socket.SHUT_RDWR)
        try:
            h.send(bits('x.bin', 24 * MB))
        finally:
            gate.release()
    return fetch(go, size=24 * MB, s=80)

@case('parts without a total size')
def web_star():
    def go(h):
        b = bits('x.bin', 24 * MB)
        r = h.headers.get('range')
        if not r:
            return h.send(b)
        a, _, e = r.split('=')[1].partition('-')
        a, e = int(a), min(int(e), len(b) - 1) if e else len(b) - 1
        h.send_response(206)
        h.send_header('content-length', str(e - a + 1))
        h.send_header('content-range', f'bytes {a}-{e}/*')
        h.end_headers()
        h.command != 'HEAD' and h.wfile.write(b[a:e + 1])
    return fetch(go, size=24 * MB, want='honest', s=60)

@case('very long headers')
def web_bigheader():
    return fetch(lambda h: h.send(bits('x.bin', 3 * MB), set_cookie='a=' + 'b' * 50000), want='honest', s=60)

@case('a sign-in page instead of the archive is not kept as an archive')
def web_login():
    p = fetch(lambda h: h.send(b'<!doctype html><html><title>Sign in</title><form><input type=password></form></html>', content_type='text/html', ranges=False), n='big.zip', want='honest', check=lambda: None)
    f = find('big.zip')
    if p:
        return None if 'opens a web page' in p else p
    return f'saved as {f}, {last()}' if f and items()[-1]['status'] == 'completed' and not items()[-1].get('typeMismatch') else None

@case('a file name in an old encoding')
def web_oldname():
    def go(h):
        b = bits('x.bin', MB)
        h.send_response(200)
        h.send_header('content-length', str(len(b)))
        h._headers_buffer.append('content-disposition: attachment; filename="caf\xe9 men\xfc.bin"\r\n'.encode('latin-1'))
        h.end_headers()
        h.command != 'HEAD' and h.wfile.write(b)
    return fetch(go, check=lambda: None if any((sha(os.path.join(r, f)) == srv.digest(sum(b'x.bin'), MB) and f.endswith('.bin') for r, _, fs in os.walk(DOWN) for f in fs)) else os.listdir(DOWN))

@case('an address with spaces and foreign letters')
def web_oddpath():
    Web.routes['odd'] = lambda h: h.send(bits('x.bin', MB))
    c = cli('add', W + '/odd/ş ü 雪/a%2Fb/x.bin?name=ö&b=1 2#part')
    return None if end() == 'completed' and right('x.bin', MB) else (c, last())

@case('user name and password in the address')
def web_userpass():
    want = 'Basic ' + base64.b64encode(b'anna:p@ss').decode()
    Web.routes['auth'] = lambda h: h.send(bits('x.bin', MB)) if h.headers.get('authorization') == want else h.send(b'', 401, www_authenticate='Basic realm="x"')
    cli('add', 'http://anna:p%40ss@127.0.0.1:8098/auth/x.bin')
    if end() != 'completed' or not right('x.bin', MB):
        return last()
    return 'the password is in the log' if 'p%40ss' in open('/tmp/app.log', errors='replace').read() else None

@case('a protected file says so')
def web_denied():
    return fetch(lambda h: h.send(b'', 401, www_authenticate='Basic realm="x"'), want='failed', s=60)

@case('an address with an IPv6 number')
def web_ipv6():
    class Six(Site):
        address_family = socket.AF_INET6
    try:
        w = Six(('::1', 8094), Web)
    except OSError:
        return None
    threading.Thread(target=w.serve_forever, daemon=True).start()
    Web.routes['six'] = lambda h: h.send(bits('x.bin', MB))
    cli('add', 'http://[::1]:8094/six/x.bin')
    return None if end() == 'completed' and right('x.bin', MB) else last()

@case('an address without a file name')
def web_noname():
    Web.routes[''] = lambda h: h.send(bits('x.bin', MB))
    cli('add', W + '/?id=5')
    got = end()
    names = [f for _, _, fs in os.walk(DOWN) for f in fs]
    return None if got == 'completed' and len(names) == 1 and os.path.getsize(find(names[0])) == MB else (last(), names)

@case('the file changes while the download is paused')
def web_newversion():
    now = {'n': 'old.bin', 'size': 60 * MB, 'tag': '"old"'}

    def go(h):
        b = bits(now['n'], now['size'])
        h.send(b[:0] if h.command == 'HEAD' else b, etag=now['tag'], length=len(b) if h.command == 'HEAD' else None)
    Web.routes['ver'] = go
    cli('limit', '8M')
    cli('add', W + '/ver/x.bin')
    wait(lambda: (items()[0].get('downloaded') or 0) > 10 * MB, 20)
    cli('pause', items()[0]['id'])
    time.sleep(1)
    now.update(n='new.bin', size=50 * MB, tag='"new"')
    cli('limit', 'off')
    cli('resume', items()[0]['id'])
    got = end(1, 40)
    whole = right('x.bin', 50 * MB, sum(b'new.bin')) or right('x.bin', 60 * MB, sum(b'old.bin'))
    return None if got == 'failed' or whole else f'{last()}, {os.path.getsize(find("x.bin"))}'

@case('pausing where the server cannot continue')
def web_pausenorange():
    b = bits('x.bin', 40 * MB)

    def go(h):
        h.send(b[:0], length=len(b), ranges=False, etag=None)
        if h.command != 'HEAD':
            for i in range(0, len(b), MB):
                h.wfile.write(b[i:i + MB])
                time.sleep(0.08)
    Web.routes['nr'] = go
    cli('add', W + '/nr/x.bin')
    for _ in range(3):
        time.sleep(1)
        cli('pause', items()[0]['id'])
        time.sleep(0.4)
        cli('resume', items()[0]['id'])
    return None if end(1, 40) == 'completed' and right('x.bin', 40 * MB) else last()
