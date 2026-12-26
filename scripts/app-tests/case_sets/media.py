from case_sets.kit import *
MEDIA = dict(mediaEnabled=True, ytdlpAutoUpdate=False, retries=3)
TOOL = DATA + '/tools/yt-dlp/yt-dlp'
FILM = bits('film', 2 * MB)
FAKE = r'''#!/usr/bin/python3
import json, os, signal, subprocess, sys, time
args = sys.argv[1:]
site = 'http://127.0.0.1:8098'
raw = sys.stdout.buffer
def say(s):
    raw.write(s if isinstance(s, bytes) else (s + '\n').encode())
    raw.flush()
def fail(s):
    sys.stderr.write('ERROR: ' + s + '\n')
    sys.exit(1)
def tries():
    f = f'/tmp/tries-{kind}'
    n = int(open(f).read()) + 1 if os.path.exists(f) else 1
    open(f, 'w').write(str(n))
    return n
if '--version' in args:
    say('2099.01.01')
    sys.exit()
known = json.load(open(args[args.index('--load-info-json') + 1])) if '--load-info-json' in args else None
url = known['webpage_url'] if known else args[-1]
kind = url.rsplit('/', 1)[1]
title = {'title': '../../up\x07 ' + 'ş' * 5000}.get(kind, 'Film ' + kind)
if '-J' in args or '--flat-playlist' in args:
    if kind == 'silent':
        time.sleep(600)
    if kind == 'page':
        say('<html>not today</html>')
        sys.exit()
    info = {'id': kind, 'title': title, 'webpage_url': url, 'protocol': 'm3u8_native', 'format_id': '1', 'height': 720, 'formats': [{'format_id': '1', 'height': 720, 'vcodec': 'h264', 'acodec': 'aac'}]}
    if kind.startswith('direct'):
        end = 'gone' if kind == 'directdead' else 'ok'
        parts = [{'format_id': f, 'protocol': 'http', 'url': f'{site}/{end}/{size}/{f}.bin', 'height': 720} for f, size in (('picture', 3000000), ('sound', 700000))]
        info.update(requested_formats=parts, formats=parts)
    say(json.dumps(info))
    sys.exit()
folder = args[args.index('-P') + 1]
name = args[args.index('-o') + 1].replace('%(title).180B', title.replace('/', '_').replace('\x07', '_')[:80]).replace('%(id)s', kind).replace('%(ext)s', 'mp4').replace('%%', '%')
target = os.path.join(folder, name)
film = open('/tmp/film.bin', 'rb').read()
say('MDMTITLE:' + title)
open('/tmp/asked.json', 'w').write(json.dumps({'ffmpeg': args[args.index('--ffmpeg-location') + 1] if '--ffmpeg-location' in args else '', 'format': args[args.index('-f') + 1]}))
if kind == 'list':
    say('[download] Downloading playlist: nothing')
    sys.exit()
if kind == 'some':
    for i in range(1, 6):
        if i == 3:
            continue
        say(f'[MDM] 65536 {len(film)} None 100000 1 {i} 5')
        one = os.path.join(folder, f'{i}.mp4')
        if not os.path.exists(one):
            open('/tmp/fetched', 'a').write(f'{i} ')
            open(one, 'wb').write(film)
        say(f'MDMFILE:{one}')
    fail('[youtube] abc: Private video. Sign in if you have been granted access to this video')
if kind == 'silent':
    signal.signal(signal.SIGTERM, signal.SIG_IGN)
    time.sleep(600)
if known and known.get('requested_formats'):
    film = b''.join(open(f['url'][7:] if f['url'].startswith('file://') else f['url'], 'rb').read() for f in known['requested_formats'])
say('[download] Destination: ' + target)
if kind == 'lostff':
    one = target + '.f1'
    if not os.path.exists(one):
        open('/tmp/fetched', 'a').write('1 ')
        say('[download] Destination: ' + one)
        open(one, 'wb').write(film)
    if tries() < 3:
        fail('Postprocessing: ffmpeg not found. Please install or provide the path using --ffmpeg-location')
    os.remove(one)
if kind == 'bytes':
    say(b'\xff\xfe\x80 broken \xc3\n')
    for i in range(6000):
        say('[debug] ' + 'x' * 80)
if kind == 'errbytes':
    sys.stderr.buffer.write(b'\xff\xfe\x80 broken \xc3\n' + b'WARNING: something\n' * 40000)
if kind == 'endless':
    for i in range(60):
        say(b'x' * 1000000)
    say('')
if kind == 'numbers':
    for x in ('nan', 'inf', '-5', '1e400', '99999999999999999999999', 'None', '', '\u0665'):
        say(f'[MDM] {x} {x} {x} {x} {x} {x} {x}')
        say(f'MDMSIZE:{x}|{x}|{x}|{x}|{x}|{x}')
        say(f'MDMPP {x}')
if kind == 'shot' and tries() < 3:
    os.kill(os.getpid(), signal.SIGSEGV)
have = os.path.getsize(target + '.part') if os.path.exists(target + '.part') else 0
slow = kind.startswith('slow')
with open(target + '.part', 'ab') as f:
    while have < len(film):
        f.write(film[have:have + 65536])
        f.flush()
        have = min(have + 65536, len(film))
        say(f'[MDM] {have} {len(film)} None 100000 1 None None')
        if slow:
            time.sleep(0.1)
        if kind == 'breaks' and have > 65536 * 8 * tries():
            fail('unable to download video data: Connection reset by peer')
if kind == 'nofile':
    os.remove(target + '.part')
    sys.exit()
if kind == 'lie':
    os.remove(target + '.part')
    say('MDMFILE:' + target)
    sys.exit()
os.replace(target + '.part', target)
say('[Merger] Merging formats into "' + target + '"')
say('MDMFILE:' + target)
if kind == 'left':
    subprocess.Popen(['sleep', '611'])
'''
CONVERTER = r'''#!/usr/bin/python3
import shutil, sys
args = sys.argv[1:]
if '-version' in args:
    print('ffmpeg version 9.9')
    sys.exit()
source = args[args.index('-i') + 1]
if args[-1] == source:
    codec = 'vp9' if 'vp9' in source and open(source, 'rb').read(4) != b'h264' else 'h264'
    size = '3840x2160' if 'tall' in source else '1280x720'
    sys.stderr.write(f'  Stream #0:0: Video: {codec}, yuv420p, {size}, 30 fps\n  Stream #0:1: Audio: aac\n')
    sys.exit(1)
sys.stderr.write('[h264 @ 0x55] a small fault in the picture\n' * 8000)
sys.stderr.flush()
if 'bad' in source:
    sys.exit('Conversion failed!')
with open(args[-1], 'wb') as f:
    f.write(b'h264' + open(source, 'rb').read())
'''

