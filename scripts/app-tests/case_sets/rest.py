from case_sets.kit import *
from case_sets.win import OTHER, again, bt_get, done, get, good, moving, slow, tree
from case_sets.win_more import change
from case_sets.doors import secure
import hashlib, struct, tarfile, zlib
import window
from window import by_id, call, refused, request, shown, together
QUIET = dict(cloudScan=False, extensionSetupDone=True)
PACK = {**QUIET, 'autoExtract': True, 'extractSkipSingleFolder': False}

def state(i, *wanted, s=20):
    return wait(lambda: by_id(i)['extractState'] in wanted, s, 0.05) and by_id(i)['extractState']

def put(name, body, **more):
    Web.routes['p'] = lambda h: h.send(body)
    i = request(f'{W}/p/{urllib.parse.quote(name)}', **more)
    return i if done(i) else None

def text(*path):
    p = os.path.join(DOWN, *path)
    return open(p, 'rb').read() if os.path.isfile(p) else None

def files():
    return sorted(os.path.relpath(os.path.join(r, f), DOWN) for r, _, fs in os.walk(DOWN) for f in fs)

def locked(entries, password):
    table = []
    for n in range(256):
        c = n
        for _ in range(8):
            c = c >> 1 ^ (0xEDB88320 if c & 1 else 0)
        table.append(c)
    step = lambda c, b: c >> 8 ^ table[(c ^ b) & 255]
    out, index = b'', b''
    for name, data in entries:
        k = [0x12345678, 0x23456789, 0x34567890]

        def feed(b):
            k[0] = step(k[0], b)
            k[1] = ((k[1] + (k[0] & 255)) * 134775813 + 1) & 0xFFFFFFFF
            k[2] = step(k[2], k[1] >> 24)
        for b in password.encode():
            feed(b)
        crc = zlib.crc32(data)
        body = bytearray()
        for b in bytes(11) + bytes([crc >> 24]) + data:
            t = (k[2] | 2) & 0xFFFF
            body.append(b ^ (t * (t ^ 1) >> 8 & 255))
            feed(b)
        n = name.encode()
        rest = struct.pack('<HHHHHIIIHH', 20, 1, 0, 0, 0x21, crc, len(body), len(data), len(n), 0)
        index += b'PK\x01\x02' + struct.pack('<H', 20) + rest + struct.pack('<HHHII', 0, 0, 0, 0, len(out)) + n
        out += b'PK\x03\x04' + rest + n + bytes(body)
    return out + index + b'PK\x05\x06' + struct.pack('<HHHHIIH', 0, 0, len(entries), len(entries), len(index), len(out), 0)

@case('unpacking never replaces the own files', **{**PACK, 'extractSubfolder': False})
def rest_own():
    for n in ('photo.jpg', 'pack.zip.txt'):
        open(os.path.join(DOWN, n), 'w').write('my own')
    os.makedirs(DOWN + '/sub')
    open(DOWN + '/sub/a.txt', 'w').write('mine too')
    i = put('pack.zip', archive([('photo.jpg', b'other'), ('pack.zip', b'inner'), ('sub/a.txt', b'other'), ('new.txt', b'new')]))
    if state(i, 'done', 'failed') != 'done':
        return by_id(i)['extractState'], by_id(i).get('extractDetail')
    if (text('photo.jpg'), text('sub', 'a.txt')) != (b'my own', b'mine too') or not zipfile.is_zipfile(DOWN + '/pack.zip'):
        return f'replaced: {files()}'
    want = ['new.txt', 'pack (1).zip', 'pack.zip', 'pack.zip.txt', 'photo (1).jpg', 'photo.jpg', 'sub/a (1).txt', 'sub/a.txt']
    return None if files() == want else files()

@case('unpacking twice leaves no second copies', **PACK)
def rest_twice():
    i = put('pack.zip', archive([('a.txt', b'a' * 5000), ('d/b.txt', b'b')]))
    state(i, 'done')
    before = files()
    for _ in range(3):
        call('extract_download', id=i)
        state(i, 'done')
    together(*[('extract_download', {'id': i})] * 6)
    time.sleep(1)
    return None if state(i, 'done') and files() == before == ['pack.zip', 'pack/a.txt', 'pack/d/b.txt'] else (files(), by_id(i)['extractState'])

