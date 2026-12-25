from case_sets.kit import *
from case_sets.win import OTHER, again, bt_get, done, get, good, moving, tree
from case_sets.win_more import change
from case_sets.doors import certificate
import datetime
import window
from window import by_id, call, refused, request, shown, together
QUIET = dict(cloudScan=False, extensionSetupDone=True)
COOKIE = [{'domain': '127.0.0.1', 'name': 'sid', 'value': 'secret-77', 'path': '/', 'secure': False, 'httpOnly': False, 'hostOnly': True}]

def heads(name):
    return [h for _, p, h, _ in Web.seen if name in p]

def said(name):
    path = DATA + '/' + name
    return open(path, errors='replace').read() if os.path.isfile(path) else ''

def minutes(shift):
    t = datetime.datetime.now() + datetime.timedelta(minutes=shift)
    return t.strftime('%H:%M')

@case('the page is not told when that is not wanted', privacyNoReferrer=True, **QUIET)
def wish_noreferrer():
    i = get('a.bin', 5000, referrer='http://127.0.0.1:8098/secret/page?id=5')
    done(i)
    if any('referer' in h for h in heads('a.bin')):
        return 'the page was sent', heads('a.bin')
    change(privacyNoReferrer=False, privacyReferrerSiteOnly=True)
    done(get('b.bin', 5000, referrer='http://127.0.0.1:8098/secret/page?id=5'))
    got = {h.get('referer') for h in heads('b.bin')}
    if any('secret' in (g or '') for g in got):
        return got
    change(privacyReferrerSiteOnly=False)
    done(get('c.bin', 5000, referrer='http://127.0.0.1:8098/secret/page?id=5'))
    got = {h.get('referer') for h in heads('c.bin')}
    return None if got == {'http://127.0.0.1:8098/secret/page?id=5'} else got

@case('cookies are forgotten when a download is done', forgetCookies=True, **QUIET)
def wish_cookies():
    i = get('a.bin', 5000, cookies=COOKIE)
    k = get('b.bin', 5 * MB, 200000, cookies=COOKIE)
    done(i)
    moving(k)
    if not any('secret-77' in h.get('cookie', '') for h in heads('a.bin')):
        return 'the cookie was not used', heads('a.bin')
    time.sleep(1)
    rows = {x['id']: x for x in json.loads(said('downloads.json'))}
    if rows[i].get('cookieHeader') or not rows[k].get('cookieHeader'):
        return 'finished: %s, running: %s' % (bool(rows[i].get('cookieHeader')), bool(rows[k].get('cookieHeader')))
    again()
    return good(k, 'b.bin', 5 * MB) if done(k, 60) else by_id(k)['status']

@case('programs without encryption are refused', blockInsecurePrograms=True, **QUIET)
def wish_programs():
    for n in ('a.exe', 'B.EXE', 'c.sh', 'd.AppImage', 'e.exe?x=1', 'f.e%78e'):
        if not refused('add_download', request={'url': f'{W}/ok/5000/{n}'}):
            return f'{n} was taken'
    if not refused('add_download', request={'url': f'{W}/ok/5000/readme', 'filename': 'x.exe'}):
        return 'a chosen name was taken'
    i = get('a.bin', 5000)
    done(i)
    Web.routes['sly'] = lambda h: h.send(b'MZ' + bytes(5000), content_disposition='attachment; filename="sly.exe"')
    k = request(f'{W}/sly/file')
    wait(lambda: by_id(k)['status'] in ('completed', 'failed'), 20)
    x = by_id(k)
    if x['status'] == 'completed':
        return 'a program came under another name', x['name']
    return good(i, 'a.bin', 5000)

@case('downloads stay paused after a start when that is wanted', resumeOnStartup=False, **QUIET)
def wish_stay():
    i = get('a.bin', 6 * MB, 300000)
    moving(i)
    again()
    time.sleep(3)
    if by_id(i)['status'] != 'paused':
        return by_id(i)['status']
    call('resume_download', id=i)
    return good(i, 'a.bin', 6 * MB) if done(i, 60) else by_id(i)['status']

@case('a blocked sender gets nothing and gives nothing', torrentBannedPeers=['127.0.0.1'], **QUIET)
def wish_banned():
    i = bt_get('a.bin', [('a.bin', MB)])
    time.sleep(8)
    if by_id(i)['downloaded']:
        return by_id(i)['status'], by_id(i)['downloaded']
    change(torrentBannedPeers=[])
    if not wait(lambda: by_id(i)['status'] == 'completed' or by_id(i)['downloaded'], 8):
        call('pause_download', id=i)
        time.sleep(1)
        call('resume_download', id=i)
    return good(i, 'a.bin', MB) if done(i, 60) else (by_id(i)['status'], by_id(i)['downloaded'])

