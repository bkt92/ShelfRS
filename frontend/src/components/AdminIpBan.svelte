<script lang="ts">
  import { onMount } from 'svelte';
  import { api, type IpBanConfig, type IpBanEntry } from '../api';
  import { tr } from '../i18n.svelte';
  import Icons from './Icons.svelte';

  let {
    onTrustedIpsChanged,
    notify,
  }: {
    onTrustedIpsChanged?: (ips: string) => void;
    notify: (kind: 'success' | 'error' | 'info', msg: string) => void;
  } = $props();

  const CLOUDFLARE_CIDRS = [
    '173.245.48.0/20', '103.21.244.0/22', '103.22.200.0/22', '103.31.4.0/22',
    '141.101.64.0/18', '108.162.192.0/18', '190.93.240.0/20', '188.114.96.0/20',
    '197.234.240.0/22', '198.41.128.0/17', '162.158.0.0/15', '104.16.0.0/13',
    '104.24.0.0/14', '172.64.0.0/13', '131.0.72.0/22',
    '2400:cb00::/32', '2606:4700::/32', '2803:f800::/32', '2405:b500::/32',
    '2405:8100::/32', '2a06:98c0::/29', '2c0f:f248::/32',
  ];

  let loading = $state(true);
  let saving = $state(false);
  let cfg = $state<IpBanConfig>({
    enabled: true,
    max_attempts: 5,
    duration_hours: 24,
    window_minutes: 30,
    trust_cloudflare: false,
    whitelist: '',
  });
  let trustedProxyIps = $state('127.0.0.1,::1');
  let yourIp = $state('');
  let peerIp = $state('');
  let nowTs = $state(Math.floor(Date.now() / 1000));
  let entries = $state<IpBanEntry[]>([]);

  let manualIp = $state('');
  let manualReason = $state('');
  let banning = $state(false);

  const bannedCount = $derived(entries.filter((e) => e.is_banned).length);
  const watchingCount = $derived(entries.filter((e) => !e.is_banned).length);

  async function load() {
    loading = true;
    try {
      const res = await api.adminGetIpBan();
      cfg = { ...res.config };
      trustedProxyIps = res.trusted_proxy_ips;
      yourIp = res.your_ip;
      peerIp = res.peer_ip;
      nowTs = res.now_ts;
      entries = res.entries;
    } catch (e) {
      notify('error', e instanceof Error ? e.message : tr('Failed loading IP ban settings'));
    } finally {
      loading = false;
    }
  }

  onMount(() => {
    void load();
  });

  async function save() {
    saving = true;
    try {
      const res = await api.adminSaveIpBanConfig({
        ...cfg,
        max_attempts: Number(cfg.max_attempts) || 5,
        duration_hours: Number(cfg.duration_hours) || 24,
        window_minutes: Number(cfg.window_minutes) || 30,
        trusted_proxy_ips: trustedProxyIps,
      });
      cfg = { ...res.config };
      trustedProxyIps = res.trusted_proxy_ips;
      yourIp = res.your_ip;
      onTrustedIpsChanged?.(res.trusted_proxy_ips);
      notify('success', tr('IP ban settings saved'));
      await load();
    } catch (e) {
      notify('error', e instanceof Error ? e.message : tr('Failed saving IP ban settings'));
    } finally {
      saving = false;
    }
  }

  function addMyIpToWhitelist() {
    if (!yourIp || yourIp === 'unknown') return;
    const parts = cfg.whitelist.split(',').map((s) => s.trim()).filter(Boolean);
    if (!parts.includes(yourIp)) {
      parts.push(yourIp);
      cfg.whitelist = parts.join(', ');
    }
  }

  function addCloudflareCidrs() {
    const parts = new Set(trustedProxyIps.split(',').map((s) => s.trim()).filter(Boolean));
    for (const c of CLOUDFLARE_CIDRS) parts.add(c);
    trustedProxyIps = [...parts].join(',');
    cfg.trust_cloudflare = true;
    notify('info', tr('Added Cloudflare IP ranges — click Save to apply'));
  }

  async function manualBan(e: SubmitEvent) {
    e.preventDefault();
    if (!manualIp.trim()) return;
    banning = true;
    try {
      await api.adminManualIpBan(manualIp.trim(), Number(cfg.duration_hours) || 24, manualReason.trim());
      manualIp = '';
      manualReason = '';
      notify('success', tr('IP address banned'));
      await load();
    } catch (err) {
      notify('error', err instanceof Error ? err.message : tr('Failed banning IP'));
    } finally {
      banning = false;
    }
  }

  async function unban(ip: string) {
    try {
      await api.adminUnbanIp(ip);
      notify('success', `${tr('Unbanned')} ${ip}`);
      await load();
    } catch (err) {
      notify('error', err instanceof Error ? err.message : tr('Failed unbanning IP'));
    }
  }

  async function clearAll() {
    if (!confirm(tr('Clear all banned IPs and failed login counters?'))) return;
    try {
      await api.adminClearIpBan();
      notify('success', tr('Cleared all IP ban records'));
      await load();
    } catch (err) {
      notify('error', err instanceof Error ? err.message : tr('Failed clearing IP bans'));
    }
  }

  function formatRemaining(until: number): string {
    const secs = Math.max(0, until - nowTs);
    if (secs <= 0) return tr('Expired');
    const h = Math.floor(secs / 3600);
    const m = Math.floor((secs % 3600) / 60);
    if (h > 0 && m > 0) return `${h}h ${m}m`;
    if (h > 0) return `${h}h`;
    if (m > 0) return `${m}m`;
    return `${secs}s`;
  }

  function formatTime(ts: number): string {
    if (!ts) return '—';
    return new Date(ts * 1000).toLocaleString();
  }
