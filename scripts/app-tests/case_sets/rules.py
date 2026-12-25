from case_sets.kit import *

@case('sorted into folders by kind', organizeByCategory=True)
def rule_category():
    for n in ('a.pdf', 'b.mp3', 'c.zip', 'd.bin'):
        add(n, 50000)
    end(4)
    where = {os.path.relpath(find(n), DOWN) if find(n) else None for n in ('a.pdf', 'b.mp3', 'c.zip')}
    return None if len({os.path.dirname(w or '') for w in where}) == 3 and all((right(n, 50000) for n in ('a.pdf', 'b.mp3', 'c.zip', 'd.bin'))) else where

@case('a rule sends one file type to its own folder', fileRules=[dict(enabled=True, field='ext', pattern='iso', action='move', target='/tmp/isos', appliesTo='downloads')])
def rule_folder():
    add('a.iso', 90000)
    add('b.bin', 90000)
    end(2)
    p = '/tmp/isos/a.iso'
    return None if os.path.exists(p) and sha(p) == srv.digest(sum(b'a.iso'), 90000) and find('b.bin') and not find('a.iso') else (os.path.exists(p), last())

@case('one download at a time', maxConcurrent=1)
def rule_one():
    for i in range(5):
        add(f'o{i}.bin', 24 * MB)
    most = 0
    t = time.time()
    while time.time() - t < 30 and not all((x['status'] == 'completed' for x in items())):
        most = max(most, sum((x['status'] == 'active' for x in items())))
    return None if most == 1 and all((right(f'o{i}.bin', 24 * MB) for i in range(5))) else most

@case('the speed limit can change while it runs', speedLimit=1024)
def rule_limitchange():
    add('l.bin', 60 * MB)
    time.sleep(4)
    early = (items()[0].get('downloaded') or 0) / MB
    cli('limit', 'off')
    t = wait(lambda: items()[0]['status'] == 'completed', 15)
    return None if early < 8 and t is not None and right('l.bin', 60 * MB) else (early, t, last())

@case('no retries means one quick error', retries=0, autoRetryMax=0)
def rule_noretry():
    t = time.time()
    p = fetch(lambda h: h.send(b'oops', 500), want='failed', s=20)
    return p or (None if time.time() - t < 8 else f'{time.time() - t:.0f} s')

@case('only encrypted addresses', httpsOnly=True)
def rule_https():
    c = add('h.bin')
    end(1, 10)
    return None if not find('h.bin') and (c[0] or items()[0].get('error')) else last()

@case('own links still reach the own network when web pages may not', blockPrivateLinks=True)
def rule_private():
    add('p.bin')
    return None if end() == 'completed' and right('p.bin', MB) else last()

@case('no history when it is switched off', historyEnabled=False)
def rule_nohistory():
    add('secretname.bin', 5000)
    end()
    quit_app()
    p = DATA + '/download-history.json'
    return 'the name is in the history' if os.path.exists(p) and 'secretname' in open(p).read() else None

@case('names are gone after closing when you want that', privacyClearFinishedOnExit=True, privacyClearHistoryOnExit=True)
def rule_traces():
    add('verysecret.bin', 5000)
    end()
    time.sleep(1)
    kill()
    start()
    up()
    time.sleep(1)
    quit_app()
    left = traces('verysecret')
    return left or (None if find('verysecret.bin') else 'the file itself is gone')

@case('a command after each download', onCompleteCommand='printf "%s|%s\\n" {name} {file} >> /tmp/done.txt')
def rule_command():
    names = ['plain.bin', "it's $(touch hacked) `id`.bin", 'a;b&c.bin']
    for i, n in enumerate(names):
        add(f'c{i}.bin', 5000 + i, None, '--name', n)
    end(3)
    time.sleep(1.5)
    got = open('/tmp/done.txt').read().splitlines() if os.path.exists('/tmp/done.txt') else []
    good = len(got) == 3 and all((os.path.exists(l.split('|')[1]) for l in got))
    return None if good and not any((os.path.exists(d + '/hacked') for d in (HOME, DOWN, '/', '/tests', os.getcwd()))) else got

@case('a command when something is added', onAddCommand='echo {url} >> /tmp/added.txt')
def rule_addcommand():
    add('a.bin', 5000)
    end()
    time.sleep(1)
    return None if os.path.exists('/tmp/added.txt') and 'a.bin' in open('/tmp/added.txt').read() else 'the command did not run'

@case('keeps the wanted free space', minFreeGb=10000, speedLimit=2048)
def rule_free():
    add('f.bin', 90 * MB)
    t = wait(lambda: items()[0]['status'] == 'paused', 25)
    return None if t is not None else last()

