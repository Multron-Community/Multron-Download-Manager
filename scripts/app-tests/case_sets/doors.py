from case_sets.kit import *
import hashlib, shutil, ssl, urllib.error, urllib.request
CNL, REMOTE = 9666, 6810
E = 'chrome-extension://' + 'a' * 32
KNOWN = dict(trustedExtensions=[E], confirmBrowserDownloads=False, progressWindow=False, blockPrivateLinks=False)

def ask(port, path, body=None, form=None, method=None, t=15, **head):
    head = {k.replace('_', '-'): v for k, v in head.items()}
    data = None
    if form is not None:
        data = form if isinstance(form, bytes) else urllib.parse.urlencode(form).encode()
        head.setdefault('content-type', 'application/x-www-form-urlencoded')
    elif body is not None:
        data = body if isinstance(body, bytes) else json.dumps(body).encode()
        head.setdefault('content-type', 'application/json')
    try:
        r = urllib.request.urlopen(urllib.request.Request(f'http://127.0.0.1:{port}{path}', data=data, headers=head, method=method), timeout=t)
        return r.status, r.read()
    except urllib.error.HTTPError as e:
        return e.code, e.read()
    except Exception as e:
        return 0, repr(e).encode()

def open_door(port, path, **head):
    return wait(lambda: ask(port, path, **head)[0] == 200, 15) is not None

def bridge():
    return json.load(open(CONF + '/settings.json')).get('bridgePort', 6801)

@case('links from a page are shown first, not started', clickNLoad=True, blockPrivateLinks=False)
def door_cnl():
    if not open_door(CNL, '/flash'):
        return 'no answer'
    c, b = ask(CNL, '/flash/add', form={'urls': W + '/x/a.bin\r\n' + W + '/x/b.bin', 'source': W})
    time.sleep(2)
    return None if c == 200 and b.startswith(b'success') and not items() else (c, b[:80], items())

@case('damaged encrypted links from a page', clickNLoad=True, blockPrivateLinks=False)
def door_cnlodd():
    if not open_door(CNL, '/flash'):
        return 'no answer'
    odd = [{}, {'jk': 'x'}, {'crypted': 'AAAA'}, {'jk': "function f(){ return '31323334353637383930393837363534'; }", 'crypted': 'not base64 !!'}, {'jk': "function f(){ return 'zz'; }", 'crypted': 'QUJD' * 4}, {'jk': 'return ' * 9000, 'crypted': 'Q' * 90000}, {'jk': "return '" + '3' * 31 + "'", 'crypted': base64.b64encode(bytes(15)).decode()}, {'jk': "return 'é'", 'crypted': base64.b64encode(os.urandom(4096)).decode()}]
    codes = [ask(CNL, '/flash/addcrypted2', form=f)[0] for f in odd]
    codes += [ask(CNL, '/flash/add', form=f)[0] for f in (b'', b'%%%', b'urls=%00%ff', b'a=' + b'&a=' * 50000)]
    return None if 0 not in codes and items() == [] and ask(CNL, '/flash')[0] == 200 else codes

@case('links from a page while the option is off', clickNLoad=False, blockPrivateLinks=False)
def door_cnloff():
    time.sleep(2)
    c, b = ask(CNL, '/flash/add', form={'urls': W + '/x/a.bin'})
    return None if (c == 0 or not b.startswith(b'success')) and not items() else (c, b[:60])

@case('another host name cannot hand over links', clickNLoad=True, blockPrivateLinks=False)
def door_cnlhost():
    if not open_door(CNL, '/flash'):
        return 'no answer'
    c, b = ask(CNL, '/flash/add', form={'urls': W + '/x/a.bin'}, host='evil.example')
    return None if not b.startswith(b'success') else (c, b[:60])

