from case_sets.kit import *

def asked(word):
    return sum((x[1].startswith('/' + word) for x in Web.seen))

def alone(name, size, web, **k):
    cli('add', torrent(name, [(name, size)], announce=None, seeds=False, more={'url-list': web if isinstance(web, list) else [web]}, **k))

def whole(name, size, s=60):
    return None if bt(1, s) and right(name, size) else (last(), len(Web.seen))

def loaded():
    return ((items() or [{}])[0].get('downloaded') or 0)

@case('a web source that cannot send parts of a file')
def src_noranges():
    Web.routes['nr'] = lambda h: h.send(bits('nr.bin', 12 * MB), ranges=False)
    alone('nr.bin', 12 * MB, W + '/nr/nr.bin')
    return whole('nr.bin', 12 * MB, 90) or (None if asked('nr') < 60 else f'{asked("nr")} questions')

@case('one file is missing on the web source and people have it')
def src_missing():
    n = [(f'ms{i}.bin', 900000 + i) for i in range(6)]
    def go(h):
        x = h.where.rsplit('/', 1)[1]
        h.send(b'none', 404) if x == 'ms3.bin' else h.send(bits(x, dict(n)[x]))
    Web.routes['ms'] = go
    cli('add', torrent('Missing One', n, rate=MB, web=W + '/ms/'))
    return None if bt(1, 90) and all((right(x, s) for x, s in n)) else last()

@case('one file is missing on the only source')
def src_gap():
    n = [(f'gp{i}.bin', 900000 + i) for i in range(6)]
    def go(h):
        x = h.where.rsplit('/', 1)[1]
        h.send(b'none', 404) if x == 'gp3.bin' else h.send(bits(x, dict(n)[x]))
    Web.routes['gp'] = go
    cli('add', torrent('Gap', n, announce=None, seeds=False, web=W + '/gp/'))
    wait(lambda: loaded() > 3.5 * MB, 30)
    time.sleep(5)
    before = asked('gp')
    time.sleep(8)
    more = asked('gp') - before
    return None if items()[0]['status'] != 'completed' and right('gp0.bin', 900000) and loaded() > 3.5 * MB and more < 10 else (last(), loaded(), before, more)

@case('dead web sources before a good one')
def src_deadfirst():
    Web.routes['gone'] = lambda h: h.send(b'no', 404)
    Web.routes['df'] = lambda h: h.send(bits('df.bin', 10 * MB))
    alone('df.bin', 10 * MB, ['http://127.0.0.1:9/df.bin', W + '/gone/df.bin', 'ftp://127.0.0.1/df.bin', 'not an address', W + '/df/df.bin'])
    return whole('df.bin', 10 * MB)

@case('a web source that never answers beside a good one')
def src_silent():
    Web.routes['quiet'] = lambda h: time.sleep(120)
    Web.routes['ok2'] = lambda h: h.send(bits('sl.bin', 10 * MB))
    alone('sl.bin', 10 * MB, [W + '/quiet/sl.bin', W + '/ok2/sl.bin'])
    return whole('sl.bin', 10 * MB, 60)

@case('a web source named in a magnet link')
def src_magnet():
    size = 20 * MB
    Web.routes['mg'] = lambda h: h.send(bits('mg.bin', size))
    torrent('mg.bin', [('mg.bin', size)], rate=200 * 1024)
    q = urllib.parse.quote
    cli('add', f'magnet:?xt=urn:btih:{torrent.hash.hex()}&dn=mg.bin&tr={q(TRACKER, safe="")}&ws={q(W + "/mg/mg.bin", safe="")}')
    return whole('mg.bin', size, 40) or (None if asked('mg') else 'the web source was not asked')

@case('the app is killed while a web source sends')
def src_kill():
    size, sent = 60 * MB, [0]
    def go(h):
        a, _, e = h.headers['range'].split('=')[1].partition('-')
        a, e = int(a), int(e)
        sent[0] += e - a + 1
        time.sleep((e - a) / (12 * MB))
        h.send(bits('sk.bin', size))
    Web.routes['sk'] = go
    alone('sk.bin', size, W + '/sk/sk.bin', piece=MB)
    wait(lambda: loaded() > 20 * MB, 40)
    kill()
    start()
    up()
    done = whole('sk.bin', size, 90)
    return done or (None if sent[0] < size + 24 * MB else f'{sent[0] // MB} MB sent for {size // MB}')

@case('a web source that is busy at first')
def src_busy():
    n = [0]
    def go(h):
        n[0] += 1
        h.send(b'later', 503, retry_after='2') if n[0] <= 6 else h.send(bits('by.bin', 8 * MB))
    Web.routes['by'] = go
    alone('by.bin', 8 * MB, W + '/by/by.bin')
    return whole('by.bin', 8 * MB, 90)

@case('a web source that breaks off again and again')
def src_breaks():
    def go(h):
        a, _, e = h.headers['range'].split('=')[1].partition('-')
        a, e = int(a), int(e)
        h.send_response(206)
        h.send_header('content-range', f'bytes {a}-{e}/{8 * MB}')
        h.send_header('content-length', str(e - a + 1))
        h.end_headers()
        h.wfile.write(bits('br.bin', 8 * MB)[a:e + 1][:100000])
        h.close_connection = True
    Web.routes['br'] = go
    alone('br.bin', 8 * MB, W + '/br/br.bin')
    return whole('br.bin', 8 * MB, 90)