def whole(path, data, mode=0o644):
    with open(path + '.new', 'wb') as f:
        f.write(data)
    os.chmod(path + '.new', mode)
    os.replace(path + '.new', path)

def tools(body=FAKE):
    os.makedirs(os.path.dirname(TOOL), exist_ok=True)
    whole('/tmp/film.bin', FILM)
    for f in os.listdir('/tmp'):
        f.startswith('tries-') and os.remove('/tmp/' + f)
    for path, text in ((TOOL, body), ('/usr/local/bin/ffmpeg', CONVERTER), ('/usr/local/bin/ffprobe', CONVERTER), ('/usr/local/bin/deno', '#!/bin/sh\necho deno 9.9.9\n')):
        whole(path, text.encode(), 0o755)

def film(kind, *extra, quality='720', prepare=tools):
    prepare()
    Web.routes.setdefault('ok', lambda h: h.send(bits(h.where.rsplit('/', 1)[1], int(h.where.split('/')[2]))))
    Web.routes['v'] = lambda h: h.send(b'<!doctype html><html><title>A page</title></html>', content_type='text/html')
    c = cli('add', '--quality', quality, *extra, f'{W}/v/{kind}', t=60)
    return None if c[0] == 0 else f'not accepted: {(c[1] + c[2])[:200]}'

def helpers(*words):
    found = []
    for p in os.listdir('/proc'):
        if p.isdigit():
            try:
                line = open(f'/proc/{p}/cmdline', 'rb').read().replace(b'\0', b' ').decode(errors='replace')
            except OSError:
                continue
            if any(w in line for w in words or ('/tools/yt-dlp/', 'sleep 611')):
                found.append(line[:60])
    return found

def pieces():
    return [f for f in os.listdir(DOWN) if not f.endswith('.mp4')]

def asked(what):
    return json.load(open('/tmp/asked.json'))[what]

def came(kind, want=FILM, s=40, **more):
    trouble = film(kind, **more)
    if trouble:
        return trouble
    got = end(1, s)
    if got != 'completed':
        return f'{got}: {last()}, {helpers()}'
    files = [f for f in os.listdir(DOWN) if f.endswith('.mp4')]
    if len(files) != 1 or open(f'{DOWN}/{files[0]}', 'rb').read() != want:
        return f'wrong file: {files}, {last()}'
    if pieces():
        return f'left behind: {pieces()}'
    if wait(lambda: not helpers(), 10) is None:
        return f'still runs: {helpers()}'

