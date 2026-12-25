from case_sets.doors import *

def hand(**req):
    if not open_door(bridge(), '/api/ping', origin=E):
        return 0, b'no answer'
    return ask(bridge(), '/api/download', req, origin=E)

def share(n, size, **k):
    return lambda h: h.send(bits(n, size), **k)

def slowly(n, size, rate=2 * MB, stop=None):
    hold, clock = threading.Lock(), [0]

    def go(h):
        body = bits(n, size)
        r = h.headers.get('range')
        a = int(r.split('=')[1].split('-')[0]) if r else 0
        h.send_response(206 if r else 200)
        for k, v in (('content-length', size - a), ('accept-ranges', 'bytes'), ('etag', '"a"')):
            h.send_header(k, str(v))
        if r:
            h.send_header('content-range', f'bytes {a}-{size - 1}/{size}')
        h.end_headers()
        if h.command == 'HEAD':
            return
        while a < size and not (stop and stop()):
            h.wfile.write(body[a:a + 65536])
            a += 65536
            with hold:
                clock[0] = max(clock[0], time.time()) + 65536 / rate
                until = clock[0]
            time.sleep(max(0, until - time.time()))
        h.close_connection = True
    return go

@case('the first address is dead, a second one works', retries=1, **KNOWN)
def mir_dead():
    Web.routes['good'] = share('m.bin', 5 * MB)
    c = hand(url=W + '/gone/m.bin', filename='m.bin', mirrors=[W + '/good/m.bin'])
    return None if end(1, 40) == 'completed' and right('m.bin', 5 * MB) else (c, last())

@case('the address dies in the middle, the second one goes on', retries=1, **KNOWN)
def mir_middle():
    off = []
    one = slowly('m.bin', 12 * MB, 3 * MB, lambda: off)
    Web.routes['one'] = lambda h: h.send(b'', 404) if off else one(h)
    Web.routes['two'] = share('m.bin', 12 * MB)
    hand(url=W + '/one/m.bin', filename='m.bin', mirrors=[W + '/two/m.bin'])
    time.sleep(1.5)
    half = items()[0]['status']
    off.append(1)
    return None if half == 'active' and end(1, 60) == 'completed' and right('m.bin', 12 * MB) else (half, last())

@case('the second address has another file of another size', retries=1, **KNOWN)
def mir_other():
    off = []
    one = slowly('m.bin', 12 * MB, 3 * MB, lambda: off)
    Web.routes['one'] = lambda h: h.send(b'', 404) if off else one(h)
    Web.routes['two'] = share('other.bin', 7 * MB, etag='"b"')
    hand(url=W + '/one/m.bin', filename='m.bin', mirrors=[W + '/two/m.bin'])
    time.sleep(1.5)
    half = items()[0]['status']
    off.append(1)
    got = end(1, 60)
    p = find('m.bin')
    mixed = got == 'completed' and not (os.path.getsize(p) == 7 * MB and sha(p) == srv.digest(sum(b'other.bin'), 7 * MB))
    return None if half == 'active' and got in ('completed', 'failed') and not mixed else (half, got, p and os.path.getsize(p), last())

@case('the second address has another file of the same size', retries=1, **KNOWN)
def mir_same():
    off = []
    one = slowly('m.bin', 12 * MB, 3 * MB, lambda: off)
    Web.routes['one'] = lambda h: h.send(b'', 404) if off else one(h)
    Web.routes['two'] = share('other.bin', 12 * MB, etag='"b"')
    hand(url=W + '/one/m.bin', filename='m.bin', mirrors=[W + '/two/m.bin'])
    time.sleep(1.5)
    half = items()[0]['status']
    off.append(1)
    got = end(1, 60)
    p = find('m.bin')
    whole = got == 'completed' and sha(p) in (srv.digest(sum(b'other.bin'), 12 * MB), srv.digest(sum(b'm.bin'), 12 * MB))
    return None if half == 'active' and (got == 'failed' or whole) else ('a mix of two files', half, got, last())

@case('cookies stay with their own site when the address changes', retries=0, **KNOWN)
def mir_secret():
    Web.routes['two'] = share('m.bin', MB)
    hand(url=W + '/gone/m.bin', filename='m.bin', mirrors=['http://localhost:8098/two/m.bin'], cookies=[dict(name='sid', value='42', domain='127.0.0.1', path='/')], loginUser='anna', loginPassword='pw')
    got = end(1, 40)
    first = [x[2].get('cookie') for x in Web.seen if x[1].startswith('/gone')]
    second = [(x[2].get('cookie'), x[2].get('authorization')) for x in Web.seen if x[1].startswith('/two')]
    return None if got == 'completed' and 'sid=42' in first and set(second) == {(None, None)} else (got, first[:3], second[:3])

