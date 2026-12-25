<script lang="ts">
  import { app } from '../../lib/store.svelte';
  import { api, errorText } from '../../lib/api';
  import { t } from '../../lib/i18n.svelte';
  import type { SiteLogin } from '../../types';
  import Icon from '../Icon.svelte';
  import { lock } from '../../lib/lock.svelte';
  import { page, remember, cleanHost } from '../../lib/settings-page.svelte';
  import { toggle, group } from './parts.svelte';

  const draft = $derived(page.draft!);
  const own = remember('logins', () => ({
    newLogin: { host: '', user: '', password: '', kind: 'basic' as 'basic' | 'bearer', subdomains: true },
    showPasswords: false,
    loginSearch: '',
    loginEdit: null as number | null,
    loginReveal: {} as Record<number, boolean>,
    loginTests: {} as Record<string, { busy: boolean; text: string; tone: 'ok' | 'bad' | 'muted' }>
  }));

  let shownLogins = $derived.by(() => {
    const q = own.loginSearch.trim().toLowerCase();
    return (draft?.siteLogins ?? []).map((l, i) => ({ l, i })).filter(({ l }) => !q || l.host.includes(q) || l.user.toLowerCase().includes(q));
  });

  let newLoginHost = $derived(cleanHost(own.newLogin.host));

  let newLoginReplaces = $derived(!!newLoginHost && !!draft?.siteLogins.some((l) => l.host === newLoginHost));

  let newLoginReady = $derived(!!newLoginHost && !!own.newLogin.password && (own.newLogin.kind === 'bearer' || !!own.newLogin.user.trim()));

  function addLogin() {
    if (!draft || !newLoginReady) return;
    const login: SiteLogin = { host: newLoginHost, user: own.newLogin.kind === 'bearer' ? '' : own.newLogin.user.trim(), password: own.newLogin.password, kind: own.newLogin.kind, subdomains: own.newLogin.subdomains, enabled: true };
    draft.siteLogins = [...draft.siteLogins.filter((l) => l.host !== login.host), login];
    own.newLogin = { host: '', user: '', password: '', kind: 'basic', subdomains: true };
    own.loginEdit = null;
  }

  async function testLogin(l: SiteLogin, key: string) {
    own.loginTests[key] = { busy: true, text: t('Asking the site…'), tone: 'muted' };
    try {
      const code = await api.loginTest($state.snapshot(l) as SiteLogin);
      own.loginTests[key] =
        code === 401 || code === 403
          ? { busy: false, text: t('The site refused this login (HTTP {code}).', { code }), tone: 'bad' }
          : code < 400
            ? { busy: false, text: t('The site accepted the request (HTTP {code}). Some sites only check the login on the file itself.', { code }), tone: 'ok' }
            : { busy: false, text: t('The site answered HTTP {code}. Its front page may not need a login; try a download.', { code }), tone: 'muted' };
    } catch (e) {
      own.loginTests[key] = { busy: false, text: errorText(e), tone: 'bad' };
    }
  }
</script>

<div class="rounded-[12px] border border-line bg-white/[0.02] p-3.5 mb-3 flex gap-3">
  <div class="w-9 h-9 rounded-[10px] grid place-items-center shrink-0" style="background: color-mix(in srgb, var(--color-accent) 18%, transparent); color: var(--color-accent)"><Icon name="lock" size={16} /></div>
  <div class="text-[11.5px] text-muted leading-relaxed">
    <p class="text-[12.5px] text-white/90 font-medium mb-0.5">{t('Sites that need a login')}</p>
    <p>{app.platform === 'windows' ? t('Save a login once and every download from that site, including several links at once and LinkGrabber, logs in by itself. Logins are only sent over HTTPS, and passwords are encrypted with your Windows account.') : t('Save a login once and every download from that site, including several links at once and LinkGrabber, logs in by itself. Logins are only sent over HTTPS, and passwords are kept in a file that only your user account can read.')}</p>
  </div>
</div>
{@render toggle('Use saved logins automatically', 'On by default. Downloads from a saved site use its login without asking. A login typed in the new download window always wins.', draft.loginsAuto, (v) => (draft!.loginsAuto = v))}

