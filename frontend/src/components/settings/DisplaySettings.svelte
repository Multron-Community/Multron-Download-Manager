<script lang="ts">
  import { onMount } from 'svelte';
  import { app } from '../../lib/store.svelte';
  import { api, errorText } from '../../lib/api';
  import { t } from '../../lib/i18n.svelte';
  import Icon from '../Icon.svelte';
  import { CHOICE_KEYS, DRAW_PARTS, autoQuality, bestQuality, drawParts, graphicsInfo, smoothnessTest, type DisplayChoices, type DisplayInfo, type DrawPart, type DrawQuality, type SmoothnessResult } from '../../lib/display';
  import { page, remember } from '../../lib/settings-page.svelte';
  import { toggle, row, chip, group } from './parts.svelte';

  const draft = $derived(page.draft!);
  const own = remember('display', () => ({
    displayInfo: null as DisplayInfo | null,
    gpu: null as { renderer: string; software: boolean } | null,
    smoothness: null as SmoothnessResult[] | null,
    measuring: false
  }));

  async function runSmoothness() {
    if (own.measuring) return;
    own.measuring = true;
    own.smoothness = null;
    try {
      const area = page.content ?? document.body;
      own.smoothness = await smoothnessTest((parts) => (app.drawPartsPreview = parts), area);
    } finally {
      app.drawPartsPreview = null;
      own.measuring = false;
    }
  }

  function setDrawPart(part: DrawPart, on: boolean) {
    const off = new Set(draft!.drawCustomOff ?? []);
    if (on) off.delete(part);
    else off.add(part);
    draft!.drawCustomOff = DRAW_PARTS.filter((p) => off.has(p));
  }

  function useQuality(q: DrawQuality) {
    if (q === 'custom' && draft!.drawQuality !== 'custom') {
      const current = drawParts(draft!.drawQuality, draft!.drawCustomOff, app.platform);
      draft!.drawCustomOff = [...current];
    }
    draft!.drawQuality = q;
  }

  let engineChanged = $derived(!!draft && !!own.displayInfo && CHOICE_KEYS.some((k) => (draft as unknown as Record<string, string>)[k] !== own.displayInfo!.chosen[k]));

  let engineRows = $derived.by((): { key: keyof DisplayChoices; label: string; desc: string; opts: [string, string][]; now: string }[] => {
    const env = own.displayInfo?.environment;
    if (app.platform === 'windows')
      return [
      { key: 'windowsGpu', label: 'Hardware acceleration', desc: 'The graphics card draws the window. Off draws everything with the processor; try it when the window flickers, stays black or the graphics driver crashes.', opts: [['auto', 'Automatic'], ['on', 'On'], ['off', 'Off']] as [string, string][], now: own.displayInfo?.plan.gpu ? 'On' : 'Off' },
      { key: 'windowsGpuRaster', label: 'GPU rasterization', desc: 'Text and shapes are turned into pixels by the graphics card instead of the processor. Automatic lets WebView2 decide.', opts: [['auto', 'Automatic'], ['on', 'On'], ['off', 'Off']] as [string, string][], now: own.displayInfo?.plan.gpuRaster === 'on' ? 'On' : own.displayInfo?.plan.gpuRaster === 'off' ? 'Off' : 'WebView2 decides' },
      { key: 'windowsSmoothScrolling', label: 'Smooth scrolling', desc: 'The mouse wheel scrolls with a short glide. Off jumps straight to the new place.', opts: [['auto', 'Automatic'], ['on', 'On'], ['off', 'Off']] as [string, string][], now: own.displayInfo?.plan.smoothScrolling ? 'On' : 'Off' }
      ];
    return [
      { key: 'linuxDmabuf', label: 'DMABUF renderer', desc: 'Hands the drawn window straight to the graphics card. Faster on many systems, but with the NVIDIA driver and in some virtual machines the window stays empty, so Automatic keeps it off.', opts: [['auto', 'Automatic'], ['on', 'On'], ['off', 'Off']] as [string, string][], now: own.displayInfo?.plan.dmabuf ? 'On' : 'Off' },
      { key: 'linuxCompositing', label: 'Accelerated compositing', desc: 'The layers of the page are put together by the graphics card. Off does it with the processor; try it when the window flickers or stays black.', opts: [['auto', 'Automatic'], ['on', 'On'], ['off', 'Off']] as [string, string][], now: own.displayInfo?.plan.compositing ? 'On' : 'Off' },
      { key: 'linuxBackend', label: 'Display server', desc: 'Automatic uses X11 when the NVIDIA driver runs on Wayland, because the drawing engine works more reliably there.', opts: [['auto', 'Automatic'], ['x11', 'X11'], ['wayland', 'Wayland']] as [string, string][], now: own.displayInfo?.plan.backend === 'x11' ? 'X11' : own.displayInfo?.plan.backend === 'wayland' ? 'Wayland' : env?.session === 'wayland' ? 'Wayland' : 'X11' },
      { key: 'linuxNvidiaSync', label: 'NVIDIA flicker fix', desc: 'Turns off explicit sync in the NVIDIA driver. Helps when the window flickers on Wayland. Automatic turns it on only for NVIDIA on Wayland.', opts: [['auto', 'Automatic'], ['on', 'On'], ['off', 'Off']] as [string, string][], now: own.displayInfo?.plan.nvidiaSync ? 'On' : 'Off' }
    ];
  });

  async function saveAndRestart() {
    await page.save();
    try {
      await api.restartApp();
    } catch (e) {
      app.toast('error', errorText(e));
    }
  }

  function copyDisplayDetails() {
    const lines = [
      `Multron Download Manager ${app.version ?? ''}`.trim(),
      `${own.displayInfo?.engine ?? ''} ${own.displayInfo?.engineVersion ?? ''}`.trim(),
      JSON.stringify({ environment: own.displayInfo?.environment, plan: own.displayInfo?.plan, chosen: own.displayInfo?.chosen, external: own.displayInfo?.external, graphics: own.gpu, drawQuality: draft?.drawQuality, smoothness: own.smoothness }, null, 2)
    ];
    app.copy(lines.join('\n'));
  }

  const autoPick = $derived(autoQuality(app.platform, own.gpu?.software ?? false));
  const env = $derived(own.displayInfo?.environment);

  onMount(() => {
    api.displayInfo().then((i) => (own.displayInfo = i)).catch(() => {});
    own.gpu = graphicsInfo();
  });