@case('an archive with a password asks for it and opens with it', **PACK)
def rest_locked():
    i = put('safe.zip', locked([('secret.txt', b'top secret'), ('two.txt', b'x' * 40000)], 'şifre 1'))
    if state(i, 'password', 'done', 'failed', 'choose') != 'password':
        return by_id(i)['extractState'], by_id(i).get('extractDetail')
    open(os.path.join(DOWN, 'safe', 'secret.txt'), 'w').write('my own') if os.path.isdir(DOWN + '/safe') else None
    call('extract_with_password', id=i, password='wrong')
    time.sleep(0.5)
    if state(i, 'password', 'done', 'failed') != 'password':
        return 'wrong password: ' + by_id(i)['extractState']
    call('extract_with_password', id=i, password='şifre 1')
    time.sleep(0.5)
    if state(i, 'done', 'failed', 'password') != 'done':
        return by_id(i)['extractState'], by_id(i).get('extractDetail')
    kept = text('safe', 'secret.txt'), text('safe', 'secret (1).txt')
    return None if text('safe', 'two.txt') == b'x' * 40000 and b'top secret' in kept else files()

@case('a saved password opens an archive by itself', **{**PACK, 'extractPasswords': ['nope', 'right one'], 'extractAskPassword': False})
def rest_known():
    i = put('safe.zip', locked([('s.txt', b'top secret')], 'right one'))
    return None if state(i, 'done', 'password', 'failed') == 'done' and text('safe', 's.txt') == b'top secret' else (by_id(i)['extractState'], files())

def big_pack(n=24, size=5 * MB):
    b = io.BytesIO()
    with tarfile.open(fileobj=b, mode='w:bz2', compresslevel=1) as z:
        for k in range(n):
            i = tarfile.TarInfo(f'part{k:02}.bin')
            i.size = size
            z.addfile(i, io.BytesIO(bits(f'q{k}', size)))
    return b.getvalue()

@case('unpacking that was broken off goes on after the next start', **PACK)
def rest_broken():
    i = put('big.tar.bz2', big_pack())
    if state(i, 'extracting', 'done') != 'extracting':
        return 'too quick to break it off'
    wait(lambda: os.path.isdir(DOWN + '/big') and len(os.listdir(DOWN + '/big')) > 1, 20, 0.02)
    half = len(os.listdir(DOWN + '/big'))
    again()
    if half > 23:
        return f'too late: {half} files were there'
    if state(i, 'done', 'failed', s=60) != 'done':
        return by_id(i)['extractState'], by_id(i).get('extractDetail')
    want = [f'big/part{k:02}.bin' for k in range(24)]
    if files() != ['big.tar.bz2'] + want:
        return files()
    wrong = [k for k in range(24) if sha(f'{DOWN}/big/part{k:02}.bin') != srv.digest(sum(f'q{k}'.encode()), 5 * MB)]
    return f'wrong content: {wrong}' if wrong else None

@case('an archive in several parts is unpacked once', archiveAfterExtract='delete', **PACK)
def rest_parts():
    whole = archive([('one.bin', bits('one', 3 * MB)), ('two.txt', b'two' * 9000)])
    step = len(whole) // 5 + 1
    Web.routes['v'] = lambda h: h.send(whole[(int(h.where[-3:]) - 1) * step:int(h.where[-3:]) * step])
    ids = [request(f'{W}/v/set.zip.{k:03}') for k in (3, 1, 5, 2, 4)]
    if not all(done(i) for i in ids):
        return [by_id(i)['status'] for i in ids]
    wait(lambda: any(by_id(i)['extractState'] in ('done', 'failed') for i in ids), 20)
    time.sleep(1.5)
    states = sorted(by_id(i)['extractState'] for i in ids)
    if states != ['', '', '', '', 'done']:
        return states, [by_id(i).get('extractDetail') for i in ids]
    return None if files() == ['set/one.bin', 'set/two.txt'] and os.path.getsize(DOWN + '/set/one.bin') == 3 * MB else files()

