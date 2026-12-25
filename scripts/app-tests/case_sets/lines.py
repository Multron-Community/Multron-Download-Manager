from case_sets.kit import *

def state():
    return json.load(open(DATA + '/cli.json'))

def web(path, body=None, method=None, **headers):
    s = state()
    h = {'authorization': f'Bearer {s["token"]}', 'content-type': 'application/json', **{k.replace('_', '-'): v for k, v in headers.items()}}
    q = urllib.request.Request(f'http://127.0.0.1:{s["port"]}{path}', None if body is None else body if isinstance(body, bytes) else json.dumps(body).encode(), {k: v for k, v in h.items() if v is not None}, method=method)
    try:
        with urllib.request.urlopen(q, timeout=20) as r:
            return r.status
    except urllib.error.HTTPError as e:
        return e.code
    except Exception as e:
        return type(e).__name__

@case('help and version work without the app')
def cli_help():
    kill()
    a, b, c = cli('help'), cli('--version'), cli('add', '--help')
    return None if a[0] == b[0] == c[0] == 0 and '1.4' in b[1] and 'remove' in a[1] and not pids() else (a[0], b, c[0], pids())

@case('wrong commands say what is wrong')
def cli_wrong():
    for a in (['add'], ['add', '--folder'], ['add', 'nothing'], ['add', '--connections', '0', W + '/x'], ['add', '--sha256', 'zz', W + '/x'], ['pause'], ['limit'], ['limit', 'fast'], ['list', '--status', 'odd'], ['remove'], ['info'], ['add', '--bogus', W + '/x'], ['pause', '--all', 'abc']):
        c, o, e = cli(*a)
        if c != 2 or not e.strip() or 'panic' in e:
            return a, c, o[:80], e[:120]

@case('without --no-start nothing starts by itself')
def cli_nostart():
    kill()
    time.sleep(0.5)
    c = cli('list', '--no-start')
    return None if c[0] == 3 and not pids() else (c, pids())

@case('an unknown download is not found')
def cli_unknown():
    add('a.bin', 5000)
    end()
    for a in ('pause', 'resume', 'remove', 'info', 'wait'):
        c, o, e = cli(a, 'zzzzzzzz')
        if c == 0 or not e.strip():
            return a, c, o, e
    return None if len(items()) == 1 else 'something was removed'

@case('waiting tells how it ended')
def cli_wait():
    Web.routes['bad'] = lambda h: h.send(b'', 404)
    good = cli('add', '--wait', add and W + '/bad/x.bin', t=60)
    Web.routes['ok'] = lambda h: h.send(bits('w.bin', 3 * MB))
    fine = cli('add', '--wait', W + '/ok/1/w.bin', t=60)
    return None if good[0] != 0 and fine[0] == 0 and right('w.bin', 3 * MB) else (good, fine)

@case('a name cannot lead out of the folder')
def cli_name():
    for n in ('../../evil.bin', '/tmp/evil.bin', '..', 'a/b/c.bin', '\x01\x02.bin', '-rf'):
        add('x.bin', 5000, None, f'--name={n}', '--again')
    end(1, 20)
    time.sleep(1)
    out = [p for p in ('/tmp/evil.bin', HOME + '/evil.bin', '/evil.bin', os.path.dirname(HOME) + '/evil.bin') if os.path.exists(p)]
    return out or (None if len(pids()) == 1 else 'the app is gone')

@case('output for programs is always JSON')
def cli_json():
    add('a ş"\'\\.bin', 5000)
    end()
    i = items()[0]['id']
    for a in (['list', '--json'], ['info', i, '--json'], ['status', '--json'], ['wait', i, '--json'], ['add', '--json', '--again', W + '/ok/5000/b.bin']):
        c, o, e = cli(*a)
        try:
            json.loads(o)
        except ValueError:
            return a, c, o[:200]

@case('only the owner may use the command connection')
def cli_token():
    answers = [web('/cli/state', authorization=None), web('/cli/state', authorization='Bearer ' + 'a' * 64), web('/cli/quit', {}, authorization='Bearer '), web('/cli/state', origin='http://evil.example'), web('/cli/state', sec_fetch_site='cross-site'), web('/cli/state', host='evil.example')]
    mode = os.stat(DATA + '/cli.json').st_mode & 0o777
    return None if all((a in (401, 403) for a in answers)) and web('/cli/state') == 200 and mode == 0o600 and len(pids()) == 1 else (answers, oct(mode))

@case('odd requests on the command connection')
def cli_odd():
    for path, body in (('/cli/add', b'{'), ('/cli/add', b'[]'), ('/cli/add', {'items': 5}), ('/cli/add', {'items': []}), ('/cli/add', {'items': [{'url': 'x' * 500000}]}), ('/cli/add', b'x' * (40 * MB)), ('/cli/action', {'ids': [None]}), ('/cli/action', {'ids': [], 'action': 'explode'}), ('/cli/limit', {'kb': -1}), ('/cli/limit', {'kb': 1e30}), ('/cli/start', {'args': [5]}), ('/cli/start', {'args': ['--', '/etc/passwd', 'x']}), ('/cli/nothing', {})):
        a = web(path, body)
        if a == 500 or items() is None:
            return path, str(body)[:60], a
    return None if not find('passwd') else 'a file of this computer was copied'

@case('noise on every open port')
def cli_noise():
    ports = {int(l.split()[1].split(':')[1], 16) for f in ('/proc/net/tcp', '/proc/net/tcp6') for l in open(f).read().splitlines()[1:] if l.split()[3] == '0A'}
    ports -= {8098, 8099, 7001, 7002}
    for p in ports:
        for junk in (os.urandom(3000), b'GET / HTTP/1.1\r\n' + b'a: b\r\n' * 9000, b'\x13BitTorrent protocol' + os.urandom(500), b'\x05\x01\x00', b''):
            try:
                c = socket.create_connection(('127.0.0.1', p), 3)
                c.settimeout(0.3)
                c.sendall(junk)
                try:
                    c.recv(100)
                except OSError:
                    pass
                c.close()
            except OSError:
                pass
    add('a.bin', 5000)
    return None if end() == 'completed' and len(pids()) == 1 else (ports, last())

@case('three hundred connections that say nothing')
def cli_hang():
    p = state()['port']
    held = [socket.create_connection(('127.0.0.1', p), 3) for _ in range(300)]
    add('a.bin', 5000)
    good = end()
    [c.close() for c in held]
    return None if good == 'completed' else last()

@case('pause and resume everything at once')
def cli_all():
    cli('limit', '15M')
    for i in range(8):
        add(f'a{i}.bin', 9 * MB)
    time.sleep(0.5)
    cli('pause', '--all')
    quiet = wait(lambda: all((x['status'] in ('paused', 'completed') for x in items())), 8)
    time.sleep(1)
    a = sum((x.get('downloaded') or 0 for x in items()))
    time.sleep(1.5)
    b = sum((x.get('downloaded') or 0 for x in items()))
    cli('limit', 'off')
    cli('resume', '--all')
    good = end(8, 60) == 'completed' and all((right(f'a{i}.bin', 9 * MB) for i in range(8)))
    return None if quiet is not None and a == b and good else (quiet, a, b, last())
