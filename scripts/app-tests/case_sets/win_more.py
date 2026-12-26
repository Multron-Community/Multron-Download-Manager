from case_sets.kit import *
from case_sets import doors, media
from case_sets.win import OTHER, again, bt_get, done, get, good, moving, slow, tree
import gzip
import window
from window import by_id, call, refused, request, shown, together

def change(**new):
    now = call('get_settings')
    return call('save_settings_changes', base={k: now[k] for k in new}, next=new)

def pressed(jobs):
    for command, args in jobs:
        try:
            refused(command, **args)
        except (RuntimeError, OSError):
            return

def size_and_rest(i):
    x = by_id(i)
    p = os.path.join(x['dir'], x['name'])
    if tree() != [p]:
        return f'the list says {p}, on the disk is {tree()}'
    return None if sha(p) == srv.digest(sum(b'h.bin'), 40 * MB) else 'wrong content'

def page(text, kind='text/html; charset=utf-8'):
    return lambda h: h.send(text.encode() if isinstance(text, str) else text, ranges=False, content_type=kind)

def zipped(names, size=50):
    b = io.BytesIO()
    with zipfile.ZipFile(b, 'w', zipfile.ZIP_DEFLATED) as z:
        for n in names:
            z.writestr(n, bits(os.path.basename(n), size))
    return b.getvalue()

@case('a link is looked at before it is added')
def win_probe():
    Web.routes['ok'] = lambda h: h.send(bits('a.bin', MB))
    Web.routes['gone'] = lambda h: h.send(b'', 404)
    Web.routes['page'] = page('<title>x</title>')
    a = call('probe_url', url=W + '/ok/1048576/a.bin')
    if a['total'] != MB or a['filename'] != 'a.bin' or not a['resumable']:
        return f'{a}'
    for u in ('/gone/x.bin', '/page/x'):
        b = together(('probe_url', {'url': W + u}), ('check_link', {'url': W + u}))
        if any(x.get('ok', {}).get('total') == MB for x in b):
            return f'{u}: {b}'
    for u in ('', 'x', 'http://', 'file:///etc/passwd', 'http://127.0.0.1:9/x', 'magnet:?xt=urn:btih:' + 'a' * 40, 'http://[::1', 'x' * 60000):
        together(('probe_url', {'url': u}), ('check_link', {'url': u}))
    return f'{len(shown())} entries were made' if shown() else None

@case('a check sum beside the file is found')
def win_findsum():
    Web.routes['ok'] = lambda h: h.send(bits('a.bin', MB))
    digest = srv.digest(sum(b'a.bin'), MB)
    Web.routes['set'] = lambda h: h.send(f'{digest}  a.bin\n{"0" * 64}  b.bin\n'.encode(), ranges=False) if h.where.endswith('SHA256SUMS') else h.send(bits('a.bin', MB)) if h.where.endswith('a.bin') else h.send(b'', 404)
    a = call('find_sha256', url=W + '/set/a.bin', filename='a.bin')
    if not a or a['hash'].lower() != digest:
        return f'{a}'
    Web.routes['odd'] = lambda h: h.send(os.urandom(3 * MB), ranges=False)
    b = call('find_sha256', url=W + '/odd/a.bin', filename='a.bin')
    return f'made up: {b}' if b else None

@case('a page with thousands of links is read')
def win_scan():
    links = ''.join(f'<a href="f{i}.zip">file {i}</a>' for i in range(4000)) + '<a href="javascript:x">j</a><a href="file:///etc/passwd">f</a><a href="//x.example/y.rar">y</a><a href="../up.iso">u</a><a href="f1.zip">again</a><a href="http://[::1">bad</a>'
    Web.routes['page'] = page(f'<html><title>Şarkı 雪</title><base href="{W}/deep/er/"><body>{links}')
    a = call('scan_page', url=W + '/page/list')
    urls = [x['url'] for x in a['links']]
    bad = [u for u in urls if not u.startswith(('http://', 'https://'))]
    if bad or len(urls) != len(set(urls)) or a['title'] != 'Şarkı 雪' or W + '/deep/er/f1.zip' not in urls:
        return f'{len(urls)} links, {a["title"]!r}, {bad[:3]}, {urls[:2]}'
    for text in ('', '<', '<a href="' * 50000, '\0' * 90000, '<a href=x>' * 200000, '<!--' * 100000):
        Web.routes['odd'] = page(text)
        together(('scan_page', {'url': W + '/odd/x', 'timeout': 10}))
    return None

