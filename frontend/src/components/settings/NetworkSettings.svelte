<script lang="ts">
  import { onMount } from 'svelte';
  import { app } from '../../lib/store.svelte';
  import { api, errorText } from '../../lib/api';
  import { t } from '../../lib/i18n.svelte';
  import type { DnsPreset, DnsTestResult, Settings } from '../../types';
  import Icon from '../Icon.svelte';
  import { page, remember } from '../../lib/settings-page.svelte';
  import { row, group } from './parts.svelte';

  const draft = $derived(page.draft!);
  const own = remember('network', () => ({
    dnsPresets: [] as DnsPreset[],
    dnsResults: {} as Record<string, DnsTestResult>,
    dnsTesting: false,
    newDns: { name: '', servers: '' },
    proxyState: { busy: false, text: '', tone: 'muted' } as { busy: boolean; text: string; tone: 'ok' | 'bad' | 'muted' },
    adapters: [] as { name: string; ip: string }[]
  }));

  let dnsChoices = $derived([
    ...own.dnsPresets.map((p) => ({ id: p.id, name: p.name, servers: p.servers, note: t(p.note), custom: false })),
    ...(draft?.dnsCustom ?? []).map((d) => ({ id: d.name, name: d.name, servers: d.servers, note: t('Added by you'), custom: true })),
  ]);

  let fastestDns = $derived(
    Object.values(own.dnsResults)
      .filter((r) => r.ms != null && dnsChoices.some((c) => c.id === r.id))
      .sort((a, b) => (a.ms ?? 0) - (b.ms ?? 0))[0] ?? null,
  );

  let dnsPresetsAsked = false;

  async function testDns() {
    own.dnsTesting = true;
    try {
      const results = await api.dnsTest(dnsChoices.map((c) => ({ id: c.id, servers: c.servers })));
      own.dnsResults = Object.fromEntries(results.map((r) => [r.id, r]));
    } catch (e) {
      app.toast('error', errorText(e));
    } finally {
      own.dnsTesting = false;
    }
  }

  function chooseDns(id: string) {
    if (!draft) return;
    draft.dnsMode = 'custom';
    draft.dnsProvider = id;
  }

  function addDns() {
    if (!draft) return;
    const name = own.newDns.name.trim();
    const servers = own.newDns.servers.trim();
    if (!name || !servers) return;
    if (dnsChoices.some((c) => c.id.toLowerCase() === name.toLowerCase())) {
      app.toast('error', t('A DNS server with this name is already in the list.'));
      return;
    }
    draft.dnsCustom = [...draft.dnsCustom, { name, servers }];
    own.newDns = { name: '', servers: '' };
  }

  function removeDns(name: string) {
    if (!draft) return;
    draft.dnsCustom = draft.dnsCustom.filter((d) => d.name !== name);
    if (draft.dnsProvider === name) draft.dnsProvider = 'cloudflare';
  }

  function loadAdapters() {
    api.networkAdapters().then((a) => (own.adapters = a)).catch(() => {});
  }

  let bindMissing = $derived(!!draft?.bindAddress && own.adapters.length > 0 && !own.adapters.some((a) => a.ip === draft?.bindAddress));

  async function testProxy() {
    if (!draft) return;
    own.proxyState = { busy: true, text: t('Checking the connection…'), tone: 'muted' };
    try {
      const r = await api.proxyTest($state.snapshot(draft) as Settings);
      const where = [r.ip, r.country].filter(Boolean).join(', ');
      own.proxyState = { busy: false, text: t('Connected in {ms} ms. Sites see {address}.', { ms: r.ms, address: where || '?' }), tone: 'ok' };
    } catch (e) {
      own.proxyState = { busy: false, text: errorText(e), tone: 'bad' };
    }
  }

  $effect(() => {
    if (dnsPresetsAsked) return;
    dnsPresetsAsked = true;
    api.dnsPresets().then((p) => (own.dnsPresets = p)).catch(() => (dnsPresetsAsked = false));
  });

  onMount(loadAdapters);