@case('own ranges of the block list', ipFilterEnabled=True, ipFilterManual='127.0.0.0 - 127.255.255.255 , 000 , mine', **QUIET)
def wish_ranges():
    i = bt_get('a.bin', [('a.bin', MB)])
    time.sleep(8)
    if by_id(i)['downloaded']:
        return by_id(i)['status'], by_id(i)['downloaded']
    change(ipFilterEnabled=False)
    time.sleep(1)
    call('pause_download', id=i)
    time.sleep(1)
    call('resume_download', id=i)
    return good(i, 'a.bin', MB) if done(i, 60) else (by_id(i)['status'], by_id(i)['downloaded'])

@case('finished torrents are checked once more', torrentRecheckDone=True, **QUIET)
def wish_recheck():
    ids = [bt_get(f'r{k}', [(f'r{k}.bin', 3 * MB), (f'r{k}.txt', 9)]) for k in range(3)]
    for i in ids:
        if not done(i, 60):
            return by_id(i)['status'], by_id(i).get('error')
    time.sleep(3)
    return [by_id(i)['status'] for i in ids if by_id(i)['status'] != 'completed'] or (None if len(tree()) == 6 else tree())

@case('the plan holds downloads back until its hour', schedulerEnabled=True, schedulerStart=minutes(120), schedulerStopEnabled=True, schedulerStop=minutes(180), **QUIET)
def wish_plan():
    i = get('a.bin', 5000, later=True)
    time.sleep(3)
    held = by_id(i)['status']
    change(schedulerStart=minutes(-2))
    if not done(i, 45):
        return held, by_id(i)['status'], by_id(i).get('error')
    return None if held in ('queued', 'paused') else f'it was {held} before its hour'

@case('no plan on days that are not chosen', schedulerEnabled=True, schedulerStart=minutes(-5), schedulerStopEnabled=True, schedulerStop=minutes(60), schedulerDays=[(datetime.date.today().weekday() + 2) % 7], **QUIET)
def wish_days():
    i = get('a.bin', 5000, later=True)
    time.sleep(5)
    before = by_id(i)['status']
    if before == 'completed':
        return 'it started on a wrong day'
    change(schedulerDays=list(range(7)))
    return good(i, 'a.bin', 5000) if done(i, 45) else (before, by_id(i)['status'])

@case('the slow mode is as slow as it says', altSpeedEnabled=True, altDownloadLimit=512, speedLimit=0, **QUIET)
def wish_slow():
    t = time.time()
    i = get('a.bin', 3 * MB)
    moving(i)
    if not done(i, 40):
        return by_id(i)['status']
    took = time.time() - t
    if not 4 < took < 12:
        return f'3 MB at 512 KB/s took {took:.1f} s'
    change(altSpeedEnabled=False)
    t = time.time()
    done(get('b.bin', 3 * MB))
    return None if time.time() - t < 4 else f'without the slow mode {time.time() - t:.1f} s'

@case('traces of the last visit are gone', privacyClearHistoryOnExit=True, privacyClearFinishedOnExit=True, privacyClearCookiesOnExit=True, **QUIET)
def wish_traces():
    i = get('gone-word.bin', 5000, cookies=COOKIE)
    k = get('stay.bin', 6 * MB, 300000)
    done(i)
    moving(k)
    quit_app()
    left = [n for n in os.listdir(DATA) if os.path.isfile(DATA + '/' + n) and 'log' not in n and b'gone-word' in open(DATA + '/' + n, 'rb').read()]
    again()
    if left or by_id(i):
        return left, bool(by_id(i))
    call('resume_download', id=k)
    return good(k, 'stay.bin', 6 * MB) if done(k, 60) else by_id(k)['status']

@case('own folders for each category', categoryFolders={'video': '/dev/shm/other/films', 'music': 'Songs'}, organizeByCategory=True, **QUIET)
def wish_folders():
    ids = [get(n, 5000) for n in ('a.mp4', 'b.mp3', 'c.xyz')]
    for i, n in zip(ids, ('a.mp4', 'b.mp3', 'c.xyz')):
        done(i)
        bad = good(i, n, 5000)
        if bad:
            return bad
    where = [os.path.relpath(p, '/') for p in tree()]
    return None if 'dev/shm/other/films/a.mp4' in where and any(p.endswith('Songs/b.mp3') for p in where) else where

@case('a limit for every number of the settings page', **QUIET)
def wish_limits():
    now = call('get_settings')
    numbers = [k for k, v in now.items() if type(v) in (int, float)]
    for big in (10 ** 15, -5, 0):
        for k in numbers:
            refused('save_settings_changes', base={k: now[k]}, next={k: big})
        i = get(f'n{big}.bin', 5000)
        if not window.running():
            return f'the app is gone with {big}'
        call('save_settings_changes', base={}, next={k: now[k] for k in numbers})
        wait(lambda: by_id(i)['status'] == 'completed', 40)
        bad = good(i, f'n{big}.bin', 5000)
        if bad:
            return big, bad