@case('one file is taken out of an archive on the server')
def win_pick():
    whole = zipped(['a.txt', 'dir/b.bin', 'dir/ş 雪.bin'], 200000)
    Web.routes['z'] = lambda h: h.send(whole)
    box = call('archive_list', url=W + '/z/p.zip')
    names = [e['path'] for e in box['entries']]
    if sorted(names) != ['a.txt', 'dir/b.bin', 'dir/ş 雪.bin']:
        return f'{names}'
    e = next(x for x in box['entries'] if x['path'] == 'dir/b.bin')
    i = request(W + '/z/p.zip', archive={'format': box['format'], 'archiveSize': box['size'], 'entry': e})
    if not done(i):
        return f'{by_id(i)["status"]} {by_id(i).get("error")}'
    got = [p for p in tree() if p.endswith('b.bin')]
    if len(got) != 1 or open(got[0], 'rb').read() != bits('b.bin', 200000):
        return f'files: {tree()}'
    for body in (b'', b'PK', whole[:-30], whole[:1000], os.urandom(5000), whole.replace(b'PK\x01\x02', b'PK\x01\x03')):
        Web.routes['z'] = lambda h, body=body: h.send(body)
        together(('archive_list', {'url': W + '/z/p.zip'}))

@case('a feed is found, read and one item is downloaded', rssEnabled=True, rssInterval=60)
def win_feed():
    Web.routes['ok'] = lambda h: h.send(bits('e.bin', MB))
    Web.routes['blog'] = page('<html><head><link rel="alternate" type="application/rss+xml" title="News" href="/feed/a"></head></html>')
    items_ = ''.join(f'<item><title>Part {i} &amp; more</title><guid>g{i}</guid><enclosure url="{W}/ok/{MB}/e.bin?{i}" length="1" type="application/octet-stream"/></item>' for i in range(30))
    Web.routes['feed'] = page(f'<?xml version="1.0"?><rss version="2.0"><channel><title>News</title>{items_}</channel></rss>', 'application/rss+xml')
    found = call('discover_feeds', url=W + '/blog')
    if not found or found[0]['url'] != W + '/feed/a':
        return f'{found}'
    if call('rss_resolve', url=W + '/feed/a')['url'] != W + '/feed/a':
        return 'the address changed'
    change(rssFeeds=[{'url': W + '/feed/a', 'name': 'News', 'enabled': True}])
    call('rss_refresh')
    f = call('rss_feeds')[0]
    list_ = f['state']['items'] if 'items' in f['state'] else []
    if len(list_) != 30:
        return f'{len(list_)} items, {str(f["state"])[:200]}'
    answers = together(*[('rss_download', {'feed': f['url'], 'item': list_[0]['id']})] * 3, ('rss_mark', {'feed': f['url'], 'item': list_[1]['id']}))
    wait(lambda: shown() and all(x['status'] in ('completed', 'failed') for x in shown()), 30)
    if not refused('rss_download', feed=f['url'], item='nothing'):
        return 'an item that is not there was downloaded'
    marked = [x for x in call('rss_feeds')[0]['downloaded']]
    return None if shown() and list_[1]['id'] in marked and list_[0]['id'] in marked else f'{len(shown())} entries, marked {marked}, {answers}'

