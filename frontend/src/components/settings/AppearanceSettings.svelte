<script lang="ts">
  import { open as openDialog } from '@tauri-apps/plugin-dialog';
  import { app } from '../../lib/store.svelte';
  import { api, errorText } from '../../lib/api';
  import { t } from '../../lib/i18n.svelte';
  import type { Settings } from '../../types';
  import Icon from '../Icon.svelte';
  import { ACCENTS, MATERIALS, isStill, resolveTheme } from '../../lib/theme';
  import { BUILTIN_BACKGROUNDS, builtinBackground } from '../../lib/backgrounds';
  import { page, remember } from '../../lib/settings-page.svelte';
  import { toggle, row, chip, group } from './parts.svelte';

  const draft = $derived(page.draft!);
  const own = remember('appearance', () => ({
    bgPreview: null as string | null
  }));

  let lightTheme = $derived(draft ? resolveTheme(draft.theme) === 'light' : false);

  let bgPreviewFor = '';

  async function chooseBackground() {
    if (!draft) return;
    const res = await openDialog({ multiple: false, filters: [{ name: t('Images'), extensions: ['png', 'jpg', 'jpeg', 'webp', 'gif', 'bmp', 'avif'] }] });
    if (typeof res !== 'string') return;
    try {
      draft.backgroundImage = await api.backgroundStore(res);
    } catch (e) {
      app.toast('error', errorText(e));
    }
  }

  const EFFECTS: [string, string, string][] = [
    ['aurora', 'Moving background light', 'A soft light in the accent color slowly moves behind the window and gets livelier while something downloads.'],
    ['spotlight', 'Light that follows the mouse', 'A gentle glow in the background follows the mouse pointer.'],
    ['cards', 'Download card motion', 'Downloads slide in, lift on hover, flash green when they finish and shake when they fail.'],
    ['state', 'Moving state colors', 'The state colors on downloads breathe and a light sweeps across them. Works with Color downloads by their state.'],
    ['progress', 'Shine on progress bars', 'A light runs along the progress bar while a download is running.'],
    ['fill', 'Filling progress on cards', 'The card of a running download slowly fills with the accent color as it progresses, with a softly flowing surface.'],
    ['live', 'Live indicators', 'The pulsing dot next to Active, the glowing speed badge, the ring and bobbing icon on active downloads and numbers that pop when they change.'],
    ['accents', 'Breathing accents', 'The selected row breathes, a shine passes over New Task and titles slowly shimmer.'],
    ['transitions', 'Opening animations', 'Dialogs, menus, notices, pages and the details pane open with a short animation.']
  ];

  function allEffects(on: boolean) {
    if (!draft) return;
    draft.motion = on ? 'on' : 'off';
    draft.effectsOff = on ? [] : EFFECTS.map(([id]) => id);
    draft.hoverGlow = on;
    draft.clickRipple = on;
    draft.glassEffect = on;
    draft.stateGlow = on;
  }

  function setEffect(id: string, on: boolean) {
    if (!draft) return;
    const rest = (draft.effectsOff ?? []).filter((x) => x !== id);
    draft.effectsOff = on ? rest : [...rest, id];
  }

  const chosenBuiltin = $derived(builtinBackground(draft.backgroundImage));

  $effect(() => {
    const path = draft?.backgroundImage ?? '';
    if (path === bgPreviewFor) return;
    bgPreviewFor = path;
    if (!path) {
      own.bgPreview = null;
      return;
    }
    const builtin = builtinBackground(path);
    if (builtin) {
      own.bgPreview = builtin.thumb;
      return;
    }
    api.backgroundData(path).then((u) => {
      if (bgPreviewFor === path) own.bgPreview = u;
    }).catch(() => (own.bgPreview = null));
  });
</script>