@case('a download that is removed while it is unpacked', **PACK)
def rest_gone():
    i = put('big.tar.bz2', big_pack(12))
    state(i, 'extracting')
    call('remove_download', id=i, deleteFiles=True)
    time.sleep(3)
    j = put('after.zip', archive([('z.txt', b'z')]))
    return None if window.running() and state(j, 'done') and not shown()[1:] else [x['name'] for x in shown()]

@case('a program that calls itself a document is noticed', **QUIET)
def rest_masked():
    i = put('invoice.pdf', b'MZ\x90\x00' + bytes(5000))
    j = put('paper.pdf', b'%PDF-1.7' + bytes(5000))
    k = put('tool.exe', b'MZ\x90\x00' + bytes(5000), startWithoutAsking=True)
    seen = wait(lambda: by_id(i).get('typeMismatch'), 10)
    others = [by_id(x).get('typeMismatch') for x in (j, k) if x]
    return None if seen and not any(others) else (seen, others)

@case('no warning about disguised programs when it is turned off', checkRealType=False, **QUIET)
def rest_unmasked():
    i = put('invoice.pdf', b'MZ\x90\x00' + bytes(5000))
    time.sleep(2)
    return 'warned' if by_id(i).get('typeMismatch') else None

def clock(minutes):
    return time.strftime('%H:%M', time.localtime(time.time() + 60 * minutes))

@case('the daily plan starts and stops the downloads on time', **QUIET)
def rest_plan():
    if time.localtime().tm_hour in (0, 23):
        return None
    i = get('p.bin', 900 * MB, 300000, startPaused=True)
    j = get('q.bin', 900 * MB, 300000)
    moving(j)
    if time.localtime().tm_sec > 50:
        time.sleep(11)
    change(speedLimit=900, schedulerEnabled=True, schedulerStart=clock(-1), schedulerStop=clock(1), schedulerStopEnabled=True, schedulerScope='all')
    if not wait(lambda: by_id(i)['status'] == 'active', 15):
        return f'not started: {by_id(i)["status"]}'
    return None if wait(lambda: {by_id(i)['status'], by_id(j)['status']} == {'paused'}, 75) else f'not stopped: {by_id(i)["status"]} {by_id(j)["status"]}'

@case('a missed start is not made up for when that is turned off', **QUIET)
def rest_missed():
    if time.localtime().tm_hour in (0, 1, 22, 23):
        return None
    i = get('p.bin', 200 * MB, MB, startPaused=True)
    change(schedulerEnabled=True, schedulerStart=clock(-60), schedulerStop=clock(60), schedulerStopEnabled=True, schedulerScope='all', schedulerCatchUp=False)
    time.sleep(5)
    return None if by_id(i)['status'] == 'paused' else by_id(i)['status']

class Gate(http.server.BaseHTTPRequestHandler):
    protocol_version = 'HTTP/1.1'
    seen = []

    def log_message(self, *a):
        pass

    def do_GET(self):
        Gate.seen.append(self.path)
        if self.headers.get('proxy-authorization') != 'Basic ' + base64.b64encode('kullanıcı:p@ss:w%rd'.encode()).decode():
            self.send_response(407)
            self.send_header('proxy-authenticate', 'Basic realm="x"')
            self.send_header('content-length', '0')
            return self.end_headers()
        head = {k: v for k, v in self.headers.items() if not k.lower().startswith('proxy')}
        with urllib.request.urlopen(urllib.request.Request(self.path, headers=head)) as r:
            self.send_response(r.status)
            for k in ('content-length', 'content-range', 'accept-ranges', 'etag'):
                r.headers.get(k) and self.send_header(k, r.headers[k])
            self.end_headers()
            shutil.copyfileobj(r, self.wfile)

def gate():
    del Gate.seen[:]
    g = Site(('127.0.0.1', 8097), Gate)
    threading.Thread(target=g.serve_forever, daemon=True).start()
    return g