@case('the hours of the week stop and start downloads')
def win_plan():
    i = get('w.bin', 70 * MB, 2 * MB, threads=1)
    t = bt_get('week.bin', [('week.bin', 40 * MB)], 2 * MB)
    moving(i), moving(t)
    for r in range(2):
        change(weekPlanEnabled=True, weekPlan='2' * 168)
        if not wait(lambda: all(by_id(k)['status'] in ('paused', 'queued') for k in (i, t)), 45):
            return f'round {r}: not stopped: {[(x["name"], x["status"]) for x in shown()]}'
        at = [by_id(k)['downloaded'] for k in (i, t)]
        time.sleep(3)
        if any(by_id(k)['downloaded'] > a + 300000 for k, a in zip((i, t), at)):
            return f'round {r}: it goes on'
        change(weekPlan='0' * 168)
        if not wait(lambda: any(by_id(k)['status'] == 'active' for k in (i, t)), 45):
            return f'round {r}: not started again: {[(x["name"], x["status"]) for x in shown()]}'
    change(weekPlanEnabled=False)
    return good(i, 'w.bin', 70 * MB) if done(i, 90) and done(t, 90) else f'{[(x["name"], x["status"]) for x in shown()]}'

@case('a downloading file keeps right through a dead proxy')
def win_proxy():
    i = get('p.bin', 20 * MB, 2 * MB)
    moving(i)
    change(proxyMode='manual', proxyType='http', proxyHost='127.0.0.1', proxyPort=9, proxyBypass='')
    time.sleep(5)
    change(proxyMode='none')
    if by_id(i)['status'] in ('failed', 'paused'):
        call('resume_download', id=i)
    return good(i, 'p.bin', 20 * MB) if done(i, 90) else f'{by_id(i)["status"]} {by_id(i).get("phase")} {by_id(i).get("error")}'

@case('the number of connections changed all the time')
def win_threads():
    i = get('t.bin', 30 * MB, MB)
    moving(i)
    for n in [1, 32, 2, 16, 1, 64, 3, 8] * 3:
        call('set_threads', id=i, threads=n)
        time.sleep(0.1)
    return good(i, 't.bin', 30 * MB) if done(i, 60) else by_id(i)['status']

@case('the speed limit is changed while it downloads')
def win_speed():
    i = get('v.bin', 120 * MB, 2 * MB)
    moving(i)
    call('save_settings_changes', base={'speedLimit': 0}, next={'speedLimit': 1000})
    time.sleep(2)
    if by_id(i)['status'] != 'active':
        return f"{by_id(i)['status']} before the limit could be measured"
    a, t = by_id(i)['downloaded'], time.time()
    time.sleep(5)
    rate = (by_id(i)['downloaded'] - a) / (time.time() - t) / 1024
    if not 500 < rate < 1500:
        return f'{rate:.0f} KB/s with a limit of 1000'
    change(speedLimit=0)
    return None if done(i, 30) else 'still slow without the limit'

@case('a password is not sent over an open connection')
def win_login():
    seen = []
    Web.routes['safe'] = lambda h: (seen.append(h.headers.get('authorization')), h.send(b'no', 401, **{'www-authenticate': 'Basic realm="x"'}))
    i = request(W + '/safe/l.bin', loginUser='user', loginPassword='geheim-55')
    if not wait(lambda: by_id(i)['status'] == 'failed', 20):
        return by_id(i)['status']
    why = refused('set_download_login', id=i, user='user', password='geheim-55', remember=True)
    if not why or 'HTTPS' not in why:
        return f'no reason given: {why}'
    call('resume_download', id=i)
    time.sleep(2)
    if any(seen):
        return f'sent: {seen}'
    return next((f'others can read {p}' for p in traces('geheim-55') if os.stat(os.path.join(HOME, p)).st_mode & 0o077), None)

@case('folders of the categories renamed while files arrive', organizeByCategory=True)
def win_categories():
    ids = [get(f'c{k}.{e}', 6 * MB, MB) for k, e in enumerate(('mp4', 'mp3', 'pdf', 'zip', 'exe', 'bin'))]
    [moving(i) for i in ids]
    for c in ('de', 'tr', 'ja', 'en'):
        change(language=c)
        together(('apply_category_language', {'rename': True}))
    [done(i, 60) for i in ids]
    names = [f'c{k}.{e}' for k, e in enumerate(('mp4', 'mp3', 'pdf', 'zip', 'exe', 'bin'))]
    return next((w for i, n in zip(ids, names) if (w := good(i, n, 6 * MB))), None) or (None if len(tree()) == 6 else f'files: {tree()}')