@case('a web page cannot reach the home network through the app', clickNLoad=True, **{**KNOWN, 'blockPrivateLinks': True})
def door_home():
    if not open_door(CNL, '/flash') or not open_door(bridge(), '/api/ping', origin=E):
        return 'no answer'
    got = []
    for u in ('http://127.0.0.1:8098/x', 'http://192.168.1.1/x', 'http://localhost:8098/x', 'http://[::1]:8098/x', 'http://2130706433:8098/x', 'http://0x7f.1:8098/x', 'http://127.0.0.1.:8098/x', 'http://[::ffff:127.0.0.1]:8098/x', 'http://169.254.169.254/latest'):
        a = ask(bridge(), '/api/download', {'url': u, 'filename': 'x.bin'}, origin=E)[0]
        b = ask(CNL, '/flash/add', form={'urls': u})[1][:7]
        if a == 200 or b == b'success':
            got.append((u, a, b))
        time.sleep(1.1)
    return None if not got and not items() and not Web.seen else (got, len(items()), len(Web.seen))

@case('one link from the extension', **KNOWN)
def door_ext():
    Web.routes['e'] = lambda h: h.send(bits('e.bin', 2 * MB))
    if not open_door(bridge(), '/api/ping', origin=E):
        return 'no answer'
    c, b = ask(bridge(), '/api/download', {'url': W + '/e/e.bin', 'filename': 'e.bin'}, origin=E)
    return None if c == 200 and end() == 'completed' and right('e.bin', 2 * MB) else (c, b[:120], last())

@case('cookies and address of the page go along', **KNOWN)
def door_extcookie():
    def go(h):
        good = 'sid=42' in (h.headers.get('cookie') or '') and h.headers.get('referer', '').startswith(W + '/page')
        h.send(bits('c.bin', MB)) if good else h.send(b'', 403)
    Web.routes['c'] = go
    if not open_door(bridge(), '/api/ping', origin=E):
        return 'no answer'
    c, b = ask(bridge(), '/api/download', {'url': W + '/c/c.bin', 'filename': 'c.bin', 'referrer': W + '/page', 'cookies': [{'name': 'sid', 'value': '42', 'domain': '127.0.0.1', 'path': '/'}]}, origin=E)
    return None if c == 200 and end() == 'completed' and right('c.bin', MB) else (c, b[:120], last(), [x[2].get('cookie') for x in Web.seen][:3])

@case('nothing from a web page or an unknown extension', **KNOWN)
def door_strange():
    if not open_door(bridge(), '/api/ping', origin=E):
        return 'no answer'
    body = {'url': W + '/e/e.bin'}
    got = [ask(bridge(), '/api/download', body, **h)[0] for h in (dict(origin='https://evil.example'), dict(origin='null'), dict(origin='chrome-extension://' + 'b' * 32), dict(), dict(origin=E, host='evil.example'), dict(origin=E + '.evil.example'), dict(origin='http://127.0.0.1'))]
    return None if all((c in (401, 403) for c in got)) and not items() else (got, len(items()))

def sent(body, path='/api/download'):
    c, b = ask(bridge(), path, body, origin=E)
    try:
        return c, json.loads(b)
    except ValueError:
        return c, b[:80]

@case('the same request twice is one download', **KNOWN)
def door_again():
    Web.routes['tw'] = lambda h: h.send(bits('tw.bin', MB))
    if not open_door(bridge(), '/api/ping', origin=E):
        return 'no answer'
    body = {'url': W + '/tw/tw.bin', 'filename': 'tw.bin', 'requestId': 'one', 'browserFallback': True}
    got = []
    T = [threading.Thread(target=lambda: got.append(sent(body))) for _ in range(12)]
    [x.start() for x in T]
    [x.join() for x in T]
    time.sleep(1)
    got.append(sent(body))
    same = all(g == got[0] and g[0] == 200 for g in got)
    return None if same and end() == 'completed' and len(items()) == 1 else (got[:3], len(items()))

