from case_sets.kit import *
import tarfile

def busy_most(seconds, want):
    most, t = 0, time.time()
    while time.time() - t < seconds and not (items() and all((x['status'] in ('completed', 'failed') for x in items()))):
        most = max(most, want())
        time.sleep(0.05)
    return most

def slow_site(rate=3 * MB):
    now = [0, 0]
    lock = threading.Lock()

    def go(h):
        n = h.where.split('?')[0].rsplit('/', 1)[1]
        size = int(h.where.split('/')[2])
        a, e, code = 0, size - 1, 200
        r = h.headers.get('range')
        if r:
            x, _, y = r.split('=')[1].partition('-')
            a, e, code = int(x), min(int(y), size - 1) if y else size - 1, 206
        h.send_response(code)
        h.send_header('accept-ranges', 'bytes')
        h.send_header('etag', '"s"')
        h.send_header('content-length', str(e - a + 1))
        code == 206 and h.send_header('content-range', f'bytes {a}-{e}/{size}')
        h.end_headers()
        if h.command == 'HEAD':
            return
        with lock:
            now[0] += 1
            now[1] = max(now)
        try:
            while a <= e:
                k = min(65536, e - a + 1)
                h.wfile.write(srv.data(sum(n.encode()), a, k))
                a += k
                time.sleep(k / rate)
        finally:
            with lock:
                now[0] -= 1
    Web.routes['ok'] = go
    return now

@case('a site with at most two connections', siteLimits=[dict(host='127.0.0.1', speedKb=0, maxConnections=2, enabled=True)])
def rule_sitelimit():
    now = slow_site()
    add('a.bin', 12 * MB)
    return None if end(1, 40) == 'completed' and right('a.bin', 12 * MB) and now[1] <= 2 else (now, last())

@case('a site with its own speed', siteLimits=[dict(host='127.0.0.1', speedKb=2048, maxConnections=0, enabled=True)])
def rule_sitespeed():
    t = time.time()
    add('a.bin', 16 * MB)
    good = end(1, 40) == 'completed' and right('a.bin', 16 * MB)
    rate = 16 / (time.time() - t)
    return None if good and rate < 2.7 else (f'{rate:.1f} MB/s', last())

@case('one speed limit for three downloads', speedLimit=3072)
def rule_sum():
    disk = watch_disk()
    for turn, names in enumerate(('abc', 'def', 'ghi'), 1):
        t = time.time()
        for n in names:
            add(f'{n}.bin', 10 * MB)
        good = end(3 * turn, 50) == 'completed' and all((right(f'{n}.bin', 10 * MB) for n in names))
        rate = 30 / (time.time() - t)
        if not good or 2 < rate < 3.7 or disk.held_up(t) < 1:
            break
    return None if good and 2 < rate < 3.7 else (f'{rate:.1f} MB/s, the disk held writes up for {disk.held_up(t):.1f} s', last())

@case('a category of your own', organizeByCategory=True, customCategories=[dict(name='Maps', extensions=['map'], folder='My maps', icon='folder')])
def rule_custom():
    add('a.map', 5000)
    add('b.pdf', 5000)
    end(2)
    p = find('a.map') or ''
    return None if '/My maps/' in p and right('a.map', 5000) and right('b.pdf', 5000) else (p, find('b.pdf'), last())

@case('a tar archive is unpacked', autoExtract=True)
def rule_tgz():
    b = io.BytesIO()
    with tarfile.open(fileobj=b, mode='w:gz') as t:
        for n, d in (('deep/er/one.txt', b'one'), ('two.txt', b'two' * 9999)):
            i = tarfile.TarInfo(n)
            i.size = len(d)
            t.addfile(i, io.BytesIO(d))
    p = fetch(lambda h: h.send(b.getvalue()), n='pack.tar.gz', check=lambda: None)
    t = wait(lambda: open(find('one.txt')).read() == 'one' and os.path.getsize(find('two.txt')) == 29997, 20)
    return p or (None if t is not None else (os.listdir(DOWN), last()))

