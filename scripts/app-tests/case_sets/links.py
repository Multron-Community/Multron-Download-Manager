from case_sets.kit import *
from case_sets.doors import KNOWN, E, bridge, open_door
from case_sets.doors import ask as knock
from case_sets.late import slowly
from case_sets.win import again, done
from case_sets.win_more import change
import window
from window import by_id, call, refused, request
SIZE = 24 * MB
FILM = 'film.bin'

class Site:
    def __init__(self, gives=8 * MB, tag='"f"'):
        self.gives, self.tag, self.old, self.asked = gives, tag, [0], []
        Web.routes['old'] = self.expiring
        Web.routes['new'] = self.serve('new', bits(FILM, SIZE))
        Web.routes['other'] = self.serve('other', bits('other.bin', SIZE))
        Web.routes['longer'] = self.serve('longer', bits('longer.bin', SIZE + MB))
        Web.routes['gone'] = lambda h: h.send(b'gone', 410, ranges=False)
        Web.routes['page'] = lambda h: h.send(b'<html><title>x</title>expired</html>', ranges=False, content_type='text/html')
        Web.routes['deaf'] = lambda h: h.connection.shutdown(socket.SHUT_RDWR)

    def expiring(self, h):
        if self.old[0] >= self.gives:
            return h.send(b'expired', 403, ranges=False)
        a = int((h.headers.get('range') or 'bytes=0-').split('=')[1].split('-')[0] or 0)
        self.old[0] += min(2 * MB, SIZE - a)
        slowly(h, bits(FILM, SIZE), upto=2 * MB, pause=0.002, etag='"f"')

    def serve(self, key, body):
        def answer(h):
            self.asked.append((key, {k.lower(): v for k, v in h.headers.items()}))
            mark = self.tag if key == 'new' else self.tag and f'"{key}"'
            slowly(h, body, pause=0.001, **({'etag': mark} if mark else {}))
        return answer

def dead(site, n=FILM, **more):
    i = request(f'{W}/old/{n}', **more)
    if not wait(lambda: by_id(i)['status'] == 'failed', 90, 0.2):
        return i, f'the expired link goes on: {by_id(i)["status"]} {by_id(i).get("error")}'
    x = by_id(i)
    if not x.get('linkGone') or not 0 < x['downloaded'] < SIZE:
        return i, f'{x.get("linkGone")}, {x["downloaded"]} bytes, {x.get("error")}'
    return i, None

def taken(i, key):
    if not wait(lambda: f'/{key}/' in by_id(i)['url'], 20, 0.1):
        return f'the new link was not taken: {seen("[data-new-link-error]")}'

def seen(selector):
    return window.run('const x = document.querySelector(arguments[0]); return x ? (x.textContent || "x").trim() : null;', selector)

def write(link):
    return window.run('const f = document.querySelector("[data-new-link-field]"); if (!f) return false; f.value = arguments[0]; f.dispatchEvent(new Event("input", { bubbles: true })); return true;', link)

def click(selector):
    return window.run('const x = document.querySelector(arguments[0]); if (!x || x.disabled) return false; x.click(); return true;', selector)

def finished(i, n=FILM, size=SIZE, had=0):
    least = [had]
    def over():
        x = by_id(i)
        least[0] = min(least[0], x['downloaded'])
        return x['status'] in ('completed', 'failed')
    wait(over, 60, 0.02)
    if least[0] < had:
        return f'{had} bytes were there, it went on with {least[0]}'
    if not done(i, 1):
        return f'{by_id(i)["status"]} {by_id(i).get("error")}'
    x = by_id(i)
    p = os.path.join(x['dir'], x['name'])
    if sha(p) != srv.digest(sum(n.encode()), size):
        return f'{p} has the wrong content'
    left = [f for f in os.listdir(x['dir']) if f != x['name']]
    return f'left behind: {left}' if left else None

@case('the window for a new link opens and the download goes on')
def link_window():
    site = Site()
    i, bad = dead(site)
    if bad:
        return bad
    if not wait(lambda: seen('[data-new-link]'), 10, 0.1):
        return 'no window opened'
    had = by_id(i)['downloaded']
    for text in ('', 'x', 'ftp://a.example/f', 'https://'):
        write(text)
        if click('[data-new-link-save]'):
            return f'{text!r} was taken'
    write(f'{W}/new/{FILM}?key=2')
    time.sleep(0.2)
    if not click('[data-new-link-save]'):
        return 'the button does nothing'
    trouble = taken(i, 'new') or finished(i, had=had)
    if trouble:
        return trouble
    if seen('[data-new-link]'):
        return 'the window stays open'
    return None if by_id(i)['url'].endswith('?key=2') else 'the link was not kept'