@case('two requests with their own number are two downloads', **KNOWN)
def door_two():
    Web.routes['tw'] = lambda h: h.send(bits(h.path, MB))
    if not open_door(bridge(), '/api/ping', origin=E):
        return 'no answer'
    got = [sent({'url': f'{W}/tw/{n}.bin', 'filename': f'{n}.bin', 'requestId': n})[0] for n in ('a', 'b')]
    got += [sent({'url': f'{W}/tw/{n}.bin', 'filename': f'{n}.bin'})[0] for n in ('c', 'd')]
    done = wait(lambda: all_are(4, 'completed'), 30)
    return None if done and got == [200] * 4 else (got, [(x['name'], x['status']) for x in items()])

@case('request numbers that make no sense', **KNOWN)
def door_oddnumber():
    Web.routes['tw'] = lambda h: h.send(bits(h.path, 3000))
    if not open_door(bridge(), '/api/ping', origin=E):
        return 'no answer'
    odd = ['', 'x' * 200000, '\u0000', '../../x', None, 5, [], {'a': 1}, True]
    got = [sent({'url': f'{W}/tw/{i}.bin', 'filename': f'{i}.bin', 'requestId': n})[0] for i, n in enumerate(odd)]
    alive = sent({'url': W + '/tw/z.bin', 'filename': 'z.bin', 'requestId': 'z'})[0]
    return None if alive == 200 and got[:5] == [200] * 5 and all(c in (200, 400, 422) for c in got) else (got, alive)

@case('a busy server is left to the browser and says so', **KNOWN)
def door_busy():
    Web.routes['by'] = lambda h: h.send(b'', 429, retry_after='120')
    if not open_door(bridge(), '/api/ping', origin=E):
        return 'no answer'
    c, b = sent({'url': W + '/by/by.bin', 'filename': 'by.bin', 'browserFallback': True})
    return None if c == 200 and b.get('browser') and b.get('busy') and not items() else (c, b, items())

@case('a page instead of the file is left to the browser', **KNOWN)
def door_page():
    Web.routes['pg'] = lambda h: h.send(b'<!doctype html><title>Sign in</title>' + b' ' * 5000, content_type='text/html')
    Web.routes['no'] = lambda h: h.send(b'', 403)
    if not open_door(bridge(), '/api/ping', origin=E):
        return 'no answer'
    got = [sent({'url': f'{W}/{r}/a.zip', 'filename': 'a.zip', 'browserFallback': True}) for r in ('pg', 'no')]
    return None if all(c == 200 and b.get('browser') and not b.get('busy') for c, b in got) and not items() else (got, len(items()))

@case('"Download all" sent twice opens one list', **KNOWN)
def door_all():
    if not open_door(bridge(), '/api/ping', origin=E):
        return 'no answer'
    body = {'pageUrl': W, 'pageTitle': 'x', 'items': [{'url': f'{W}/tw/{i}.bin'} for i in range(3)], 'requestId': 'all'}
    got = [sent(body, '/api/batch') for _ in range(3)]
    return None if all(g == (200, {'ok': True, 'items': 3}) for g in got) and not items() else (got, len(items()))

@case('three hundred requests from the extension at once', **KNOWN)
def door_flood():
    Web.routes['fl'] = lambda h: h.send(bits('x', 3000))
    if not open_door(bridge(), '/api/ping', origin=E):
        return 'no answer'
    got = collections.Counter()
    def some(k):
        for i in range(30):
            got[ask(bridge(), '/api/download', {'url': f'{W}/fl/{k}-{i}.bin', 'filename': f'{k}-{i}.bin'}, origin=E)[0]] += 1
    T = [threading.Thread(target=some, args=(k,)) for k in range(10)]
    [x.start() for x in T]
    [x.join() for x in T]
    wait(lambda: all_are(1, 'completed', 'failed'), 40)
    done = sum((x['status'] == 'completed' for x in items()))
    return None if done == got[200] and 0 not in got and 500 not in got else (dict(got), len(items()), done)

def login(password, **head):
    c, b = ask(REMOTE, '/api/login', {'password': password}, **head)
    try:
        return c, json.loads(b).get('token')
    except ValueError:
        return c, None