@case('pictures from the web that are none')
def win_picture():
    bodies = {'big': b'\x89PNG\r\n\x1a\n' + bytes(40 * MB), 'page': b'<html>', 'svg': b'<svg onload="alert(1)"/>', 'none': b'', 'gif': b'GIF89a' + b'\xff' * 100}
    for n, b in bodies.items():
        Web.routes['pic'] = lambda h, b=b: h.send(b, ranges=False, content_type='image/png')
        together(('web_picture', {'url': W + '/pic/' + n}))
    for u in ('', 'file:///etc/passwd', 'data:image/png;base64,AA', 'http://127.0.0.1:9/x'):
        if not refused('web_picture', url=u):
            return f'{u!r} was shown'
    for p in ('', '/etc/passwd', '/dev/zero', '/none', DOWN):
        if not refused('background_store', path=p):
            return f'{p!r} became the background'

@case('backups by themselves with a full list')
def win_autobackup():
    ids = [get(f'a{k}.bin', 2000, startPaused=True) for k in range(120)]
    one = together(*[('auto_backup_now', {})] * 4)
    folder, files = call('auto_backups')
    if not files or any('bad' in a for a in one):
        return f'{files} {one}'
    call('remove_downloads', ids=ids, deleteFiles=False)
    n, _ = call('backup_import', path=os.path.join(folder, files[0]['name']))
    return None if n == 120 and len(shown()) == 120 else f'{n} of 120 came back'

@case('a program is not started without asking')
def win_program():
    i = get('setup.exe', 5000)
    done(i)
    why = refused('open_file', id=i)
    if not why or 'confirm' not in why:
        return f'{why}'
    return good(i, 'setup.exe', 5000)

@case('shredded files leave nothing')
def win_shred():
    i, j = get('s.bin', 3 * MB), get('u.bin', 20 * MB, MB)
    done(i), moving(j)
    call('remove_downloads', ids=[i, j], deleteFiles=True, shred=True)
    return None if wait(lambda: not tree(), 20) and not shown() else f'left: {tree()}'

@case('cookies are gone when they are cleared')
def win_cookies():
    seen = []
    Web.routes['c'] = lambda h: (seen.append(h.headers.get('cookie')), h.send(bits('k.bin', MB)))[1]
    i = request(W + '/c/k.bin', cookies=[{'name': 'sid', 'value': 'geheimkeks', 'domain': '127.0.0.1', 'path': '/', 'secure': False, 'httpOnly': True}])
    done(i)
    if not any(c and 'geheimkeks' in c for c in seen):
        return f'the cookie was not sent: {seen[:3]}'
    call('clear_cookies')
    return None if wait(lambda: not traces('geheimkeks'), 10) else f'still in {traces("geheimkeks")}'

@case('settings of an old window do not undo new ones')
def win_oldwindow():
    old = call('get_settings')
    change(threads=11, maxConcurrent=7)
    call('save_settings_changes', base=old, next={**old, 'retries': 9})
    now = call('get_settings')
    got = [now[k] for k in ('threads', 'maxConcurrent', 'retries')]
    return None if got == [11, 7, 9] else f'{got}'

@case('five hundred added through the window at once', maxConcurrent=8)
def win_flood():
    Web.routes['ok'] = lambda h: h.send(bits(h.where.rsplit('/', 1)[1], 3000))
    for r in range(5):
        answers = together(*[('add_download', {'request': {'url': f'{W}/ok/3000/m{r}-{k}.bin'}}) for k in range(100)])
        bad = [a['bad'] for a in answers if 'bad' in a]
        if bad:
            return bad[0]
    if not wait(lambda: sum(x['status'] == 'completed' for x in shown()) == 500, 100, 0.5):
        return f'{sum(x["status"] == "completed" for x in shown())} of 500'
    return None if len(tree()) == 500 else f'{len(tree())} files'

