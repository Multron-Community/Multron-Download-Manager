import subprocess, threading, time, json, os, re, signal, hashlib, sys, urllib.request, glob, shutil
import server as srv
HERE = os.path.dirname(os.path.abspath(__file__))
M = 'multron-download-manager'
HOME = os.path.expanduser('~')
DATA = HOME + '/.local/share/com.multron.downloadmanager'
CONF = HOME + '/.config/com.multron.downloadmanager'
CACHE = HOME + '/.cache/com.multron.downloadmanager'
DOWN = HOME + '/Downloads'
os.makedirs(DOWN, exist_ok=True)
bad = []
started = []
CRASHES = (signal.SIGABRT, signal.SIGSEGV, signal.SIGBUS, signal.SIGILL, signal.SIGFPE, signal.SIGTRAP)
LAST_WORDS = re.compile(r'panicked|assertion|(free|malloc|realloc)\(\): |double free or|corrupted (size|double|top)|Bail out!|fatal runtime error|overflowed its stack|memory allocation of')

def ok(name, cond, info=''):
    print(('  ok   ' if cond else '  FAIL ') + name + (f'  ({info})' if info != '' else ''), flush=True)
    if not cond:
        bad.append(name)

def alive(p):
    try:
        return 'State:\tZ' not in open(f'/proc/{p}/status').read()
    except OSError:
        return False

def pids():
    return [p for p in subprocess.run(['pgrep', '-x', 'multron-downloa'], capture_output=True, text=True).stdout.split() if alive(p) and b'--type' not in open(f'/proc/{p}/cmdline', 'rb').read()]

def cli(*a, t=30):
    try:
        r = subprocess.run([M, *a], capture_output=True, text=True, timeout=t)
        return (r.returncode, r.stdout, r.stderr)
    except subprocess.TimeoutExpired:
        return (99, '', 'timeout')

def items():
    c, o, e = cli('list', '--json')
    if c:
        return None
    d = json.loads(o)
    return d if isinstance(d, list) else d.get('downloads', [])

PATIENCE = 5 if os.environ.get('SLOW_DISK') else 1

def wait(f, s, step=0.2):
    t = time.time()
    while time.time() - t < s * PATIENCE:
        try:
            if f():
                return max(0.1, round(time.time() - t, 1))
        except Exception:
            pass
        time.sleep(step)
    return None

def start(env=None, *a):
    e = dict(os.environ)
    e.update(env or {})
    p = subprocess.Popen([M, *a], stdout=open('/tmp/app.log', 'ab'), stderr=subprocess.STDOUT, env=e, start_new_session=True)
    started.append(p)
    return p

def up(s=40):
    return wait(lambda: items() is not None, s)

def kill():
    for p in pids():
        signalled(p, signal.SIGKILL)
    wait(lambda: not pids(), 10, 0.05)

class Disk(threading.Thread):
    def __init__(self):
        super().__init__(daemon=True)
        self.waits, self.since = [], None
        self.start()

    def run(self):
        path = os.path.join(HOME, '.disk-probe')
        while True:
            self.since = time.time()
            with open(path, 'wb') as f:
                f.write(b'x' * 4096)
                f.flush()
                os.fsync(f.fileno())
            now = time.time()
            self.waits, self.since = self.waits[-500:] + [(self.since, now)], now
            time.sleep(0.2)

    def longest(self, since):
        return max((end - max(start, since) for start, end in self.waits + [(self.since, time.time())] if end > since), default=0)

    def held_up(self, since):
        waits = [(max(start, since), end) for start, end in self.waits + [(self.since, time.time())] if end > since and end - start > 0.3]
        return sum(end - start for start, end in waits)

disk = None

def watch_disk():
    global disk
    disk = disk or Disk()
    return disk

def quit_app(s=40):
    watch_disk()
    began = time.time()
    cli('quit')
    took = wait(lambda: not pids(), s, 0.05)
    held = disk.held_up(began)
    if took is None or held < 1:
        return took
    print(f'  closing took {took:.1f} s, but the disk held writes up for {held:.1f} s of it')
    return max(0, took - held)

def slow_to_close(limit=8):
    took = quit_app()
    return None if took is not None and took <= limit else f'closing took {"more than 40" if took is None else round(took)} s'

def settings(unknown_to_the_app=None, **kw):
    known = json.load(open('/srv/settings.json'))
    wrong = [k for k in kw if k not in known]
    if wrong:
        raise SystemExit(f'the app has no setting named {", ".join(wrong)}')
    os.makedirs(CONF, exist_ok=True)
    f = CONF + '/settings.json'
    d = json.load(open(f)) if os.path.exists(f) else {'settingsVersion': 9}
    d.update(kw)
    d.update(unknown_to_the_app or {})
    json.dump(d, open(f, 'w'))

def sha(p):
    h = hashlib.sha256()
    with open(p, 'rb') as f:
        while (b := f.read(1 << 20)):
            h.update(b)
    return h.hexdigest()

def find(name):
    for r, _, fs in os.walk(DOWN):
        for f in fs:
            if f == name:
                return os.path.join(r, f)

def panics():
    ends = [-p.poll() for p in started if (p.poll() or 0) < 0]
    crashes = [f'the app ended with {signal.Signals(s).name}\n' for s in ends if s in CRASHES]
    try:
        return crashes + [l for l in open('/tmp/app.log', errors='replace') if LAST_WORDS.search(l)]
    except OSError:
        return crashes

def server(port=8099, **env):
    e = dict(os.environ)
    e.update({k: str(v) for k, v in env.items()})
    p = subprocess.Popen([sys.executable, os.path.join(HERE, 'server.py'), str(port)], env=e)
    time.sleep(0.7)
    return p

TICK = os.sysconf('SC_CLK_TCK')

def family():
    kids = {}
    for p in os.listdir('/proc'):
        if p.isdigit():
            try:
                kids.setdefault(open(f'/proc/{p}/stat').read().rsplit(')', 1)[1].split()[1], []).append(p)
            except OSError:
                pass
    out, todo = [], pids()
    while todo:
        p = todo.pop()
        out.append(p)
        todo += kids.get(p, [])
    return out

def cpu(ps):
    total = 0
    for p in ps:
        try:
            total += sum(map(int, open(f'/proc/{p}/stat').read().rsplit(')', 1)[1].split()[11:13]))
        except OSError:
            pass
    return total / TICK

def written(ps):
    total = 0
    for p in ps:
        try:
            total += int([l for l in open(f'/proc/{p}/io') if l.startswith('wchar')][0].split()[1])
        except OSError:
            pass
    return total

def memory():
    return sum((int(l.split()[1]) for p in pids() for l in open(f'/proc/{p}/status') if l.startswith(('VmRSS', 'VmSwap')))) // 1024

def signalled(p, what):
    try:
        os.kill(int(p), what)
    except ProcessLookupError:
        pass

def freeze(seconds, meanwhile=None):
    ps = family()
    for p in ps:
        signalled(p, signal.SIGSTOP)
    time.sleep(seconds / 2)
    if meanwhile:
        meanwhile()
    time.sleep(seconds / 2)
    for p in ps:
        signalled(p, signal.SIGCONT)

def report():
    p = panics()
    ok('no crash and no panic', not p, ''.join(p[:3])[:300])
    print('RESULT', len(bad), 'problems', bad)
    sys.exit(1 if bad else 0)
