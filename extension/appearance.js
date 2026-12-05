(() => {
  const PRESETS = {
    blue: '#2f8cf0',
    cyan: '#4fc3d1',
    green: '#2eb85c',
    orange: '#ff8c1a',
    purple: '#8e5ce6',
    red: '#e53935',
    pink: '#e84a9b',
    teal: '#14b8a6',
    gray: '#808080'
  };
  const DEFAULTS = {
    themeMode: 'multron',
    accentMode: 'multron',
    accentCustom: '#2f8cf0',
    overlayStyle: 'glass',
    desktopAppearance: null
  };
  const HEX = /^#[0-9a-f]{6}$/i;
  const WHITE = [255, 255, 255];
  const BLACK = [0, 0, 0];

  const rgb = (h) => [1, 3, 5].map((i) => parseInt(h.slice(i, i + 2), 16));
  const hex = (c) => '#' + c.map((v) => Math.round(Math.max(0, Math.min(255, v))).toString(16).padStart(2, '0')).join('');
  const mix = (a, b, t) => a.map((v, i) => v + (b[i] - v) * t);
  const luminance = (c) => {
    const [r, g, b] = c.map((v) => {
      const s = v / 255;
      return s <= 0.03928 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4;
    });
    return 0.2126 * r + 0.7152 * g + 0.0722 * b;
  };
  const contrast = (a, b) => {
    const x = luminance(a);
    const y = luminance(b);
    return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05);
  };
  const lightQuery = () => globalThis.matchMedia?.('(prefers-color-scheme: light)') ?? null;
  const systemTheme = () => (lightQuery()?.matches ? 'light' : 'dark');

  function resolve(settings) {
    const s = { ...DEFAULTS, ...settings };
    const desktop = s.desktopAppearance && typeof s.desktopAppearance === 'object' ? s.desktopAppearance : null;
    let theme = s.themeMode;
    if (theme === 'multron') theme = desktop?.theme;
    if (theme !== 'dark' && theme !== 'light') theme = systemTheme();
    let accent = s.accentMode === 'custom' ? s.accentCustom : s.accentMode === 'multron' ? desktop?.accent : PRESETS[s.accentMode];
    if (!HEX.test(accent || '')) accent = PRESETS.blue;
    const surface = theme === 'dark' ? [20, 26, 35] : WHITE;
    let main = rgb(accent);
    for (let i = 0; i < 12 && contrast(main, surface) < 3; i++) main = mix(main, theme === 'dark' ? WHITE : BLACK, 0.12);
    const strong = mix(main, BLACK, theme === 'dark' ? 0.15 : 0.25);
    const onAccent = contrast(WHITE, strong) >= contrast([11, 15, 20], strong) ? '#ffffff' : '#0b0f14';
    return { theme, accent: hex(main), accentStrong: hex(strong), onAccent, glass: s.overlayStyle !== 'solid' };
  }

  function watch(onChange) {
    let current = { ...DEFAULTS };
    const run = () => onChange(resolve(current));
    chrome.storage.local
      .get(DEFAULTS)
      .then((values) => {
        current = { ...DEFAULTS, ...values };
        run();
      })
      .catch(run);
    chrome.storage.onChanged.addListener((changes, area) => {
      if (area !== 'local') return;
      let changed = false;
      for (const key of Object.keys(DEFAULTS)) {
        if (changes[key]) {
          current[key] = changes[key].newValue ?? DEFAULTS[key];
          changed = true;
        }
      }
      if (changed) run();
    });
    lightQuery()?.addEventListener?.('change', run);
  }

  // languages written right to left; the popup and the player window are mirrored for them
  const RTL = ['fa', 'ar', 'he', 'ur', 'ps', 'ckb', 'yi'];
  function watchDirection(apply) {
    // uiLang is the app's language (such as 'fa@1.1.0'); without the app, the browser's language decides
    const run = (uiLang) => apply(RTL.includes(String(uiLang || chrome.i18n?.getUILanguage?.() || '').split('@')[0].toLowerCase().split(/[-_]/)[0]));
    chrome.storage.local.get({ uiLang: '' }).then(({ uiLang }) => run(uiLang)).catch(() => run(''));
    chrome.storage.onChanged.addListener((changes, area) => {
      if (area === 'local' && changes.uiLang) run(changes.uiLang.newValue);
    });
  }

  globalThis.MultronAppearance = { PRESETS, DEFAULTS, HEX, resolve, watch, watchDirection };
})();
