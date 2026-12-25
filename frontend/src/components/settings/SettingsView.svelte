<script lang="ts">
  import { onMount, tick, untrack } from 'svelte';
  import settingNames from 'virtual:settings-index';
  import { app } from '../../lib/store.svelte';
  import { t } from '../../lib/i18n.svelte';
  import { page } from '../../lib/settings-page.svelte';
  import { sections } from '../../lib/settings-sections';
  import Icon from '../Icon.svelte';
  import { PAGES } from './pages';

  let filter = $state('');
  let current = $derived(sections.find((s) => s.id === app.settingsSection) ?? sections[0]);
  let Page = $derived(PAGES[current.id]);

  page.open();
  onMount(() => () => (app.appearancePreview = null));

  $effect(() => {
    if (app.settings) untrack(page.takeNewSettings);
  });

  $effect(() => {
    const draft = page.draft;
    if (!draft) return;
    app.appearancePreview = {
      theme: draft.theme,
      accentColor: draft.accentColor,
      accentCustom: draft.accentCustom,
      accentContrast: draft.accentContrast,
      accentText: draft.accentText,
      buttonColor: draft.buttonColor,
      glassEffect: draft.glassEffect,
      hoverGlow: draft.hoverGlow,
      clickRipple: draft.clickRipple,
      stateGlow: draft.stateGlow,
      motion: draft.motion,
      effectsOff: draft.effectsOff,
      drawQuality: draft.drawQuality,
      drawCustomOff: draft.drawCustomOff,
      headingColor: draft.headingColor,
      lightBrightness: draft.lightBrightness,
      darkBrightness: draft.darkBrightness,
      backgroundImage: draft.backgroundImage,
      backgroundOpacity: draft.backgroundOpacity,
      backgroundBlur: draft.backgroundBlur,
      backgroundBlurOn: draft.backgroundBlurOn,
      roundedCorners: draft.roundedCorners,
      transparency: draft.transparency,
      backdropMaterial: draft.backdropMaterial,
      transparencyLevel: draft.transparencyLevel
    };
  });

  let toolRunning = false;
  $effect(() => {
    const busy = !!app.toolProgress;
    if (toolRunning && !busy) page.refreshTools();
    toolRunning = busy;
  });

  let settingHits = $derived.by(() => {
    const q = filter.trim().toLowerCase();
    const hits: Record<string, string[]> = {};
    if (!q) return hits;
    for (const s of sections) {
      const found = (settingNames[s.id] ?? []).filter((n) => n.toLowerCase().includes(q) || t(n).toLowerCase().includes(q));
      if (found.length) hits[s.id] = found;
    }
    return hits;
  });

  let bySection = $derived.by(() => {
    const q = filter.trim().toLowerCase();
    if (!q) return sections;
    return sections.filter((s) => (s.label + ' ' + t(s.label) + ' ' + s.keywords).toLowerCase().includes(q));
  });

  let visible = $derived(bySection.length || !filter.trim() ? bySection : sections.filter((s) => settingHits[s.id]));

  let showHits = $derived(!!filter.trim() && !bySection.length);

  async function goToSetting(section: string, name: string) {
    app.settingsSection = section;
    await tick();
    const label = t(name);
    const target = [...(page.content?.querySelectorAll('span, h4') ?? [])].find((el) => el.textContent?.trim() === label);
    if (!target) return;
    const tab = target.closest<HTMLElement>('[data-cloud-tab]')?.dataset.cloudTab;
    if (tab) {
      page.cloudTab = tab;
      await tick();
    }
    const box = (target.closest('label, h4, div') ?? target) as HTMLElement;
    box.scrollIntoView({ block: 'center', behavior: 'smooth' });
    box.animate([{ backgroundColor: 'rgba(80, 140, 255, 0.28)' }, { backgroundColor: 'transparent' }], { duration: 1800, easing: 'ease-out' });
  }
</script>

<div class="flex-1 flex min-w-0 min-h-0 bg-bg">
  <aside class="w-[240px] max-[1000px]:w-[205px] max-[860px]:w-[158px] flex-shrink-0 border-e border-line bg-panel flex flex-col min-h-0">
    <div class="px-4 pt-4 pb-2 text-[14px] font-semibold flex items-center gap-2"><Icon name="settings" size={15} />{t('Options')}</div>
    <nav class="flex-1 overflow-y-auto px-2 space-y-[1px]">
      {#each visible as s}
        <button
          class="glow-target w-full min-h-[30px] py-[3px] rounded-[7px] flex items-center gap-2 text-[12.5px] text-start leading-tight cursor-pointer transition-colors {s.parent ? 'ps-[30px]' : 'px-[10px]'} {app.settingsSection === s.id ? 'bg-line text-white' : 'text-muted hover:bg-hover hover:text-white'}"
          onclick={() => (app.settingsSection = s.id)}
        >
          <Icon name={s.icon} size={14} class="flex-shrink-0" /><span class="min-w-0 [overflow-wrap:anywhere]">{t(s.label)}</span>
        </button>
        {#if showHits}
          {#each settingHits[s.id] ?? [] as name}
            <button class="w-full text-start ps-[30px] pe-2 py-[3px] rounded-[6px] text-[11.5px] text-muted hover:bg-hover hover:text-white cursor-pointer truncate" title={t(name)} onclick={() => goToSetting(s.id, name)}>{t(name)}</button>
          {/each}
        {/if}
      {/each}
      {#if filter.trim() && !visible.length}
        <p class="px-[10px] py-2 text-[11.5px] text-muted">{t('Nothing found.')}</p>
      {/if}
    </nav>
    <div class="p-3 border-t border-line">
      <div class="h-[30px] px-[10px] bg-bg border border-line rounded-full flex items-center gap-2 focus-within:border-accent">
        <Icon name="search" size={12} class="text-muted" />
        <input class="bg-transparent outline-none text-[12px] w-full" data-search placeholder={t('type filter text')} bind:value={filter} />
      </div>
    </div>
  </aside>

  {#if page.draft}
    <div class="flex-1 flex flex-col min-w-0 min-h-0">
      <div class="h-[54px] px-6 flex items-center justify-between border-b border-line flex-shrink-0">
        <span class="text-[17px] font-semibold tracking-tight flex items-center gap-2.5"><span class="settings-title-icon w-[30px] h-[30px] rounded-[9px] flex items-center justify-center flex-shrink-0"><Icon name={current.icon} size={15} /></span><span class="title-glow">{t(current.label)}</span></span>
        {#if page.dirty}<span class="pill bg-warn/15 text-warn">{t('Unsaved changes')}</span>{/if}
      </div>

      <div class="settings-page flex-1 overflow-y-auto px-6 max-[1000px]:px-3 py-4 min-h-0" bind:this={page.content}>
        <div class="max-w-[760px]">
          <Page />
        </div>
      </div>

      <div class="h-[52px] px-5 border-t border-line flex items-center justify-between flex-shrink-0 bg-panel">
        <span class="text-[11px] text-muted">{t('Changes apply as soon as you press Save.')}</span>
        <div class="flex gap-2">
          <button class="btn" disabled={!page.dirty} onclick={page.resetDraft}>{t('Cancel')}</button>
          <button class="btn btn-primary" disabled={!page.dirty} onclick={page.save}>{t('Save')}</button>
        </div>
      </div>
    </div>
  {/if}
</div>