PROXY = dict(proxyMode='manual', proxyType='http', proxyHost='127.0.0.1', proxyPort=8097, proxyBypass='', proxyUser='kullanıcı')

@case('a proxy with a login', **{**QUIET, **PROXY, 'proxyPassword': 'p@ss:w%rd'})
def rest_proxy():
    g = gate()
    i = get('v.bin', 2 * MB)
    done(i)
    g.shutdown()
    return good(i, 'v.bin', 2 * MB) or (None if Gate.seen else 'the proxy was not used')

@case('a proxy with a wrong password is never gone around', **{**QUIET, **PROXY, 'proxyPassword': 'secret-word'})
def rest_badproxy():
    g = gate()
    i = get('v.bin', 2 * MB)
    wait(lambda: by_id(i)['status'] == 'failed' or len(Gate.seen) > 2, 25)
    x = by_id(i)
    g.shutdown()
    if x['status'] == 'completed' or Web.seen:
        return 'gone around the proxy'
    return 'the password is shown' if 'secret-word' in json.dumps(x) else None

@case('unknown certificates are accepted only when that is turned on', tlsAcceptInvalidCerts=True, **QUIET)
def rest_cert():
    Web.routes['ok'] = lambda h: h.send(bits('c.bin', MB))
    s = secure()
    i = request('https://localhost:8443/ok/c.bin')
    done(i)
    trouble = good(i, 'c.bin')
    change(tlsAcceptInvalidCerts=False)
    j = request('https://localhost:8443/ok/d.bin')
    done(j, 60)
    s.shutdown()
    return trouble or (None if by_id(j)['status'] != 'completed' else 'still accepted')

@case('a secure link that leads to an open one', tlsAcceptInvalidCerts=True, blockInsecureRedirects=True, **QUIET)
def rest_downgrade():
    Web.routes['away'] = lambda h: h.send(b'', 302, location=f'{W}/plain/o.bin')
    Web.routes['plain'] = lambda h: h.send(bits('o.bin', MB))
    s = secure()
    i = request('https://localhost:8443/away/o.bin')
    done(i, 60)
    first = by_id(i)['status'], bool(by_id(i).get('error'))
    change(blockInsecureRedirects=False)
    j = request('https://localhost:8443/away/o.bin')
    done(j)
    s.shutdown()
    return None if first == ('failed', True) and by_id(j)['status'] == 'completed' else (first, by_id(j)['status'], by_id(j).get('error'))

FILM = [('show/film.mp4', 6 * MB), ('show/readme.txt', 2000)]

def play(memory):
    change(watchInMemory=memory)
    path = torrent('show', FILM, piece=64 * 1024)
    v = call('playback_start', request={'torrentFile': path, 'file': None, 'mode': 'none', 'source': ''})
    wait(lambda: call('playback_status', id=v['id'])['state'] in ('ready', 'failed', 'choose'), 40)
    ready = call('playback_status', id=v['id'])
    if ready['state'] != 'ready':
        return f'{ready}'[:300]
    for a, e in ((0, 99999), (6 * MB - 5000, 6 * MB - 1), (3 * MB, 3 * MB + 300000), (0, 6 * MB - 1)):
        r = urllib.request.Request(ready['url'], headers={'range': f'bytes={a}-{e}'})
        with urllib.request.urlopen(r, timeout=60) as x:
            got = x.read()
        if len(got) != e - a + 1:
            return f'{len(got)} bytes instead of {e - a + 1}'
        if hashlib.sha1(got).digest() != hashlib.sha1(srv.data(sum(b'show/film.mp4'), a, e - a + 1)).digest():
            return f'wrong bytes from {a} to {e}'
    call('playback_cancel', id=v['id'])
    call('playback_cancel', id=v['id'])
    return None if window.running() else 'the app is gone'

@case('a film of a torrent is watched while it loads', **QUIET)
def rest_watch():
    return play(False)

@case('a film of a torrent is watched from the memory', **QUIET)
def rest_memory():
    return play(True)