def refused_with_reason(kind, s=40):
    trouble = film(kind)
    if trouble:
        return trouble
    got = end(1, s)
    x = items()[-1]
    return None if got == 'failed' and x.get('error') else f'{got}: {last()}, {os.listdir(DOWN)}'

@case('a film from a page', **MEDIA)
def med_plain():
    return came('plain')

@case('yt-dlp writes broken letters and then a lot', **MEDIA)
def med_bytes():
    return came('bytes')

@case('yt-dlp complains in broken letters and then a lot', **MEDIA)
def med_errbytes():
    return came('errbytes')

@case('yt-dlp ends but leaves a program running', **MEDIA)
def med_left():
    return came('left')

@case('yt-dlp says it is done without a file', **MEDIA)
def med_nofile():
    return refused_with_reason('nofile')

@case('yt-dlp names a file that is not there', **MEDIA)
def med_lie():
    return refused_with_reason('lie')

@case('a list without any film is not called finished', **MEDIA)
def med_list():
    return refused_with_reason('list')

@case('yt-dlp crashes twice', **MEDIA)
def med_shot():
    trouble = film('shot')
    got = trouble or end(1, 60)
    if got == 'failed' and items()[-1].get('error'):
        cli('resume', items()[-1]['id'])
        wait(lambda: all_are(1, 'completed'), 5)
        cli('resume', items()[-1]['id'])
        return None if bt(1, 40) else f'does not go on: {last()}'
    return None if got == 'completed' else f'{got}: {last()}'

@case('yt-dlp says nothing at all', **MEDIA)
def med_silent():
    trouble = film('silent') or film('plain')
    if trouble:
        return trouble
    if wait(lambda: any(x['status'] == 'completed' for x in items()), 40) is None:
        return f'the other film waits too: {[x["status"] for x in items()]}'
    i = next(x['id'] for x in items() if x['status'] != 'completed')
    if wait(helpers, 20) is None:
        return 'it does not run'
    cli('pause', i)
    if wait(lambda: not helpers(), 12) is None:
        return f'pausing does not end it: {helpers()}'
    cli('resume', i)
    wait(helpers, 20)
    t = time.time()
    if quit_app() is None or time.time() - t > 10:
        return f'closing took {time.time() - t:.0f} s'
    return None if wait(lambda: not helpers(), 10) is not None else f'still runs: {helpers()}'

@case('progress that makes no sense', **MEDIA)
def med_numbers():
    return came('numbers')

@case('a line of sixty million letters', **MEDIA)
def med_endless():
    before = memory()
    trouble = came('endless', s=60)
    grown = memory() - before
    return trouble or (f'the memory grew by {grown} MB' if grown > 120 else None)

@case('a title that is no file name', **MEDIA)
def med_title():
    trouble = came('title')
    names = [x['name'] for x in items()]
    return trouble or (f'the name in the list: {names[0][:80]!r}' if any(len(n) > 300 or '/' in n for n in names) else None)

@case('the page of a film is no answer', **MEDIA)
def med_page():
    return came('page')

@case('the converter has a lot to say', **{**MEDIA, 'mediaContainer': 'mp4-h264'})
def med_vp9():
    return came('vp9', b'h264' + FILM)

@case('the converter fails', **{**MEDIA, 'mediaContainer': 'mp4-h264'})
def med_vp9bad():
    trouble = refused_with_reason('vp9bad', 60)
    left = [f for f in os.listdir(DOWN) if 'mdmpart' in f]
    return trouble or (f'left behind: {left}' if left else None)

@case('a picked 4K film stays as it is', **{**MEDIA, 'mediaContainer': 'mp4-h264'})
def med_vp9tall():
    trouble = came('vp9tall', quality='2160')
    return trouble or (f'only H.264 was asked for: {asked("format")[:90]}' if 'avc' in asked('format') else None)

@case('4K was picked but the film is small', **{**MEDIA, 'mediaContainer': 'mp4-h264'})
def med_vp9low():
    return came('vp9low', b'h264' + FILM, quality='2160')

def own_ffmpeg_broken():
    tools()
    folder = DATA + '/tools/ffmpeg/'
    os.makedirs(folder, exist_ok=True)
    for name in ('ffmpeg', 'ffprobe'):
        open(folder + name, 'w').write('#!/bin/sh\nexit 1\n')
        os.chmod(folder + name, 0o755)

def no_ffmpeg_runs():
    own_ffmpeg_broken()
    for name in ('ffmpeg', 'ffprobe'):
        os.remove('/usr/local/bin/' + name)

