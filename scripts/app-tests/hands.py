import http.server, random, threading, urllib.parse
from app import *
import swarm, window
from window import Refused, by_id, call, refused, shown, together
KIND = sys.argv[1]
SEED = int(os.environ.get('SEED') or 1)
COUNT = int(os.environ.get('COUNT') or 0)
ONLY = os.environ.get('ONLY')
W = 'http://127.0.0.1:8097'
MB = srv.MB
OTHER = '/dev/shm/other'
CALM = dict(autoUpdate=False, checkUpdatesOnStartup=False, torrentDht=False, torrentLsd=False, torrentUpnp=False, torrentPex=False, torrentPublicTrackers=False, torrentEncryption='off', historyWarn=False, confirmBrowserDownloads=False, askCloseWindow=False, maxConcurrent=4, torrentMaxActive=0, torrentMaxActiveDownloads=0, torrentMaxActiveSeeds=0, clipboardMonitor=False)
NAMES = ['a.bin', 'türkçe ğüş.bin', '雪の日', 'dots..in..it', "it's (1).zip", 'a&b=c;d', 'x' * 180, '[tag] 100%.mp4', 'CON', '.hidden', '-rf', '$(id)', '😀.pdf', 'ş' * 110, 'a.tar.gz', 'A.BIN', 'no ending']
BAD = ['', '.', '..', '   ', '/', '../../up.bin', '/etc/x', 'a/b', 'a\0b', '\n', 'x' * 5000]
wrong, tried = [], 0

def dice(i):
    return random.Random(f'{KIND}:{SEED}:{i}')

def miss(i, what, about=''):
    wrong.append(i)
    if len(wrong) <= 20:
        print(f'  FAIL {KIND} SEED={SEED} ONLY={i}: {str(what)[:400]}  {str(about)[:2500]}', flush=True)

class Slow(http.server.BaseHTTPRequestHandler):
    protocol_version = 'HTTP/1.1'

    def log_message(self, *a):
        pass

    def do_HEAD(self):
        self.go()

    def do_GET(self):
        self.go()

    def go(self):
        try:
            self.serve()
        except (OSError, ValueError):
            self.close_connection = True

    def serve(self):
        _, kind, seed, size, rate, *_ = self.path.split('/')
        seed, size, rate = int(seed), int(size), int(rate)
        a, e, code = 0, size - 1, 200
        r = self.headers.get('range')
        if r and kind != 'whole':
            x, _, y = r.split('=')[1].partition('-')
            a, e, code = int(x), min(int(y), size - 1) if y else size - 1, 206
        if r and a >= size:
            self.send_response(416)
            self.send_header('content-length', '0')
            return self.end_headers()
        self.send_response(code)
        self.send_header('content-type', 'application/octet-stream')
        self.send_header('content-length', str(e - a + 1))
        self.send_header('etag', f'"{seed}"')
        kind != 'whole' and self.send_header('accept-ranges', 'bytes')
        code == 206 and self.send_header('content-range', f'bytes {a}-{e}/{size}')
        self.end_headers()
        while self.command != 'HEAD' and a <= e:
            k = min(32768, e - a + 1)
            self.wfile.write(srv.data(seed, a, k))
            a += k
            rate and time.sleep(k / rate)

class Shop(http.server.ThreadingHTTPServer):
    daemon_threads = True
    request_queue_size = 256

    def handle_error(self, *a):
        pass

def files():
    return {os.path.join(r, f) for top in (DOWN, OTHER) for r, _, fs in os.walk(top) for f in fs}

def fresh(**conf):
    os.path.exists(CONF + '/settings.json') and os.remove(CONF + '/settings.json')
    settings(**{**CALM, **conf})

def finish():
    p = panics()
    p and miss(-1, 'panic', ''.join(p[:3]))
    print(f'RESULT {KIND} SEED={SEED}: {tried} rounds, {len(wrong)} wrong', flush=True)
    sys.exit(1 if wrong else 0)

def soon(s):
    return int((time.time() + s) * 1000)

def brief(n, a, r):
    who = a.get('id') or (a.get('ids') or [''])[0]
    rest = ','.join(str(v).replace(DOWN, '~D')[:30] for k, v in a.items() if k not in ('id', 'ids', 'base'))
    return f"{n.replace('download', 'd').replace('torrent', 't')}:{who[:4]}({rest}){'=' + r['bad'][:60] if 'bad' in r else ''}"