</script>

{@render group('Proxy')}
{@render row('Proxy for downloads', 'Used for direct downloads and videos. Torrents have their own proxy under Torrent → Privacy. While Download through Tor is on, Tor is used instead.')}
<select aria-label={t('Proxy for downloads')} class="field !w-auto min-w-[340px] max-w-full mt-1.5" bind:value={draft.proxyMode}>
  <option value="off">{t('No proxy, connect directly')}</option>
  <option value="system">{app.platform === 'windows' ? t('Use the Windows proxy settings') : t('Use the system proxy settings')}</option>
  <option value="manual">{t('Use this proxy')}</option>
</select>
{#if draft.proxyMode === 'manual'}
  <div class="grid grid-cols-[150px_minmax(0,1fr)_100px] gap-2 mt-3">
    <label class="flex flex-col gap-1 text-[11px] text-muted">{t('Type')}
      <select class="field" bind:value={draft.proxyType}>
        <option value="http">HTTP</option>
        <option value="https">HTTPS</option>
        <option value="socks5">SOCKS5</option>
        <option value="socks5h">{t('SOCKS5, names looked up by the proxy')}</option>
        <option value="socks4">SOCKS4</option>
      </select>
    </label>
    <label class="flex flex-col gap-1 text-[11px] text-muted">{t('Address')}
      <input class="field mono" placeholder="proxy.example.com" bind:value={draft.proxyHost} />
    </label>
    <label class="flex flex-col gap-1 text-[11px] text-muted">{t('Port')}
      <input type="number" min="1" max="65535" class="field" bind:value={draft.proxyPort} />
    </label>
  </div>
  <div class="grid grid-cols-2 gap-2 mt-2">
    <label class="flex flex-col gap-1 text-[11px] text-muted">{t('User name (optional)')}
      <input class="field" autocomplete="off" bind:value={draft.proxyUser} />
    </label>
    <label class="flex flex-col gap-1 text-[11px] text-muted">{t('Password (optional)')}
      <input class="field" type="password" autocomplete="off" bind:value={draft.proxyPassword} />
    </label>
  </div>
  {@render row('Connect directly to', 'Sites listed here skip the proxy, separated by commas. Subdomains are included.')}
  <input aria-label={t('Connect directly to')} class="field mono mt-1" bind:value={draft.proxyBypass} />
{/if}
{#if draft.proxyMode !== 'off'}
  <div class="flex items-center gap-2 mt-3">
    <button class="btn" type="button" disabled={own.proxyState.busy || (draft.proxyMode === 'manual' && !draft.proxyHost.trim())} onclick={testProxy}>{t('Test')}</button>
    {#if own.proxyState.text}
      <p class="text-[11.5px] {own.proxyState.tone === 'ok' ? 'text-ok' : own.proxyState.tone === 'bad' ? 'text-bad' : 'text-muted'}">{own.proxyState.text}</p>
    {/if}
  </div>
{/if}
{@render group('DNS')}
{@render row('Name lookups', 'The DNS server finds the address of each download site. A faster one makes downloads start sooner. Used for direct downloads; videos and torrents use the system’s DNS.')}
<select aria-label={t('Name lookups')} class="field !w-auto min-w-[340px] max-w-full mt-1.5" bind:value={draft.dnsMode}>
  <option value="system">{t('Use the system’s DNS')}</option>
  <option value="custom">{t('Use the DNS server chosen below')}</option>
</select>
<div class="rounded-[10px] border border-line mt-3 overflow-hidden {draft.dnsMode === 'system' ? 'opacity-70' : ''}">
  {#each dnsChoices as c (c.id)}
    {@const r = own.dnsResults[c.id]}
    <label class="grid grid-cols-[22px_minmax(0,1fr)_minmax(0,1fr)_96px_28px] gap-2 items-center px-3 py-2 border-b border-line/50 last:border-b-0 cursor-pointer hover:bg-white/[0.03]">
      <input type="radio" name="dns-provider" checked={draft.dnsMode === 'custom' && draft.dnsProvider === c.id} onchange={() => chooseDns(c.id)} />
      <span class="flex flex-col min-w-0">
        <span class="text-[12.5px] truncate" title={c.name}>{c.name}</span>
        <span class="text-[10.5px] text-muted leading-snug [overflow-wrap:anywhere]">{c.note}</span>
      </span>
      <span class="mono text-[11px] text-muted truncate" title={c.servers}>{c.servers}</span>
      <span class="text-[11px] text-end">
        {#if r?.ms != null}
          <span class={fastestDns?.id === c.id ? 'text-ok font-semibold' : ''}>{Math.round(r.ms)} ms</span>
          {#if fastestDns?.id === c.id}<span class="block text-[10px] text-ok">{t('Fastest')}</span>{/if}
        {:else if r}
          <span class="text-bad">{t('No answer')}</span>
        {/if}
      </span>
      {#if c.custom}
        <button class="icon-btn hover:!text-bad" type="button" title={t('Remove')} onclick={(e) => { e.preventDefault(); removeDns(c.id); }}><Icon name="trash" size={12} /></button>
      {:else}
        <span></span>
      {/if}
    </label>
  {/each}
</div>
<div class="flex items-center gap-2 mt-2 flex-wrap">
  <button class="btn" type="button" disabled={own.dnsTesting || !dnsChoices.length} onclick={testDns}>{own.dnsTesting ? t('Testing…') : t('Test speed')}</button>
  <button class="btn" type="button" disabled={!fastestDns || own.dnsTesting} onclick={() => fastestDns && chooseDns(fastestDns.id)}>{t('Use the fastest')}</button>
  {#if fastestDns}<span class="text-[11px] text-muted">{t('Fastest here: {name}', { name: dnsChoices.find((c) => c.id === fastestDns?.id)?.name ?? '' })}</span>{/if}
</div>
{@render row('Add your own DNS server', 'For example the one your provider or your company gives you. Several addresses can be separated by commas; IPv6 works too.')}
<div class="flex flex-wrap gap-2 mt-1.5">
  <input class="field !h-[30px] text-[12px] !w-[180px]" placeholder={t('Name')} bind:value={own.newDns.name} />
  <input class="field !h-[30px] mono text-[12px] flex-1 min-w-[240px]" placeholder="192.168.1.1, 2001:db8::53" bind:value={own.newDns.servers} onkeydown={(e) => e.key === 'Enter' && addDns()} />
  <button class="btn !h-[30px]" type="button" disabled={!own.newDns.name.trim() || !own.newDns.servers.trim()} onclick={addDns}><Icon name="plus" size={12} />{t('Add')}</button>
</div>
{@render group('Network adapter')}
{@render row('Send downloads through', 'Direct and video downloads use only this network adapter. If it is not connected, for example while the VPN is off, they stop instead of going out another way. Torrents have their own setting.')}
<div class="flex items-center gap-2 mt-1.5 flex-wrap">
  <select aria-label={t('Send downloads through')} class="field !w-auto min-w-[340px] max-w-full" bind:value={draft.bindAddress}>
    <option value="">{t('Any adapter (the system decides)')}</option>
    {#each own.adapters as a (a.name + a.ip)}
      <option value={a.ip}>{a.name} — {a.ip}</option>
    {/each}
    {#if bindMissing}
      <option value={draft.bindAddress}>{draft.bindAddress} — {t('Not connected')}</option>
    {/if}
  </select>
  <button class="btn" type="button" onclick={loadAdapters}>{t('Refresh')}</button>
</div>
{#if bindMissing}<p class="text-[11px] text-warn mt-1.5">{t('This adapter is not connected now, so downloads cannot start.')}</p>{/if}
