import re, socket, threading, struct, time, random, os, sys, hashlib, urllib.parse
import server as srv
R = random.Random(9)

class Seeder:

    def __init__(s, port=7001):
        s.t = {}
        s.port = port
        s.uploaded = 0
        s.lock = threading.Lock()
        l = socket.socket()
        l.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        l.bind(('127.0.0.1', port))
        l.listen(256)
        s.l = l
        threading.Thread(target=s.loop, daemon=True).start()

    def add(s, ih, files, piece, mode='ok', rate=0, info=b''):
        s.t[ih] = dict(files=files, piece=piece, mode=mode, rate=rate, info=info, total=sum((z for _, z in files)))

    def loop(s):
        while True:
            c, _ = s.l.accept()
            threading.Thread(target=s.guard, args=(c,), daemon=True).start()

    def guard(s, c):
        try:
            s.peer(c)
        except Exception:
            pass
        finally:
            c.close()

    def read(s, t, off, n):
        out = b''
        for name, size in t['files']:
            if n <= 0:
                break
            if off < size:
                k = min(n, size - off)
                out += srv.data(sum(name.encode()), off, k)
                off += k
                n -= k
            off -= size
        return out

    def peer(s, c):

        def rx(n):
            b = b''
            while len(b) < n:
                d = c.recv(n - len(b))
                if not d:
                    raise EOFError
                b += d
            return b
        c.settimeout(150)
        h = rx(68)
        if h[:20] != b'\x13BitTorrent protocol':
            return
        t = s.t.get(h[28:48])
        if not t:
            return
        ext = t['info'] and h[25] & 16
        t['met'] = t.get('met', 0) + 1
        if t['mode'] == 'shy' and t['met'] == 1:
            return
        if t['mode'] == 'late' and time.time() < t.setdefault('until', time.time() + 6):
            time.sleep(t['until'] - time.time())
        c.sendall(b'\x13BitTorrent protocol' + bytes(5) + (b'\x10' if ext else b'\x00') + bytes(2) + h[28:48] + b'-TS0001-' + os.urandom(12))
        n = (t['total'] + t['piece'] - 1) // t['piece']
        bits = bytearray((n + 7) // 8)
        for i in range(n):
            bits[i // 8] |= 128 >> i % 8
        c.sendall(struct.pack('>IB', 1 + len(bits), 5) + bits)
        c.sendall(struct.pack('>IB', 1, 1))
        if ext:
            hello = b'd1:md11:ut_metadatai3ee13:metadata_sizei%dee' % len(t['info'])
            c.sendall(struct.pack('>IBB', 2 + len(hello), 20, 0) + hello)
        theirs = 0
        asked = 0
        sent = 0
        limit = R.randint(1 << 20, 6 << 20) if t['mode'] == 'drops' else None
        while True:
            l = struct.unpack('>I', rx(4))[0]
            if not l:
                continue
            m = rx(l)
            if m[0] == 20 and m[1] == 0:
                found = re.search(rb'11:ut_metadatai(\d+)e', m)
                theirs = int(found[1]) if found else 0
            elif m[0] == 20 and m[1] == 3 and theirs:
                p = int(re.search(rb'5:piecei(\d+)e', m)[1])
                part = t['info'][p * 16384:(p + 1) * 16384]
                if t['mode'] == 'badinfo':
                    part = os.urandom(len(part))
                d = b'd8:msg_typei1e5:piecei%de10:total_sizei%dee' % (p, len(t['info'])) + part
                c.sendall(struct.pack('>IBB', 2 + len(d), 20, theirs) + d)
            if m[0] != 6:
                continue
            asked += 1
            if t['mode'] == 'flaps' and asked % 90 == 0:
                c.sendall(struct.pack('>IB', 1, 0))
                c.settimeout(0.1)
                try:
                    while c.recv(65536):
                        pass
                except TimeoutError:
                    pass
                c.settimeout(150)
                c.sendall(struct.pack('>IB', 1, 1))
                continue
            i, b, k = struct.unpack('>III', m[1:13])
            d = s.read(t, i * t['piece'] + b, k)
            if t['mode'] == 'lies' and R.random() < 0.02:
                d = bytes(len(d))
            if t['mode'] == 'stalls' and sent > 3 << 20:
                time.sleep(200)
                return
            if limit and sent > limit:
                return
            if t['rate']:
                with s.lock:
                    now = time.time()
                    t['next'] = max(t.get('next', 0), now) + k / t['rate']
                    w = t['next'] - now
                time.sleep(max(0, w))
            c.sendall(struct.pack('>IBII', 9 + len(d), 7, i, b) + d)
            sent += len(d)
            s.uploaded += len(d)
