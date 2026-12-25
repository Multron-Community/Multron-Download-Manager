from case_sets.kit import *

@case('an existing file of yours is never replaced')
def heal_mine():
    os.makedirs(DOWN, exist_ok=True)
    open(DOWN + '/mine.bin', 'wb').write(b'my own work')
    add('mine.bin', 5 * MB)
    end()
    names = [f for f in os.listdir(DOWN) if os.path.isfile(os.path.join(DOWN, f))]
    here = open(DOWN + '/mine.bin', 'rb').read()
    return None if here == b'my own work' and any((os.path.getsize(os.path.join(DOWN, f)) == 5 * MB for f in names)) else (len(here), names, last())

@case('the data folder disappears while the app runs')
def heal_nodata():
    add('one.bin', 5000)
    end()
    for _ in range(20):
        shutil.rmtree(DATA, ignore_errors=True)
    add('two.bin', 5000)
    end(2)
    time.sleep(2)
    quit_app()
    start()
    up()
    n = len(items() or [])
    return None if n == 2 and right('two.bin', 5000) else (n, os.path.exists(DATA + '/downloads.json'))

@case('the settings file disappears while the app runs', maxConcurrent=7)
def heal_nosettings():
    os.remove(CONF + '/settings.json')
    add('one.bin', 5000)
    end()
    quit_app()
    start()
    up()
    return None if items() is not None and len(items()) == 1 else last()

@case('killed again and again with 1500 entries')
def heal_biglist():
    Web.routes['ok'] = lambda h: h.send(b'x' * 50)
    for k in range(15):
        cli('add', '--paused', *[f'{W}/ok/1/b{k * 100 + i}.bin' for i in range(100)], t=60)
    if len(items()) != 1500:
        return len(items())
    time.sleep(3)
    for _ in range(6):
        ids = [x['id'] for x in R.sample(items(), 60)]
        cli('resume', *ids)
        time.sleep(R.uniform(0, 0.5))
        kill()
        start()
        up()
        if len(items()) != 1500:
            return f'{len(items())} left'

@case('killed while files are deleted')
def heal_killdelete():
    for i in range(30):
        add(f'k{i}.bin', 200000)
    end(30)
    ids = [x['id'] for x in items()]
    threading.Thread(target=lambda: cli('remove', *ids[:20], '--delete-files'), daemon=True).start()
    time.sleep(0.1)
    kill()
    start()
    up()
    cli('remove', *[x['id'] for x in items() if x['id'] in ids[:20]], '--delete-files')
    time.sleep(1)
    return None if len(items()) == 10 and all((find(x['name']) for x in items())) else (len(items()), len(os.listdir(DOWN)))

@case('killed in the last moments of a download')
def heal_lastmoment():
    size = 30 * MB
    for k in range(6):
        n = f'm{k}.bin'
        add(n, size)
        wait(lambda: items()[-1]['status'] == 'completed' or (items()[-1].get('downloaded') or 0) > size * (0.5 + k * 0.09), 20, 0.005)
        kill()
        start()
        up()
        if end(k + 1, 30) != 'completed' or not right(n, size):
            return last()
    rest = [f for f in os.listdir(DOWN) if not f.startswith('m') or not f.endswith('.bin')]
    return rest or None

@case('a folder stands where the file should go')
def heal_folderinway():
    os.makedirs(DOWN + '/way.bin')
    add('way.bin', 5 * MB)
    got = end()
    names = [f for f in os.listdir(DOWN) if os.path.isfile(os.path.join(DOWN, f)) and os.path.getsize(os.path.join(DOWN, f)) == 5 * MB]
    return None if os.path.isdir(DOWN + '/way.bin') and (names or got == 'failed') else (got, os.listdir(DOWN))

@case('a finished file that you delete is not fetched again')
def heal_deleted():
    add('gone.bin', 5000)
    end()
    os.remove(find('gone.bin'))
    quit_app()
    start()
    up()
    time.sleep(2)
    return None if not find('gone.bin') and len(items()) == 1 else last()

@case('twenty quick pauses in a row')
def heal_pauses():
    cli('limit', '20M')
    add('p.bin', 40 * MB)
    i = items()[0]['id']
    for _ in range(20):
        cli('pause', i)
        cli('resume', i)
    cli('limit', 'off')
    return None if end() == 'completed' and right('p.bin', 40 * MB) else last()

@case('removed while it is being written, then added again')
def heal_readd():
    for k in range(5):
        add('r.bin', 60 * MB)
        time.sleep(0.05 * k)
        cli('remove', items()[0]['id'], '--delete-files')
        wait(lambda: not items(), 5)
    add('r.bin', 60 * MB)
    got, names = end(), os.listdir(DOWN)
    return None if got == 'completed' and len(names) == 1 and right(names[0], 60 * MB, sum(b'r.bin')) else (last(), names)
