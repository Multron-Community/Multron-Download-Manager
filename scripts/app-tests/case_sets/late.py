from case_sets.kit import *
import hashlib, stat
MINE = '/tmp/late'

def sums(n):
    p = find(n)
    return p and hashlib.sha256(open(p, 'rb').read()).hexdigest()

def slowly(h, body, upto=None, pause=0.03, **more):
    a, e = 0, len(body) - 1
    r, only_if = h.headers.get('range'), h.headers.get('if-range')
    if only_if and only_if not in (more.get('etag'), more.get('last-modified')):
        r = None
    if r:
        x, _, y = r.split('=')[1].partition('-')
        a, e = int(x or 0), min(int(y), len(body) - 1) if y else len(body) - 1
    h.send_response(206 if r else 200)
    for k, v in {'content-type': 'application/octet-stream', 'content-length': str(e - a + 1), 'accept-ranges': 'bytes', **({'content-range': f'bytes {a}-{e}/{len(body)}'} if r else {}), **more}.items():
        h.send_header(k, v)
    h.end_headers()
    if h.command == 'HEAD':
        return
    last_byte = e + 1 if upto is None else min(e + 1, a + upto)
    for i in range(a, last_byte, 65536):
        h.wfile.write(body[i:min(i + 65536, last_byte)])
        time.sleep(pause)
    if last_byte < e + 1:
        h.close_connection = True
        h.connection.shutdown(socket.SHUT_RDWR)

def two(n, size, tell, when):
    old, new = bits('old' + n, size), bits('new' + n, size)
    served = [0]
    def answer(h):
        served[0] += 1
        now = new if when(served[0], h) else old
        slowly(h, now, **tell('new' if now is new else 'old'))
    good = [hashlib.sha256(x).hexdigest() for x in (old, new)]
    return lambda s=60: fetch(answer, n, size, s, want='honest', check=lambda: None if sums(n) in good else f'a mixture of two files, {served[0]} answers')

@case('an address that only counts for four questions')
def web_signed():
    body = bits('signed.bin', 12 * MB)
    asked, given = collections.Counter(), [0]
    def door(h):
        given[0] += 1
        h.send(b'', 302, location=f'/s{given[0]}/signed.bin', ranges=False)
    def behind(h):
        k = h.where.split('/')[1]
        asked[k] += 1
        if asked[k] > 4:
            return h.send(b'expired', 403, ranges=False)
        slowly(h, body, upto=2 * MB, pause=0.005, etag='"s"')
    for i in range(1, 200):
        Web.routes[f's{i}'] = behind
    return fetch(door, 'signed.bin', 12 * MB, 90)

@case('a line that breaks down ten times on the way', retries=1)
def web_outages():
    body = bits('outages.bin', 20 * MB)
    seen = [0, 0]
    def answer(h):
        if seen[1] > 0:
            seen[1] -= 1
            h.connection.shutdown(socket.SHUT_RDWR)
            h.close_connection = True
            return
        if h.command != 'HEAD' and h.headers.get('range') != 'bytes=0-0':
            seen[0] += 1
            seen[1] = 3
        slowly(h, body, upto=2 * MB, pause=0.001, etag='"o"')
    return fetch(answer, 'outages.bin', 20 * MB, 170, extra=('--connections', '1'))

@case('two servers behind one address have different files')
def web_twins():
    return two('twins.bin', 16 * MB, lambda v: {'etag': f'"{v}"'}, lambda k, h: k % 2 == 0)()

@case('the file is replaced while it comes, with a version tag')
def web_swaptag():
    return two('swaptag.bin', 30 * MB, lambda v: {'etag': f'"{v}"'}, lambda k, h, began=[]: began.append(time.time()) or time.time() - began[0] > 1.5)()

