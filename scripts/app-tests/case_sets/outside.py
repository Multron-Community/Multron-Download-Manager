from case_sets.kit import *
from case_sets.late import silly_proxy
FILES = [('out1.bin', 2 * MB), ('out2.bin', 900000)]

def dead(c):
    c.close()

def silent(c):
    time.sleep(300)

def noisy(c):
    c.recv(100)
    c.sendall(bytes(range(256)) * 8)
    c.close()

def lives(name, change, torrents=True, works=True):
    kill()
    os.path.exists(CONF + '/settings.json') and os.remove(CONF + '/settings.json')
    settings(**{**BASE, 'retries': 1, **change})
    start()
    if not up():
        return f'{name}: the app does not start'
    n = len(items() or [])
    if add(f'{n}.bin')[0]:
        return f'{name}: the command line is dead'
    if torrents and cli('add', torrent(f't{n}', [(f'{n}-{f}', s) for f, s in FILES]))[0]:
        return f'{name}: the torrent was not accepted'
    n += 2 if torrents else 1
    if works and not bt(n, 60):
        return f'{name}: stands still, {[(x["name"], x["status"], x.get("error")) for x in items() if x["status"] != "completed"]}'
    if not works:
        time.sleep(4)
        last_one = (items() or [{}])[-1]
        if last_one.get('status') == 'completed':
            return f'{name}: went another way'
        if 'hidden-word' in str(last_one.get('error')):
            return f'{name}: the error shows the password'
        for x in items():
            x['status'] == 'failed' and cli('remove', x['id'])
    t = time.time()
    if quit_app() is None or time.time() - t > 8:
        return f'{name}: closing took {time.time() - t:.0f} s'

def all_live(table):
    for name, change, *more in table:
        trouble = lives(name, change, *more)
        if trouble:
            return trouble

@case('tracker lists from a web address that does not answer')
def out_trackers():
    Web.routes['quiet'] = lambda h: time.sleep(200)
    Web.routes['junk'] = lambda h: h.send(bytes(range(256)) * 3000)
    return all_live([(k, dict(torrentTrackerUrl=u, extraTrackers=['http://127.0.0.1:1/announce', 'udp://127.0.0.1:1', 'nonsense', 'wss://127.0.0.1:1/x'])) for k, u in (('nobody there', 'http://127.0.0.1:9/list'), ('silent', W + '/quiet/list'), ('junk', W + '/junk/list'), ('no address', 'nonsense'))])

@case('an I2P router that is not there or talks nonsense')
def out_i2p():
    return all_live([(f.__name__, dict(torrentI2p=True, torrentI2pMixed=True, torrentI2pPort=silly_proxy(f))) for f in (dead, silent, noisy)])

@case('name servers that do not answer')
def out_dns():
    return all_live([(f.__name__, dict(dnsMode='custom', dnsCustom=[f'https://127.0.0.1:{silly_proxy(f)}/dns-query'])) for f in (dead, silent)] + [('odd', dict(dnsMode='custom', dnsCustom=['', 'x', '999.1.1.1'])), ('unknown', dict(dnsMode='nonsense', dnsProvider='nonsense'))])

@case('network addresses and cards that do not exist')
def out_bind():
    return all_live([('no such address', dict(bindAddress='10.99.99.99'), False, False), ('no such card', dict(torrentBindInterface='nope0'), False), ('nonsense', dict(bindAddress='nonsense', torrentAnnounceIp='nonsense', torrentOutPortFrom=65000, torrentOutPortTo=10)), ('itself', dict(bindAddress='127.0.0.1'))])

@case('ports that somebody else already uses')
def out_ports():
    kill()
    taken = []
    def take(port):
        try:
            taken.append(socket.create_server(('0.0.0.0', port)))
            return True
        except OSError:
            return None
    for port in (9000, 22155, 22156, 6810, 6801, 9666):
        if not wait(lambda: take(port), 10, 0.2):
            return f'{port} is still taken'
    try:
        return all_live([('all taken', dict(torrentEmbeddedTracker=True, torrentTrackerPort=9000, torrentSsl=True, remoteEnabled=True, clickNLoad=True))])
    finally:
        [s.close() for s in taken]

@case('a Tor that is not running')
def out_tor():
    return all_live([('nobody there', dict(torEnabled=True, torProxy='socks5h://127.0.0.1:9'), False, False), ('nonsense', dict(torEnabled=True, torProxy='nonsense'), False, False), ('empty', dict(torEnabled=True, torProxy=''), False, False), ('a wrong proxy', dict(proxyMode='manual', proxyType='nonsense', proxyHost='not a host', proxyPort=1, proxyBypass=''), False, False), ('a wrong torrent proxy', dict(torrentProxy='nonsense', torrentProxyOnly=True), True, False), ('a wrong port', dict(torrentProxy='socks5://me:hidden-word@127.0.0.1:99999', torrentProxyOnly=True), True, False), ('off again', dict(torEnabled=False, torProxy='nonsense'))])

@case('browser peers whose tracker is silent')
def out_web():
    return all_live([(f.__name__, dict(torrentWebtorrent=True, torrentStun='127.0.0.1:9', extraTrackers=[f'ws://127.0.0.1:{silly_proxy(f)}/x', f'wss://127.0.0.1:{silly_proxy(f)}/x'])) for f in (silent, noisy)])

@case('odd torrent limits all at once')
def out_limits():
    return all_live([('tiny', dict(torrentMaxConnections=1, torrentRequestWindow=1, torrentPeerLimit=1, torrentUploadSlots=1, torrentDialsPerSecond=1, torrentTrackerParallel=1, torrentMaxChecking=1)), ('huge', dict(torrentMaxConnections=10**9, torrentRequestWindow=10**9, torrentPeerLimit=10**9, torrentUploadSlots=10**9, torrentDialsPerSecond=10**9, torrentDscp=255)), ('only TCP', dict(torrentUtp=False, torrentIpv4Only=True, torrentDisableTrackers=False)), ('only uTP', dict(torrentTcp=False), True, False)])