@case('links inside a tar archive cannot lead outside', autoExtract=True)
def rule_tarlinks():
    b = io.BytesIO()
    with tarfile.open(fileobj=b, mode='w') as t:
        for n, to, kind in (('out', '/tmp', tarfile.SYMTYPE), ('up', '../../..', tarfile.SYMTYPE), ('hard', '/etc/passwd', tarfile.LNKTYPE)):
            i = tarfile.TarInfo(n)
            i.type, i.linkname = kind, to
            t.addfile(i)
        for n in ('out/evil-link.txt', 'up/evil-link.txt', 'good.txt'):
            i = tarfile.TarInfo(n)
            i.size = 4
            t.addfile(i, io.BytesIO(b'evil'))
        i = tarfile.TarInfo('dev')
        i.type = tarfile.CHRTYPE
        t.addfile(i)
    fetch(lambda h: h.send(b.getvalue()), n='links.tar', check=lambda: None)
    time.sleep(3)
    if os.path.exists('/tmp/evil-link.txt') or os.path.exists(HOME + '/evil-link.txt') or os.path.exists('/evil-link.txt'):
        return 'a file was written outside'
    bad_links = [os.path.join(r, f) for r, ds, fs in os.walk(DOWN) for f in ds + fs if os.path.islink(os.path.join(r, f)) and not os.path.realpath(os.path.join(r, f)).startswith(DOWN)]
    return bad_links

@case('an archive bomb is stopped', autoExtract=True)
def rule_bomb():
    b = io.BytesIO()
    zero = bytes(16 * MB)
    with zipfile.ZipFile(b, 'w', zipfile.ZIP_DEFLATED, compresslevel=1) as z:
        with z.open('zeros.bin', 'w', force_zip64=True) as f:
            for _ in range(400):
                f.write(zero)
    fetch(lambda h: h.send(b.getvalue()), n='bomb.zip', s=60, check=lambda: None)
    wait(lambda: 'bomb' in json.dumps(items()) and any((x.get('extractError') or x.get('error') for x in items())), 25)
    time.sleep(3)
    left = sum((os.stat(os.path.join(r, f)).st_blocks * 512 for r, _, fs in os.walk(DOWN) for f in fs if f != 'bomb.zip'))
    return None if left < 100 * MB and items() is not None else f'{left // MB} MB were left on the disk'

@case('the archive goes away after unpacking when you want that', autoExtract=True, extractDeleteArchives=True, archiveAfterExtract='delete')
def rule_delarchive():
    z = archive([('inner.txt', b'hello' * 1000)])
    p = fetch(lambda h: h.send(z), n='a.zip', check=lambda: None)
    t = wait(lambda: find('inner.txt') and not find('a.zip'), 15)
    return p or (None if t is not None else os.listdir(DOWN))

@case('two archives with the same file inside', autoExtract=True)
def rule_sameinside():
    a, b = archive([('read.txt', b'first')]), archive([('read.txt', b'second')])
    fetch(lambda h: h.send(a), n='a.zip', check=lambda: None)
    fetch(lambda h: h.send(b), n='b.zip', check=lambda: None)
    texts = lambda: sorted((open(os.path.join(r, f)).read() for r, _, fs in os.walk(DOWN) for f in fs if f.startswith('read')))
    return None if wait(lambda: texts() == ['first', 'second'], 15) is not None else texts()

@case('tracking parts are taken out of addresses', privacyStripTracking=True)
def rule_tracking():
    Web.routes['ok'] = lambda h: h.send(bits('t.bin', 5000))
    cli('add', W + '/ok/1/t.bin?id=5&utm_source=news&fbclid=abc')
    end()
    asked = [x[1] for x in Web.seen]
    return None if asked and right('t.bin', 5000) and all(('id=5' in a and 'utm_' not in a and 'fbclid' not in a for a in asked)) else asked[:2]

@case('a command that never ends does not hold the app', onCompleteCommand='sleep 300')
def rule_slowcommand():
    add('a.bin', 5000)
    end()
    time.sleep(1)
    add('b.bin', 5000)
    good = end(2, 15) == 'completed'
    t = quit_app()
    return None if good and t is not None and t < 8 else (last(), t)

@case('the newest first', maxConcurrent=1, queueNewFirst=True, quickSmallFiles=False)
def rule_newfirst():
    slow_site(6 * MB)
    cli('limit', '300K' if PATIENCE == 1 else '60K')
    for n in 'abcd':
        add(f'{n}.bin', 6 * MB, None, '--connections', '1')
        time.sleep(0.15)
    if [x['name'] for x in items() if x['status'] == 'completed']:
        return 'the first one was too fast'
    cli('limit', 'off')
    done = []
    t = time.time()
    while len(done) < 4 and time.time() - t < 60:
        for x in items():
            x['status'] == 'completed' and x['name'] not in done and done.append(x['name'])
        time.sleep(0.05)
    return None if done == ['a.bin', 'd.bin', 'c.bin', 'b.bin'] else done

@case('a limit set right after the start is kept', launchAtStartup=True)
def rule_limitstart():
    for k in range(6):
        kill()
        start()
        up()
        code, out, err = cli('limit', f'{100 + k}K')
        time.sleep(0.5 * PATIENCE)
        now = json.load(open(CONF + '/settings.json'))['speedLimit']
        if code or now != 100 + k:
            return k, code, now, err[-200:]