class Round:
    def __init__(self, i):
        self.i, self.d = i, dice(i)
        self.goods, self.gone, self.kept, self.story, self.made = {}, set(), 0, [], 0

    def note(self, *what):
        self.story.append(' '.join(what))

    def told(self, *ids):
        marks = [i[:4] for i in ids]
        return ' | '.join(s for s in self.story if not ids or any(m in s for m in marks) or ':' not in s or '_all' in s)

    def add(self, *more):
        d = self.d
        self.made += 1
        seed = d.randrange(1, 9999)
        if KIND == 'torrents' and d.random() < 0.75:
            many = d.choice((1, 1, 2, 4))
            name = f'T{self.i}-{self.made} {d.choice(NAMES)[:60]}'
            some = [(name, d.choice((70000, MB, 4 * MB + 5)))] if many == 1 else [(f'{k} {self.made}{d.choice((".bin", ".mkv", ""))}', d.choice((0, 5, 40000, 262144, 2 * MB + 1))) for k in range(many)]
            if not sum(s for _, s in some):
                some[0] = (some[0][0], 50000)
            path = swarm.torrent(name, some, rate=d.choice((0, MB, 3 * MB)), piece=d.choice((32768, 262144)), save=f'/tmp/own/{self.i}-{self.made}.torrent')
            i = call('add_download', request={'url': '', 'torrentFile': path, 'kind': 'torrent'})
            self.goods[i] = dict(kind='torrent', files=some, many=many)
            return
        size = d.choice((0, 1, 70000, MB, 3 * MB + 7, 9 * MB))
        rate = d.choice((0, 200000, MB, 4 * MB))
        kind = d.choice(('parts', 'parts', 'parts', 'whole'))
        name = d.choice(NAMES)
        i = call('add_download', request={'url': f'{W}/{kind}/{seed}/{size}/{rate}/{self.i}-{self.made}/{urllib.parse.quote(name)}', 'allowDuplicate': True, 'startPaused': d.random() < 0.2, 'threads': d.choice((None, 1, 4, 16))})
        self.goods[i] = dict(kind='http', seed=seed, size=size)

    def act(self):
        d = self.d
        i = d.choice(list(self.goods))
        torrent = self.goods[i]['kind'] == 'torrent'
        name = d.choice(NAMES) if d.random() < 0.85 else d.choice(BAD)
        dirs = [DOWN, DOWN + '/one', DOWN + '/two/three', OTHER, OTHER + '/ü']
        acts = [
            ('pause_download', {'id': i}), ('resume_download', {'id': i}), ('resume_download', {'id': i}),
            ('rename_download', {'id': i, 'name': name}), ('rename_download', {'id': i, 'name': name}),
            ('move_download', {'id': i, 'dir': d.choice(dirs)}), ('move_download', {'id': i, 'dir': d.choice(dirs)}),
            ('move_in_queue', {'id': i, 'to': d.choice(('top', 'bottom', 'up', 'down'))}),
            ('set_download_priority', {'ids': d.sample(list(self.goods), min(2, len(self.goods))), 'priority': d.choice((-1, 0, 1))}),
            ('start_download_now', {'id': i}), ('set_threads', {'id': i, 'threads': d.choice((1, 3, 16, 32))}),
            ('set_speed_limit', {'id': i, 'kib': d.choice((0, 300, 5000))}),
            ('set_start_time', {'ids': [i], 'at': d.choice((None, soon(0.6), soon(2)))}),
            ('set_download_meta', {'id': i, 'tags': ['x', name[:30]], 'note': name}),
            ('set_download_category', {'ids': [i], 'category': d.choice((None, 'video', 'music'))}),
            ('set_download_mirrors', {'id': i, 'mirrors': d.choice(([], ['http://127.0.0.1:9/x']))}),
            ('pause_all', {}), ('resume_all', {}), ('stop_all', {}),
            ('save_settings_changes', {'base': {'maxConcurrent': 4}, 'next': {'maxConcurrent': d.choice((1, 2, 8))}}),
            ('save_settings_changes', {'base': {'speedLimit': 0}, 'next': {'speedLimit': d.choice((0, 3000))}}),
        ]
        if torrent:
            acts += [
                ('torrent_recheck', {'id': i}), ('torrent_force_start', {'id': i, 'on': d.random() < 0.5}),
                ('torrent_rename_file', {'id': i, 'index': d.randrange(4), 'name': f'{d.randrange(99)} {name[:80]}'}),
                ('torrent_rename_file', {'id': i, 'index': d.randrange(4), 'name': f'sub {d.randrange(3)}/{name[:80]}'}),
                ('torrent_file_priority', {'id': i, 'files': [0], 'rank': d.choice((1, 2, 3))}),
                ('torrent_piece_order', {'id': i, 'sequential': d.random() < 0.5, 'firstLast': d.random() < 0.5}),
                ('torrent_add_trackers', {'id': i, 'trackers': ['http://127.0.0.1:9/announce']}),
                ('torrent_ask_again', {'id': i}), ('torrent_add_peers', {'id': i, 'peers': ['127.0.0.1:7001']}),
                ('torrent_sources', {'id': i, 'noDht': True, 'noPex': d.random() < 0.5, 'noLsd': True}),
                ('torrent_details', {'id': i}),
            ]
        else:
            acts.append(('set_expected_hash', {'id': i, 'hash': d.choice((None, srv.digest(self.goods[i]['seed'], self.goods[i]['size'])))}))
        return d.choice(acts)

    def remove(self):
        i = self.d.choice(list(self.goods))
        self.note(f'remove:{i[:4]}')
        call('remove_download', id=i, deleteFiles=True)
        self.gone.add(i)
        del self.goods[i]

    def play(self):
        d = self.d
        for _ in range(d.choice((2, 4, 7))):
            self.add()
        for _ in range(d.choice((6, 14, 25))):
            time.sleep(d.choice((0, 0, 0, 0.05, 0.3)))
            luck = d.random()
            if luck < 0.04:
                self.note('kill')
                window.on_disk(self.goods) or miss(self.i, 'the list was not saved within 10 s', self.told())
                kill()
                window.launch() or miss(self.i, 'did not start again', self.told())
            elif luck < 0.07:
                self.note('quit')
                quit_app() or miss(self.i, 'did not close', self.told())
                window.launch() or miss(self.i, 'did not start again', self.told())
            elif luck < 0.12 and len(self.goods) > 1:
                self.remove()
            elif luck < 0.17:
                self.note('add')
                self.add()
            else:
                some = [self.act() for _ in range(d.choice((1, 1, 2, 3, 5)))]
                began = time.time()
                answers = together(*some)
                took = time.time() - began
                self.note(*[brief(n, a, r) for (n, a), r in zip(some, answers)])
                for (n, a), r in zip(some, answers):
                    if any(w in r.get('bad', '') for w in ('invalid args', 'not found', 'panicked')) and 'download not found' not in r['bad']:
                        miss(self.i, f'{n}: {r["bad"]}', a)
                took > 20 * PATIENCE and miss(self.i, f'an answer took {took:.0f} s', self.story[-1])
        self.end()

    def end(self):
        call('save_settings_changes', base={'maxConcurrent': 1, 'speedLimit': 1}, next={'maxConcurrent': 8, 'speedLimit': 0})
        for i in self.goods:
            together(('set_speed_limit', {'id': i, 'kib': 0}), ('set_start_time', {'ids': [i], 'at': None}), ('set_download_mirrors', {'id': i, 'mirrors': []}))
        done = lambda: all(by.get(i, {}).get('status') == 'completed' for by in [{x['id']: x for x in shown()}] for i in self.goods)
        for _ in range(4):
            together(*[('resume_download', {'id': i}) for i in self.goods])
            if wait(done, 20):
                break
        now = {x['id']: x for x in shown()}
        extra = set(now) - set(self.goods)
        extra and miss(self.i, f'{len(extra)} entries came back', self.told())
        want = 0
        for i, g in self.goods.items():
            x = now.get(i)
            why = 'lost from the list' if not x else f'{x["status"]}: {x.get("error")} {x["downloaded"]} of {x.get("total")}' if x['status'] != 'completed' else self.right(x, g)
            why and miss(self.i, f'{g["kind"]} {i[:4]}: {why}', self.told(i))
            want += sum(1 for _, s in g['files']) if g['kind'] == 'torrent' else 1
        have = wait(lambda: len(files()) == want, 5)
        have or miss(self.i, f'{len(files())} files for {want}', (sorted(files())[:12], [(i[:4], now[i]['dir'], now[i]['name'][:30]) for i in self.goods if i in now], self.told()))
        self.goods and call('remove_downloads', ids=list(self.goods), deleteFiles=True)
        left = None if wait(lambda: not files(), 10) else sorted(files())[:5]
        left and miss(self.i, 'files left after removing everything', (left, self.told()))
        for f in files():
            os.remove(f)

    def right(self, x, g):
        if g['kind'] == 'http':
            p = os.path.join(x['dir'], x['name'])
            if not os.path.isfile(p):
                return f'no file {p[-80:]}'
            return None if sha(p) == srv.digest(g['seed'], g['size']) else f'wrong content, {os.path.getsize(p)} of {g["size"]}'
        have = {(os.path.getsize(p), sha(p)) for r, _, fs in os.walk(x['dir']) for p in (os.path.join(r, f) for f in fs)}
        for n, size in g['files']:
            if (size, srv.digest(sum(n.encode()), size)) not in have:
                return f'a file is wrong or missing: {n[:40]!r} {size}'

def rounds(limit):
    global tried
    fresh()
    shutil.rmtree(OTHER, ignore_errors=True)
    os.makedirs(OTHER)
    os.makedirs('/tmp/own', exist_ok=True)
    threading.Thread(target=Shop(('127.0.0.1', 8097), Slow).serve_forever, daemon=True).start()
    tracker = server(8099)
    window.launch() or miss(-1, 'the app does not start')
    ends = time.time() + float(os.environ.get('LONG') or 1e9)
    for i in [int(ONLY)] if ONLY else range(COUNT or limit):
        round_ = Round(i)
        try:
            round_.play()
        except (Refused, RuntimeError, OSError) as e:
            miss(i, f'{type(e).__name__}: {e}', round_.told())
        tried += 1
        if not pids() or panics():
            miss(i, 'the app is gone' if not pids() else 'crashed', round_.told())
            break
        if time.time() > ends or len(wrong) > 40:
            break
    quit_app() or miss(-1, 'did not close')
    tracker.kill()

def mixed():
    rounds(60)

def torrents():
    rounds(40)
if __name__ == '__main__':
    {'mixed': mixed, 'torrents': torrents}[KIND]()
    finish()
