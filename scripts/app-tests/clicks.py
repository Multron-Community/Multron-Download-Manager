import collections, os, random, shutil, sys, time
import window
from case_sets.kit import *
from case_sets.win import OTHER, slow
from window import call, request, run
KIND = sys.argv[1]
SEED = int(os.environ.get('SEED') or 1)
COUNT = int(os.environ.get('COUNT') or 0) or 60
ONLY = os.environ.get('ONLY')
EACH = 60
PAGE = open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'clicks.js')).read()
MINE = '/tmp/mine'
wrong = collections.OrderedDict()

def miss(what, round_, story=()):
    key = what.split('\n')[0][:160]
    if key not in wrong:
        print('  FAIL', f'{KIND} SEED={SEED} round {round_}:', what[:900], '\n     ', ' > '.join(story)[:1500], flush=True)
    wrong[key] = wrong.get(key, 0) + 1

def crashes():
    text = open('/tmp/app.log', errors='replace').read()
    return [l[:300] for l in text.splitlines() if 'panicked at' in l or 'stack overflow' in l]

def serve():
    Web.routes['ok'] = lambda h: h.send(bits(h.where.split('?')[0].rsplit('/', 1)[1], int(h.where.split('/')[2])))
    Web.routes['s'] = slow(400000)
    feed = ''.join(f'<item><title>Part {i}</title><guid>g{i}</guid><enclosure url="{W}/ok/90000/e{i}.bin" length="1" type="x/y"/></item>' for i in range(12))
    Web.routes['feed'] = lambda h: h.send(f'<?xml version="1.0"?><rss version="2.0"><channel><title>News</title>{feed}</channel></rss>'.encode(), content_type='application/rss+xml')

def begin(R):
    kill()
    for d in (DATA, CONF, DOWN, OTHER, '/tmp/copies'):
        shutil.rmtree(d, ignore_errors=True)
    os.makedirs(DOWN)
    os.makedirs(OTHER, exist_ok=True)
    settings(**{**BASE, 'language': R.choice(['en', 'de', 'tr', 'ja', 'ar']), 'theme': R.choice(['dark', 'light']), 'motion': R.choice(['on', 'off']), 'cloudScanAccepted': R.random() < 0.5,
                'extensionSetupDone': True, 'rssEnabled': True, 'rssInterval': 60, 'rssFeeds': [{'url': W + '/feed/a', 'name': 'News', 'enabled': True}]})
    if window.launch() is None:
        raise SystemExit('the app does not start')
    for i, (size, more) in enumerate([(90000, {}), (3 * MB, {}), (90000, {'tags': ['a', 'ş']}), (5 * MB, {'startPaused': True})]):
        request(f'{W}/ok/{size}/f{i}.{"bin mp4 zip exe".split()[i]}', **more)
    request(f'{W}/s/{9 * MB}/slow.bin')
    request('http://127.0.0.1:9/none.bin', startPaused=True)
    request(W + '/gone/x.bin')
    request('', torrentFile=torrent('seeded', [('seeded/a.mp4', 2 * MB), ('seeded/b.bin', MB)], piece=64 * 1024), kind='torrent')
    request('', torrentFile=torrent('slowly', [('slowly.bin', 20 * MB)], rate=300000, piece=64 * 1024), kind='torrent')
    request('magnet:?xt=urn:btih:' + 'b' * 40, kind='torrent')

def told():
    try:
        return window.run('return (window.__story || []).slice(-12)')
    except (RuntimeError, OSError) as e:
        return [f'the page does not even answer now: {type(e).__name__}']

def untouched(i):
    lost = [k for k in range(20) if not os.path.exists(p := f'{MINE}/keep{k}.txt') or open(p).read() != f'mine {k}']
    lost and miss(f'files of the user were changed: {lost[:5]}', i)

def buttons():
    os.makedirs(MINE)
    for k in range(20):
        open(f'{MINE}/keep{k}.txt', 'w').write(f'mine {k}')
    server(), site()
    serve()
    seen, fresh, pressed, met = 0, True, 0, set()
    first, _, last_one = (ONLY or '').partition('-')
    for i in range(int(first), int(last_one or first) + 1) if ONLY else range(COUNT):
        R = random.Random(SEED * 100003 + i)
        if fresh or i % 8 == 0:
            begin(random.Random(SEED * 7919 + i // 8))
            fresh = False
        t = time.time()
        try:
            window.stay()
            got = window.ask(f'/session/{window.session}/execute/async', {'script': PAGE, 'args': [R.randrange(2**31), EACH]})
        except (RuntimeError, OSError) as e:
            log = open('/tmp/app.log', errors='replace').read()[-3000:]
            closed = 'closing: saved after' in log
            print('  the last words of the app:', *log.splitlines()[-12:], sep='\n     ', flush=True)
            why = f'the app is gone{", it closed by itself" if closed else ""}' if len(pids()) != 1 else f'the page stopped: {type(e).__name__} {str(e)[:300]}'
            miss(why, i, crashes()[-2:] + told())
            fresh = True
            continue
        pressed += EACH
        met.update(got['met'])
        for w in ([got['why']] if got['why'] else []) + got['wrong']:
            miss(w, i, got['story'])
            fresh = True
        if time.time() - t > 60:
            miss(f'{EACH} actions took {time.time() - t:.0f} s', i, got['story'])
        t = time.time()
        try:
            call('get_global_stats')
        except Exception as e:
            miss(f'the app no longer answers: {e}', i, got['story'])
            fresh = True
            continue
        if time.time() - t > 5:
            miss(f'the app answered after {time.time() - t:.0f} s', i, got['story'])
        bad = crashes()
        if len(bad) > seen:
            seen = len(bad)
            miss(bad[-1], i, got['story'])
        untouched(i)
        if i % 8 == 7 and not fresh:
            before = len(pids())
            kill()
            if window.launch() is None or before != 1:
                miss('the app does not start again', i, got['story'])
    print('  ', len(met), 'different things were pressed')
    return pressed

if __name__ == '__main__':
    n = {'buttons': buttons}[KIND]()
    print(f'RESULT {KIND} SEED={SEED}: {n} random actions, {len(wrong)} wrong')
    sys.exit(1 if wrong else 0)