@case('archives are unpacked', autoExtract=True)
def rule_unpack():
    z = archive([('in/inner.txt', b'hello' * 1000), ('second.bin', bits('s', 90000))])
    p = fetch(lambda h: h.send(z), n='a.zip', check=lambda: None)
    t = wait(lambda: find('inner.txt') and find('second.bin') and open(find('inner.txt'), 'rb').read() == b'hello' * 1000, 15)
    return p or (None if t is not None else os.listdir(DOWN))

@case('an archive cannot write outside its folder', autoExtract=True)
def rule_evilzip():
    z = archive([('../../../../tmp/evil1.txt', b'x'), ('/tmp/evil2.txt', b'x'), ('..\\..\\evil3.txt', b'x'), ('good.txt', b'fine')])
    fetch(lambda h: h.send(z), n='evil.zip', check=lambda: None)
    time.sleep(3)
    out = [p for p in ('/tmp/evil1.txt', '/tmp/evil2.txt', HOME + '/evil3.txt', '/evil3.txt', HOME + '/tmp/evil1.txt') if os.path.exists(p)]
    return out or (None if items() is not None else 'the app is gone')

@case('a broken archive does no harm', autoExtract=True)
def rule_brokenzip():
    z = bytearray(archive([('a.bin', bits('a', 900000))]))
    z[2000:400000] = os.urandom(398000)
    fetch(lambda h: h.send(bytes(z)), n='broken.zip', check=lambda: None)
    time.sleep(3)
    return None if find('broken.zip') and items() is not None else last()

@case('the right check sum')
def rule_sha():
    add('s.bin', MB, None, '--sha256', srv.digest(sum(b's.bin'), MB))
    return None if end() == 'completed' and right('s.bin', MB) else last()

@case('a wrong check sum is told')
def rule_badsha():
    add('s.bin', MB, None, '--sha256', 'ab' * 32)
    end()
    time.sleep(1)
    x = json.loads(cli('info', items()[0]['id'], '--json')[1])
    return None if x.get('status') == 'failed' or 'ismatch' in json.dumps(x) or 'match' in str(x.get('error')) else json.dumps(x)[:400]

@case('everything goes through the proxy', proxyMode='manual', proxyHost='127.0.0.1', proxyPort=8096, proxyBypass='')
def rule_proxy():
    site(8096)
    del Web.seen[:]
    add('x.bin', 20 * MB)
    got = end()
    direct = [x[:2] for x in Web.seen if not x[3]]
    return None if got == 'completed' and right('x.bin', 20 * MB) and Web.seen and not direct else (last(), direct[:3])

@case('a dead proxy never leads to a direct connection', proxyMode='manual', proxyHost='127.0.0.1', proxyPort=8095, proxyBypass='')
def rule_deadproxy():
    del Web.seen[:]
    add('x.bin')
    end(1, 25)
    return None if not Web.seen and items()[0]['status'] != 'completed' else (last(), Web.seen[:2])

@case('without Tor nothing leaves when Tor is on', torEnabled=True, proxyBypass='')
def rule_deadtor():
    del Web.seen[:]
    c = add('x.bin')
    end(1, 25)
    return None if not Web.seen and not find('x.bin') else (c, last(), Web.seen[:2])

@case('one hundred connections for a small file', threads=100, autoConnections=False)
def rule_hundred():
    add('t.bin', 3 * MB, None, '--connections', '100')
    return None if end() == 'completed' and right('t.bin', 3 * MB) else last()

@case('in order from the start', sequential=True)
def rule_order():
    add('q.bin', 60 * MB)
    return None if end() == 'completed' and right('q.bin', 60 * MB) else last()

@case('a chosen browser name and the privacy signal are sent', userAgent='MyAgent/7', privacyGpc=True)
def rule_agent():
    del Web.seen[:]
    add('u.bin', 5000)
    end()
    heads = [x[2] for x in Web.seen]
    return None if heads and all((h.get('user-agent') == 'MyAgent/7' and h.get('sec-gpc') == '1' for h in heads)) else heads[:1]

@case('a new download folder only counts for new downloads')
def rule_newfolder():
    add('one.bin', 5000)
    end()
    quit_app()
    settings(downloadDir='/tmp/new place')
    start()
    up()
    add('two.bin', 5000)
    end(2)
    return None if right('one.bin', 5000) and os.path.exists('/tmp/new place/two.bin') and all((x['status'] == 'completed' and not x.get('error') for x in items())) else [last(), items()]

@case('a backup is made on time', autoBackup=True, autoBackupDir='/tmp/backups', autoBackupUnit='day')
def rule_backup():
    t = wait(lambda: os.listdir('/tmp/backups'), 170, 1)
    return None if t is not None else 'no backup after 170 s'