@case('watching nonsense is refused', **QUIET)
def rest_nofilm():
    for bad in ({'source': 'https://example.com/a.html'}, {'source': ''}, {'source': '', 'downloadId': 'none'}, {'source': '', 'torrentFile': '/etc/passwd'}, {'source': 'magnet:?xt=urn:btih:zz'}):
        try:
            v = call('playback_start', request={'mode': 'none', 'file': None, **bad})
        except window.Refused:
            continue
        if not wait(lambda: call('playback_status', id=v['id'])['state'] in ('failed', 'cancelled'), 20):
            return bad, call('playback_status', id=v['id'])
    for c in ('playback_cancel', 'playback_open', 'playback_reveal', 'playback_status'):
        refused(c, id='nothing')
    return None if window.running() else 'the app is gone'

@case('asking for peers again and again', **QUIET)
def rest_ask():
    return ask_much({})

@case('asking for peers again when no tracker is known', **QUIET)
def rest_asknone():
    return ask_much({'announce': ''}) or ask_much({'announce': 'udp://127.0.0.1:9/announce'}, 'udp.bin')

def ask_much(more, n='ask.bin'):
    i = request('', torrentFile=torrent(n, [(n, 30 * MB)], rate=400000, piece=64 * 1024, **more), kind='torrent')
    wait(lambda: by_id(i)['status'] == 'active', 10)
    time.sleep(1)
    for _ in range(4):
        together(*[('torrent_ask_again', {'id': i})] * 5, ('torrent_add_peers', {'id': i, 'peers': ['127.0.0.1:7001', 'nonsense', '[::1]:5']}), ('set_torrent_upload_limit', {'id': i, 'kib': 50}))
        time.sleep(0.3)
    call('pause_download', id=i)
    together(*[('torrent_ask_again', {'id': i})] * 5)
    return None if window.running() and by_id(i) else 'the app is gone'

@case('trackers are taken over from another link', **QUIET)
def rest_trackers():
    i = bt_get('t.bin', [('t.bin', MB)])
    done(i)
    n = call('torrent_merge_trackers', id=i, source='magnet:?xt=urn:btih:' + 'c' * 40 + '&tr=http%3A%2F%2F127.0.0.1%3A9%2Fannounce&tr=nonsense&tr=http%3A%2F%2F127.0.0.1%3A9%2Fannounce', file=None)
    twice = call('torrent_merge_trackers', id=i, source='magnet:?tr=http%3A%2F%2F127.0.0.1%3A9%2Fannounce', file=None)
    bad = refused('torrent_merge_trackers', id=i, source='', file='/does/not/exist')
    return None if n >= 1 and twice == 0 and bad else (n, twice, bad)

@case('a server that allows one connection only', serverExceptions=[{'host': '127.0.0.1', 'connections': 1, 'enabled': True}], **QUIET)
def rest_single():
    now, most, lock = [0], [0], threading.Lock()
    answer = slow(3 * MB)

    def counted(h):
        with lock:
            now[0] += 1
            most[0] = max(most[0], now[0])
        try:
            answer(h)
        finally:
            with lock:
                now[0] -= 1
    Web.routes['one'] = counted
    i = request(f'{W}/one/{12 * MB}/one.bin', threads=8)
    done(i, 60)
    return good(i, 'one.bin', 12 * MB) or (None if most[0] <= 2 else f'{most[0]} connections at once')

@case('VirusTotal without a key, with nonsense and without a network', **QUIET)
def rest_virustotal():
    i = get('v.bin', 5000)
    done(i)
    first = refused('virustotal_check', id=i, file=None, upload=False)
    change(virustotalKey='ş\n<not a key>' * 20)
    t = time.time()
    second = refused('virustotal_check', id=i, file=None, upload=True)
    third = refused('virustotal_check', id=i, file='/etc/passwd', upload=True)
    return None if first and second and third and time.time() - t < 60 else (first, second, third)