@case('the file is replaced while it comes, with only a date')
def web_swapdate():
    dates = {'old': 'Mon, 01 Dec 2025 10:00:00 GMT', 'new': 'Tue, 02 Dec 2025 10:00:00 GMT'}
    return two('swapdate.bin', 30 * MB, lambda v: {'last-modified': dates[v]}, lambda k, h, began=[]: began.append(time.time()) or time.time() - began[0] > 1.5)()

@case('the file is replaced by a longer one while it comes, without any mark')
def web_swaplength():
    old, new = bits('oldlen', 30 * MB), bits('newlen', 31 * MB)
    began = []
    def answer(h):
        began.append(time.time())
        slowly(h, new if time.time() - began[0] > 1.5 else old, upto=3 * MB)
    good = [hashlib.sha256(x).hexdigest() for x in (old, new)]
    return fetch(answer, 'swaplength.bin', 30 * MB, 90, want='honest', check=lambda: None if sums('swaplength.bin') in good else 'a mixture of two files')

@case('come back in three million years')
def web_never():
    calls = [0]
    def answer(h):
        calls[0] += 1
        if calls[0] <= 2:
            return h.send(b'', 503, ranges=False, retry_after='99999999999999')
        h.send(bits('never.bin', MB))
    Web.routes['never'] = answer
    cli('add', f'{W}/never/never.bin')
    add('other.bin')
    if wait(lambda: any(x['name'] == 'other.bin' and x['status'] == 'completed' for x in items()), 20) is None:
        return f'the other one waits too: {[(x["name"], x["status"]) for x in items()]}'
    i = next(x['id'] for x in items() if x['name'] != 'other.bin')
    for k in range(4):
        if all_are(2, 'completed'):
            break
        cli('pause', i)
        cli('resume', i)
        wait(lambda: all_are(2, 'completed'), 6)
    return None if right('never.bin', MB) else f'{[(x["name"], x["status"], x.get("error")) for x in items()]}'

@case('named pipes stand where the file should go')
def heal_pipes():
    os.mkfifo(DOWN + '/pipe.bin')
    os.mkfifo(DOWN + '/half.bin.mdmpart')
    add('pipe.bin')
    add('half.bin')
    if not end(2, 40):
        return f'it hangs: {[(x["name"], x["status"]) for x in items()]}'
    if not stat.S_ISFIFO(os.lstat(DOWN + '/pipe.bin').st_mode):
        return 'the pipe was replaced'
    done = [f for f in os.listdir(DOWN) if stat.S_ISREG(os.lstat(f'{DOWN}/{f}').st_mode)]
    failed = [x for x in items() if x['status'] == 'failed']
    return None if len(done) + len(failed) >= 2 and all(x.get('error') for x in failed) else f'{done}, {last()}'

@case('links laid out as a trap in the download folder')
def heal_traps():
    shutil.rmtree(MINE, ignore_errors=True)
    os.makedirs(MINE)
    for k in 'ab':
        open(f'{MINE}/{k}', 'w').write('mine')
    os.symlink(f'{MINE}/a', DOWN + '/one.bin.mdmpart')
    os.symlink(f'{MINE}/b', DOWN + '/two.bin')
    os.symlink(f'{MINE}/new', DOWN + '/three.bin')
    os.symlink(f'{MINE}/part', DOWN + '/four.bin.mdmpart')
    for n in ('one', 'two', 'three', 'four'):
        add(n + '.bin', 300000)
    if not end(4, 40):
        return last()
    hurt = [k for k in 'ab' if open(f'{MINE}/{k}').read() != 'mine']
    return f'written through a link: {hurt}, {os.listdir(MINE)}' if hurt or sorted(os.listdir(MINE)) != ['a', 'b'] else None

@case('closes by itself when all is done', whenDone='quit', retries=0)
def rule_quit():
    add('q1.bin', 3 * MB)
    cli('add', W + '/nothing/q2.bin')
    if wait(lambda: not pids(), 60, 0.5) is None:
        return f'it stays open: {[(x["name"], x["status"]) for x in items() or []]}'
    saved = {x['name']: x['status'] for x in json.load(open(DATA + '/downloads.json'))}
    if len(saved) != 2 or not right('q1.bin', 3 * MB):
        return str(saved)
    start()
    return None if up() is not None and len(items()) == 2 and wait(lambda: not pids(), 8) is None else 'the next start is not a normal one'