@case('only TLS 1.3 when that is chosen', requireTls13=True, tlsAcceptInvalidCerts=False, **QUIET)
def wish_tls():
    import ssl
    certificate()
    c = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    c.load_cert_chain('/tmp/c.pem', '/tmp/k.pem')
    c.maximum_version = ssl.TLSVersion.TLSv1_2
    met = []

    class Old(Site):
        def finish_request(self, request_, where):
            try:
                request_.do_handshake()
                met.append('open')
            except OSError as e:
                met.append(str(e))
                raise
            super().finish_request(request_, where)
    w = Old(('127.0.0.1', 8443), Web)
    w.socket = c.wrap_socket(w.socket, server_side=True, do_handshake_on_connect=False)
    threading.Thread(target=w.serve_forever, daemon=True).start()
    i = request('https://localhost:8443/ok/5000/a.bin', filename='a.bin')
    done(i, 40)
    w.shutdown()
    x = by_id(i)
    if x['status'] != 'failed' or not x.get('error'):
        return x['status'], x.get('error'), met[:3]
    return None if met and not any('unknown ca' in m.lower() or m == 'open' for m in met) else met[:3]

@case('all share limits have to be reached when that is chosen', seedAfterComplete=True, seedLimitsAll=True, seedRatio=5, seedTimeLimit=1, seedLimitAction='remove', **QUIET)
def wish_seedall():
    i = bt_get('a.bin', [('a.bin', MB)])
    if not done(i, 60):
        return by_id(i)['status']
    time.sleep(75)
    if not by_id(i):
        return 'it left although only the time was reached'
    change(seedLimitsAll=False)
    return None if wait(lambda: not by_id(i), 30) and tree() else 'it stays although the time is over'

@case('a torrent nobody asks for ends by itself', seedAfterComplete=True, seedRatio=0, seedTimeLimit=0, seedInactiveLimit=1, seedLimitAction='pause', **QUIET)
def wish_idle():
    i = bt_get('a.bin', [('a.bin', MB)])
    if not done(i, 60):
        return by_id(i)['status']
    sharing = lambda: (by_id(i).get('torrent') or {}).get('seedDone')
    time.sleep(20)
    if sharing():
        return 'it ended too early'
    return None if wait(sharing, 90) else by_id(i).get('torrent')

@case('a category has its own torrent folder', torrentAutoManage=True, customCategories=[{'name': 'Linux', 'folder': 'Linux', 'extensions': ['iso'], 'icon': 'disc'}], organizeByCategory=True, **QUIET)
def wish_auto():
    i = bt_get('a.bin', [('a.bin', MB)])
    done(i, 60)
    was = by_id(i)['dir']
    call('set_download_category', ids=[i], category='custom:Linux')
    if not wait(lambda: by_id(i)['dir'] != was, 15):
        return 'it stayed in', was
    time.sleep(1)
    return good(i, 'a.bin', MB) or (None if len(tree()) == 1 and 'Linux' in tree()[0] else tree())

@case('old backups make room for new ones', autoBackup=True, autoBackupKeep=3, autoBackupDir='/tmp/backups', autoBackupUnit='day', **QUIET)
def wish_backups():
    os.makedirs('/tmp/backups')
    for k in range(1, 7):
        open(f'/tmp/backups/multron-backup-2025-01-0{k}_10-00.json', 'w').write('{}')
    open('/tmp/backups/my own.json', 'w').write('{}')
    call('auto_backup_now')
    have = sorted(os.listdir('/tmp/backups')) if os.path.isdir('/tmp/backups') else []
    return None if len(have) == 4 and 'my own.json' in have and have[0].endswith('2025-01-05_10-00.json') else have

@case('a second torrent goes on while the first is slow', torrentMaxActiveDownloads=1, torrentIgnoreSlow=True, torrentSlowDown=200, torrentSlowSecs=5, **QUIET)
def wish_slowones():
    a = bt_get('slow', [('slow.bin', 20 * MB)], 40000)
    time.sleep(1)
    b = bt_get('fast', [('fast.bin', MB)])
    if not done(b, 60):
        return by_id(a)['status'], by_id(b)['status'], by_id(a).get('speed')
    return None if [os.path.getsize(p) for p in tree() if p.endswith('/fast.bin')] == [MB] else tree()

@case('the same torrent with other trackers', torrentMergeTrackers=True, torrentPublicTrackers=False, **QUIET)
def wish_merge():
    i = bt_get('a.bin', [('a.bin', 20 * MB)], 100000)
    time.sleep(2)
    path = torrent('a.bin', [('a.bin', 20 * MB)], rate=100000, piece=64 * 1024, announce=W + '/other-tracker', save='/tmp/second.torrent')
    if not call('find_duplicate', request={'url': '', 'torrentFile': path, 'kind': 'torrent'}):
        return 'the app does not know that it has this torrent'
    time.sleep(1)
    names = json.dumps(call('torrent_details', id=i))
    return None if len(shown()) == 1 and 'other-tracker' in names else (len(shown()), names[:300])