{@render group('Add a login')}
<div class="rounded-[12px] border border-line p-3.5 space-y-3">
  <div class="grid grid-cols-2 gap-2">
    {#each [{ id: 'basic', title: 'User name and password', desc: 'The usual login of a site or file server.' }, { id: 'bearer', title: 'Access token', desc: 'A key the site gives you, sent as Bearer token.' }] as k (k.id)}
      <button type="button" class="text-start rounded-[10px] border px-3 py-2.5 transition-colors cursor-pointer {own.newLogin.kind === k.id ? 'border-accent/60 bg-raised' : 'border-line hover:bg-hover'}" onclick={() => (own.newLogin.kind = k.id as 'basic' | 'bearer')}>
        <span class="block text-[12.5px] {own.newLogin.kind === k.id ? 'text-white' : ''}">{t(k.title)}</span>
        <span class="block text-[11px] text-muted leading-snug mt-0.5">{t(k.desc)}</span>
      </button>
    {/each}
  </div>
  <label class="flex flex-col gap-1 text-[11px] text-muted">{t('Site')}
    <input class="field mono" bind:value={own.newLogin.host} placeholder="files.example.com" onkeydown={(e) => e.key === 'Enter' && addLogin()} />
  </label>
  <div class="grid {own.newLogin.kind === 'basic' ? 'grid-cols-2' : 'grid-cols-1'} gap-2">
    {#if own.newLogin.kind === 'basic'}
      <label class="flex flex-col gap-1 text-[11px] text-muted">{t('User name')}
        <input class="field" autocomplete="off" bind:value={own.newLogin.user} />
      </label>
    {/if}
    <label class="flex flex-col gap-1 text-[11px] text-muted">{own.newLogin.kind === 'bearer' ? t('Token') : t('Password')}
      <input class="field {own.newLogin.kind === 'bearer' ? 'mono' : ''}" type={own.showPasswords ? 'text' : 'password'} autocomplete="new-password" bind:value={own.newLogin.password} onkeydown={(e) => e.key === 'Enter' && addLogin()} />
    </label>
  </div>
  <div class="flex items-center gap-3 flex-wrap">
    <label class="flex items-center gap-2 text-[11.5px] cursor-pointer"><input type="checkbox" bind:checked={own.newLogin.subdomains} />{t('Also use it for subdomains such as cdn.{site}', { site: newLoginHost || 'example.com' })}</label>
    <span class="flex-1"></span>
    {#if newLoginReplaces}<span class="text-[11px] text-warn">{t('Replaces the saved login of this site.')}</span>{/if}
    <button class="btn btn-accent" type="button" disabled={!newLoginReady} onclick={addLogin}><Icon name="plus" size={12} />{t('Save login')}</button>
  </div>
</div>

<div class="flex items-center gap-2 mt-6 mb-2">
  <h4 class="settings-group text-[12px] font-semibold text-white/90 flex items-center gap-2 flex-1"><span class="settings-group-dot"></span>{t('Saved sites')} <span class="text-muted font-normal">{draft.siteLogins.length}</span></h4>
  {#if draft.siteLogins.length > 3}
    <input class="field !h-[28px] !w-[200px] text-[12px]" placeholder={t('Search')} bind:value={own.loginSearch} />
  {/if}
  <label class="flex items-center gap-1.5 text-[11.5px] text-muted cursor-pointer"><input type="checkbox" bind:checked={own.showPasswords} />{t('Show passwords')}</label>
</div>
{#each shownLogins as { l, i } (i)}
  {@const key = l.host + '#' + i}
  <div class="rounded-[12px] border border-line mb-2 {l.enabled ? '' : 'opacity-60'}">
    <div class="flex flex-wrap items-center gap-x-3 gap-y-2 px-3 py-2.5">
      <div class="w-8 h-8 rounded-full grid place-items-center text-[13px] font-semibold uppercase shrink-0" style="background: color-mix(in srgb, var(--color-accent) 16%, transparent); color: var(--color-accent)">{(l.host || '?').charAt(0)}</div>
      <div class="min-w-[min(320px,calc(100%-50px))] flex-1">
        <div class="flex items-center gap-2 min-w-0">
          <span class="mono text-[12.5px] truncate" title={l.host}>{l.host || t('(no site)')}</span>
          <span class="text-[10.5px] rounded-[5px] border border-line px-1.5 py-[1px] text-muted shrink-0">{l.kind === 'bearer' ? t('Token') : t('Password')}</span>
          {#if l.subdomains}<span class="text-[10.5px] text-muted shrink-0">{t('+ subdomains')}</span>{/if}
        </div>
        <div class="text-[11px] text-muted truncate">
          {l.kind === 'bearer' ? t('Sent as Bearer token') : l.user || t('(no user name)')}
          {#if own.showPasswords || own.loginReveal[i]}<span class="mono ms-2">{l.password}</span>{:else}<span class="ms-2">••••••••</span>{/if}
        </div>
      </div>
      <div class="flex items-center gap-3 ms-auto">
      <button class="icon-btn" type="button" title={own.loginReveal[i] ? t('Hide') : t('Show')} onclick={() => (own.loginReveal[i] = !own.loginReveal[i])}><Icon name={own.loginReveal[i] ? 'eyeOff' : 'eye'} size={13} /></button>
      <button class="btn !h-[28px]" type="button" disabled={own.loginTests[key]?.busy} onclick={() => testLogin(l, key)}>{t('Test')}</button>
      <button class="btn !h-[28px]" type="button" onclick={() => (own.loginEdit = own.loginEdit === i ? null : i)}><Icon name="edit" size={12} />{own.loginEdit === i ? t('Done') : t('Edit')}</button>
      <input type="checkbox" class="toggle" title={t('Use this login')} bind:checked={l.enabled} />
      <button class="icon-btn hover:!text-bad" type="button" title={t('Remove')} onclick={() => { draft!.siteLogins = draft!.siteLogins.filter((_, j) => j !== i); own.loginEdit = null; }}><Icon name="trash" size={12} /></button>
      </div>
    </div>
    {#if own.loginTests[key]?.text}
      <p class="px-3 pb-2 -mt-1 text-[11px] {own.loginTests[key].tone === 'ok' ? 'text-ok' : own.loginTests[key].tone === 'bad' ? 'text-bad' : 'text-muted'}">{own.loginTests[key].text}</p>
    {/if}
    {#if own.loginEdit === i}
      <div class="border-t border-line/60 px-3 py-3 grid grid-cols-2 gap-2">
        <label class="flex flex-col gap-1 text-[11px] text-muted">{t('Site')}<input class="field mono" bind:value={l.host} /></label>
        <label class="flex flex-col gap-1 text-[11px] text-muted">{t('Type')}
          <select class="field" bind:value={l.kind}><option value="basic">{t('User name and password')}</option><option value="bearer">{t('Access token')}</option></select>
        </label>
        {#if l.kind === 'basic'}
          <label class="flex flex-col gap-1 text-[11px] text-muted">{t('User name')}<input class="field" autocomplete="off" bind:value={l.user} /></label>
        {/if}
        <label class="flex flex-col gap-1 text-[11px] text-muted {l.kind === 'bearer' ? 'col-span-2' : ''}">{l.kind === 'bearer' ? t('Token') : t('Password')}<input class="field" type={own.showPasswords || own.loginReveal[i] ? 'text' : 'password'} autocomplete="new-password" bind:value={l.password} /></label>
        <label class="col-span-2 flex items-center gap-2 text-[11.5px] cursor-pointer"><input type="checkbox" bind:checked={l.subdomains} />{t('Also use it for subdomains such as cdn.{site}', { site: l.host || 'example.com' })}</label>
      </div>
    {/if}
  </div>
{:else}
  <div class="rounded-[12px] border border-dashed border-line px-4 py-6 text-center text-[12px] text-muted">
    {draft.siteLogins.length ? t('No saved site matches.') : t('No saved sites yet. Add one above, or tick “Remember for this site” when a download asks for a login.')}
  </div>
{/each}