</script>

{#if own.displayInfo?.fellBack}
  <div class="flex items-start gap-2 p-2.5 mb-3 rounded-[9px] border border-warn/40 bg-warn/10 text-[12px]">
    <Icon name="alert" size={14} class="text-warn mt-[1px] flex-shrink-0" />
    <span>{t('The window did not draw with the display options you chose, so the automatic options are used again.')}</span>
  </div>
{/if}
{@render group('Your system')}
<div class="grid grid-cols-[max-content_1fr] gap-x-5 gap-y-1.5 text-[12px] mb-1">
  <span class="text-muted">{t('Operating system')}</span><span>{app.platform === 'windows' ? 'Windows' : app.platform === 'macos' ? 'macOS' : 'Linux'}</span>
  {#if env?.desktop}<span class="text-muted">{t('Desktop environment')}</span><span>{env.desktop}</span>{/if}
  {#if env?.session}<span class="text-muted">{t('Display server')}</span><span>{env.session === 'wayland' ? 'Wayland' : 'X11'}</span>{/if}
  {#if env?.gpuVendor}<span class="text-muted">{t('Graphics card')}</span><span>{env.gpuVendor === 'nvidia' ? 'NVIDIA' : env.gpuVendor === 'amd' ? 'AMD' : env.gpuVendor === 'intel' ? 'Intel' : env.gpuVendor === 'virtual' ? t('Virtual graphics') : env.gpuVendor}{env.gpuDriver ? ` · ${env.gpuDriver}` : ''}</span>{/if}
  <span class="text-muted">{t('Drawing with')}</span>
  <span class="flex flex-wrap items-center gap-1.5"><bdi class="break-all">{own.gpu?.renderer || t('Unknown')}</bdi>{#if own.gpu?.software}{@render chip(['warn', 'Software'])}{:else if own.gpu?.renderer}{@render chip(['ok', 'Graphics card'])}{/if}</span>
  {#if env?.virtualMachine}<span class="text-muted">{t('Virtual machine')}</span><span>{env.virtualMachine}</span>{/if}
  {#if env?.sandbox}<span class="text-muted">{t('Package')}</span><span>{env.sandbox === 'flatpak' ? 'Flatpak' : env.sandbox === 'snap' ? 'Snap' : 'AppImage'}</span>{/if}
  {#if own.displayInfo}<span class="text-muted">{t('Drawing engine')}</span><span>{own.displayInfo.engine}{own.displayInfo.engineVersion ? ` ${own.displayInfo.engineVersion}` : ''}</span>{/if}
</div>
<button type="button" class="btn !h-[28px] mt-1" onclick={copyDisplayDetails}><Icon name="copy" size={12} />{t('Copy details')}</button>

{@render group('Drawing quality')}
<p class="text-[11.5px] text-muted leading-snug mb-2">{t('How much of the glass look is drawn. Lighter keeps scrolling smooth on slow graphics and in virtual machines. It changes right away.')}</p>
<div class="flex flex-wrap gap-1.5 mb-1">
  {#each [['auto', 'Automatic (recommended)'], ['full', 'Full'], ['balanced', 'Balanced'], ['light', 'Lightweight'], ['custom', 'Custom']] as [id, label] (id)}
    <button type="button" class="h-[30px] px-3 rounded-[8px] border text-[12px] cursor-pointer {draft.drawQuality === id ? 'border-accent/60 bg-raised text-white' : 'border-line text-muted hover:bg-hover hover:text-white'}" onclick={() => useQuality(id as DrawQuality)}>{t(label)}</button>
  {/each}
</div>
<p class="text-[11px] text-dim mb-1">
  {#if draft.drawQuality === 'auto'}{t('Here Automatic uses {name}.', { name: t(autoPick === 'full' ? 'Full' : autoPick === 'balanced' ? 'Balanced' : 'Lightweight') })} {app.platform === 'linux' ? t('On Linux the drawing engine draws shadows and blur with the processor, so Automatic leaves out the most costly parts.') : own.gpu?.software ? t('The graphics run in software here, so Automatic leaves out the most costly parts.') : t('The graphics card draws everything here, so nothing is left out.')}
  {:else if draft.drawQuality === 'full'}{t('Everything you turned on under Appearance is drawn.')}
  {:else if draft.drawQuality === 'balanced'}{t('No blur, and the download rows are drawn flat. Buttons and panels keep the glass look.')}
  {:else if draft.drawQuality === 'light'}{t('No blur, no glass shadows, no glow under the mouse, and animations stop after one round.')}
  {:else}{t('Pick each part yourself.')}{/if}
</p>
<div class="ps-[42px] {draft.drawQuality === 'custom' ? '' : 'opacity-45 pointer-events-none'}">
  {@render toggle(t('Blur'), t('The moving light behind the window and the dimmed background of dialogs are blurred.'), !(drawParts(draft.drawQuality, draft.drawCustomOff, app.platform) as string[]).includes('blur'), (v) => setDrawPart('blur', v))}
  {@render toggle(t('Glass on downloads'), t('Each download row gets the glass sheen and a soft shadow. Off helps most when you scroll a long list.'), !(drawParts(draft.drawQuality, draft.drawCustomOff, app.platform) as string[]).includes('rows'), (v) => setDrawPart('rows', v))}
  {@render toggle(t('Shadows on buttons and fields'), t('Buttons, fields and sidebar tiles get a soft shadow under them.'), !(drawParts(draft.drawQuality, draft.drawCustomOff, app.platform) as string[]).includes('controls'), (v) => setDrawPart('controls', v))}
  {@render toggle(t('Animations while nothing happens'), t('The moving light, the breathing selection and the shine on buttons keep running. Off stops them after one round.'), !(drawParts(draft.drawQuality, draft.drawCustomOff, app.platform) as string[]).includes('idle'), (v) => setDrawPart('idle', v))}
  {@render toggle(t('Glow under the mouse'), t('On by default. Buttons, cards and fields light up softly where the mouse is. Works together with the glass effect.'), !(drawParts(draft.drawQuality, draft.drawCustomOff, app.platform) as string[]).includes('glow'), (v) => setDrawPart('glow', v))}
</div>

{@render group('Smoothness test')}
<p class="text-[11.5px] text-muted leading-snug mb-2">{t('Scrolls this page for about two seconds with each quality and counts the frames per second, on this computer and in this package.')}</p>
<button type="button" class="btn" disabled={own.measuring} onclick={runSmoothness}><Icon name="gauge" size={13} />{own.measuring ? t('Measuring…') : t('Run the test')}</button>
{#if own.smoothness}
  {@const best = bestQuality(own.smoothness)}
  <div class="grid grid-cols-[max-content_max-content_max-content] gap-x-6 gap-y-1 text-[12px] mt-3">
    <span class="text-dim">{t('Quality')}</span><span class="text-dim">{t('Frames per second')}</span><span class="text-dim">{t('Slow frames')}</span>
    {#each own.smoothness as r (r.quality)}
      <span class={r.quality === best ? 'text-accent font-semibold' : ''}>{t(r.quality === 'full' ? 'Full' : r.quality === 'balanced' ? 'Balanced' : 'Lightweight')}</span>
      <span class={r.fps >= 50 ? 'text-ok' : r.fps >= 30 ? 'text-warn' : 'text-bad'}>{r.fps}</span>
      <span>{r.slow}%</span>
    {/each}
  </div>
  <div class="flex items-center gap-2 mt-2">
    <span class="text-[12px]">{t('Smoothest with the most effects: {name}', { name: t(best === 'full' ? 'Full' : best === 'balanced' ? 'Balanced' : 'Lightweight') })}</span>
    <button type="button" class="btn btn-accent !h-[28px]" onclick={() => (draft!.drawQuality = best)}><Icon name="check" size={12} />{t('Use it')}</button>
  </div>
{/if}

{#if app.platform !== 'macos'}
  {@render group(app.platform === 'windows' ? 'Drawing engine (WebView2)' : 'Drawing engine (WebKitGTK)')}
  <p class="text-[11.5px] text-muted leading-snug mb-1">{t('These are used when the app starts. If the window does not draw within 45 seconds after a change, the app goes back to the automatic options by itself.')}</p>
  {#if own.displayInfo?.external?.length}
    <p class="text-[11.5px] text-warn mb-1">{t('{name} is set outside the app, so the app leaves it as it is.', { name: own.displayInfo.external.join(', ') })}</p>
  {/if}
  {#each engineRows as { key, label, desc, opts, now } (key)}
    {@render row(label, desc)}
    <div class="flex flex-wrap items-center gap-1.5 mt-1.5 mb-2">
      {#each opts as [id, optLabel] (id)}
        <button type="button" class="h-[28px] px-3 rounded-[8px] border text-[12px] cursor-pointer {(draft as unknown as Record<string, string>)[key] === id ? 'border-accent/60 bg-raised text-white' : 'border-line text-muted hover:bg-hover hover:text-white'}" onclick={() => ((draft as unknown as Record<string, string>)[key] = id)}>{t(optLabel)}</button>
      {/each}
      <span class="text-[11px] text-dim ms-1">{t('Now: {name}', { name: t(now) })}</span>
    </div>
  {/each}
  {#if engineChanged}
    <div class="flex flex-wrap items-center gap-2 p-2.5 mt-2 rounded-[9px] border border-accent/40 bg-accent/10 text-[12px]">
      <Icon name="refresh" size={14} class="text-accent" />
      <span class="flex-1">{own.displayInfo?.canRestart ? t('The drawing engine options are used after a restart.') : t('The drawing engine options are used after you close Multron Download Manager and open it again.')}</span>
      {#if own.displayInfo?.canRestart}<button type="button" class="btn btn-accent !h-[28px]" onclick={saveAndRestart}>{t('Save and restart')}</button>{/if}
    </div>
  {/if}
{:else}
  {@render group('Drawing engine (WKWebView)')}
  <p class="text-[11.5px] text-muted leading-snug">{t('macOS decides how WKWebView draws, so there are no engine options here. The drawing quality above still applies.')}</p>
{/if}