@case('started again in the moment it closes')
def heal_again():
    for i in range(4):
        add(f'z{i}.bin', 20000)
    end(4)
    time.sleep(1)
    for i in range(6):
        cli('quit')
        time.sleep(i * 0.05)
        start()
        if wait(lambda: len(pids()) == 1 and items() is not None and len(items()) == 4, 20) is None:
            return f'round {i}: {len(pids())} copies, {len(items() or [])} downloads'
    return None

@case('odd languages and time zones of the system')
def heal_zone():
    for env in ({'TZ': 'Nonsense/Zone', 'LANG': 'xx_YY.bad', 'LC_ALL': 'xx'}, {'TZ': '', 'LANG': '', 'LC_ALL': 'C'}, {'TZ': 'Pacific/Kiritimati', 'LC_ALL': 'POSIX', 'LANGUAGE': ':::'}):
        kill()
        start(env)
        if up() is None:
            return f'does not start with {env}'
        n = f'zö{env["LC_ALL"]}ş.bin'
        add(urllib.parse.quote(n), 30000)
        if end(len(items())) != 'completed' or not find(n):
            return f'{env}: {last()}, {os.listdir(DOWN)}'

def silly_proxy(answer):
    s = socket.create_server(('127.0.0.1', 0))
    def serve():
        while True:
            try:
                c, _ = s.accept()
            except OSError:
                return
            threading.Thread(target=answer, args=(c,), daemon=True).start()
    threading.Thread(target=serve, daemon=True).start()
    return s.getsockname()[1]

@case('proxies that answer nonsense or nothing', retries=1)
def rule_proxies():
    def noise(c):
        c.recv(100)
        c.sendall(bytes(range(256)) * 4)
        c.close()
    def silence(c):
        time.sleep(300)
    kept = 0
    for k, (kind, answer) in enumerate((kind, a) for a in (noise, silence) for kind in ('socks5', 'http')):
        kill()
        settings(proxyMode='manual', proxyType=kind, proxyBypass='', proxyHost='127.0.0.1', proxyPort=silly_proxy(answer))
        del Web.seen[:]
        start()
        up()
        kept += add(f'p{k}.bin')[0] == 0
        got = end(max(kept, 1), 25 if answer is noise else 4)
        if got == 'completed' or any('p' in x[1] for x in Web.seen):
            return f'{kind}: went around the proxy, {last()}'
        t = time.time()
        if quit_app() is None or time.time() - t > 8:
            return f'{kind}: closing took {time.time() - t:.0f} s'
    settings(proxyMode='none')
    start()
    up()
    cli('resume', '--all')
    if len(items() or []) < kept:
        return f'{kept} were accepted, {len(items() or [])} are left'
    return None if bt(kept, 40) else f'does not go on without the proxy: {last()}'

@case('a block list that cannot be loaded when the app starts', ipFilterEnabled=True, ipFilterSource=W + '/deadlist/a')
def rule_deadlist():
    for k, answer in enumerate((None, lambda h: h.send(b'gone', 404), lambda h: h.send(b'<html>sorry</html>', content_type='text/html'), lambda h: h.connection.shutdown(socket.SHUT_RDWR))):
        if answer:
            kill()
            Web.routes['deadlist'] = answer
            start()
            up()
        if add(f'd{k}.bin')[0]:
            return f'{k}: the command line is dead'
        if not bt(k + 1, 40):
            return f'{k}: downloads stand still: {last()}'
    path = torrent('listed', [('listed.bin', 2 * MB)])
    if cli('add', path)[0] or not bt(5, 60):
        return f'torrents stand still: {last()}'
    t = time.time()
    return None if quit_app() is not None and time.time() - t < 8 else f'closing took {time.time() - t:.0f} s'
