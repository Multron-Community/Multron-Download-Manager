import json, os, shutil, stat, subprocess, time, urllib.error, urllib.request
import app
from app import CONF, M, pids, settings, wait
GIVEN = '/srv/driver'
PORT = 4455
INVOKE = '''
const done = arguments[arguments.length - 1];
const ask = ([name, args]) => window.__TAURI_INTERNALS__.invoke(name, args).then((ok) => ({ ok }), (bad) => ({ bad: String(bad && bad.message || bad) }));
Promise.all(arguments[0].map(ask)).then(done);
'''
driver = None
session = None

class Refused(Exception):
    pass

def tool():
    if not os.path.isdir(GIVEN):
        return shutil.which('WebKitWebDriver'), {}
    os.makedirs('/tmp/driver-libs', exist_ok=True)
    for f in os.listdir(GIVEN):
        if f.startswith('libicu'):
            shutil.copy(f'{GIVEN}/{f}', '/tmp/driver-libs')
    return f'{GIVEN}/WebKitWebDriver', {'LD_LIBRARY_PATH': '/tmp/driver-libs'}

def ask(path, body=None, method=None, s=130):
    data = None if body is None else json.dumps(body).encode()
    r = urllib.request.Request(f'http://127.0.0.1:{PORT}{path}', data, {'Content-Type': 'application/json'}, method=method)
    try:
        return json.load(urllib.request.urlopen(r, timeout=s))['value']
    except urllib.error.HTTPError as e:
        raise RuntimeError(f'the window does not answer: {e.read()[:200]}')

def launch(env=None):
    global driver, session
    if driver:
        driver.kill()
        driver.wait()
    f = CONF + '/settings.json'
    if os.path.exists(f):
        settings()
    lines = ''.join(f"export {k}='{v}'\n" for k, v in (env or {}).items())
    with open('/tmp/run-app.sh', 'w') as w:
        w.write(f'#!/bin/sh\nunset LD_LIBRARY_PATH\nexport TAURI_WEBVIEW_AUTOMATION=true TAURI_AUTOMATION=true\n{lines}exec {M} >> /tmp/app.log 2>&1\n')
    os.chmod('/tmp/run-app.sh', os.stat('/tmp/run-app.sh').st_mode | stat.S_IXUSR)
    program, libs = tool()
    if not program:
        raise SystemExit('WebKitWebDriver is missing')
    driver = subprocess.Popen([program, f'--port={PORT}'], env={**os.environ, **libs}, stdout=open('/tmp/driver.log', 'ab'), stderr=subprocess.STDOUT)
    wait(lambda: ask('/status', s=2) is not None, 10, 0.05)
    made = ask('/session', {'capabilities': {'alwaysMatch': {'webkitgtk:browserOptions': {'binary': '/tmp/run-app.sh', 'args': []}}}})
    session = made['sessionId']
    ask(f'/session/{session}/timeouts', {'script': 120000})
    wait(lambda: run('return !!window.__TAURI_INTERNALS__'), 20)
    return app.up()

def run(script, *args):
    return ask(f'/session/{session}/execute/sync', {'script': script, 'args': list(args)})

def inside(part, script):
    at = f'/session/{session}/window'
    here = ask(at)
    try:
        for handle in ask(at + '/handles'):
            ask(at, {'handle': handle})
            if run('return location.hash').startswith(part):
                return run(script)
    finally:
        ask(at, {'handle': here})

STAY = '''
for (const o of document.querySelectorAll('option')) if (['quit', 'shutdown', 'sleep'].includes(o.value)) o.disabled = true;
if (window.__stays) return;
window.__stays = true;
const ask = window.fetch;
const done = () => new Response('null', { headers: { 'Tauri-Response': 'ok', 'Content-Type': 'application/json' } });
window.fetch = (to, ...more) => (/[/]quit_app$/.test(String(to)) ? Promise.resolve(done()) : ask(to, ...more));
'''

def stay():
    run(STAY)

def together(*calls):
    return ask(f'/session/{session}/execute/async', {'script': INVOKE, 'args': [[[n, a] for n, a in calls]]})

def call(command, /, **args):
    answer = together((command, args))[0]
    if 'bad' in answer:
        raise Refused(answer['bad'])
    return answer.get('ok')

def refused(command, /, **args):
    answer = together((command, args))[0]
    return answer.get('bad')

def shown():
    return [{**v, **v.pop('record', {})} for v in call('get_downloads')]

def one(name):
    return next((d for d in shown() if d['name'] == name), None)

def by_id(i):
    return next((d for d in shown() if d['id'] == i), None)

def on_disk(ids=None):
    ids = ids or [d['id'] for d in shown()]
    def there():
        listed = open(f'{app.DATA}/downloads.json', encoding='utf-8').read()
        return all(i in listed for i in ids)
    return wait(there, 10, 0.02)

def request(url, **more):
    return call('add_download', request={'url': url, **more})

def press(words):
    return run('const b = [...document.querySelectorAll("button, [role=menuitem], a")].find((x) => x.offsetParent && x.textContent.trim() === arguments[0]); if (b) b.click(); return !!b;', words)

def running():
    return len(pids()) == 1