@case('killed while an unfinished file is moved and renamed')
def win_halfkill():
    i = get('h.bin', 40 * MB, 3 * MB)
    moving(i)
    time.sleep(PATIENCE)
    names = ['h.bin', 'h1.bin', 'h2.bin', 'h3.bin']
    for k, d in enumerate((OTHER, DOWN, OTHER, DOWN + '/x')):
        before = by_id(i)['downloaded']
        jobs = [('move_download', {'id': i, 'dir': d})] if k % 2 else [('rename_download', {'id': i, 'name': names[k + 1]}), ('move_download', {'id': i, 'dir': d})]
        threading.Thread(target=lambda: pressed(jobs), daemon=True).start()
        time.sleep(0.02 + 0.3 * k)
        kill()
        window.launch()
        if not wait(lambda: by_id(i)['status'] in ('active', 'queued', 'completed'), 15):
            return f'round {k}: {by_id(i)["status"]} {by_id(i).get("error")}'
        time.sleep(1)
        now = by_id(i)['downloaded']
        if now < before * 0.5:
            return f'round {k}: {before} bytes before, {now} after, files {tree()}'
    if not done(i, 60):
        return f'{by_id(i)["status"]} {by_id(i).get("error")}'
    return size_and_rest(i)

@case('killed right after a file was given another name')
def win_namekill():
    i = get('n.bin', 5 * MB)
    done(i)
    time.sleep(PATIENCE)
    for k in range(5):
        threading.Thread(target=lambda: pressed([('rename_download', {'id': i, 'name': f'n{k}.bin'})]), daemon=True).start()
        time.sleep(0.01 + 0.02 * k)
        kill()
        window.launch()
        x = by_id(i)
        if tree() != [os.path.join(x['dir'], x['name'])] or os.path.getsize(tree()[0]) != 5 * MB:
            return f'round {k}: the list says {x["name"]}, on the disk is {tree()}'

@case('a list of films with one that is private', **media.MEDIA)
def win_films():
    media.tools()
    os.path.exists('/tmp/fetched') and os.remove('/tmp/fetched')
    i = request(f'{W}/v/some', kind='media', quality='720', playlist=True)
    if not wait(lambda: by_id(i)['status'] in ('completed', 'failed'), 60, 0.2):
        return f'{by_id(i)["status"]} {by_id(i).get("phase")}'
    x = by_id(i)
    films = sorted(f for f in os.listdir(DOWN) if f.endswith('.mp4'))
    told = open('/tmp/fetched').read()
    if films != ['1.mp4', '2.mp4', '4.mp4', '5.mp4'] or told != '1 2 4 5 ':
        return f'{films}, fetched {told}, {x["status"]} {x.get("error")}'
    return None if 'rivate' in (x.get('error') or '') else f'the missing film is not named: {x["status"]} {x.get("error")}, {x.get("phase")}'

@case('a block list of a torrent, packed and with odd letters')
def win_blocklist():
    lists = {'odd': b'Caf\xe9:9.9.9.0-9.9.9.255\n127.0.0.0 - 127.255.255.255 , 000 , here\n', 'free': b'127.0.0.0 - 127.255.255.255 , 200 , here\n9.9.9.9-1.1.1.1\n8.8.8.8\n', 'none': b'nothing here', 'cut': b''}
    def answer(h):
        name = h.where.split('/')[2]
        packed = gzip.compress(lists[name])
        h.send(packed[:20] if name == 'cut' else packed, ranges=False)
    Web.routes['l'] = answer
    change(ipFilterEnabled=True, ipFilterSource=f'{W}/l/odd')
    if not wait(lambda: call('ip_filter_status')['rules'] == 2, 15, 0.2):
        return f'odd: {call("ip_filter_status")}'
    i = bt_get('blocked', [('b1.bin', 3 * MB)])
    if wait(lambda: by_id(i)['downloaded'] > 0, 12, 0.2):
        return 'a blocked peer sent something'
    for bad in ('none', 'cut'):
        change(ipFilterSource=f'{W}/l/{bad}')
        now = call('ip_filter_status')
        if not now['error'] or now['rules'] != 2:
            return f'{bad}: {now}'
    change(ipFilterSource=f'{W}/l/free')
    now = call('ip_filter_status')
    if now['error'] or now['rules'] != 1:
        return f'free: {now}'
    return None if done(i, 90) else f'the peer is still blocked: {by_id(i)["status"]} {by_id(i)["downloaded"]}'

