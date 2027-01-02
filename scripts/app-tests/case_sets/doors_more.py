from case_sets.kit import *
from case_sets.doors import E, KNOWN, REMOTE, ask, bridge, login, open_door

def paired(path, body=None, **head):
    c, b = ask(bridge(), path, body, origin=E, **head)
    try:
        return c, json.loads(b or b'null')
    except ValueError:
        return c, b

def seeded(name, size, rate=0):
    path = torrent('play', [(name, size)], rate=rate, piece=64 * 1024)
    Web.routes['t'] = lambda h: h.send(open(path, 'rb').read(), content_type='application/x-bittorrent')
    return W + '/t/play.torrent'

def ready(view, s=40):
    now = lambda: paired('/api/play/' + view['id'])[1]
    wait(lambda: now().get('url') or now().get('error'), s, 0.2)
    return now()

def piece(url, a=None, e=None, t=30):
    head = {} if a is None else {'range': f'bytes={a}-{"" if e is None else e}'}
    port, _, path = url.partition('127.0.0.1:')[2].partition('/')
    return ask(int(port), '/' + path, t=t, **head)

@case('a limit set from the phone counts at once', remoteEnabled=True, remotePassword='correct horse')
def door_limit():
    Web.routes['ok'] = lambda h: h.send(bits('l.bin', 80 * MB))
    if not open_door(REMOTE, '/'):
        return 'no answer'
    A = dict(authorization=f'Bearer {login("correct horse")[1]}')
    ask(REMOTE, '/api/limit', {'kb': 1500}, **A)
    ask(REMOTE, '/api/add', {'links': W + '/ok/l.bin'}, **A)
    size = lambda: (json.loads(ask(REMOTE, '/api/state', **A)[1])['downloads'] or [{}])[0].get('downloaded', 0)
    if not wait(lambda: size() > 0, 15):
        return 'it does not start'
    time.sleep(2)
    a, t = size(), time.time()
    time.sleep(5)
    rate = (size() - a) / (time.time() - t) / 1024
    if not 800 < rate < 2300:
        return f'{rate:.0f} KB/s with a limit of 1500'
    odd = [ask(REMOTE, '/api/limit', b, **A)[0] for b in ({'kb': -5}, {'kb': 'x'}, {'kb': 10 ** 30}, {}, b'\xff', {'kb': None})]
    if 0 in odd or 500 in odd:
        return f'odd limits: {odd}'
    c, b = ask(REMOTE, '/api/limit', {'kb': 0}, **A)
    return None if c == 200 and end() == 'completed' and right('l.bin', 80 * MB) else (c, b, last())

@case('sixteen phones at once', remoteEnabled=True, remotePassword='correct horse', maxConcurrent=8)
def door_phones():
    Web.routes['ok'] = lambda h: h.send(bits(h.where.split('/')[-1], 200000))
    if not open_door(REMOTE, '/'):
        return 'no answer'
    wrong = []
    def phone(k):
        c, tok = login('correct horse')
        A = dict(authorization=f'Bearer {tok}')
        for r in range(4):
            c = ask(REMOTE, '/api/add', {'links': f'{W}/ok/p{k}-{r}.bin'}, **A)[0]
            s = ask(REMOTE, '/api/state', **A)[0]
            if (c, s) != (200, 200):
                wrong.append((k, r, c, s))
    crowd = [threading.Thread(target=phone, args=(k,)) for k in range(16)]
    [t.start() for t in crowd]
    [t.join() for t in crowd]
    end(64, 60)
    whole = sum(right(f'p{k}-{r}.bin', 200000) for k in range(16) for r in range(4))
    return None if not wrong and whole == 64 else (wrong[:4], whole, len(items()))

@case('a film from a torrent plays in the browser', **KNOWN)
def door_play():
    size = 12 * MB
    link = seeded('film.mp4', size, 4 * MB)
    if not open_door(bridge(), '/api/ping', origin=E):
        return 'no answer'
    c, v = paired('/api/play', {'source': link, 'mode': 'browser', 'title': 'Şarkı <b>'})
    if c != 200:
        return f'{c} {v}'
    v = ready(v)
    if not v or not v.get('url'):
        return f'no address: {v}'
    c, whole = piece(v['url'])
    if c not in (200, 206) or len(whole) != size:
        return f'{c}, {len(whole)} bytes of {size}'
    for a, e in ((0, 0), (0, 99), (5 * MB, 5 * MB + 70000), (size - 5, None), (size - 1, size + 99)):
        c, b = piece(v['url'], a, e)
        if c != 206 or b != whole[a:min(size, (size if e is None else e + 1))]:
            return f'bytes {a}-{e}: {c}, {len(b)}'
    bad = [piece(v['url'], a, e)[0] for a, e in ((size, None), (size + 5, size + 9), (9, 3))]
    if 0 in bad or 500 in bad:
        return f'impossible ranges: {bad}'
    lost = [ask(bridge(), p)[0] for p in ('/play/' + 'a' * 32, '/play/../../etc/passwd', '/stream/x/' + 'a' * 40 + '/0', '/stream/' + 'b' * 32 + '/zz/99999999999999999999')]
    return None if set(lost) <= {400, 403, 404} else f'wrong addresses: {lost}'