{@render row(t('Theme'))}
<div class="flex gap-2 mt-1 flex-wrap">
  {#each [{ id: 'system', label: 'Match the system theme', icon: 'app' }, { id: 'dark', label: 'Dark', icon: 'moon' }, { id: 'light', label: 'Light', icon: 'sun' }] as opt}
    <button
      type="button"
      class="h-[34px] px-3 rounded-[8px] border text-[12.5px] flex items-center gap-2 cursor-pointer transition-colors {draft.theme === opt.id ? 'border-accent/60 bg-raised text-white' : 'border-line text-muted hover:bg-hover hover:text-white'}"
      onclick={() => (draft!.theme = opt.id as Settings['theme'])}
    >
      <Icon name={opt.icon} size={14} />{t(opt.label)}
    </button>
  {/each}
</div>
<p class="text-[11px] text-muted mt-1.5 leading-snug">
  {t('“Match the system theme” is dark when Windows, macOS or Linux uses dark mode and light otherwise, and changes along with the system. The sun/moon button at the top switches manually.')}
</p>

{@render group('Brightness')}
<p class="text-[11px] text-muted leading-snug mb-1.5">{t('Makes the backgrounds of each theme darker or lighter, for example when the light theme is too bright for your screen. Text keeps its contrast. 0 is the default.')}</p>
{#each [{ key: 'lightBrightness', label: 'Light', icon: 'sun' }, { key: 'darkBrightness', label: 'Dark', icon: 'moon' }] as b (b.key)}
  {@const value = draft[b.key as 'lightBrightness' | 'darkBrightness'] ?? 0}
  <div class="flex items-center gap-3 py-1.5">
    <span class="w-[90px] flex items-center gap-2 text-[12.5px]"><Icon name={b.icon} size={13} />{t(b.label)}</span>
    <input type="range" min="-30" max="30" step="1" class="w-[260px] accent-[var(--color-accent-strong)]" value={value} oninput={(e) => (draft![b.key as 'lightBrightness' | 'darkBrightness'] = Number(e.currentTarget.value))} aria-label={t(b.label)} />
    <span class="w-[40px] text-[12px] tabular-nums {value === 0 ? 'text-muted' : 'text-white'}">{value > 0 ? '+' : ''}{value}</span>
    <button type="button" class="btn !h-[26px] !text-[11.5px]" disabled={value === 0} onclick={() => (draft![b.key as 'lightBrightness' | 'darkBrightness'] = 0)}>{t('Reset')}</button>
  </div>
{/each}

{@render group(t('Color'))}
<div class="flex gap-2 flex-wrap mt-1">
  {#each ACCENTS as a}
    <button
      type="button"
      title={t(a.name)}
      class="h-[34px] ps-2 pe-3 rounded-[8px] border text-[12px] flex items-center gap-2 cursor-pointer transition-colors {draft.accentColor === a.id ? 'border-accent/70 bg-raised text-white' : 'border-line text-muted hover:bg-hover hover:text-white'}"
      onclick={() => (draft!.accentColor = a.id)}
    >
      <span class="w-[16px] h-[16px] rounded-full flex items-center justify-center" style="background: {a.color}">
        {#if draft.accentColor === a.id}<Icon name="check" size={10} stroke={3} class="text-white" />{/if}
      </span>
      {t(a.name)}
    </button>
  {/each}
  <label
    title={t('Custom color')}
    class="h-[34px] ps-2 pe-3 rounded-[8px] border text-[12px] flex items-center gap-2 cursor-pointer transition-colors {draft.accentColor === 'custom' ? 'border-accent/70 bg-raised text-white' : 'border-line text-muted hover:bg-hover hover:text-white'}"
  >
    <span class="relative w-[16px] h-[16px] rounded-full overflow-hidden flex items-center justify-center" style="background: {draft.accentCustom}">
      {#if draft.accentColor === 'custom'}<Icon name="check" size={10} stroke={3} class="text-white relative z-[1]" />{/if}
      <input type="color" class="absolute inset-0 opacity-0 cursor-pointer" value={draft.accentCustom} oninput={(e) => { draft!.accentCustom = e.currentTarget.value; draft!.accentColor = 'custom'; }} onclick={() => (draft!.accentColor = 'custom')} />
    </span>
    {t('Custom color')}
  </label>
</div>
<p class="text-[11px] text-muted mt-1.5">{t('Used for buttons, progress bars and the tint of transparent backgrounds.')}</p>
{@render row('Readable colors', 'Automatic lightens or darkens a very dark or very light color just enough that buttons, links and outlines stay visible on the background. Exact uses the color as it is.')}
<div class="flex flex-wrap gap-1.5 mt-2">
  {#each [['auto', 'Automatic'], ['exact', 'Exact color']] as [id, label] (id)}
    <button type="button" class="h-[30px] px-3 rounded-[8px] border text-[12px] cursor-pointer {(draft.accentContrast ?? 'auto') === id ? 'border-accent/60 bg-raised text-white' : 'border-line text-muted hover:bg-hover hover:text-white'}" onclick={() => (draft!.accentContrast = id as Settings['accentContrast'])}>{t(label)}</button>
  {/each}
</div>
{@render row('Button color', 'The color of all buttons, such as Scan for malware, VirusTotal, the round buttons and New Task. By default it follows the color above.')}
<div class="flex flex-wrap items-center gap-1.5 mt-2">
  <button type="button" class="h-[30px] px-3 rounded-[8px] border text-[12px] cursor-pointer {!draft.buttonColor ? 'border-accent/60 bg-raised text-white' : 'border-line text-muted hover:bg-hover hover:text-white'}" onclick={() => (draft!.buttonColor = '')}>{t('Same as the color')}</button>
  {#each ['#2f8cf0', '#14b8a6', '#8e5ce6', '#e84a9b', '#ff8c1a', '#2eb85c', '#ffffff', '#808080'] as c (c)}
    <button type="button" class="w-[26px] h-[26px] rounded-full cursor-pointer transition-transform hover:scale-110 {draft.buttonColor === c ? 'ring-2 ring-offset-2 ring-offset-bg ring-white/80' : ''}" style="background: {c}; box-shadow: inset 0 0 0 1px rgb(0 0 0 / 0.25)" title={c} aria-label={c} onclick={() => (draft!.buttonColor = c)}></button>
  {/each}
  <label class="h-[30px] px-3 rounded-[8px] border text-[12px] flex items-center gap-2 cursor-pointer {draft.buttonColor && !['#2f8cf0', '#14b8a6', '#8e5ce6', '#e84a9b', '#ff8c1a', '#2eb85c', '#ffffff', '#808080'].includes(draft.buttonColor) ? 'border-accent/60 bg-raised text-white' : 'border-line text-muted hover:bg-hover hover:text-white'}">
    <input type="color" class="w-[16px] h-[16px] p-0 border-0 bg-transparent cursor-pointer" value={draft.buttonColor || '#2f8cf0'} oninput={(e) => (draft!.buttonColor = e.currentTarget.value)} />{t('Custom color')}
  </label>
</div>
{@render row('Text on buttons', 'Automatic keeps the text readable on every button. Pick a color to use it on all buttons.')}
<div class="flex flex-wrap items-center gap-1.5 mt-2">
  {#each [['', 'Automatic'], ['#ffffff', 'White'], ['#0b0f14', 'Dark']] as [id, label] (id)}
    <button type="button" class="h-[30px] px-3 rounded-[8px] border text-[12px] cursor-pointer {(draft.accentText ?? '') === id ? 'border-accent/60 bg-raised text-white' : 'border-line text-muted hover:bg-hover hover:text-white'}" onclick={() => (draft!.accentText = id)}>{t(label)}</button>
  {/each}
  <label class="h-[30px] px-3 rounded-[8px] border text-[12px] flex items-center gap-2 cursor-pointer {draft.accentText && !['#ffffff', '#0b0f14'].includes(draft.accentText) ? 'border-accent/60 bg-raised text-white' : 'border-line text-muted hover:bg-hover hover:text-white'}">
    <input type="color" class="w-[16px] h-[16px] p-0 border-0 bg-transparent cursor-pointer" value={draft.accentText || '#ffffff'} oninput={(e) => (draft!.accentText = e.currentTarget.value)} />{t('Custom color')}
  </label>
</div>
<div class="flex flex-wrap items-center gap-2 mt-3 p-3 rounded-[10px] border border-line">
  <span class="text-[11px] text-dim me-1">{t('Preview')}</span>
  <button type="button" class="btn">{t('Browse')}</button>
  <button type="button" class="chip-btn chip-accent"><Icon name="scan" size={12} />{t('Scan for malware')}</button>
  <button type="button" class="chip-btn"><Icon name="virus" size={12} />VirusTotal</button>
  <button type="button" class="round-btn" aria-label={t('Open')}><Icon name="file" size={13} /></button>
  <button type="button" class="btn btn-accent">{t('Add feed')}</button>
  <button type="button" class="btn btn-primary">{t('New Task')}</button>
</div>

{@render group(t('Glass effect'))}
{@render toggle(t('Glass effect'), t('On by default. Cards, buttons and fields get a soft sheen and a light top edge, like Multron Win Cleaner.'), draft.glassEffect, (v) => (draft!.glassEffect = v))}
<div class="ps-[42px] {draft.glassEffect ? '' : 'opacity-45 pointer-events-none'}">
  {@render toggle(t('Glow under the mouse'), t('On by default. Buttons, cards and fields light up softly where the mouse is. Works together with the glass effect.'), draft.hoverGlow, (v) => (draft!.hoverGlow = v))}
</div>
{@render row('Animations', app.platform === 'windows' ? t('Moving effects such as the click ripple, the light on downloads and the soft moving background. Follow Windows turns them off when Windows is set to show fewer animations.') : t('Moving effects such as the click ripple, the light on downloads and the soft moving background. Follow the system turns them off when the system is set to show fewer animations.'))}
<div class="flex flex-wrap gap-1.5 mt-2 mb-2">
  {#each [['on', 'Always on'], ['system', app.platform === 'windows' ? t('Follow Windows') : t('Follow the system')], ['off', 'Off']] as [id, label] (id)}
    <button type="button" class="h-[30px] px-3 rounded-[8px] border text-[12px] cursor-pointer {draft.motion === id ? 'border-accent/60 bg-raised text-white' : 'border-line text-muted hover:bg-hover hover:text-white'}" onclick={() => (draft!.motion = id as Settings['motion'])}>{t(label)}</button>
  {/each}
</div>
<div class="flex items-center gap-2 mb-2 flex-wrap">
  <button type="button" class="btn !h-[28px]" onclick={() => allEffects(false)}><Icon name="x" size={12} />{t('Turn all effects off')}</button>
  <button type="button" class="btn !h-[28px]" onclick={() => allEffects(true)}><Icon name="check" size={12} />{t('Turn all effects on')}</button>
  <span class="text-[11px] text-dim">{t('Off gives a plain, still look: no animations, glow, glass sheen, ripple or state colors.')}</span>
</div>
<div class="ps-[42px] mb-2 {isStill(draft.motion) ? 'opacity-45 pointer-events-none' : ''}" inert={isStill(draft.motion)}>
  {#each EFFECTS as [id, label, desc] (id)}
    {@render toggle(label, desc, !(draft.effectsOff ?? []).includes(id), (v) => setEffect(id, v))}
  {/each}
</div>
{@render row('Sidebar title color', 'The color of the group titles in the sidebar, such as Sources and Categories.')}
<div class="flex flex-wrap items-center gap-1.5 mt-2 mb-2">
  {#each [['accent', 'Accent color'], ['gray', 'Gray'], ['white', lightTheme ? 'Black' : 'White']] as [id, label] (id)}
    <button type="button" class="h-[30px] px-3 rounded-[8px] border text-[12px] flex items-center gap-2 cursor-pointer {draft.headingColor === id ? 'border-accent/60 bg-raised text-white' : 'border-line text-muted hover:bg-hover hover:text-white'}" onclick={() => (draft!.headingColor = id)}>
      <span class="w-[10px] h-[10px] rounded-full heading-swatch-{id}"></span>{t(label)}
    </button>
  {/each}
  <label class="h-[30px] px-3 rounded-[8px] border text-[12px] flex items-center gap-2 cursor-pointer {draft.headingColor.startsWith('#') ? 'border-accent/60 bg-raised text-white' : 'border-line text-muted hover:bg-hover hover:text-white'}">
    <input type="color" class="w-[16px] h-[16px] p-0 border-0 bg-transparent cursor-pointer" value={draft.headingColor.startsWith('#') ? draft.headingColor : '#8ab4ff'} oninput={(e) => (draft!.headingColor = e.currentTarget.value)} />{t('Custom color')}
  </label>
</div>
{@render toggle(t('Color downloads by their state'), t('Off by default. Each download gets a faint glow in the color of its state: red when it failed or a threat was found, green when it finished, the accent color while it downloads and amber when it is paused.'), draft.stateGlow, (v) => (draft!.stateGlow = v))}
{@render toggle(t('Ripple when clicking'), t('On by default. A soft wave in the accent color spreads from where you click: inside buttons, downloads, fields and the sidebar, and as a ring on empty space.'), draft.clickRipple, (v) => (draft!.clickRipple = v))}
{@render toggle(t('Rounded corners'), t('On by default. The sidebar, the main area and the status bar become separate cards with soft rounded corners, like Multron Win Cleaner.'), draft.roundedCorners, (v) => (draft!.roundedCorners = v))}

{@render group('Background image')}
<div class="flex items-start gap-4">
  <div class="w-[160px] h-[90px] rounded-[10px] border border-line bg-bg overflow-hidden flex items-center justify-center flex-shrink-0 bg-cover bg-center" style={own.bgPreview ? `background-image: url(${own.bgPreview})` : ''}>
    {#if !own.bgPreview}<Icon name="image" size={22} class="text-dim" />{/if}
  </div>
  <div class="flex-1 space-y-2">
    <p class="text-[11.5px] text-muted leading-snug">{t('Show a picture behind the window. The panels become see-through so the picture shines through.')}</p>
    <div class="flex gap-2">
      <button type="button" class="btn" onclick={chooseBackground}><Icon name="image" size={13} />{draft.backgroundImage ? t('Change image') : t('Choose image')}</button>
      {#if draft.backgroundImage}<button type="button" class="btn hover:!text-bad" onclick={() => (draft!.backgroundImage = '')}><Icon name="x" size={12} />{t('Remove')}</button>{/if}
    </div>
  </div>
</div>
<div class="mt-3">
  <span class="label">{t('Built-in backgrounds')}</span>
  <div class="flex flex-wrap gap-2 mt-1.5">
    {#each BUILTIN_BACKGROUNDS as b (b.id)}
      <button
        type="button"
        class="builtin-bg w-[112px] h-[63px] rounded-[9px] bg-cover bg-center cursor-pointer {draft.backgroundImage === b.value ? 'is-on' : ''}"
        style="background-image: url({b.thumb})"
        title={t('Photo by {name} on Unsplash', { name: b.author })}
        aria-label={t('Photo by {name} on Unsplash', { name: b.author })}
        aria-pressed={draft.backgroundImage === b.value}
        onclick={() => (draft!.backgroundImage = b.value)}
      ></button>
    {/each}
  </div>
  {#if chosenBuiltin}
    <p class="text-[11px] text-muted mt-1.5">
      {t('Photo by {name} on Unsplash', { name: chosenBuiltin.author })}
      · <button type="button" class="text-accent hover:underline cursor-pointer" onclick={() => app.run(() => api.openUrl(chosenBuiltin.page))}>unsplash.com</button>
    </p>
  {/if}
</div>
<div class="mt-3 {draft.backgroundImage ? '' : 'opacity-45 pointer-events-none'}">
  {@render toggle('Blur the background', 'Blurs the picture behind the panels. Turn it off to see the picture sharp.', draft.backgroundBlurOn, (v) => (draft!.backgroundBlurOn = v))}
  <div class="grid grid-cols-[180px_minmax(0,1fr)_48px] gap-x-3 gap-y-2 items-center max-w-[560px] mt-1">
    <span class="text-[12.5px]">{t('Panel opacity')}</span>
    <input aria-label={t('Panel opacity')} type="range" min="20" max="98" bind:value={draft.backgroundOpacity} class="accent-[var(--color-accent-strong)]" />
    <span class="text-[11.5px] text-muted text-end">{draft.backgroundOpacity}%</span>
    <span class="text-[12.5px] {draft.backgroundBlurOn ? '' : 'opacity-45'}">{t('Blur strength')}</span>
    <input aria-label={t('Blur strength')} type="range" min="1" max="30" bind:value={draft.backgroundBlur} disabled={!draft.backgroundBlurOn} class="accent-[var(--color-accent-strong)] {draft.backgroundBlurOn ? '' : 'opacity-45'}" />
    <span class="text-[11.5px] text-muted text-end {draft.backgroundBlurOn ? '' : 'opacity-45'}">{draft.backgroundBlurOn ? `${draft.backgroundBlur}px` : t('Off')}</span>
  </div>
</div>

{@render group(t('Sidebar'))}
{@render toggle('Show Statistics', 'A page with daily and monthly totals, the most used sites and the space each category takes.', draft.showStats, (v) => (draft!.showStats = v))}
{@render toggle('Show Download history', 'Everything you downloaded, also after it was removed from the list.', draft.showHistory, (v) => (draft!.showHistory = v))}
{@render toggle('Show Tags', 'Your tags as filters in the sidebar.', draft.showTags, (v) => (draft!.showTags = v))}
{@render toggle('Right-click menu in the sidebar', 'On by default. Right-click an item, a group or a status to open, move, edit or remove it.', draft.sidebarContextMenu, (v) => (draft!.sidebarContextMenu = v))}
{@render row(t('Search, RSS and Create torrent'), t('Show them as rows like the rest of the sidebar or as three tiles.'))}
<div class="flex gap-2 mt-1 flex-wrap">
  {#each [{ id: 'list', label: 'Rows', icon: 'list' }, { id: 'tiles', label: 'Tiles', icon: 'app' }] as opt}
    <button
      type="button"
      class="h-[34px] px-3 rounded-[8px] border text-[12.5px] flex items-center gap-2 cursor-pointer transition-colors {draft.sidebarShortcuts === opt.id ? 'border-accent/60 bg-raised text-white' : 'border-line text-muted hover:bg-hover hover:text-white'}"
      onclick={() => (draft!.sidebarShortcuts = opt.id as Settings['sidebarShortcuts'])}
    >
      <Icon name={opt.icon} size={14} />{t(opt.label)}
    </button>
  {/each}
</div>

{@render group(t('Transparency'))}
{#if app.materials.length}
  {@render toggle(t('Transparency effects'), t('Window backgrounds are see-through and tinted with the color above.'), draft.transparency, (v) => (draft!.transparency = v))}
  <div class="flex gap-4 flex-wrap ps-[42px] {draft.transparency ? '' : 'opacity-45 pointer-events-none'}">
    {#if app.materials.length > 1}
      <label class="flex flex-col gap-1">
        <span class="label">{t('Material')}</span>
        <select class="field !w-auto min-w-[180px] max-w-full" value={app.materials.includes(draft.backdropMaterial) ? draft.backdropMaterial : app.materials[0]} onchange={(e) => (draft!.backdropMaterial = e.currentTarget.value)}>
          {#each app.materials as m}<option value={m}>{MATERIALS[m] ?? m}</option>{/each}
        </select>
      </label>
    {/if}
    <label class="flex flex-col gap-1">
      <span class="label">{t('Strength')}</span>
      <select class="field !w-auto min-w-[180px] max-w-full" bind:value={draft.transparencyLevel}>
        <option value={0}>{t('Light')}</option>
        <option value={1}>{t('Medium')}</option>
        <option value={2}>{t('Strong')}</option>
      </select>
    </label>
  </div>
{:else}
  <p class="text-[12px] text-muted">{t('This system does not support transparent windows, so Multron Download Manager uses solid backgrounds. Theme and color still apply.')}</p>
{/if}
<p class="text-[11px] text-dim mt-3">{t('Changes are previewed right away; press Save to keep them.')}</p>