@case('the own FFmpeg does not start, another one does', **MEDIA)
def med_ffbroken():
    trouble = came('plain', prepare=own_ffmpeg_broken)
    return trouble or (None if os.path.realpath(asked('ffmpeg')) == os.path.realpath('/usr/local/bin') else f'used {asked("ffmpeg")!r}')

@case('no FFmpeg starts at all', **MEDIA)
def med_ffnone():
    trouble = came('plain', s=110, prepare=no_ffmpeg_runs)
    return trouble or (f'used {asked("ffmpeg")!r}' if asked('ffmpeg') else None)

@case('FFmpeg is lost at the end, the film is not fetched again', **MEDIA)
def med_lostff():
    if os.path.exists('/tmp/fetched'):
        os.remove('/tmp/fetched')
    trouble = came('lostff', s=60)
    count = open('/tmp/fetched').read().split()
    return trouble or (f'fetched {len(count)} times' if len(count) != 1 else None)

@case('the line breaks off again and again', **MEDIA)
def med_breaks():
    return came('breaks', s=90)

@case('picture and sound are fetched by the app itself', **MEDIA)
def med_direct():
    return came('direct', bits('picture.bin', 3000000) + bits('sound.bin', 700000))

@case('the addresses of picture and sound are dead', **MEDIA)
def med_directdead():
    trouble = film('directdead')
    got = trouble or end(1, 60)
    return None if got in ('completed', 'failed') and not [f for f in pieces() if 'mdm' in f] else f'{got}: {last()}, {pieces()}'

@case('paused and continued ten times', **MEDIA)
def med_slow():
    trouble = film('slow')
    if trouble or wait(helpers, 20) is None:
        return trouble or 'it does not run'
    i = items()[-1]['id']
    for k in range(10):
        time.sleep(R.random() * 0.5)
        cli('pause', i)
        time.sleep(R.random() * 0.2)
        cli('resume', i)
    if not bt(1, 60):
        return last()
    files = os.listdir(DOWN)
    return None if len(files) == 1 and open(f'{DOWN}/{files[0]}', 'rb').read() == FILM else f'wrong: {files}'

@case('removed with its pieces', **MEDIA)
def med_slowgone():
    open(DOWN + '/mine.part', 'w').write('mine')
    trouble = film('slowgone')
    if trouble or wait(lambda: any('Film' in f for f in os.listdir(DOWN)), 20) is None:
        return trouble or 'no piece came'
    cli('remove', '--delete-files', items()[-1]['id'])
    if wait(lambda: os.listdir(DOWN) == ['mine.part'], 15) is None:
        return f'left behind: {os.listdir(DOWN)}'
    return None if wait(lambda: not helpers(), 10) is not None else f'still runs: {helpers()}'

@case('the app is killed while a film comes', **MEDIA)
def med_slowkill():
    trouble = film('slowkill')
    if trouble or wait(lambda: any('Film' in f for f in os.listdir(DOWN)), 20) is None:
        return trouble or 'no piece came'
    kill()
    start()
    if up() is None:
        return 'does not start again'
    if not bt(1, 60):
        return last()
    files = os.listdir(DOWN)
    return None if len(files) == 1 and open(f'{DOWN}/{files[0]}', 'rb').read() == FILM else f'wrong: {files}'

@case('twelve films at once, paused and continued', **{**MEDIA, 'maxConcurrent': 12})
def med_many():
    for k in range(12):
        trouble = film(f'slow{k}')
        if trouble:
            return trouble
    for k in range(4):
        cli('pause', '--all')
        time.sleep(0.4)
        cli('resume', '--all')
        time.sleep(0.6)
    if not bt(12, 100):
        return str([(x['name'], x['status'], x.get('error')) for x in items() if x['status'] != 'completed'])[:300]
    bad = [f for f in os.listdir(DOWN) if open(f'{DOWN}/{f}', 'rb').read() != FILM]
    return f'wrong: {bad}' if bad or len(os.listdir(DOWN)) != 12 else None

@case('yt-dlp is damaged, a folder or not allowed to run', **MEDIA)
def med_damaged():
    for k, spoil in enumerate((lambda: open(TOOL, 'w').close(), lambda: os.chmod(TOOL, 0o644), lambda: open(TOOL, 'wb').write(b'\x7fELF\x02\x01\x01' + bytes(500)))):
        tools()
        spoil()
        Web.routes['v'] = lambda h: h.send(b'<!doctype html><html></html>', content_type='text/html')
        c = cli('add', '--quality', '720', f'{W}/v/plain{k}', t=60)
        if c[0]:
            return f'not accepted: {(c[1] + c[2])[:200]}'
        got = end(k + 1, 100)
        if got not in ('completed', 'failed') or (got == 'failed' and not items()[-1].get('error')):
            return f'{k}: {got}: {last()}'