</script>

<div class="space-y-4">
  <!-- Policy & Proxy Config -->
  <div class="sr-card p-5 space-y-5">
    <div class="flex flex-wrap items-start justify-between gap-3">
      <div>
        <div class="flex flex-wrap items-center gap-2">
          <h2 class="font-editorial font-bold text-lg">{tr('IP Ban & Brute-Force Protection')}</h2>
          <span class="px-2 py-0.5 rounded-full text-[11px] font-semibold {cfg.enabled ? 'bg-emerald-100 text-emerald-800 dark:bg-emerald-900/40 dark:text-emerald-300' : 'sr-card-alt sr-muted'}">
            {cfg.enabled ? tr('Enabled') : tr('Disabled')}
          </span>
        </div>
        <p class="text-xs sr-muted mt-0.5">{tr('Automatically block IPs after repeated failed login attempts and auto-unban after the configured duration (default 24 hours).')}</p>
      </div>
      <label class="sr-card-alt inline-flex items-center gap-2 text-sm font-medium cursor-pointer select-none px-3 py-1.5 shrink-0">
        <input type="checkbox" bind:checked={cfg.enabled} class="sr-accent-check w-4 h-4 rounded" />
        <span>{tr('Enable IP Ban')}</span>
      </label>
    </div>

    <!-- Detected IP verification banner -->
    <div class="sr-card-alt px-3.5 py-2.5 flex flex-wrap items-center justify-between gap-2 text-xs">
      <div class="flex flex-wrap items-center gap-x-4 gap-y-1">
        <span>
          <span class="sr-muted">{tr('Your detected IP:')}</span>
          <code class="font-mono font-semibold ms-1">{yourIp || '—'}</code>
        </span>
        {#if peerIp && peerIp !== yourIp}
          <span>
            <span class="sr-muted">{tr('Proxy peer IP:')}</span>
            <code class="font-mono ms-1">{peerIp}</code>
          </span>
        {/if}
      </div>
      <button type="button" onclick={addMyIpToWhitelist} class="sr-btn-secondary px-2.5 py-1 rounded-lg text-[11px] font-medium shrink-0">
        + {tr('Whitelist my IP')}
      </button>
    </div>

    <div class="grid grid-cols-1 sm:grid-cols-3 gap-4 text-sm transition {cfg.enabled ? '' : 'opacity-60'}">
      <label class="block">
        <span class="text-xs font-medium sr-muted">{tr('Max Failed Attempts')}</span>
        <input type="number" min="1" max="100" bind:value={cfg.max_attempts} class="mt-1 sr-input w-full px-3 py-2 font-mono text-xs" />
      </label>
      <label class="block">
        <span class="text-xs font-medium sr-muted">{tr('Ban Duration (hours)')}</span>
        <input type="number" min="1" max="720" bind:value={cfg.duration_hours} class="mt-1 sr-input w-full px-3 py-2 font-mono text-xs" />
      </label>
      <label class="block">
        <span class="text-xs font-medium sr-muted">{tr('Failure Window (minutes)')}</span>
        <input type="number" min="1" max="1440" bind:value={cfg.window_minutes} class="mt-1 sr-input w-full px-3 py-2 font-mono text-xs" />
      </label>
    </div>

    <div class="pt-4 border-t sr-border space-y-4">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <label class="inline-flex items-center gap-2 text-sm cursor-pointer select-none">
          <input type="checkbox" bind:checked={cfg.trust_cloudflare} class="sr-accent-check w-4 h-4 rounded" />
          <span>{tr('Trust Cloudflare Headers')} (<code class="font-mono text-xs">CF-Connecting-IP</code> / <code class="font-mono text-xs">True-Client-IP</code>)</span>
        </label>
        <button type="button" onclick={addCloudflareCidrs} class="sr-btn-secondary px-2.5 py-1 text-[11px] font-medium rounded-lg">
          + {tr('Add Cloudflare IP Ranges')}
        </button>
      </div>

      <label class="block text-sm">
        <span class="text-xs font-medium sr-muted">{tr('Trusted Proxy IPs / CIDRs')}</span>
        <input bind:value={trustedProxyIps} placeholder="127.0.0.1,::1,172.16.0.0/12" class="mt-1 sr-input w-full px-3 py-2 font-mono text-xs" />
        <span class="block mt-1 text-[11px] sr-muted">{tr('Proxy/Cloudflare headers are ONLY trusted when the direct connection comes from these IPs/CIDRs (prevents IP spoofing). X-Forwarded-For is parsed right-to-left.')}</span>
      </label>

      <label class="block text-sm">
        <span class="text-xs font-medium sr-muted">{tr('Whitelist IPs / CIDRs (never banned)')}</span>
        <input bind:value={cfg.whitelist} placeholder="192.168.1.0/24, 10.0.0.1" class="mt-1 sr-input w-full px-3 py-2 font-mono text-xs" />
      </label>
    </div>

    <div class="pt-4 border-t sr-border flex justify-end">
      <button type="button" onclick={save} disabled={saving} class="sr-accent-btn px-5 py-2 text-sm font-medium rounded-xl disabled:opacity-50">
        {saving ? tr('Saving…') : tr('Save IP Ban Settings')}
      </button>
    </div>
  </div>

  <!-- Active Bans & Manual Control -->
  <div class="sr-card p-5 space-y-4">
    <div class="flex flex-wrap items-center justify-between gap-3">
      <div>
        <h3 class="font-editorial font-bold text-base">{tr('Active Bans & Failed Attempts')}</h3>
        <p class="text-xs sr-muted mt-0.5">
          {bannedCount} {tr('banned')} · {watchingCount} {tr('watching')}
        </p>
      </div>
      <div class="flex items-center gap-2">
        <button type="button" onclick={load} class="sr-btn-secondary inline-flex items-center gap-1.5 px-3 py-1.5 text-xs font-medium rounded-xl">
          <Icons name="refresh" class="w-3.5 h-3.5" />
          <span>{tr('Refresh')}</span>
        </button>
        {#if entries.length > 0}
          <button type="button" onclick={clearAll} class="px-3 py-1.5 text-xs font-semibold rounded-xl border border-rose-300 dark:border-rose-800 text-rose-600 dark:text-rose-400 hover:bg-rose-50 dark:hover:bg-rose-950/30">
            {tr('Clear All')}
          </button>
        {/if}
      </div>
    </div>

    <!-- Manual ban form -->
    <form onsubmit={manualBan} class="flex flex-wrap items-center gap-2 text-xs">
      <input bind:value={manualIp} placeholder="203.0.113.10" class="sr-input px-3 py-2 font-mono w-44" />
      <input bind:value={manualReason} placeholder={tr('Reason (optional)')} class="sr-input px-3 py-2 flex-1 min-w-[160px]" />
      <button type="submit" disabled={banning || !manualIp.trim()} class="sr-btn-secondary px-3.5 py-2 font-semibold rounded-xl disabled:opacity-50 shrink-0">
        {tr('Ban IP')}
      </button>
    </form>

    {#if loading}
      <div class="py-8 text-center text-xs sr-muted">{tr('Loading…')}</div>
    {:else if entries.length === 0}
      <div class="sr-card-alt py-8 text-center text-xs sr-muted">{tr('No banned IPs or recent failed login attempts.')}</div>
    {:else}
      <div class="overflow-x-auto border sr-border rounded-xl">
        <table class="w-full text-xs">
          <thead class="text-left sr-muted uppercase border-b sr-border bg-[var(--sr-surface-alt)]">
            <tr>
              <th class="px-3 py-2.5">IP</th>
              <th class="px-3 py-2.5">{tr('Status')}</th>
              <th class="px-3 py-2.5">{tr('Attempts')}</th>
              <th class="px-3 py-2.5">{tr('Last User')}</th>
              <th class="px-3 py-2.5">{tr('Expires In')}</th>
              <th class="px-3 py-2.5 hidden md:table-cell">{tr('Last Seen')}</th>
              <th class="px-3 py-2.5 text-right">{tr('Action')}</th>
            </tr>
          </thead>
          <tbody class="divide-y sr-border">
            {#each entries as item (item.ip)}
              <tr>
                <td class="px-3 py-2.5 font-mono font-semibold whitespace-nowrap">{item.ip}</td>
                <td class="px-3 py-2.5 whitespace-nowrap">
                  {#if item.is_banned}
                    <span class="px-2 py-0.5 rounded-full text-[10px] font-semibold bg-rose-100 text-rose-800 dark:bg-rose-900/40 dark:text-rose-300">{tr('Banned')}</span>
                  {:else}
                    <span class="px-2 py-0.5 rounded-full text-[10px] font-semibold bg-amber-100 text-amber-800 dark:bg-amber-900/40 dark:text-amber-300">{tr('Watching')}</span>
                  {/if}
                </td>
                <td class="px-3 py-2.5 tabular-nums">{item.failed_attempts}</td>
                <td class="px-3 py-2.5 sr-muted">{item.last_username || '—'}</td>
                <td class="px-3 py-2.5 tabular-nums whitespace-nowrap">{item.is_banned ? formatRemaining(item.banned_until) : '—'}</td>
                <td class="px-3 py-2.5 hidden md:table-cell sr-muted whitespace-nowrap">{formatTime(item.last_failed_at)}</td>
                <td class="px-3 py-2.5 text-right whitespace-nowrap">
                  <button
                    type="button"
                    onclick={() => unban(item.ip)}
                    class="sr-btn-secondary px-2.5 py-1 rounded-lg font-medium text-emerald-700 dark:text-emerald-300"
                  >
                    {item.is_banned ? tr('Unban') : tr('Clear')}
                  </button>
                </td>
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
    {/if}
  </div>
</div>
