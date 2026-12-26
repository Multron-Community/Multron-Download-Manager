import { CLOSED, DIALOGS, VIEWS } from './views.mjs';

const CODES = { ' ': ['Space', 32], Enter: ['Enter', 13], Escape: ['Escape', 27], Tab: ['Tab', 9], Delete: ['Delete', 46], ArrowUp: ['ArrowUp', 38], ArrowDown: ['ArrowDown', 40], Home: ['Home', 36], End: ['End', 35], ',': ['Comma', 188] };
const STAY = ['update screen', 'update failed'];
const HELD = { Alt: 1, Ctrl: 2, Shift: 8 };
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

function describe(key) {
  if (CODES[key]) return CODES[key];
  if (/^F\d+$/.test(key)) return [key, 111 + Number(key.slice(1))];
  if (/^\d$/.test(key)) return [`Digit${key}`, 48 + Number(key)];
  return [`Key${key.toUpperCase()}`, key.toUpperCase().charCodeAt(0)];
}

export async function shortcutChecks({ s, step, evaluate, report, everything }) {
  const press = async (keys, wait = 90) => {
    const names = keys.split('+');
    const last = names.pop();
    const key = last === 'Space' ? ' ' : last;
    const modifiers = names.reduce((sum, n) => sum + HELD[n], 0);
    const [code, windowsVirtualKeyCode] = describe(key);
    const text = modifiers & 3 || key.length > 1 ? (key === 'Enter' ? '\r' : undefined) : key;
    const it = { key: modifiers & 8 && key.length === 1 ? key.toUpperCase() : key, code, windowsVirtualKeyCode, modifiers };
    await s('Input.dispatchKeyEvent', { type: text ? 'keyDown' : 'rawKeyDown', ...it, ...(text ? { text } : {}) });
    await s('Input.dispatchKeyEvent', { type: 'keyUp', ...it });
    await sleep(wait);
  };
  const now = (expression) => evaluate(`(() => { const app = window.__multronApp; const at = document.activeElement; return ${expression}; })()`);
  const want = async (name, expression, wanted) => {
    let got = await now(expression);
    for (let i = 0; i < 150 && String(got) !== String(wanted); i++) {
      await sleep(100);
      got = await now(expression);
    }
    if (String(got) !== String(wanted)) report(name, `${expression.slice(0, 90)} is ${got}, not ${wanted}`);
  };
  const clean = `${CLOSED}; app.view = 'downloads'; app.openSection('downloads'); app.search = ''; document.activeElement?.blur()`;
  const wait = () => sleep(120);

  await step('shortcuts: go to', clean);
  for (const [keys, view] of [['Ctrl+3', 'search'], ['Ctrl+4', 'rss'], ['Ctrl+5', 'stats'], ['Ctrl+L', 'grabber'], ['Ctrl+H', 'history'], ['Ctrl+,', 'settings'], ['Ctrl+1', 'downloads']]) {
    await press(keys);
    await want(`shortcut ${keys}`, `app.view`, view);
  }
  await press('Ctrl+2');
  await want('shortcut Ctrl+2', `app.view + ' ' + app.section`, 'downloads torrents');
  await press('Ctrl+F');
  await want('shortcut Ctrl+F in Torrents', `app.section + ' ' + at.id`, 'torrents global-search');
  await press('F1', 250);
  await want('shortcut F1', `app.view + ' ' + app.settingsSection + ' ' + document.querySelectorAll('[data-shortcut]').length`, 'settings shortcuts 30');
  await press('Ctrl+F');
  await want('shortcut Ctrl+F in Settings', `app.view + ' ' + at.hasAttribute('data-search')`, 'settings true');

  await step('shortcuts: change keys', `document.querySelector('[data-shortcut=new]').click()`);
  await press('Ctrl+B');
  await want('new keys', `document.querySelector('[data-shortcut=new]').textContent.replace(/\\s+/g, '').replace('⌘', 'Ctrl')`, 'CtrlB');
  await step('shortcuts: taken keys', `document.querySelector('[data-shortcut=new]').click()`);
  await press('Ctrl+F');
  await want('taken keys', `document.querySelector('[data-shortcut=new]').textContent.replace(/\\s+/g, '').replace('⌘', 'Ctrl') + ' ' + !!document.querySelector('[data-shortcut-clear=search]') + ' ' + !!document.querySelector('[data-shortcut-reset=search]')`, 'CtrlF false true');
  await step('shortcuts: keys that cannot be used', `document.querySelector('[data-shortcut=new]').click()`);
  await press('Ctrl+V');
  await want('unusable keys', `document.querySelector('[data-shortcut=new]').textContent.replace(/\\s+/g, '').replace('⌘', 'Ctrl') + ' ' + document.querySelectorAll('.settings-row [role=status]').length`, 'CtrlF 1');
  await step('shortcuts: cancelled', `document.querySelector('[data-shortcut=quit]').click()`);
  await press('Escape');
  await want('cancelled keys', `!!document.querySelector('[data-shortcut-clear=quit]')`, false);
  await step('shortcuts: all original', `document.querySelector('[data-shortcut-reset-all]').click()`);
  await want('original keys', `document.querySelector('[data-shortcut=new]').textContent.replace(/\\s+/g, '').replace('⌘', 'Ctrl') + ' ' + document.querySelectorAll('[data-shortcut-reset]').length`, 'CtrlN 0');

  await step('shortcuts: list', clean);
  await press('ArrowDown');
  await press('ArrowDown');
  await want('arrow keys', `app.visibleOrder.indexOf(app.selectedId)`, 1);
  await press('Shift+ArrowDown');
  await want('Shift and arrow', `app.checked.length`, 2);
  await press('Escape');
  await want('Escape in the list', `app.checked.length`, 0);
  await press('End');
  await want('End', `app.visibleOrder.at(-1) === app.selectedId`, true);
  await press('Ctrl+A');
  await want('Ctrl+A', `app.checked.length === app.filtered.length`, true);
  await step('shortcuts: selection', `app.clearChecks(); app.selectedId = 'd3'; window.__smokeLast = null`);
  await press('Space');
  await want('Space', `/^(pause|resume)_download$/.test(window.__smokeLast?.cmd) && window.__smokeLast.args.id`, 'd3');
  await press('F2');
  await want('F2', `app.renaming?.id + ' ' + at.tagName`, 'd3 INPUT');
  await press('Ctrl+2');
  await want('no shortcuts behind a dialog', `app.section`, 'downloads');
  await press('Escape');
  await press('Delete', 180);
  await want('Delete', `app.removeTargets.length + ' ' + at.hasAttribute('data-default')`, '1 true');
  await press('Enter', 180);
  await want('Enter on Cancel', `app.removeTargets.length + ' ' + (window.__smokeLast?.cmd ?? '')`.replace(`(window.__smokeLast?.cmd ?? '')`, `/remove/.test(window.__smokeLast?.cmd ?? '')`), '0 false');
  await step('shortcuts: typing', `document.getElementById('global-search').focus()`);
  await press('Delete');
  await press('a');
  await press('Space');
  await want('typing', `app.removeTargets.length + ' ' + JSON.stringify(app.search)`, '0 "a "');
  await step('shortcuts: own keys', `${clean}; app.settings = { ...app.settings, shortcutKeys: { new: 'Ctrl+B' } }`);
  await press('Ctrl+N');
  await want('the old keys', `app.addOpen`, false);
  await press('Ctrl+B', 200);
  await want('own keys', `app.addOpen + ' ' + at.id`, 'true url');
  await press('Escape');
  await step('shortcuts: off', `app.settings = { ...app.settings, shortcutKeys: {}, shortcutsEnabled: false }`);
  await press('Ctrl+3');
  await want('shortcuts off', `app.view`, 'downloads');
  await step('shortcuts: on', `app.settings = { ...app.settings, shortcutsEnabled: true }`);
  await press('Ctrl+K');
  await want('Ctrl+K', `app.paletteOpen + ' ' + document.querySelectorAll('kbd').length`.replace(`document.querySelectorAll('kbd').length`, `(document.querySelectorAll('kbd').length > 8)`), 'true true');
  await press('Ctrl+K');
  await want('Ctrl+K again', `app.paletteOpen`, false);

  if (!everything) return;
  const forms = async (name) => {
    const wrong = await now(`[...document.querySelectorAll('form')].map((f) => [...f.elements].find((e) => e.type === 'submit')).filter((b) => b && b.matches('button') && !b.matches('.btn-primary, .btn-accent, [data-default]')).map((b) => b.textContent.trim()).join(', ')`);
    if (wrong) report('enter in a form', `${name}: Enter presses "${wrong}"`);
  };
  for (const [name, code] of VIEWS) {
    await step(`forms: ${name}`, `${CLOSED}; ${code}`);
    await forms(name);
  }
  for (const [name, code] of DIALOGS) {
    await step(`focus: ${name}`, `${CLOSED}; await new Promise((r) => setTimeout(r, 60)); ${code}`);
    await wait();
    await forms(name);
    const inside = `(() => { const covers = [...document.querySelectorAll('.fixed.inset-0:not(.pointer-events-none)')]; return !covers.length || covers.some((c) => c.contains(at)); })()`;
    if (!(await now(inside))) report('focus', `${name}: the keyboard stays behind the dialog, on ${await now(`at.tagName + ' ' + at.className.toString().slice(0, 60)`)}`);
    for (let i = 0; i < 3; i++) await press(i === 2 ? 'Shift+Tab' : 'Tab', 15);
    if (!(await now(inside))) report('focus', `${name}: Tab leaves the dialog`);
    const covers = `document.querySelectorAll('.fixed.inset-0:not(.pointer-events-none)').length`;
    const open = await now(covers);
    if (open && !STAY.includes(name)) {
      await press('Escape', 220);
      if ((await now(covers)) !== open - 1) report('escape', `${name}: ${await now(covers)} of ${open} dialogs are left`);
    }
  }
  await step('two dialogs', `${CLOSED}; await new Promise((r) => setTimeout(r, 60)); app.addOpen = true; await new Promise((r) => setTimeout(r, 120)); app.removeTargets = [app.downloads[1]]`);
  await wait();
  await press('Escape', 220);
  await want('Escape with two dialogs', `app.removeTargets.length + ' ' + app.addOpen + ' ' + at.id`, '0 true url');
  await press('Escape', 220);
  await want('Escape again', `app.addOpen`, false);
  await step('focus: agreement', `${CLOSED}; app.cloudEulaFor = 'launch'`);
  await wait();
  await want('the agreement is not accepted by Enter', `at.classList.contains('btn-accent')`, false);
  await step('shortcuts: end', clean);
}
