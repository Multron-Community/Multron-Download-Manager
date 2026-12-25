<script lang="ts">
  import { app } from '../../lib/store.svelte';
  import { api } from '../../lib/api';
  import { cloudView } from '../../lib/cloud';
  import { date } from '../../lib/format';
  import { i18n, t } from '../../lib/i18n.svelte';
  import type { Download } from '../../types';
  import Icon from '../Icon.svelte';

  let { item }: { item: Download } = $props();

  let percent = $derived(item.extractTotal ? Math.min(100, ((item.extractDone ?? 0) / item.extractTotal) * 100) : 0);
  let cloud = $derived(cloudView(item.cloudState, item.cloudDetail));
  let extracted = $derived((item.extractDetail ?? '').split('\n'));

  async function showScan() {
    if (item.cloudState === 'locked') {
      app.cloudPasswordFor = item.id;
      return;
    }
    if (!(await app.showCloudReport(item)) && item.cloudState !== 'scanning')
      app.toast(cloud.tone === 'bad' ? 'error' : cloud.tone === 'ok' ? 'success' : 'warning', [cloud.badge, cloud.reason].filter(Boolean).join(' — '));
  }

  function openSettings(section: string) {
    app.settingsSection = section;
    app.view = 'settings';
  }
</script>

{#snippet mark(id: string, icon: string, tone: string, title: string, act: () => void)}
  <button type="button" class="flex-shrink-0 flex p-[4px] -m-[4px] cursor-pointer {tone}" data-mark={id} {title} aria-label={title.split('\n')[0]} onclick={(e) => { e.stopPropagation(); act(); }} ondblclick={(e) => e.stopPropagation()}><Icon name={icon} size={13} /></button>
{/snippet}

{#if item.extractState === 'extracting'}
  {@render mark('extract', 'archive', 'text-accent', item.extractTotal ? t('Extracting {percent}%', { percent: percent.toFixed(percent >= 10 ? 0 : 1) }) : t('Extracting…'), () => (app.selectedId = item.id))}
  {#if item.extractTotal}<span class="flex-shrink-0 text-[10.5px] text-accent tabular-nums" data-extract-percent>{percent.toFixed(0)}%</span>{/if}
{:else if item.extractState === 'waiting'}
  {@render mark('extract', 'archive', 'text-dim', t('Waiting for the other parts'), () => app.toast('info', t('The archive is extracted when all of its parts have finished.')))}
{:else if item.extractState === 'done'}
  {@render mark('extract', 'archive', 'text-ok', Number(extracted[0]) === 1 ? t('Extracted · 1 file') : t('Extracted · {count} files', { count: Number(extracted[0]) || 0 }), () => extracted[1] && api.openPath(extracted[1]).catch(() => {}))}
{:else if item.extractState === 'choose' || item.extractState === 'password'}
  {@render mark('extract', 'lock', 'text-warn', item.extractState === 'choose' ? t('Choose a password') : t('Archive needs a password'), () => (item.extractState === 'choose' ? (app.passwordFor = item) : openSettings('files')))}
{:else if item.extractState === 'failed'}
  {@render mark('extract', 'archive', 'text-bad', `${t('Could not extract')}\n${item.extractDetail ?? ''}`.trim(), () => app.toast('error', item.extractDetail || t('No details')))}
{/if}
{#if item.scanState === 'threat'}
  {@render mark('antivirus', 'alert', 'text-bad', t('Blocked by your antivirus'), () => app.toast('error', `${t('Antivirus')}: ${item.scanDetail || t('No details')}`))}
{/if}
{#if item.cloudState}
  <button type="button" class="flex-shrink-0 flex p-[4px] -m-[4px] cursor-pointer {item.cloudState === 'scanning' ? 'text-accent' : cloud.tone === 'bad' ? 'text-bad' : cloud.tone === 'ok' ? 'text-ok' : 'text-warn'}" data-cloud={item.cloudState} title={item.cloudState === 'scanning' ? t('Multron Cloud: scanning…') : [cloud.badge, cloud.reason].filter(Boolean).join(' — ')} aria-label={item.cloudState === 'scanning' ? t('Multron Cloud: scanning…') : cloud.badge} onclick={(e) => { e.stopPropagation(); showScan(); }} ondblclick={(e) => e.stopPropagation()}><Icon name={item.cloudState === 'scanning' ? 'cloudScan' : cloud.icon === 'cloudCheck' ? 'cloudCheck' : cloud.icon === 'lock' ? 'lock' : 'alert'} size={13} /></button>
{/if}
{#if item.quarantined}
  {@render mark('quarantine', 'quarantine', 'text-warn', t('In quarantine'), () => openSettings('cloud'))}
{/if}
{#if item.startAt && item.status !== 'completed'}
  {@render mark('start', 'clock', 'text-accent', t('Starts {time}', { time: date(item.startAt, i18n.lang) }), () => (app.startTimeFor = [item.id]))}
{:else if item.later && item.status === 'paused'}
  {@render mark('start', 'clock', 'text-accent', t('Waiting for the scheduler'), () => openSettings('scheduler'))}
{/if}
{#if item.note}
  {@render mark('note', 'doc', 'text-dim', item.note, () => (app.selectedId = item.id))}
{/if}