@case('a cloud scan without a network does not hold anything up', cloudScan=False, extensionSetupDone=True, cloudScanExtensions=['*'])
def rest_cloud():
    change(cloudScanAccepted=True, cloudScan=True)
    ids = [get(f'c{k}.exe', 300000, startWithoutAsking=True) for k in range(4)]
    z = put('c.zip', archive([('in.exe', b'MZ' + bytes(9000))]))
    for i in ids:
        if not done(i):
            return by_id(i)['status']
    refused('cloud_scan_all')
    refused('cloud_scan_paths', paths=[DOWN, '/none', ''])
    for x in shown():
        call('cloud_scan_stop', id=x['id'])
    ended = wait(lambda: all(x.get('cloudState') != 'scanning' for x in shown()), 15)
    now = [(x['status'], x.get('cloudState'), x.get('cloudDetail')) for x in shown()]
    return None if ended and z else f'{ended} {z} {now}'

@case('a display server that is not there does not lock anybody out', linuxBackend='wayland', **QUIET)
def rest_screen():
    i = get('s.bin', 5000)
    done(i)
    again()
    return good(i, 's.bin', 5000) or (None if window.running() else 'the app is gone')

@case('files in quarantine come back or go', **QUIET)
def rest_vault():
    kill()
    box = DATA + '/quarantine'
    os.makedirs(box, exist_ok=True)
    rows = []
    for n in range(1, 5):
        stored = f'{box}/{n}.quarantined'
        n == 4 or open(stored, 'w').write(f'bad {n}')
        rows.append(dict(id=n, download='', name=f'b{n}.exe', original=f'{DOWN}/gone/b{n}.exe' if n == 2 else f'{DOWN}/b{n}.exe', stored=stored, detail='x', sha256=str(n) * 64, size=5, at=1000 * n))
    json.dump(rows, open(box + '/index.json', 'w'))
    open(DOWN + '/b1.exe', 'w').write('my own')
    window.launch()
    if len(call('quarantine_list')) != 4:
        return call('quarantine_list')
    answers = together(*[('quarantine_restore', {'id': 1})] * 4, ('quarantine_restore', {'id': 2}), *[('quarantine_delete', {'id': 3})] * 3, ('quarantine_restore', {'id': 4}), ('quarantine_restore', {'id': 99}))
    fine = ['bad' not in a for a in answers]
    left = [x['id'] for x in call('quarantine_list')]
    kept = text('b1.exe'), text('b1 (restored 1).exe'), text('gone', 'b2.exe'), text('b3.exe')
    if sum(fine[:4]) != 1 or not fine[4] or sum(fine[5:8]) != 1 or fine[8] or fine[9]:
        return fine
    return None if left == [4] and kept == (b'my own', b'bad 1', b'bad 2', None) else (left, kept)

@case('pages, feeds and searches without a network answer in time', **QUIET)
def rest_offline():
    t = time.time()
    answers = together(('podcast_search', {'term': 'news'}), ('torrent_search', {'query': 'ubuntu', 'sites': None}), ('rss_resolve', {'url': 'https://example.com/feed'}), ('discover_feeds', {'url': 'https://example.com'}), ('dns_test', {'targets': [{'id': 'a', 'servers': '1.1.1.1'}, {'id': 'b', 'servers': 'nonsense'}]}), ('tor_check', {'proxy': 'nonsense'}), ('proxy_test', {'settings': call('get_settings')}), ('check_app_update', {}), ('fastest_trackers', {}), ('media_probe', {'url': 'https://example.com/v'}))
    return None if len(answers) == 10 and window.running() and time.time() - t < 100 else f'{time.time() - t:.0f} s'