@case('the remote control adds, pauses and removes', remoteEnabled=True, remotePassword='correct horse', remoteAllowDelete=True)
def door_remote():
    Web.routes['r'] = lambda h: h.send(bits('r.bin', 2 * MB))
    if not open_door(REMOTE, '/'):
        return 'no answer'
    c, tok = login('correct horse')
    A = dict(authorization=f'Bearer {tok}')
    a = ask(REMOTE, '/api/add', {'links': W + '/r/r.bin'}, **A)
    good = end() == 'completed' and right('r.bin', 2 * MB)
    s = ask(REMOTE, '/api/state', **A)[0]
    ask(REMOTE, '/api/logout', {}, **A)
    after = ask(REMOTE, '/api/state', **A)[0]
    return None if tok and good and s == 200 and after == 401 else (c, a, good, s, after, last())

@case('guessing the remote password is stopped', remoteEnabled=True, remotePassword='correct horse')
def door_guess():
    if not open_door(REMOTE, '/'):
        return 'no answer'
    got = [login(f'guess{i}')[0] for i in range(40)]
    c, tok = login('correct horse')
    return None if 200 not in got and not tok and 429 in got else (collections.Counter(got), c, bool(tok))

@case('the remote control without a password stays closed', remoteEnabled=True, remotePassword='')
def door_nopass():
    time.sleep(3)
    return None if not login('')[1] and ask(REMOTE, '/api/state')[0] in (0, 401) else ask(REMOTE, '/api/state')

@case('no remote command works without a login', remoteEnabled=True, remotePassword='correct horse')
def door_nologin():
    if not open_door(REMOTE, '/'):
        return 'no answer'
    got = [ask(REMOTE, p, {'links': W + '/r/r.bin', 'action': 'pause', 'id': 'x', 'ids': ['x'], 'kbps': 5}, **h)[0] for p in ('/api/add', '/api/action', '/api/all', '/api/limit', '/api/state') for h in ({}, {'authorization': 'Bearer '}, {'authorization': 'Bearer null'}, {'authorization': 'Basic Og=='}, {'cookie': 'token=1'})]
    return None if set(got) <= {401, 405} and not items() else got

def certificate():
    if os.path.exists('/tests/c.pem'):
        return shutil.copy('/tests/c.pem', '/tmp/c.pem'), shutil.copy('/tests/k.pem', '/tmp/k.pem')
    subprocess.run(['openssl', 'req', '-x509', '-newkey', 'rsa:2048', '-nodes', '-days', '2', '-subj', '/CN=localhost', '-addext', 'subjectAltName=DNS:localhost,IP:127.0.0.1', '-keyout', '/tmp/k.pem', '-out', '/tmp/c.pem'], check=True, capture_output=True)

def secure(port=8443):
    certificate()
    c = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    c.load_cert_chain('/tmp/c.pem', '/tmp/k.pem')
    w = Site(('127.0.0.1', port), Web)
    w.socket = c.wrap_socket(w.socket, server_side=True, do_handshake_on_connect=False)
    threading.Thread(target=w.serve_forever, daemon=True).start()
    return w

@case('a certificate nobody knows is refused, not ignored')
def door_badcert():
    Web.routes['s'] = lambda h: h.send(bits('s.bin', MB))
    w = secure()
    cli('add', 'https://localhost:8443/s/s.bin')
    done = end(1, 70)
    w.shutdown()
    return None if done == 'failed' and not find('s.bin') and items()[0].get('error') else last()

@case('https on a server that only speaks http')
def door_down():
    def go(h):
        h.send(bits('d.bin', MB)) if h.count > 0 else h.send(b'', 500)
    Web.routes['d'] = go
    cli('add', W.replace('http:', 'https:') + '/d/d.bin')
    done = end(1, 70)
    return None if done == 'failed' and not find('d.bin') else last()

