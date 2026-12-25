from case_sets.kit import *
import zipfile, tarfile

def zipped(names, size=20000, nested=False):
    b = io.BytesIO()
    with zipfile.ZipFile(b, 'w') as z:
        for n in names:
            z.writestr(n, zipped(['deep.txt'], 500) if nested else bits(n, size))
    return b.getvalue()

def fetch_zip(name, body):
    Web.routes['z'] = lambda h: h.send(body, content_type='application/zip')
    cli('add', f'{W}/z/{urllib.parse.quote(name)}')
    done = end()
    time.sleep(2.5)
    return done

def tree():
    return sorted((os.path.relpath(os.path.join(r, f), DOWN) for r, _, fs in os.walk(DOWN) for f in fs))

@case('an archive is unpacked', autoExtract=True)
def zip_plain():
    fetch_zip('pack.zip', zipped(['a.txt', 'dir/b.txt']))
    return None if sum((t.endswith(('a.txt', 'b.txt')) for t in tree())) == 2 else tree()

@case('an archive that wants to write outside its folder', autoExtract=True)
def zip_slip():
    fetch_zip('slip.zip', zipped(['../../out.txt', '/tmp/abs.txt', 'ok.txt', '..\\..\\win.txt', 'C:/x.txt']))
    loose = [p for p in (HOME + '/out.txt', HOME + '/../out.txt', '/tmp/abs.txt', HOME + '/win.txt') if os.path.exists(p)]
    return None if not loose and items()[0]['status'] == 'completed' else (loose, tree())

@case('an archive with a link to another place', autoExtract=True)
def zip_link():
    b = io.BytesIO()
    with zipfile.ZipFile(b, 'w') as z:
        i = zipfile.ZipInfo('door')
        i.create_system, i.external_attr = 3, 0o120777 << 16
        z.writestr(i, '/tmp')
        z.writestr('door/through.txt', b'x')
    fetch_zip('link.zip', b.getvalue())
    return None if not os.path.exists('/tmp/through.txt') and items()[0]['status'] == 'completed' else tree()

@case('a damaged archive stays as it is', autoExtract=True)
def zip_broken():
    body = zipped(['a.txt', 'b.txt'], 200000)
    done = fetch_zip('broken.zip', body[:len(body) // 2])
    p = find('broken.zip')
    return None if done == 'completed' and p and os.path.getsize(p) == len(body) // 2 else (done, tree(), last())

@case('an archive full of zeros does not fill the disk', autoExtract=True)
def zip_bomb():
    b = io.BytesIO()
    with zipfile.ZipFile(b, 'w', zipfile.ZIP_DEFLATED, compresslevel=9) as z:
        with z.open('zeros.bin', 'w', force_zip64=True) as f:
            for _ in range(3000):
                f.write(bytes(MB))
    before = memory()
    fetch_zip('zeros.zip', b.getvalue())
    time.sleep(4)
    size = sum((os.path.getsize(os.path.join(DOWN, t)) for t in tree() if os.path.exists(os.path.join(DOWN, t))))
    return None if up(5) is not None and memory() < before + 300 else (size // MB, before, memory())

@case('an archive in an archive', autoExtract=True)
def zip_nested():
    done = fetch_zip('outer.zip', zipped(['inner.zip'], nested=True))
    return None if done == 'completed' and any((t.endswith(('inner.zip', 'deep.txt')) for t in tree())) else tree()

@case('strange names in an archive', autoExtract=True)
def zip_names():
    names = ['雪.txt', 'ğüşi.txt', 'a:b.txt', 'con.txt', ' lead.txt', 'x' * 180 + '.txt', 'e\u0301.txt', '.hidden']
    fetch_zip('names.zip', zipped(names, 100))
    got = [t for t in tree() if not t.endswith('.zip')]
    return None if len(got) == len(names) else got

@case('killed while an archive is unpacked', autoExtract=True)
def zip_kill():
    body = zipped([f'{i}.bin' for i in range(60)], 2 * MB)
    Web.routes['z'] = lambda h: h.send(body, content_type='application/zip')
    cli('add', W + '/z/big.zip')
    wait(lambda: find('0.bin') or find('5.bin') or items()[0]['status'] == 'completed', 20, 0.02)
    kill()
    start()
    if up() is None:
        return 'it does not start'
    time.sleep(3)
    p = find('big.zip')
    whole = sum((right(f'{i}.bin', 2 * MB) for i in range(60)))
    return None if (p and os.path.getsize(p) == len(body)) or whole == 60 else (whole, last(), tree()[:4])

@case('the archive is removed only after all is out', autoExtract=True, extractDeleteArchives=True)
def zip_remove():
    fetch_zip('gone.zip', zipped(['a.txt', 'b.txt']))
    t = tree()
    return None if sum((x.endswith(('a.txt', 'b.txt')) for x in t)) == 2 else t

@case('twelve archives at once', autoExtract=True, maxConcurrent=12)
def zip_many():
    for i in range(12):
        Web.routes[f'z{i}'] = lambda h, i=i: h.send(zipped([f'{i}-{k}.bin' for k in range(20)], 100000), content_type='application/zip')
        cli('add', f'{W}/z{i}/p{i}.zip')
    end(12, 60)
    good = wait(lambda: sum((right(f'{i}-{k}.bin', 100000) for i in range(12) for k in range(20))) == 240, 40, 1)
    return None if good is not None else (len(tree()), last())

@case('a video list whose pieces come and go')
def zip_hls():
    part = bits('ts', 188 * 2000)
    def go(h):
        n = h.where.split('/')[-1]
        if n == 'list.m3u8':
            return h.send(('#EXTM3U\n#EXT-X-TARGETDURATION:4\n' + ''.join((f'#EXTINF:4,\n{i}.ts\n' for i in range(12))) + '#EXT-X-ENDLIST\n').encode(), content_type='application/vnd.apple.mpegurl', ranges=False)
        h.send(b'', 503) if h.count == 1 and int(n[:-3]) % 3 == 0 else h.send(part, content_type='video/mp2t')
    Web.routes['v'] = go
    cli('add', W + '/v/list.m3u8')
    done = end(1, 40)
    return None if done in ('completed', 'failed') and (done == 'completed' or items()[0].get('error')) else last()
