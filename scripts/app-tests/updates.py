from app import *

def package(which):
    return subprocess.run(f'rpm -qp --qf %{{VERSION}} /pkg/{which}/*.rpm', shell=True, capture_output=True, text=True).stdout
B = 'http://127.0.0.1:8099'
OLD = package('a')
NEW = package('b')
KEY = open('/srv/files/key.pub').read().strip()
ENV = {'MULTRON_UPDATE_API': B + '/static/latest', 'MULTRON_UPDATE_PUBKEY': KEY, 'RUST_LOG': 'info'}

def asked():
    try:
        return open('/tmp/asked').read().split()
    except OSError:
        return []

def version():
    return subprocess.run(['rpm', '-q', '--qf', '%{VERSION}', 'multron-download-manager'], capture_output=True, text=True).stdout

def pkexec(body):
    open('/usr/bin/pkexec', 'w').write('#!/bin/sh\n' + body + '\n')
    os.chmod('/usr/bin/pkexec', 493)

def back():
    kill()
    subprocess.run('rpm -U --oldpackage --replacepkgs /pkg/a/*.rpm', shell=True, capture_output=True)
    shutil.rmtree(CACHE + '/update', ignore_errors=True)
    for f in ('update-attempt.json',):
        try:
            os.remove((CONF if f == 'settings.json' else DATA) + '/' + f)
        except OSError:
            pass
which = sys.argv[1]
os.environ.update(ENV)
print('==', which)

if which == 'works':
    pkexec('exec "$@"')
    s = server(RATE=6000000.0, CUT=5000000.0)
    settings(autoUpdate=False)
    start()
    up()
    ok('no update while it is switched off', version() == OLD and (not glob.glob(CACHE + '/update/*')))
    size = 80 * srv.MB
    for i in range(3):
        cli('add', f'{B}/f/steady/{size}/d{i}.bin')
    cli('add', 'magnet:?xt=urn:btih:' + 'ab' * 20 + '&dn=test')
    time.sleep(3)
    quit_app()
    settings(autoUpdate=True)
    first = start()
    up()
    old = pids()
    t = wait(lambda: version() == NEW and pids() and (pids() != old) and (items() is not None), 150)
    ok('updated itself over a line that breaks every 5 MB', t is not None, f'{t} s, version {version()}')
    time.sleep(2)
    ok('one copy runs', len(pids()) == 1, pids())
    exe = os.readlink(f'/proc/{pids()[0]}/exe') if pids() else ''
    ok('it runs the new file', exe and 'deleted' not in exe, exe)
    d = wait(lambda: sum((x['status'] == 'completed' for x in items())) >= 3, 150)
    ok('the downloads went on and finished', d is not None, f'{d} s')
    for i in range(3):
        p = find(f'd{i}.bin')
        ok(f'd{i}.bin is intact', bool(p) and sha(p) == srv.digest(sum(f'd{i}.bin'.encode()), size))
    ok('the torrent is still in the list', any(('torrent' in str(x.get('kind', '')) for x in items() or [])), [x['name'] for x in items() or []])
    ok('the attempt note is gone after success', not os.path.exists(DATA + '/update-attempt.json'))
    ok('quits', quit_app() is not None)

if which == 'denied':
    pkexec('echo x >> /tmp/asked; exit 126')
    s = server()
    settings(autoUpdate=True)
    start()
    up()
    t = wait(lambda: os.path.exists('/tmp/asked') and len(asked()) >= 2, 120)
    ok('asked for permission twice', t is not None, t)
    time.sleep(12)
    n = len(asked())
    ok('it does not ask forever', n == 2, n)
    ok('the old version opens and works', up(30) is not None and version() == OLD and (len(pids()) == 1), pids())
    cli('add', f'{B}/f/ok/{5 * srv.MB}/n.bin')
    ok('downloads still work', wait(lambda: find('n.bin') and sha(find('n.bin')) == srv.digest(sum(b'n.bin'), 5 * srv.MB), 30) is not None)
    h = json.loads(urllib.request.urlopen(B + '/hits').read())
    ok('the package was downloaded once', sum((v for k, v in h.items() if k.endswith('.rpm'))) == 1, h)
    quit_app()
    time.sleep(5)
    ok('closing the app asks for nothing', len(asked()) == 2)
    start()
    up()
    time.sleep(6)
    ok('a later start does not try again at once', len(asked()) == 2 and len(pids()) == 1)
    quit_app()
    import window
    window.launch(ENV)
    notice = 'const b = document.querySelector("[data-toast-page]"); return b ? b.closest(".toast-in").textContent : ""'
    wait(lambda: window.run(notice), 40, 0.1)
    said = window.run(notice)
    ok('the window offers the page with the new version', NEW in said and 'releases/latest' in said, said)

