import { responses, stub } from './sample-app.mjs';

export async function loadingScreen({ s, evaluate, report, url, data }) {
  for (const [scene, motion, hold, update] of [['light', 'on', 0], ['dark', 'on', 0], ['dark', 'on', 6500], ['light', 'off', 0], ['dark', 'off', 0], ['dark', 'on', 0, 'update'], ['dark', 'on', 6500, 'update']]) {
    const whole = { ...data, settings: { ...data.settings, motion }, responses: update ? { ...responses, mandatory_update_status: { version: '9.9.9', phase: 'downloading', error: null } } : responses };
    const look = JSON.stringify(JSON.stringify({ theme: scene, motion }));
    const watch = `new MutationObserver(() => {
      const splash = document.getElementById('splash');
      if (!splash?.querySelector('li')) return;
      const moving = () => splash.getAnimations({ subtree: true }).filter((a) => a.playState === 'running' && a.animationName).length;
      const scene = () => ['.grave', '.moon', '.lead', '.crew', '.wave', '.sun', '.range', '.man'].map((n) => splash.querySelectorAll(n).length).join();
      if (performance.now() < 4500 && splash.querySelector('.spot')) window.__smokeEarly = true;
      if (splash.classList.contains('gone')) window.__smokeLeft ??= { at: performance.now(), scene: scene(), moving: moving(), lines: ['interface', 'list', 'window'].map((n) => splash.querySelector('[data-step=' + n + ']').className).join(), updates: splash.querySelector('[data-step=updates]').className };
    }).observe(document, { childList: true, subtree: true, attributes: true });`;
    const slow = hold ? `{ const real = window.__TAURI_INTERNALS__.invoke; window.__TAURI_INTERNALS__.invoke = async (cmd, args) => { if (cmd === 'get_bootstrap') await new Promise((r) => setTimeout(r, ${hold})); return real(cmd, args); }; }` : '';
    const { identifier } = await s('Page.addScriptToEvaluateOnNewDocument', { source: `localStorage.setItem('mdm-splash', ${look});${watch}(${stub})(${JSON.stringify(whole)});${slow}` });
    await s('Page.navigate', { url });
    const picture = motion === 'off' || update ? '0,0,0,0,0,0,0,0' : scene === 'light' ? '0,0,0,0,6,1,2,1' : hold ? '24,1,1,4,0,0,0,0' : '24,1,0,0,0,0,0,0';
    const seen = await evaluate(`(async () => {
      for (let t = 0; t < 600 && !window.__multronApp?.ready; t++) await new Promise((r) => setTimeout(r, 50));
      for (let t = 0; t < 40 && document.getElementById('splash'); t++) await new Promise((r) => setTimeout(r, 50));
      if (document.getElementById('splash')) return 'it stays although the app is ready';
      const left = window.__smokeLeft;
      if (window.__smokeEarly) return 'the dancers come before 5 seconds';
      const late = ${!hold && scene === 'dark' && motion === 'on' && !update} && left?.at >= 5000;
      if (left?.scene !== '${picture}' && !(late && left.scene === '24,1,1,4,0,0,0,0')) return 'the picture is wrong: ' + left?.scene;
      if (left?.lines !== 'done,done,done') return 'a line is not ticked: ' + left?.lines;
      if (left.updates !== 'now') return 'the update check is not shown';
      if (${motion === 'on' && !update} ? left.moving < ${hold ? 40 : 4} : left.moving > 0) return left.moving + ' parts move with animations ${motion}';
      if (${!update}) return 'ok';
      const at = () => document.querySelector('[data-update-scene] .scene');
      const played = (part) => Math.max(0, ...[...at().querySelectorAll(part)].flatMap((el) => el.getAnimations()).map((a) => a.currentTime));
      if (at()?.querySelectorAll('.grave').length !== 24) return 'the picture did not move to the update screen';
      const dancing = at().querySelectorAll('.spot').length;
      if (dancing !== ${hold ? 5 : 0}) return dancing + ' dancers right after the change to the update screen';
      if (${hold > 0} && (played('.moon ~ *, .stars') < 5500 || Math.abs(played('.stars') - 5000 - played('.lead')) > 600)) return 'the picture started again: ' + [played('.stars'), played('.lead')];
      for (let t = 0; t < 130 && !at().querySelector('.spot'); t++) await new Promise((r) => setTimeout(r, 50));
      return at().querySelectorAll('.spot').length === 5 ? 'ok' : 'the dancers do not come on the update screen';
    })()`, 60000);
    if (seen !== 'ok') report(`loading screen (${scene}, animations ${motion}, ${hold ? 'slow' : 'quick'} start${update ? ', update' : ''})`, String(seen));
    await s('Page.removeScriptToEvaluateOnNewDocument', { identifier });
  }
}
