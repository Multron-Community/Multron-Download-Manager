export async function browserStateChecks({ step, evaluate, report }) {
  const states = () =>
    evaluate(`JSON.stringify([...document.querySelectorAll('[data-extension]')].map((e) => {
      const mark = e.querySelector('svg');
      return { state: e.dataset.extension, color: getComputedStyle(mark).color, edge: getComputedStyle(e).borderColor, button: e.querySelector('button').innerText.trim(), says: e.innerText };
    }))`).then(JSON.parse);
  await step('browsers: states', `app.view = 'settings'; app.settingsSection = 'browser'`);
  const shown = await states();
  const names = shown.map((s) => s.state).join();
  if (names !== 'ok,attention,missing,unknown') report('browsers: states', `shows ${names || 'nothing'}`);
  const plain = await evaluate(`getComputedStyle(document.querySelector('.app-shell')).color`);
  for (const kind of ['color', 'edge']) {
    const used = shown.map((s) => s[kind]);
    if (new Set(used).size !== used.length || used.includes(plain)) report('browsers: states', `two states share a ${kind}, or one has none: ${used.join(' ')}`);
  }
  if (new Set(shown.map((s) => s.button)).size !== 2 || shown.filter((s) => s.button === shown[0]?.button).length !== 1) report('browsers: states', 'only a connected browser may offer to install the extension again');
}