@case('a new link without any mark is compared with what is there')
def link_compared():
    site = Site(tag=None)
    i, bad = dead(site)
    if bad:
        return bad
    had = by_id(i)['downloaded']
    a = call('change_download_link', id=i, link=f'{W}/new/{FILM}', startOver=False)
    if not a['taken']:
        return f'the same file was refused: {a}'
    return finished(i, had=had)

@case('a new link that leads to another file')
def link_other():
    site = Site(tag=None)
    i, bad = dead(site)
    if bad:
        return bad
    had = by_id(i)['downloaded']
    for key, size in (('other', SIZE), ('longer', SIZE + MB)):
        a = call('change_download_link', id=i, link=f'{W}/{key}/{FILM}', startOver=False)
        if a['taken'] or a['size'] != size or a['was'] != SIZE:
            return f'{key}: {a}'
    x = by_id(i)
    if x['downloaded'] != had or x['status'] != 'failed' or '/old/' not in x['url']:
        return f'asking changed it: {x["downloaded"]} of {had}, {x["status"]}, {x["url"]}'
    if not wait(lambda: seen('[data-new-link]'), 10, 0.1) or not write(f'{W}/longer/{FILM}'):
        return 'no window'
    time.sleep(0.2)
    click('[data-new-link-save]')
    if not wait(lambda: seen('[data-new-link-other]'), 20, 0.1):
        return f'no question: {seen("[data-new-link]")}'
    click('[data-new-link-over]')
    return taken(i, 'longer') or finished(i, 'longer.bin', size=SIZE + MB)

@case('new links that do not work either')
def link_bad():
    site = Site()
    i, bad = dead(site)
    if bad:
        return bad
    had = by_id(i)['downloaded']
    for link in ('/gone/x', '/page/x', '/deaf/x', '/missing', '/old/film.bin'):
        why = refused('change_download_link', id=i, link=W + link, startOver=False)
        if not why:
            return f'{link} was taken'
        x = by_id(i)
        if x['downloaded'] != had or x['status'] != 'failed' or not x['linkGone']:
            return f'{link}: {x["downloaded"]} of {had}, {x["status"]}, {x.get("linkGone")}'
    for link in ('', 'x', 'magnet:?xt=urn:btih:' + 'a' * 40, 'file:///etc/passwd', 'http://', 'http://127.0.0.1:9/x', 'x' * 70000):
        if not refused('change_download_link', id=i, link=link, startOver=True):
            return f'{link[:60]!r} was taken'
    if not refused('change_download_link', id='nobody', link=W + '/new/x', startOver=False):
        return 'a download that does not exist got a link'
    call('change_download_link', id=i, link=f'{W}/new/{FILM}', startOver=False)
    trouble = finished(i)
    return trouble or (None if refused('change_download_link', id=i, link=W + '/new/x', startOver=False) else 'a finished download got a link')

@case('another link while it is running')
def link_running():
    Site()
    Web.routes['old'] = lambda h: slowly(h, bits(FILM, SIZE), pause=0.25, etag='"f"')
    i = request(f'{W}/old/{FILM}')
    if not wait(lambda: by_id(i)['downloaded'] > 2 * MB, 30, 0.1):
        return 'it does not start'
    call('change_download_link', id=i, link=f'{W}/new/{FILM}', startOver=False)
    return finished(i, had=2 * MB)

@case('pressed in every order at once')
def link_mad():
    site = Site()
    i, bad = dead(site)
    if bad:
        return bad
    good = ('change_download_link', dict(id=i, link=f'{W}/new/{FILM}', startOver=False))
    jobs = [good, ('pause_download', dict(id=i)), ('resume_download', dict(id=i)), ('change_download_link', dict(id=i, link=f'{W}/other/{FILM}', startOver=False)), ('rename_download', dict(id=i, name='renamed.bin')), ('change_download_link', dict(id=i, link=f'{W}/gone/x', startOver=True))]
    for _ in range(6):
        R.shuffle(jobs)
        window.together(*jobs)
        if by_id(i)['status'] == 'completed':
            break
    if by_id(i)['status'] != 'completed':
        refused('change_download_link', id=i, link=f'{W}/new/{FILM}', startOver=True)
        refused('resume_download', id=i)
    return finished(i)