if which == 'badsign':
    pkexec('echo x >> /tmp/asked; exit 0')
    s = server()
    settings(autoUpdate=True)
    start()
    up()
    time.sleep(30)
    ok('a wrongly signed update is refused', not os.path.exists('/tmp/asked') and version() == OLD)
    ok('nothing is left behind', not glob.glob(CACHE + '/update/*.rpm*'), glob.glob(CACHE + '/update/*'))
    cli('add', f'{B}/f/ok/{5 * srv.MB}/n.bin')
    ok('the app still works', wait(lambda: find('n.bin'), 30) is not None)

if which == 'killed':
    pkexec('exec "$@"')
    s = server(RATE=4000000.0)
    settings(autoUpdate=True)
    for k in range(4):
        start()
        wait(lambda: glob.glob(CACHE + '/update/*.part'), 30, 0.05)
        time.sleep(0.4 + k * 0.5)
        kill()
    ok('still the old version after four kills', version() == OLD)
    start()
    t = wait(lambda: version() == NEW and items() is not None and (len(pids()) == 1), 150)
    ok('the next start updates', t is not None, t)

if which == 'busyclose':
    pkexec('sleep 6; exec "$@"')
    s = server()
    settings(autoUpdate=True)
    start()
    up()
    wait(lambda: not pids(), 60, 0.05)
    p = start(None, B + '/f/ok/1000000/link.bin')
    t = wait(lambda: version() == NEW, 60)
    time.sleep(8)
    ok('opening the app during the installation does no harm', t is not None and len(pids()) == 1 and (up(20) is not None), f'{t} s, {len(pids())} running')

if which == 'quitdown':
    pkexec('echo x >> /tmp/asked; exec "$@"')
    s = server(RATE=3000000.0)
    settings(autoUpdate=True)
    start()
    wait(lambda: glob.glob(CACHE + '/update/*.part'), 30, 0.05)
    time.sleep(3)
    q = quit_app()
    ok('closing during the download is quick', q is not None and q < 6, q)
    time.sleep(6)
    ok("nothing is installed behind the user's back", not asked() and version() == OLD)
    start()
    t = wait(lambda: version() == NEW and items() is not None and (len(pids()) == 1), 120)
    ok('the next start updates', t is not None, t)

if which == 'later':
    import window
    pkexec('exec "$@"')
    s = server(RATE=1500000.0)
    settings(autoUpdate=True, language='en', extensionSetupDone=True)
    look = 'const q = (s) => document.querySelector(s); return { now: q("[data-update-now]")?.disabled ?? null, check: q("[data-check-updates]")?.disabled ?? null, title: q("[data-update-panel] h3")?.textContent ?? "", skip: !!q("[data-skip-update]"), bar: q("[data-update-loading]")?.textContent.trim() ?? "", restart: document.body.innerText.includes("Restart to update") }'
    def put_off():
        window.launch(ENV)
        return wait(lambda: window.run('const b = document.querySelector("[data-update-later]"); if (b) b.click(); return !!b'), 30, 0.1)
    ok('an update can be put off while it is downloading', put_off() is not None)
    wait(lambda: window.press('Settings'), 10)
    wait(lambda: window.press('Updates & About'), 10)
    seen = []
    for _ in range(12):
        seen.append(window.run(look))
        time.sleep(0.25)
    ok('no second download can be started', all(x['now'] is True or x['now'] is None for x in seen) and seen[-1]['now'] is True, seen[-1])
    ok('it does not say that it is still looking', all(x['title'].startswith('Downloading') and x['check'] for x in seen), sorted({x['title'] for x in seen}))
    ok('the bar at the bottom shows how far it is', all('%' in x['bar'] for x in seen), seen[-1]['bar'])
    ok('it cannot be skipped halfway', not any(x['skip'] for x in seen))
    done = wait(lambda: window.run(look)['restart'], 60)
    end = window.run(look)
    ok('it is offered once it is there', done is not None and not end['bar'] and end['check'] is False, end)
    h = json.loads(urllib.request.urlopen(B + '/hits').read())
    ok('the package was downloaded once', sum((v for k, v in h.items() if k.endswith('.rpm'))) == 1, h)
    back()
    put_off()
    wait(lambda: glob.glob(CACHE + '/update/*.part'), 30, 0.05)
    window.call('save_settings_changes', base={'skippedUpdate': ''}, next={'skippedUpdate': NEW})
    wait(lambda: not glob.glob(CACHE + '/update/*.part'), 60)
    time.sleep(1)
    ok('a version skipped during its download is not installed', window.call('app_update_ready') is None and version() == OLD)

if which == 'nodisk':
    pkexec('exec "$@"')
    s = server()
    settings(autoUpdate=True)
    start()
    up()
    time.sleep(25)
    ok('a full disk leaves the old version working', version() == OLD and items() is not None)
    ok('the disk is freed', not glob.glob(CACHE + '/update/*.part'), os.popen('df -h ' + CACHE).read().split('\n')[1])
report()