@case('site rules with patterns that cannot work', **QUIET)
def rest_patterns():
    page = ''.join(f'<a href="/f/{k}/file{k}.zip">f</a>' for k in range(30)) + '<a href="' + 'a' * 40 + '!">x</a>'
    Web.routes['page'] = lambda h: h.send(page.encode(), content_type='text/html')
    rule = dict(enabled=True, name='x', host='', onlyRule=True, follow=False, onAdd=False)
    fine = call('site_rule_test', rule={**rule, 'pattern': 'file1*.zip'}, url=W + '/page')
    t = time.time()
    for bad in ('(((', '(a+)+$', '[', '*' * 500, '\\', '(?<x>a)(?<x>b)', '', 'ş' * 3000):
        refused('site_rule_test', rule={**rule, 'pattern': bad}, url=W + '/page')
    refused('site_rule_test', rule={**rule, 'pattern': '*'}, url='nonsense')
    return None if fine and window.running() and time.time() - t < 20 else f'{time.time() - t:.0f} s'

@case('files without an end are never read to the end', **QUIET)
def rest_endless():
    os.path.exists('/tmp/pipe') or os.mkfifo('/tmp/pipe')
    i = bt_get('t.bin', [('t.bin', MB)])
    done(i)
    for p in ('/dev/zero', '/tmp/pipe', '/', '/proc/self/mem'):
        if not refused('backup_import', path=p):
            return f'{p} was taken as a backup'
        refused('torrent_merge_trackers', id=i, source='', file=p)
        refused('torrent_preview', source='', torrentFile=p)
        refused('torrent_certificate', id=i, certificate=p, key=p)
        refused('add_download', request={'url': '', 'torrentFile': p, 'kind': 'torrent'})
    return None if window.running() and memory() < 900 else 'the app is gone or took too much memory'

@case('free space, codes and folders for strange input', **QUIET)
def rest_input():
    for p in ('', '/none/at/all', '../..', 'relative', '\x00', '/' + 'x' * 5000, None):
        refused('disk_space', path=p)
    if 'svg' not in call('qr_svg', text='https://example.com/ş'):
        return 'no code'
    if not refused('qr_svg', text='x' * 9000):
        return 'a text that is too long'
    i = get('f.bin', 5000)
    done(i)
    os.remove(DOWN + '/f.bin')
    for c, a in (('open_file', {'id': i}), ('show_in_folder', {'id': i}), ('reveal_downloaded_file', {'id': i, 'path': '/etc/passwd'}), ('verify_checksum', {'id': i}), ('extract_download', {'id': i})):
        refused(c, **a)
    return None if window.running() and by_id(i) else 'the app is gone'

@case('sharing ends after the set time and the torrent leaves the list', seedAfterComplete=True, seedTimeLimit=1, seedRatio=0, seedLimitAction='remove', **QUIET)
def rest_share():
    i = bt_get('share.bin', [('share.bin', MB)])
    if not done(i):
        return by_id(i)['status']
    gone = wait(lambda: by_id(i) is None, 100, 0.5)
    return None if gone and right('share.bin', MB) else f'{by_id(i) and by_id(i)["status"]}, {files()}'

@case('a file or folder of somebody else with the same name is never moved or deleted', **QUIET)
def rest_strangers():
    i = get('same.bin', 6 * MB, MB)
    moving(i)
    call('pause_download', id=i)
    if not wait(lambda: by_id(i)['status'] == 'paused', 20):
        return by_id(i)['status']
    mine = [f'{DOWN}/same.bin/mine.txt', f'{OTHER}/same.bin/mine.txt', f'{DOWN}/lost.bin']
    def put(p):
        os.makedirs(os.path.dirname(p), exist_ok=True)
        open(p, 'w').write('mine')
    put(mine[0])
    call('move_download', id=i, dir=OTHER)
    if not os.path.isfile(mine[0]) or not os.path.isfile(f'{OTHER}/same.bin.part'):
        return f'after the move: {tree()}'
    put(mine[1])
    call('remove_download', id=i, deleteFiles=True)
    Web.routes['none'] = lambda h: h.send(b'gone', 404)
    j = request(f'{W}/none/lost.bin')
    if not wait(lambda: by_id(j)['status'] == 'failed', 40):
        return by_id(j)['status']
    put(mine[2])
    call('remove_download', id=j, deleteFiles=True)
    wait(lambda: not os.path.exists(f'{OTHER}/same.bin.part'), 10)
    time.sleep(2)
    return None if tree() == sorted(mine) else f'files: {tree()}'