@case('old entries leave the history', historyKeepDays=30)
def win_history():
    path, now = DATA + '/download-history.json', int(time.time() * 1000)
    days = {'a': 0, 'b': 29, 'c': 31, 'd': 4000, 'e': -400}
    kill()
    with open(path, 'w') as f:
        json.dump([dict(id=k, name=f'{k}.bin', url=f'{W}/{k}', size=1, kind='http', host='127.0.0.1', dir=DOWN, at=now - d * 86400000) for k, d in days.items()], f)
    window.launch()
    left = lambda: sorted(x['id'] for x in call('download_history'))
    if not wait(lambda: left() == ['a', 'b', 'e'], 15, 0.3):
        return f'left: {left()}'
    change(historyKeepDays=10)
    if not wait(lambda: left() == ['a', 'e'], 15, 0.3):
        return f'after 10 days: {left()}'
    again()
    return None if wait(lambda: left() == ['a', 'e'], 15, 0.3) else f'after a restart: {left()}'

@case('sizes for the quality menu of the extension', **{**doors.KNOWN, **media.MEDIA})
def win_sizes():
    media.film('plain')
    if not doors.open_door(doors.bridge(), '/api/ping', origin=doors.E):
        return 'no answer'
    look = lambda kind, t=30: doors.ask(doors.bridge(), '/api/sizes', {'url': f'{W}/v/{kind}'}, origin=doors.E, t=t)
    code, body = look('direct')
    if code != 200 or not any(json.loads(body)['sizes'].values()):
        return f'direct: {code} {body[:200]}'
    code, body = look('page')
    if code != 502 or not json.loads(body)['error']:
        return f'page: {code} {body[:200]}'
    got = []
    crowd = [threading.Thread(target=lambda k=k: got.append(look(f'direct{k}', 60)[0])) for k in range(12)]
    [t.start() for t in crowd]
    [t.join() for t in crowd]
    if got != [200] * 12:
        return f'twelve at once: {got}'
    at = time.time()
    code = look('silent', 150)[0]
    if code != 502 or time.time() - at > 130:
        return f'silent: {code} after {time.time() - at:.0f} s'
    return None if wait(lambda: not media.helpers(), 10) else f'still runs: {media.helpers()}'

@case('a second quiet start leaves the window hidden')
def win_quiet():
    seen = lambda: call('plugin:window|is_visible', label='main')
    call('plugin:window|hide', label='main')
    if wait(lambda: not seen(), 10) is None:
        return 'the window does not hide'
    for _ in range(3):
        start(None, '--minimized').wait(20)
        time.sleep(1)
        if seen():
            return 'a start with the system opened the window'
    os.remove(DATA + '/cli.json')
    if cli('list')[0] != 0 or seen():
        return f'the command line: window open {seen()}'
    start().wait(20)
    return None if wait(seen, 10) is not None else 'a normal start does not open it'

SMALL = "const bar = document.querySelector('.progress-track > div'); return [parseFloat(bar?.style.width) || 0, document.body.innerText]"

@case('the small download window keeps counting while the main window is in the tray', **{**doors.KNOWN, 'progressWindow': True, 'closeToTray': True})
def win_watched():
    Web.routes['s'] = slow(400000)
    port = doors.bridge()
    if not doors.open_door(port, '/api/ping', origin=doors.E):
        return 'no answer'
    refused('plugin:window|close', label='main')
    if wait(lambda: not call('plugin:window|is_visible', label='main'), 10) is None:
        return 'the window does not go to the tray'
    code, answer = doors.ask(port, '/api/download', {'url': f'{W}/s/{24 * MB}/film.bin', 'filename': 'film.bin'}, origin=doors.E)
    if code != 200:
        return code, answer[:90]
    widths, end = set(), time.time() + 60
    while time.time() < end:
        width, text = window.inside('#ask', SMALL) or (0, '')
        widths.add(width)
        if 'Completed' in text:
            break
        time.sleep(0.4)
    between = [x for x in widths if 0 < x < 100]
    return None if len(between) >= 3 and 'Completed' in text else (sorted(widths), text[:200])
