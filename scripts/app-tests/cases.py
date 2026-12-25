from case_sets.kit import *
from case_sets import web, web_more, rules, rules_more, heal, heal_more, lines, peers, peers_more, dice, doors, doors_more, archives, mirrors, crowd, watch, moving, sources, media, late, win, win_bt, win_more, links, outside, keys, rest, wish
import window
GROUPS = {'web': 5, 'rule': 4, 'heal': 3, 'cli': 1, 'bt': 5, 'dice': 8, 'door': 3, 'zip': 2, 'mir': 2, 'pack': 3, 'see': 2, 'mov': 2, 'src': 2, 'med': 2, 'link': 2, 'out': 2, 'key': 2, 'rest': 4, 'wish': 2, 'win': 8}
which = sys.argv[1]
print('==', which)
kind, part = which.rstrip('123456789'), int(which.lstrip('abcdefghijklmnopqrstuvwxyz') or 1)
assert part <= GROUPS[kind], which
only = sys.argv[2:]
server()
site()
done = 0
for title, conf, f in CASES[kind] if only else CASES[kind][part - 1::GROUPS[kind]]:
    if only and f.__name__ not in only:
        continue
    kill()
    Web.routes.clear()
    del Web.seen[:]
    for d in (DATA, CONF, DOWN, win.OTHER, '/tmp/unfinished', '/tmp/copies', '/tmp/watch', '/tmp/backups'):
        shutil.rmtree(d, ignore_errors=True)
    os.makedirs(DOWN)
    settings(**{**BASE, **conf})
    window.launch() if kind in ('win', 'link', 'key', 'rest', 'wish') else start()
    t = time.time()
    try:
        trouble = f() if up() is not None else 'the app does not start'
        if not trouble and len(pids()) > 1:
            trouble = 'the app runs twice'
    except Exception as e:
        trouble = f'{type(e).__name__}: {e}'
    ok(title, not trouble, f'{time.time() - t:.0f} s' if not trouble else f'{f.__name__}: {trouble}'[:400])
    done += 1
print('  ', done, 'cases')
report()
