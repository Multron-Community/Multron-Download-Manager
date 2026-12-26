from case_sets.kit import *
from case_sets.win import again, done, get, good, moving
from case_sets.win_more import change
import random
import window
from window import by_id, call, run, shown
NAMES = {'Ctrl': '\ue009', 'Shift': '\ue008', 'Alt': '\ue00a', 'Enter': '\ue007', 'Escape': '\ue00c', 'Tab': '\ue004', 'Delete': '\ue017', 'Up': '\ue013', 'Down': '\ue015', 'Home': '\ue011', 'End': '\ue010', 'Space': ' ', 'F1': '\ue031', 'F2': '\ue032'}

QUIET = dict(cloudScan=False, extensionSetupDone=True)

def tap(*combos, pause=0.12):
    for combo in combos:
        keys = [NAMES.get(k, k) for k in combo.split('+')]
        steps = [{'type': 'keyDown', 'value': k} for k in keys] + [{'type': 'keyUp', 'value': k} for k in reversed(keys)]
        window.ask(f'/session/{window.session}/actions', {'actions': [{'type': 'key', 'id': 'keyboard', 'actions': steps}]})
        time.sleep(pause)

def write(text):
    tap(*text, pause=0.01)

def there(selector):
    return run('return !!document.querySelector(arguments[0])', selector)

def dialog():
    return there('.fixed.inset-0:not(.pointer-events-none)')

def at_ease():
    wait(lambda: not there('#splash') and there('.app-shell'), 20)
    for _ in range(4):
        if not dialog():
            break
        tap('Escape', pause=0.3)
    return None if not dialog() else 'open: ' + run('return document.querySelector(".fixed.inset-0:not(.pointer-events-none)").innerText.slice(0, 160)')

def mark(name):
    return run('const c = [...document.querySelectorAll("[data-row]")].find((x) => x.textContent.includes(arguments[0])); c?.querySelector(".download-card").click(); document.activeElement?.blur(); return !!c', name)

@case('downloads are paused, resumed and removed with the keyboard', **QUIET)
def key_list():
    i = get('k.bin', 300 * MB, MB)
    get('z.bin')
    trouble = at_ease() or (None if moving(i) and mark('k.bin') else 'the row is not there')
    if trouble:
        return trouble
    tap('Space')
    if not wait(lambda: by_id(i)['status'] == 'paused', 10, 0.1):
        return f'Space did not pause: {by_id(i)["status"]}'
    tap('Space')
    if not wait(lambda: by_id(i)['status'] == 'active', 10, 0.1):
        return f'Space did not resume: {by_id(i)["status"]}'
    tap('Delete', pause=0.5)
    if not dialog():
        return 'Delete asks nothing'
    tap('Enter', pause=0.6)
    if dialog() or not by_id(i):
        return f'Enter on Cancel: dialog {dialog()}, there {bool(by_id(i))}'
    tap('Delete', pause=0.5)
    tap('Tab', 'Enter')
    return None if wait(lambda: by_id(i) is None, 10, 0.1) and len(shown()) == 1 else f'not removed: {[x["name"] for x in shown()]}'

@case('a new download without the mouse', **QUIET)
def key_new():
    Web.routes['ok'] = lambda h: h.send(bits('typed.bin', MB))
    trouble = at_ease()
    if trouble:
        return trouble
    tap('Ctrl+n', pause=0.6)
    if not there('#url'):
        return 'Ctrl+N opens nothing'
    write(W + '/ok/1048576/typed.bin')
    if run('return document.querySelector("#url").value') != W + '/ok/1048576/typed.bin':
        return f'typed {run("return document.querySelector(arguments[0]).value", "#url")}'
    tap('Enter', pause=0.5)
    if not wait(lambda: shown() and done(shown()[0]['id']), 20):
        return f'{shown()}'[:200]
    return good(shown()[0]['id'], 'typed.bin')

@case('a finished file gets another name with F2', **QUIET)
def key_name():
    i = get('old.bin')
    trouble = at_ease() or (None if done(i) and mark('old.bin') else 'no row')
    if trouble:
        return trouble
    tap('F2', pause=0.5)
    tap('Ctrl+a')
    write('new name.bin')
    tap('Enter')
    path = os.path.join(by_id(i)['dir'], 'new name.bin')
    return None if wait(lambda: os.path.isfile(path), 10, 0.1) and by_id(i)['name'] == 'new name.bin' else f'{by_id(i)["name"]}, {os.listdir(by_id(i)["dir"])}'