@case('the browser sends the new link', **KNOWN)
def link_browser():
    site = Site()
    i, bad = dead(site)
    if bad:
        return bad
    if not wait(lambda: seen('[data-new-link]'), 10, 0.1):
        return 'no window opened'
    if not open_door(bridge(), '/api/ping', origin=E):
        return 'the bridge does not answer'
    time.sleep(0.5)
    other = knock(bridge(), '/api/download', {'url': f'{W}/other/another.bin', 'filename': 'another.bin'}, origin=E)
    if other[0] != 200 or len(window.shown()) != 2:
        return f'another download was taken for this one: {other}'
    got = knock(bridge(), '/api/download', {'url': f'{W}/new/{FILM}?key=3', 'filename': FILM, 'cookies': [{'name': 'sid', 'value': '77', 'domain': '127.0.0.1', 'path': '/'}]}, origin=E)
    if got[0] != 200 or len(window.shown()) != 2:
        return f'{got}, {len(window.shown())} entries'
    if not done(i, 60) or sha(os.path.join(by_id(i)['dir'], by_id(i)['name'])) != srv.digest(sum(FILM.encode()), SIZE):
        return f'{by_id(i)["status"]} {by_id(i).get("error")}'
    if not any('sid=77' in h.get('cookie', '') for k, h in site.asked if k == 'new'):
        return 'the cookies of the browser were not used'
    return None if wait(lambda: not seen('[data-new-link]'), 10, 0.1) else 'the window stays open'

@case('no window when it is turned off', askNewLink=False)
def link_off():
    site = Site()
    i, bad = dead(site)
    if bad:
        return bad
    time.sleep(3)
    if seen('[data-new-link]'):
        return 'the window opened anyway'
    if not wait(lambda: seen('[data-ask-link]'), 5, 0.1):
        return 'the row has no button'
    click('[data-ask-link]')
    if not wait(lambda: seen('[data-new-link]'), 5, 0.1):
        return 'the button opens nothing'
    write(f'{W}/new/{FILM}')
    time.sleep(0.2)
    click('[data-new-link-save]')
    return taken(i, 'new') or finished(i)

@case('stopped right after the new link was taken')
def link_killed():
    site = Site()
    i, bad = dead(site)
    if bad:
        return bad
    call('change_download_link', id=i, link=f'{W}/new/{FILM}', startOver=False)
    time.sleep(1.2)
    again()
    x = by_id(i)
    if '/new/' not in x['url']:
        return f'the new link is gone: {x["url"]}'
    if x['status'] not in ('active', 'queued', 'completed'):
        refused('resume_download', id=i)
    return finished(i)

@case('many dead links at the same moment')
def link_many():
    Site()
    ids = [request(f'{W}/gone/{k}.bin') for k in range(12)]
    if not wait(lambda: all(by_id(i)['status'] == 'failed' for i in ids), 60, 0.2):
        return 'they do not fail'
    if not wait(lambda: (seen('[data-new-link-count]') or '').endswith('/ 12'), 10, 0.1):
        return f'the count says {seen("[data-new-link-count]")}'
    write(f'{W}/new/{FILM}')
    time.sleep(0.2)
    click('[data-new-link-save]')
    if not wait(lambda: (seen('[data-new-link-count]') or '').endswith('/ 11'), 20, 0.1):
        return f'the count says {seen("[data-new-link-count]")} after the first'
    window.run('window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" }))')
    time.sleep(0.5)
    if seen('[data-new-link]'):
        return 'it does not close'
    request(f'{W}/gone/late.bin')
    time.sleep(4)
    return 'it opened again at once' if seen('[data-new-link]') else None

@case('logins stay with the old site')
def link_secrets():
    site = Site()
    i, bad = dead(site, cookies=[{'name': 'sid', 'value': 'secret', 'domain': '127.0.0.1', 'path': '/'}])
    if bad:
        return bad
    call('change_download_link', id=i, link=f'http://localhost:8098/new/{FILM}', startOver=False)
    trouble = finished(i)
    if trouble:
        return trouble
    told = [h['cookie'] for k, h in site.asked if h.get('cookie')]
    return f'the cookie went to another site: {told[:2]}' if told else None