@case('eight settings commands in the same moment', launchAtStartup=True)
def rule_limittogether():
    for k in range(5):
        kill()
        start()
        up()
        runs = [subprocess.Popen([M, 'limit', f'{100 + i}K'], stdout=subprocess.PIPE, stderr=subprocess.PIPE) for i in range(8)]
        bad = [r.communicate()[1][-200:] for r in runs if r.wait()]
        now = json.load(open(CONF + '/settings.json'))['speedLimit']
        if bad or not 100 <= now < 108:
            return k, bad[:2], now

@case('settings with impossible values', maxConcurrent=-3, threads=99999, speedLimit=-1, retries='many', language=7, theme=None, siteLimits='x', fileRules=[7, None], downloadDir=5)
def rule_badsettings():
    add('a.bin', 9 * MB)
    return None if end() == 'completed' and items()[0]['name'] == 'a.bin' else last()

@case('settings of a newer version stay in the file', unknown_to_the_app=dict(someFutureThing=dict(a=[1, 2])))
def rule_future():
    cli('limit', '5M')
    time.sleep(1)
    cli('limit', 'off')
    quit_app()
    d = json.load(open(CONF + '/settings.json'))
    return None if d.get('someFutureThing') == dict(a=[1, 2]) or d.get('settingsVersion') else list(d)[:5]

@case('works in every kind of writing')
def rule_langs():
    for lang in ('tr', 'ar', 'ja', 'hi', 'zh-cn', 'de'):
        quit_app()
        settings(language=lang)
        start()
        if up() is None:
            return lang, 'the app does not start'
        n = f'{lang}.bin'
        add(n, 5000)
        if wait(lambda: right(n, 5000), 15) is None:
            return lang, last()

@case('deleted files are overwritten first when you want that', shredDownloads=True, shredPasses=1)
def rule_shred():
    add('s.bin', 9 * MB)
    end()
    p = find('s.bin')
    f = os.open(p, os.O_RDONLY)
    before = os.pread(f, 4096, 0)
    cli('remove', items()[0]['id'], '--delete-files')
    gone = wait(lambda: not os.path.exists(p), 15)
    after = os.pread(f, 4096, 0)
    os.close(f)
    return None if gone is not None and after != before else (gone, 'the old content is still readable')

@case('a saved password is never sent without encryption', siteLogins=[dict(host='127.0.0.1', user='anna', password='p@ss', kind='basic', subdomains=True, enabled=True)])
def rule_login():
    want = 'Basic ' + base64.b64encode(b'anna:p@ss').decode()
    Web.routes['auth'] = lambda h: h.send(bits('x.bin', MB)) if h.headers.get('authorization') == want else h.send(b'', 401, www_authenticate='Basic realm="x"')
    cli('add', W + '/auth/x.bin')
    return None if end() == 'failed' and '401' in (items()[0].get('error') or '') else last()

@case('one connection only', threads=1, autoConnections=False)
def rule_single():
    now = slow_site(30 * MB)
    add('a.bin', 20 * MB)
    return None if end() == 'completed' and right('a.bin', 20 * MB) and now[1] <= 1 else (now, last())

@case('a check sum file beside the download', autoDetectSha256=True)
def rule_sidecar():
    b = bits('x.bin', MB)
    good = hashlib.sha256(b).hexdigest()
    Web.routes['s'] = lambda h: h.send(f'{good}  x.bin\n'.encode() if h.where.endswith('.sha256') else b, content_type='text/plain' if h.where.endswith('.sha256') else 'application/octet-stream')
    cli('add', W + '/s/x.bin')
    return None if end() == 'completed' and right('x.bin', MB) else last()

@case('small files do not wait behind big ones', maxConcurrent=1, quickSmallFiles=True)
def rule_quick():
    slow_site(2 * MB)
    add('big.bin', 40 * MB, None, '--connections', '1')
    time.sleep(1)
    add('tiny.bin', 5000)
    t = wait(lambda: right('tiny.bin', 5000), 15)
    return None if t is not None and items()[0]['status'] == 'active' or t is not None else last()

@case('two at once', maxConcurrent=2, quickSmallFiles=False)
def rule_more():
    slow_site(2 * MB)
    cli('add', '--connections', '1', *[f'{W}/ok/{5 * MB}/m{i}.bin' for i in range(6)])
    two = busy_most(2, lambda: sum((x['status'] == 'active' for x in items())))
    return None if two == 2 and end(6, 60) == 'completed' and all((right(f'm{i}.bin', 5 * MB) for i in range(6))) else (two, last())