@case('the order of the queue with the keyboard', maxConcurrent=1, **QUIET)
def key_order():
    get('busy.bin', 40 * MB, MB)
    ids = [get(f'q{k}.bin', 12 * MB) for k in range(4)]
    waiting = lambda: [x['id'] for x in sorted((x for x in shown() if x['status'] == 'queued'), key=lambda x: x['queuePos'])]
    if not wait(lambda: len(waiting()) == 4, 10, 0.1):
        return f'{len(waiting())} wait'
    trouble = at_ease() or (None if mark('q3.bin') else 'no row')
    if trouble:
        return trouble
    for keys, wanted in (('Ctrl+Shift+Up', [3, 0, 1, 2]), ('Ctrl+Down', [0, 3, 1, 2]), ('Ctrl+Up', [3, 0, 1, 2]), ('Ctrl+Shift+Down', [0, 1, 2, 3])):
        tap(keys)
        if not wait(lambda: waiting() == [ids[k] for k in wanted], 5, 0.1):
            return f'{keys}: {[ids.index(x) for x in waiting()]}'

@case('own shortcuts are saved and stay after a restart', **QUIET)
def key_own():
    trouble = at_ease()
    if trouble:
        return trouble
    tap('F1', pause=0.8)
    if not wait(lambda: there('[data-shortcut=new]'), 5, 0.1):
        return 'F1 does not open the list'
    run('document.querySelector("[data-shortcut=new]").click()')
    tap('Ctrl+j', pause=0.3)
    run('document.querySelector("[data-shortcut=quit]").click()')
    tap('Escape', pause=0.3)
    if not window.press('Save') or not wait(lambda: call('get_settings')['shortcutKeys'] == {'new': 'Ctrl+J'}, 10, 0.1):
        return f'saved: {call("get_settings")["shortcutKeys"]}'
    again()
    trouble = at_ease()
    if trouble:
        return trouble
    tap('Ctrl+n', pause=0.5)
    if there('#url'):
        return 'the old keys still work'
    tap('Ctrl+j', pause=0.6)
    if not there('#url'):
        return 'the new keys do not work after a restart'
    tap('Escape', pause=0.4)
    change(shortcutKeys={'new': 'Ctrl+J', 'bad id!': 'x', 'palette': 'y' * 90})
    return None if call('get_settings')['shortcutKeys'] == {'new': 'Ctrl+J'} else f'{call("get_settings")["shortcutKeys"]}'

@case('downloads go on while a folder window is open', **QUIET)
def key_browse():
    kill()
    os.environ['TOKIO_WORKER_THREADS'] = '1'
    try:
        window.launch()
    finally:
        del os.environ['TOKIO_WORKER_THREADS']
    i = get('big.bin', 80 * MB, MB // 2)
    trouble = at_ease()
    if trouble:
        return trouble
    tap('Ctrl+n', pause=0.4)
    if not run('const b = [...document.querySelectorAll(".fixed.inset-0 button")].find((x) => x.textContent.trim() === "Browse"); b?.click(); return !!b'):
        return 'no button for the folder'
    time.sleep(1)
    if by_id(i)['status'] == 'completed':
        return 'the download ended before the folder window was open'
    return None if done(i, 40) else f'the download waits for the folder window: {by_id(i)["downloaded"]} bytes'

@case('five hundred shortcuts in a hurry', **QUIET)
def key_storm():
    [get(f's{k}.bin', 6 * MB, 2 * MB) for k in range(6)]
    trouble = at_ease()
    if trouble:
        return trouble
    window.stay()
    dice = random.Random(int(os.environ.get('SEED') or 7))
    keys = ['Down', 'Up', 'Home', 'End', 'Shift+Down', 'Shift+Up', 'Space', 'Escape', 'Enter', 'Tab', 'Ctrl+a', 'Delete', 'F1', 'F2', 'Ctrl+1', 'Ctrl+2', 'Ctrl+3', 'Ctrl+4', 'Ctrl+5', 'Ctrl+h', 'Ctrl+l', 'Ctrl+,', 'Ctrl+f', 'Ctrl+k', 'Ctrl+n', 'Ctrl+Up', 'Ctrl+Shift+Down', 'Ctrl+Shift+p', 'Ctrl+Shift+r', 'Ctrl+Shift+l']
    for n in range(500):
        tap(dice.choice(keys), pause=0)
    if len(pids()) != 1:
        return 'the app is gone'
    t = time.time()
    left = len(shown())
    if time.time() - t > 3:
        return f'an answer took {time.time() - t:.1f} s'
    trouble = at_ease()
    if trouble:
        return trouble
    call('resume_all')
    return None if wait(lambda: all(x['status'] == 'completed' for x in shown()), 60) else f'{left} left, {[(x["name"], x["status"], x.get("error")) for x in shown()]}'[:300]