@case('a film is closed while it loads', **KNOWN)
def door_playstop():
    link = seeded('film.mp4', 40 * MB, MB)
    if not open_door(bridge(), '/api/ping', origin=E):
        return 'no answer'
    for r in range(4):
        c, v = paired('/api/play', {'source': link, 'mode': 'browser'})
        if c != 200:
            return f'round {r}: {c} {v}'
        time.sleep([0, 0.1, 1, 4][r])
        paired(f'/api/play/{v["id"]}/cancel', {})
        paired(f'/api/play/{v["id"]}/cancel', {})
    time.sleep(3)
    c, v = paired('/api/play', {'source': link, 'mode': 'browser'})
    v = ready(v) if c == 200 else v
    if not v or not v.get('url'):
        return f'not played after it was closed: {c} {v}'
    c, b = piece(v['url'], 0, 99999)
    return None if c == 206 and len(b) == 100000 else f'{c} {len(b)}'

@case('nonsense instead of a film', **KNOWN)
def door_playodd():
    Web.routes['page'] = lambda h: h.send(b'<html>', content_type='text/html')
    Web.routes['junk'] = lambda h: h.send(b'd8:announce3:abc4:infod6:lengthi-5e4:name1:xee', content_type='application/x-bittorrent')
    if not open_door(bridge(), '/api/ping', origin=E):
        return 'no answer'
    odd = ['', 'x', 'file:///etc/passwd', '/etc/passwd', W + '/page', W + '/junk', W + '/none', 'magnet:?', 'magnet:?xt=urn:btih:zz', 'magnet:?xt=urn:btih:' + 'a' * 40, 'http://127.0.0.1:9/x', 'x' * 500000]
    codes = collections.Counter()
    for s in odd:
        for mode in ('browser', '', 'nothing'):
            c, v = paired('/api/play', {'source': s, 'mode': mode, 'file': 999999, 'torrentFile': '/etc/passwd', 'downloadId': '../x'})
            codes[c] += 1
            if c == 200:
                paired('/api/play/' + v['id'])
                paired(f'/api/play/{v["id"]}/cancel', {})
    codes.update(paired(p)[0] for p in ('/api/play/x', '/api/play/' + 'a' * 9000, '/api/play/%00'))
    return None if not {0, 500} & set(codes) and ask(bridge(), '/api/ping', origin=E)[0] == 200 else dict(codes)

@case('nothing of the bridge works before it is allowed', confirmBrowserDownloads=False)
def door_unknown():
    if wait(lambda: ask(bridge(), '/api/ping', origin=E)[0], 15) is None:
        return 'no answer'
    got = {p: ask(bridge(), p, b, origin=E)[0] for p, b in (('/api/sizes', {'url': W + '/x'}), ('/api/play', {'source': W + '/x'}), ('/api/play/x', None), ('/api/play/x/cancel', {}), ('/api/jobs/next', None), ('/api/jobs/result', {'id': 'x'}), ('/api/batch', {'links': []}), ('/api/download', {'url': W + '/x'}))}
    return None if set(got.values()) <= {401, 422} and not items() else got

@case('which browser an extension was seen in', **KNOWN)
def door_seen():
    chrome = 'Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Safari/537.36'
    if not open_door(bridge(), '/api/ping?browser=Not%20A%20Brand,Google%20Chrome,Chromium', origin=E, user_agent=chrome):
        return 'no answer'
    for i in range(300):
        ask(bridge(), '/api/ping', origin='chrome-extension://' + ''.join(random.choice('abcdefghijklmnop') for _ in range(32)), user_agent='x' * 3000 + str(i), sec_ch_ua='"Brave";v="1"' * 50)
    for odd in ('browser=', 'browser=' + 'z' * 6000, 'browser=%00%ff', 'browser=a&browser=b', '&&=', 'x'):
        if ask(bridge(), '/api/ping?' + odd, origin=E, user_agent=chrome)[0] not in (200, 400, 414):
            return odd[:40]
    ask(bridge(), '/api/ping', origin=W, user_agent=chrome, sec_ch_ua='"Opera";v="1"')
    path = DATA + '/extensions.json'
    wait(lambda: os.path.exists(path) and {'chrome', 'brave'} <= set(json.load(open(path))), 15)
    text = os.path.exists(path) and open(path).read()
    return None if text and {'chrome', 'brave'} <= set(json.loads(text)) <= {'chrome', 'brave', 'chromium'} and W not in text and len(text) < 1000 and os.stat(path).st_mode & 0o077 == 0 else (text or 'nothing was noted')[:300]

@case('answers to questions nobody asked', **KNOWN)
def door_jobs():
    if not open_door(bridge(), '/api/ping', origin=E):
        return 'no answer'
    codes = collections.Counter()
    crowd = [threading.Thread(target=lambda: codes.update([ask(bridge(), '/api/jobs/next', origin=E, t=2)[0]])) for _ in range(40)]
    [t.start() for t in crowd]
    odd = [{'id': 'x'}, {'id': 'x', 'ok': True, 'status': 99999}, {'id': ''}, {}, [], {'id': 'x' * 100000}, b'\xff\xfe', {'id': 'x', 'body': 'A' * 5000000}]
    got = [ask(bridge(), '/api/jobs/result', b, origin=E)[0] for b in odd]
    [t.join() for t in crowd]
    return None if not {0, 500} & set(got) and ask(bridge(), '/api/ping', origin=E)[0] == 200 else got