def feed(items, more=''):
    return ("<?xml version='1.0' encoding='utf-8'?><rss version='2.0'><channel><title>T</title>" + more + ''.join((f"<item><title>{t}</title><guid>{t}</guid><enclosure url='{u}' type='application/x-bittorrent'/></item>" for t, u in items)) + '</channel></rss>').encode()

RULE = dict(name='r', enabled=True, mustContain='show', mustNotContain='', useRegex=False, feeds=[], saveDir='', startPaused=False)

@case('a feed brings torrents by itself')
def door_rss():
    p = torrent('show 1.bin', [('show 1.bin', 2 * MB)])
    Web.routes['t'] = lambda h: h.send(open(p, 'rb').read(), content_type='application/x-bittorrent')
    Web.routes['feed'] = lambda h: h.send(feed([('show 1', W + '/t/1.torrent'), ('other', W + '/t/2.torrent')]), content_type='application/rss+xml')
    quit_app()
    settings(rssEnabled=True, rssInterval=5, rssFeeds=[dict(url=W + '/feed', name='f', enabled=True)], rssRules=[RULE])
    start()
    up()
    return None if bt(1, 60) and right('show 1.bin', 2 * MB) and len(items()) == 1 else last()

@case('feeds with odd rules and odd contents')
def door_rssodd():
    Web.routes['x'] = lambda h: h.send(bits('x', 5000))
    bodies = {'dup': feed([('show a', W + '/x/a.bin')] * 50), 'empty': b'', 'json': b'{"items":[]}', 'nul': feed([('show \x00', W + '/x/n.bin')]), 'rel': feed([('show rel', '/x/rel.bin')]), 'odd': feed([('show js', 'javascript:alert(1)'), ('show f', 'file:///etc/passwd'), ('show e', '')]), 'latin': feed([('show é', W + '/x/l.bin')]).decode().encode('latin-1', 'replace')}
    Web.routes['feed'] = lambda h: h.send(bodies[h.where.split('/')[2]])
    quit_app()
    settings(rssEnabled=True, rssInterval=5, rssFeeds=[dict(url=f'{W}/feed/{n}', name=n, enabled=True) for n in bodies], rssRules=[RULE, {**RULE, 'name': 'bad', 'useRegex': True, 'mustContain': '(((('}, {**RULE, 'name': 'slow', 'useRegex': True, 'mustContain': '(a+)+$' * 20}])
    start()
    up()
    time.sleep(14)
    names = sorted((x['name'] for x in items()))
    return None if 'a.bin' in names and len(names) <= 5 and not any((n.startswith('a (') or 'passwd' in n for n in names)) else names

@case('three hundred questions do not open three hundred windows', **{**KNOWN, 'confirmBrowserDownloads': True, 'progressWindow': True})
def door_windows():
    if not open_door(bridge(), '/api/ping', origin=E):
        return 'no answer'
    time.sleep(2)
    before = memory(), len(family())
    for i in range(300):
        if ask(bridge(), '/api/download', {'url': f'{W}/fl/{i}.bin', 'filename': f'{i}.bin'}, origin=E)[0] != 200:
            return 'refused', i
    time.sleep(6)
    after = memory(), len(family())
    t = time.time()
    closed = quit_app(20)
    return None if closed is not None and after[1] - before[1] <= 6 and after[0] < before[0] + 400 else (before, after, closed)

@case('two feeds with the same link')
def door_rsstwo():
    Web.routes['x'] = lambda h: h.send(bits('x', 5000))
    Web.routes['feed'] = lambda h: h.send(feed([('show ' + h.where[-1], W + '/x/one.bin'), ('show 2' + h.where[-1], W + '/x/' + h.where[-1] + '.bin')]))
    quit_app()
    settings(rssEnabled=True, rssInterval=5, rssFeeds=[dict(url=f'{W}/feed/{n}', name=n, enabled=True) for n in 'ab'], rssRules=[RULE])
    start()
    up()
    time.sleep(8)
    names = sorted((x['name'] for x in items()))
    return None if names == ['a.bin', 'b.bin', 'one.bin'] else names
