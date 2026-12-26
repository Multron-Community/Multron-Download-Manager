export async function updatePageChecks({ step, evaluate, report }) {
  const updateAnswer = (app) => `window.__smokeAnswers = { ...window.__smokeAnswers, check_updates: ${JSON.stringify({ app: { current: '0.0.0', latest: null, hasUpdate: false, url: 'https://example.com', notes: null, publishedAt: null, error: null, ...app }, appManagedBy: null, components: [], checkedAt: Date.now() })} }; document.querySelector('[data-check-updates]').click()`;
  const updatePage = () => evaluate(`JSON.stringify({ tone: document.querySelector('[data-update-panel]')?.dataset.updatePanel, kind: document.querySelector('[data-update-kind]')?.dataset.updateKind ?? '', held: document.querySelector('[data-held-update]')?.dataset.heldUpdate ?? '', now: !!document.querySelector('[data-update-now]'), picked: document.querySelector('[data-choices=update-kinds] [aria-checked=true]')?.dataset.choice, choices: document.querySelectorAll('[data-choices=update-kinds] [role=radio]').length, notes: document.querySelectorAll('[data-notes-list] > *').length })`).then(JSON.parse);
  await step('updates page', `app.settingsSection = 'about'`);
  const first = await updatePage();
  if (first.picked !== 'all' || first.choices !== 3) report('updates page', `${first.choices} choices, "${first.picked}" is selected`);
  await step('updates: big version found', updateAnswer({ latest: '9.9.9', hasUpdate: true, kind: 'big', notes: '## News\n- **One** [link](https://example.com)\n- Two', publishedAt: '2026-12-20T10:00:00Z', asset: { name: 'a.exe', size: 12000000 } }));
  await step('updates: what is new', `document.querySelector('[data-update-notes]')?.click()`);
  const found = await updatePage();
  if (found.tone !== 'warn' || found.kind !== 'big' || !found.now || found.notes !== 3) report('updates: big version found', JSON.stringify(found));
  const loading = () => evaluate(`JSON.stringify({ now: document.querySelector('[data-update-now]')?.disabled, check: document.querySelector('[data-check-updates]').disabled, spins: !!document.querySelector('[data-update-panel] .animate-spin'), tone: document.querySelector('[data-update-panel]').dataset.updatePanel, skip: !!document.querySelector('[data-skip-update]'), bar: document.querySelector('[data-update-loading]')?.textContent.trim() ?? '', offers: document.querySelectorAll('[data-update-offer]').length })`).then(JSON.parse);
  const loads = (l) => l.now === true && l.check && !l.spins && l.tone === 'warn' && !l.skip && l.bar.includes('9.9.9') && l.bar.includes('25%') && !l.offers;
  await step('updates: downloading by itself', `app.appUpdate = { latest: '9.9.9', hasUpdate: true }; app.appUpdateProgress = { tool: 'Multron Download Manager 9.9.9', downloaded: 3000000, total: 12000000, speed: 1000000, done: false }`);
  if (!loads(await loading())) report('updates: downloading by itself', JSON.stringify(await loading()));
  await step('updates: looking while downloading', `const report = window.__smokeAnswers.check_updates; const running = app.appUpdateProgress; app.appUpdateProgress = null; await new Promise((r) => setTimeout(r, 60)); window.__smokeAnswers.check_updates = new Promise((r) => (window.__smokeFound = () => r(report))); document.querySelector('[data-check-updates]').click(); app.appUpdateProgress = running`);
  if (!loads(await loading())) report('updates: looking while downloading', JSON.stringify(await loading()));
  await step('updates: downloaded', `window.__smokeFound(); app.appUpdateProgress = { ...app.appUpdateProgress, done: true }`);
  const got = await loading();
  if (got.now !== false || got.check || got.bar || !got.skip || got.offers !== 1) report('updates: downloaded', JSON.stringify(got));
  await evaluate(`window.__multronApp.appUpdate = null; window.__multronApp.appUpdateProgress = null`);
  await step('updates: small only', `document.querySelector('[data-choices=update-kinds] [data-choice=small]').click()`);
  if ((await updatePage()).picked !== 'small') report('updates: small only', 'the choice was not taken');
  for (const [why, kind] of [['kind', 'big'], ['kind', 'small'], ['skipped', 'big'], ['new', 'small']]) {
    await step(`updates: held back (${why}, ${kind})`, updateAnswer({ latest: '0.0.0', held: { version: '9.9.9', kind, why, until: Date.now() + 86400000, url: 'https://example.com' } }));
    const page = await updatePage();
    if (page.held !== why || page.now || page.tone !== 'ok') report(`updates: held back (${why}, ${kind})`, JSON.stringify(page));
  }
  await step('updates: check failed', updateAnswer({ error: 'error sending request' }));
  if ((await updatePage()).tone !== 'bad') report('updates: check failed', 'the failed check looks fine');
  await step('updates: no automatic check', `document.querySelector('[data-auto-check]').click()`);
  if (!(await evaluate(`document.querySelector('[data-auto-install]').disabled`))) report('updates: no automatic check', 'automatic installing can still be changed');
  await step('updates: all again', `document.querySelector('[data-auto-check]').click(); document.querySelector('[data-choices=update-kinds] [data-choice=all]').click()`);
}