@case('twenty dead addresses end with a reason', retries=0, **KNOWN)
def mir_alldead():
    hand(url=W + '/gone/m.bin', filename='m.bin', mirrors=[f'{W}/gone{i}/m.bin' for i in range(20)])
    got = end(1, 60)
    return None if got == 'failed' and items()[0].get('error') else (got, last())

@case('mirrors that are not web addresses are dropped', retries=0, **KNOWN)
def mir_odd():
    c = hand(url=W + '/gone/m.bin', filename='m.bin', mirrors=['file:///etc/passwd', 'javascript:1', '', 'ftp://x/y', '/etc/passwd'])
    got = end(1, 30)
    return None if got == 'failed' and not find('passwd') and not find('m.bin') else (c, got, last())

@case('a wrong checksum is told', **KNOWN)
def mir_sum():
    Web.routes['s'] = share('s.bin', MB)
    hand(url=W + '/s/s.bin', filename='s.bin', sha256='0' * 64)
    got = end(1, 30)
    return None if got == 'failed' and items()[0].get('error') else (got, last())

@case('a right checksum passes', **KNOWN)
def mir_sumok():
    Web.routes['s'] = share('s.bin', MB)
    hand(url=W + '/s/s.bin', filename='s.bin', sha256=srv.digest(sum(b's.bin'), MB))
    return None if end(1, 30) == 'completed' and right('s.bin', MB) else last()

@case('the extension asks for silly things', **KNOWN)
def mir_silly():
    Web.routes['s'] = share('s.bin', MB)
    odd = [dict(threads=0), dict(threads=4294967295), dict(speedLimit=1 << 60), dict(total=1 << 62), dict(total=1), dict(filename='../../../up.bin'), dict(filename='/etc/cron.d/x'), dict(filename='x' * 5000), dict(filename='\x00\n'), dict(kind='nothing'), dict(userAgent='a\r\nX-Evil: 1'), dict(referrer='a\nb'), dict(tags=['t' * 999] * 500), dict(note='n' * 200000), dict(quality='-1'), dict(cookies=[dict(name='a\nb', value='c\r\nd', domain='127.0.0.1', path='/')])]
    codes = []
    for i, x in enumerate(odd):
        codes.append(hand(**{**dict(url=f'{W}/s/s{i}.bin', filename=f's{i}.bin'), **x})[0])
        time.sleep(0.4)
    end(1, 40)
    outside = [p for p in ('/etc/cron.d/x', '/up.bin', HOME + '/up.bin') if os.path.exists(p)]
    evil = [x for x in Web.seen if 'x-evil' in x[2]]
    stuck = [(x['name'][:20], x['status']) for x in items() if x['status'] not in ('completed', 'failed')]
    return None if not outside and not evil and not stuck and 0 not in codes else (codes, outside, len(evil), stuck)

@case('broken questions to the bridge', **KNOWN)
def mir_broken():
    if not open_door(bridge(), '/api/ping', origin=E):
        return 'no answer'
    bad = [b'', b'{', b'[]', b'null', b'{"url":1}', b'{"url":null}', b'{"url":""}', b'{"url":"http://"}', b'\xff\xfe', b'{"url":"' + b'a' * 3000000 + b'"}', b'[' * 100000]
    codes = [ask(bridge(), p, b, origin=E)[0] for p in ('/api/download', '/api/batch', '/api/sizes', '/api/play') for b in bad]
    alive = ask(bridge(), '/api/ping', origin=E)[0]
    return None if alive == 200 and 500 not in codes and len(items()) <= 1 else (alive, collections.Counter(codes), len(items()))

@case('a hundred connections that say nothing', **KNOWN)
def mir_idle():
    if not open_door(bridge(), '/api/ping', origin=E):
        return 'no answer'
    held = [socket.create_connection(('127.0.0.1', bridge())) for _ in range(100)]
    [s.sendall(b'POST /api/download HTTP/1.1\r\nhost: 127.0.0.1\r\ncontent-length: 999\r\n\r\n') for s in held[:50]]
    Web.routes['s'] = share('s.bin', MB)
    c = hand(url=W + '/s/s.bin', filename='s.bin')
    good = end(1, 30) == 'completed'
    [s.close() for s in held]
    return None if good and c[0] == 200 else (c, last())