@case('a paused torrent leaves the web source alone')
def src_pause():
    size = 60 * MB
    def go(h):
        time.sleep(0.15)
        h.send(bits('pa.bin', size))
    Web.routes['pa'] = go
    alone('pa.bin', size, W + '/pa/pa.bin')
    wait(lambda: loaded() > 5 * MB, 30, 0.05)
    cli('pause', items()[0]['id'])
    wait(lambda: items()[0]['status'] == 'paused', 10)
    time.sleep(1.5)
    before = asked('pa')
    time.sleep(6)
    quiet = asked('pa') - before
    cli('resume', items()[0]['id'])
    return whole('pa.bin', size, 90) or (None if quiet == 0 else f'{quiet} questions while paused')

@case('a removed torrent leaves the web source alone')
def src_remove():
    size = 60 * MB
    def go(h):
        time.sleep(0.15)
        h.send(bits('rm.bin', size))
    Web.routes['rm'] = go
    alone('rm.bin', size, W + '/rm/rm.bin')
    wait(lambda: loaded() > 5 * MB, 30, 0.05)
    cli('remove', items()[0]['id'])
    time.sleep(1.5)
    before = asked('rm')
    time.sleep(6)
    return None if before and asked('rm') == before else f'{asked("rm") - before} questions after removing'

@case('a web source that sends to another address')
def src_redirect():
    Web.routes['here'] = lambda h: h.send(b'', 302, location=W + '/there/rd.bin')
    Web.routes['there'] = lambda h: h.send(bits('rd.bin', 8 * MB))
    alone('rd.bin', 8 * MB, W + '/here/rd.bin')
    return whole('rd.bin', 8 * MB)

@case('a web source that sends round in circles')
def src_circle():
    Web.routes['ci'] = lambda h: h.send(b'', 302, location=W + '/ci/ci.bin')
    alone('ci.bin', 4 * MB, W + '/ci/ci.bin')
    time.sleep(15)
    return None if items()[0]['status'] != 'completed' and asked('ci') < 200 else (last(), asked('ci'))

@case('a web source that shows a login page')
def src_login():
    page = b'<html>please sign in</html>' * 100
    Web.routes['lg'] = lambda h: h.send(page, ranges=False, content_type='text/html')
    alone('lg.bin', 4 * MB, W + '/lg/lg.bin')
    time.sleep(15)
    return None if items()[0]['status'] != 'completed' and 0 < asked('lg') < 60 else (last(), asked('lg'))

@case('forty web sources in one torrent')
def src_many():
    Web.routes['mn'] = lambda h: h.send(bits('mn.bin', 40 * MB))
    alone('mn.bin', 40 * MB, [f'{W}/mn/{i}/mn.bin' for i in range(40)])
    used = lambda: len({x[1].split('/')[2] for x in Web.seen if x[1].startswith('/mn')})
    return whole('mn.bin', 40 * MB) or (None if used() <= 16 else f'{used()} sources at once')

@case('the only good web source stands behind thirty bad ones')
def src_last():
    Web.routes['no'] = lambda h: h.send(b'<html>gone</html>', ranges=False)
    Web.routes['la'] = lambda h: h.send(bits('la.bin', 8 * MB))
    alone('la.bin', 8 * MB, [f'{W}/no/{i}/la.bin' for i in range(30)] + [W + '/la/la.bin'])
    return whole('la.bin', 8 * MB, 90)

@case('the speed limit holds for web sources', speedLimit=2048)
def src_limit():
    Web.routes['li'] = lambda h: h.send(bits('li.bin', 24 * MB))
    t = time.time()
    alone('li.bin', 24 * MB, W + '/li/li.bin')
    bad = whole('li.bin', 24 * MB, 60)
    took = time.time() - t
    return bad or (None if 8 <= took <= 30 else f'{took:.0f} s for 24 MB with 2 MB/s')

@case('closing the app while a web source hangs')
def src_close():
    Web.routes['hg'] = lambda h: time.sleep(120)
    alone('hg.bin', 4 * MB, W + '/hg/hg.bin')
    wait(lambda: asked('hg'), 20)
    t = time.time()
    gone = quit_app(20)
    return None if gone is not None and time.time() - t < 10 else f'{time.time() - t:.0f} s to close'

@case('web sources stay behind the torrent proxy', torrentProxy='socks5://127.0.0.1:9')
def src_proxy():
    Web.routes['px'] = lambda h: h.send(bits('px.bin', 4 * MB))
    alone('px.bin', 4 * MB, W + '/px/px.bin')
    time.sleep(12)
    return None if asked('px') == 0 and items()[0]['status'] != 'completed' else f'asked {asked("px")} times past the proxy'

@case('small files share pieces in a folder from the web')
def src_small():
    n = [(f'sm{i:03}.txt', 1 + i * 137) for i in range(300)]
    Web.routes['sm'] = lambda h: h.send(bits(h.where.rsplit('/', 1)[1], dict(n)[h.where.rsplit('/', 1)[1]]))
    cli('add', torrent('Small Web', n, announce=None, seeds=False, web=W + '/sm/'))
    bad = [x for x, s in n if not right(x, s)] if bt(1, 90) else 'not finished'
    return None if not bad and asked('sm') < 1200 else (last(), bad[:5], asked('sm'))

@case('a web source finishes what the people could not')
def src_partner():
    size = 24 * MB
    Web.routes['pr'] = lambda h: h.send(bits('pr.bin', size))
    cli('add', torrent('pr.bin', [('pr.bin', size)], rate=100 * 1024, web=W + '/pr/pr.bin'))
    return whole('pr.bin', size, 40)
