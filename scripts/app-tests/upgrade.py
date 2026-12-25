from app import *
from swarm import *
B = 'http://127.0.0.1:8099'
which = sys.argv[1]
print('==', which)

def installed():
    return subprocess.run(['rpm', '-q', '--qf', '%{VERSION}', M], capture_output=True, text=True).stdout

def install(folder, *how):
    r = subprocess.run(f'rpm -U --nodeps {" ".join(how)} {folder}/*.rpm', shell=True, capture_output=True, text=True)
    return r.returncode == 0

def by_name(name):
    return next((x for x in items() or [] if x['name'] == name), None)

def state(name):
    x = by_name(name) or {}
    return x.get('status'), (x.get('downloaded') or 0) // MB

def everything():
    return [(x['name'], x['status'], (x.get('downloaded') or 0) // MB, str(x.get('error') or '')[:80]) for x in items() or []]

def intact(name, size):
    p = find(name)
    return bool(p) and os.path.getsize(p) == size and sha(p) == srv.digest(sum(name.encode()), size)

def hits():
    return json.loads(urllib.request.urlopen(B + '/hits').read())

if not glob.glob('/pkg/old/*.rpm'):
    print('no older package in /pkg/old, nothing to compare')
    sys.exit(0)
NEW = installed()
if not install('/pkg/old', '--oldpackage', '--replacepkgs'):
    sys.exit('the older package cannot be installed')
OLD = installed()
print('from', OLD, 'to', NEW)
serving = server()
start()
ok('the older version starts', up() is not None)
quit_app()
MINE = dict(language='de', theme='light', maxConcurrent=7, torrentDht=False, torrentLsd=False, torrentUpnp=False)
settings(autoUpdate=False, torrentPex=False, torrentEncryption='off', **MINE)
start()
up()
time.sleep(1)
HALF = 60 * MB
cli('add', f'{B}/f/ok/{5 * MB}/ready.bin')
cli('add', f'{B}/f/ok/{MB}/removed-file.bin')
wait(lambda: state('ready.bin')[0] == state('removed-file.bin')[0] == 'completed', 30)
os.remove(find('removed-file.bin'))
for name in ('waits.bin', 'runs.bin'):
    cli('add', f'{B}/f/steady/{HALF}/{name}')
cli('add', f'{B}/f/404/{MB}/gone.bin')
seeded = torrent('seeded', [('s1.bin', 9 * MB), ('s2.bin', 3 * MB)])
cli('add', seeded)
slow = torrent('slow.bin', [('slow.bin', HALF)], rate=4 * MB, piece=4 * MB)
cli('add', slow)
held = torrent('held.bin', [('held.bin', HALF)], rate=4 * MB, piece=4 * MB)
cli('add', held)
ok('everything is on its way', wait(lambda: all(state(n)[1] >= 12 for n in ('waits.bin', 'runs.bin', 'slow.bin', 'held.bin')) and state('seeded')[1] >= 12, 60) is not None, everything())
for name in ('waits.bin', 'held.bin'):
    cli('pause', by_name(name)['id'])
wait(lambda: state('waits.bin')[0] == state('held.bin')[0] == 'paused', 10)
time.sleep(2)
def saved_as_paused():
    try:
        kept = {x['name']: x['status'] for x in json.load(open(DATA + '/downloads.json'))}
    except (OSError, ValueError):
        return False
    return kept.get('waits.bin') == kept.get('held.bin') == 'paused'
def who():
    said = []
    for p in pids():
        try:
            stat = open(f'/proc/{p}/stat').read().rsplit(')', 1)[1].split()
            said.append((p, 'child of ' + stat[1], stat[0], open(f'/proc/{p}/cmdline', 'rb').read().replace(b'\0', b' ').decode(errors='replace')[:200]))
        except OSError:
            said.append((p, 'gone'))
    return said

ok('the older version saved the pause', wait(saved_as_paused, 30) is not None)
before = {x['name']: x for x in items()}
state_before = sum((before[n].get('downloaded') or 0) // MB for n in ('slow.bin', 'held.bin'))
places = {n: find(n) for n in ('ready.bin', 's1.bin', 's2.bin')}
print('  before:', everything())

if which == 'crash':
    kill()
if which in ('running', 'stuck'):
    ok('the new version is installed while the old one runs', install('/pkg/a') and items() is not None)
if which == 'running':
    old = pids()
    start()
    time.sleep(4)
    ok('a start in between leaves the running one alone', pids() == old and items() is not None, (old, pids()))
if which == 'stuck':
    for p in pids():
        os.kill(int(p), signal.SIGSTOP)
    os.remove(DATA + '/cli.json')
elif which != 'crash':
    print('  the older version closed after', quit_app(60), 's')
if which in ('quit', 'crash'):
    ok('the new version is installed', install('/pkg/a'))
asked = hits()
sent = S.uploaded
start()
came = up() is not None
alone = wait(lambda: len(pids()) == 1, 5) is not None
ok('the new version starts', came and installed() == NEW and alone, (installed(), who()))
time.sleep(2)
after = {x['name']: x for x in items()}
ok('the list is the same', sorted(after) == sorted(before), (sorted(before), sorted(after)))
ok('finished ones stay finished', after.get('ready.bin', {}).get('status') == 'completed' and state('seeded')[0] in ('completed', 'seeding'), everything())
ok('paused ones stay paused', state('waits.bin')[0] == state('held.bin')[0] == 'paused', everything())
for name in ('waits.bin', 'held.bin'):
    had, has = (int((x.get(name) or {}).get('downloaded') or 0) // MB for x in (before, after))
    ok(f'{name} kept its progress', has >= had - (16 if name == 'held.bin' else 1), (had, has))
now = json.load(open(CONF + '/settings.json'))
ok('the settings are kept', all(now.get(k) == v for k, v in MINE.items()), {k: now.get(k) for k in MINE})
ok('nothing was called damaged', not glob.glob(DATA + '/*.broken*') + glob.glob(CONF + '/*.broken*'))
for name in ('waits.bin', 'held.bin', 'runs.bin', 'slow.bin'):
    if state(name)[0] == 'paused':
        cli('resume', by_name(name)['id'])
names = ('waits.bin', 'runs.bin', 'slow.bin', 'held.bin')
ok('all unfinished ones finish', wait(lambda: all(state(n)[0] in ('completed', 'seeding') for n in names), 120) is not None, everything())
for name in names:
    ok(f'{name} is intact', intact(name, HALF))
ok('the finished files stayed in their place', all(p and os.path.exists(p) for p in places.values()) and intact('s1.bin', 9 * MB) and intact('ready.bin', 5 * MB), places)
extra = (S.uploaded - sent) // MB
needed = 120 - state_before
ok('the torrents did not start from the beginning', extra <= needed + 36, f'{extra} MB sent after the change, {needed} MB were missing')
again = {k: v - asked.get(k, 0) for k, v in hits().items() if v > asked.get(k, 0) and 'ready.bin' in k}
ok('the finished download is not fetched again', not again, again)
f = torrent('later.bin', [('later.bin', 3 * MB)])
cli('add', f)
cli('add', f'{B}/f/ok/{MB}/later-web.bin')
ok('new ones work', wait(lambda: intact('later.bin', 3 * MB) and intact('later-web.bin', MB), 40) is not None, everything())
quit_app()
start()
ok('and it starts again', up() is not None and len(items()) == len(before) + 2, everything())

if which == 'quit':
    quit_app()
    ok('the older version can be installed again', install('/pkg/old', '--oldpackage'))
    start()
    up()
    time.sleep(2)
    ok('and still shows the list', len(items() or []) >= len(before), everything())
    quit_app()
report()
