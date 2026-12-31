<script lang="ts">
  import { onMount } from 'svelte';
  import { api, type KosyncMeResponse } from '../api';
  import type { Book } from '../types';
  import { tr } from '../i18n.svelte';
  import Icons from './Icons.svelte';

  let {
    notify,
    onOpenBook,
    embedded = false,
  }: {
    notify: (kind: 'success' | 'error' | 'info', msg: string) => void;
    onOpenBook?: (bookId: number) => void;
    embedded?: boolean;
  } = $props();

  let info = $state<KosyncMeResponse | null>(null);
  let loading = $state(true);
  let refreshing = $state(false);
  let legacyPw = $state('');
  let newDeviceName = $state('');
  let createdSecret = $state<{ name: string; password: string } | null>(null);
  let editingId = $state<number | null>(null);
  let editingName = $state('');

  // Progress filters
  let progFilter = $state<'all' | 'linked' | 'unlinked'>('all');
  let progDeviceFilter = $state('all');
  let progSearch = $state('');

  // Manual document -> book linker
  let linkingDoc = $state<string | null>(null);
  let linkQuery = $state('');
  let linkResults = $state<Book[]>([]);
  let linkSearching = $state(false);
  let linkTimer: ReturnType<typeof setTimeout> | null = null;

  const isLocalhost = $derived.by(() => {
    const url = info?.server_url ?? '';
    return /:\/\/(localhost|127\.0\.0\.1|\[::1\])(:|\/|$)/i.test(url);
  });

  const unlinkedCount = $derived(
    (info?.progress ?? []).filter((p) => !p.book_id).length
  );

  const uniqueProgressDevices = $derived.by(() => {
    const s = new Set<string>();
    for (const p of info?.progress ?? []) {
      if (p.device) s.add(p.device);
    }
    return [...s].sort();
  });

  const filteredProgress = $derived.by(() => {
    const q = progSearch.trim().toLowerCase();
    return (info?.progress ?? []).filter((p) => {
      if (progFilter === 'linked' && !p.book_id) return false;
      if (progFilter === 'unlinked' && p.book_id) return false;
      if (progDeviceFilter !== 'all' && p.device !== progDeviceFilter) return false;
      if (q) {
        const hay = `${p.title ?? ''} ${p.document} ${p.device}`.toLowerCase();
        if (!hay.includes(q)) return false;
      }
      return true;
    });
  });

  async function refresh(silent = false) {
    if (!info) loading = true;
    else if (!silent) refreshing = true;
    try {
      info = await api.kosyncMe();
    } catch {
      if (!info) info = null;
    } finally {
      loading = false;
      refreshing = false;
    }
  }

  onMount(() => {
    void refresh();
  });

  async function copy(text: string, label: string) {
    try {
      if (navigator.clipboard && window.isSecureContext) {
        await navigator.clipboard.writeText(text);
        notify('success', `${tr('Copied')} ${label}`);
        return;
      }
      const ta = document.createElement('textarea');
      ta.value = text;
      ta.setAttribute('readonly', '');
      ta.style.position = 'fixed';
      ta.style.opacity = '0';
      document.body.appendChild(ta);
      ta.select();
      const ok = document.execCommand('copy');
      document.body.removeChild(ta);
      if (ok) notify('success', `${tr('Copied')} ${label}`);
      else notify('info', text);
    } catch {
      notify('info', text);
    }
  }

  async function addDevicePassword() {
    try {
      const name = newDeviceName.trim() || 'KOReader device';
      const res = await api.kosyncAddDevice(name);
      createdSecret = { name: res.name, password: res.password };
      newDeviceName = '';
      await refresh(true);
      notify('success', `${tr('Created sync password for')} ${res.name}`);
    } catch (e) {
      notify('error', e instanceof Error ? e.message : String(e));
    }
  }

  async function saveRename(id: number) {
    if (!editingName.trim()) return;
    try {
      await api.kosyncRenameDevice(id, editingName.trim());
      editingId = null;
      await refresh(true);
    } catch (e) {
      notify('error', e instanceof Error ? e.message : String(e));
    }
  }

  async function revokeDevice(id: number, name: string) {
    if (!confirm(`${tr('Revoke sync password for')} "${name}"?`)) return;
    try {
      await api.kosyncRevokeDevice(id);
      await refresh(true);
      notify('success', `${tr('Revoked')} ${name}`);
    } catch (e) {
      notify('error', e instanceof Error ? e.message : String(e));
    }
  }

  async function saveLegacyPassword() {
    if (!legacyPw.trim()) return;
    try {
      await api.kosyncSetup(legacyPw.trim());
      legacyPw = '';
      await refresh(true);
      notify('success', tr('KOReader sync password updated'));
    } catch (e) {
      notify('error', e instanceof Error ? e.message : String(e));
    }
  }

  async function createSendShelf() {
    try {
      await api.kosyncCreateSendShelf();
      await refresh(true);
      notify('success', tr('Send to device shelf ready'));
    } catch (e) {
      notify('error', e instanceof Error ? e.message : String(e));
    }
  }

  function openLinkPicker(doc: string) {
    if (linkingDoc === doc) {
      linkingDoc = null;
      return;
    }
    linkingDoc = doc;
    linkQuery = '';
    linkResults = [];
    void searchBooksForLink('');
  }

  async function searchBooksForLink(q: string) {
    linkSearching = true;
    try {
      const res = await api.catalog({ q: q.trim() || undefined, per_page: 8, sort: 'new' });
      linkResults = res.items;
    } catch {
      linkResults = [];
    } finally {
      linkSearching = false;
    }
  }

  function onLinkQueryInput() {
    if (linkTimer) clearTimeout(linkTimer);
    linkTimer = setTimeout(() => void searchBooksForLink(linkQuery), 220);
  }

  async function doLinkBook(doc: string, bk: Book) {
    const fmt = bk.formats?.[0]?.format?.toLowerCase();
    try {
      await api.kosyncLinkDocument(doc, bk.id, fmt);
      linkingDoc = null;
      notify('success', `${tr('Document linked to book')}: ${bk.title}`);
      await refresh(true);
    } catch (e) {
      notify('error', e instanceof Error ? e.message : String(e));
    }
  }

  async function doUnlinkBook(doc: string) {
    if (!confirm(tr('Unlink this hash from the book?'))) return;
    try {
      await api.kosyncUnlinkDocument(doc);
      notify('info', tr('Document unlinked'));
      await refresh(true);
    } catch (e) {
      notify('error', e instanceof Error ? e.message : String(e));
    }
  }

  async function doDeleteProgress(doc: string) {
    if (!confirm(tr('Delete this unlinked progress record?'))) return;
    try {
      await api.kosyncDeleteProgress(doc);
      if (linkingDoc === doc) linkingDoc = null;
      notify('success', tr('Unlinked record deleted'));
      await refresh(true);
    } catch (e) {
      notify('error', e instanceof Error ? e.message : String(e));
    }
  }

  async function doClearUnlinked() {
    if (unlinkedCount === 0) return;
    if (!confirm(`${tr('Delete all unlinked progress records')} (${unlinkedCount})?`)) return;
    try {
      const res = await api.kosyncClearUnlinkedProgress();
      linkingDoc = null;
      notify('success', `${tr('Deleted')} ${res.deleted} ${tr('unlinked record(s)')}`);
      await refresh(true);
    } catch (e) {
      notify('error', e instanceof Error ? e.message : String(e));
    }
  }

  function formatLocalTime(ts: number | null): string {
    if (!ts) return tr('never');
    const d = new Date(ts * 1000);
    const pad = (n: number) => String(n).padStart(2, '0');
    return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}`;
  }

  function formatAgo(ts: number | null): string {
    if (!ts) return tr('never');
    const diff = Math.max(0, Math.floor(Date.now() / 1000 - ts));
    if (diff < 60) return tr('just now');
    if (diff < 3600) return `${Math.floor(diff / 60)} ${tr('min ago')}`;
    if (diff < 86400) return `${Math.floor(diff / 3600)} ${tr('h ago')}`;
    return `${Math.floor(diff / 86400)} ${tr('d ago')}`;
  }

  function isRecent(ts: number | null): boolean {
    if (!ts) return false;
    return Date.now() / 1000 - ts < 86400; // active within 24h
  }

  function toggleDeviceFilter(dev: string) {
    progDeviceFilter = progDeviceFilter === dev ? 'all' : dev;
  }
</script>

{#if loading && !info}
  <div class="{embedded ? '' : 'pt-4 border-t sr-border'} text-xs sr-muted">{tr('Loading KOReader Sync…')}</div>
{:else if info}
  <div class="{embedded ? '' : 'pt-4 border-t sr-border'} space-y-5 text-sm">
    <!-- Header -->
    <div class="flex flex-wrap items-start justify-between gap-3">
      <div>
        <h3 class="font-editorial font-bold text-lg flex items-center gap-2">
          <Icons name="refresh" class="w-4 h-4 text-[var(--sr-accent-text)]" />
          <span>{tr('KOReader / Readest Sync')}</span>
        </h3>
        <p class="text-xs sr-muted mt-0.5">
          {tr('Auto-matches both KOReader and Readest progress hashes — no external plugin needed.')}
        </p>
      </div>
      <div class="flex items-center gap-2 shrink-0">
        <span class="px-2.5 py-0.5 text-[11px] rounded-full font-semibold {!info.enabled
          ? 'bg-rose-100 text-rose-700 dark:bg-rose-900/40 dark:text-rose-300'
          : info.registered
            ? 'bg-emerald-100 text-emerald-800 dark:bg-emerald-900/40 dark:text-emerald-300'
            : 'sr-card-alt sr-muted'}">
          {!info.enabled ? tr('Disabled') : info.registered ? tr('Active') : tr('Not Configured')}
        </span>
        <button
          type="button"
          onclick={() => void refresh()}
          disabled={refreshing}
          class="sr-btn-secondary inline-flex items-center gap-1 px-2.5 py-1 text-xs font-medium rounded-xl cursor-pointer disabled:opacity-50"
          title={tr('Refresh')}
        >
          <Icons name="refresh" class="w-3.5 h-3.5 {refreshing ? 'animate-spin' : ''}" />
          <span class="hidden sm:inline">{tr('Refresh')}</span>
        </button>
      </div>
    </div>

    <!-- Summary KPIs -->
    <div class="grid grid-cols-3 gap-2.5 text-xs">
      <div class="rounded-xl border sr-border bg-[var(--sr-surface-alt)]/55 px-3 py-2.5">
        <div class="sr-muted truncate">{tr('Device Keys')}</div>
        <div class="text-lg font-bold mt-0.5 flex items-baseline gap-1.5">
          <span>{info.passwords.length}</span>
          {#if info.legacy_registered}
            <span class="text-[10px] font-medium px-1.5 py-0.5 rounded bg-emerald-100 text-emerald-800 dark:bg-emerald-900/40 dark:text-emerald-300">+{tr('shared')}</span>
          {/if}
        </div>
      </div>
      <div class="rounded-xl border sr-border bg-[var(--sr-surface-alt)]/55 px-3 py-2.5">
        <div class="sr-muted truncate">{tr('Connected e-readers')}</div>
        <div class="text-lg font-bold mt-0.5">{info.devices.length}</div>
      </div>
      <div class="rounded-xl border sr-border bg-[var(--sr-surface-alt)]/55 px-3 py-2.5">
        <div class="sr-muted truncate">{tr('Synced Books')}</div>
        <div class="text-lg font-bold mt-0.5 flex items-baseline gap-1.5">
          <span>{info.progress.length}</span>
          {#if unlinkedCount > 0}
            <span class="text-[10px] font-semibold px-1.5 py-0.5 rounded bg-amber-100 text-amber-800 dark:bg-amber-900/40 dark:text-amber-300">{unlinkedCount} {tr('unlinked')}</span>
          {/if}
        </div>
      </div>
    </div>

    {#if isLocalhost}
      <div class="rounded-xl bg-amber-50 dark:bg-amber-950/30 border border-amber-200 dark:border-amber-800 px-3 py-2 text-[11px] text-amber-800 dark:text-amber-300">
        {tr('You are opening this via')} <code>localhost</code>. {tr('On your e-reader, replace it with your server LAN IP or domain.')}
      </div>
    {/if}

    <!-- Connection Details -->
    <div class="rounded-xl border sr-border bg-[var(--sr-surface-alt)]/50 p-3.5 text-xs space-y-2">
      <div class="flex items-center justify-between gap-2 font-mono">
        <span class="truncate"><span class="font-sans sr-muted font-medium">{tr('Sync URL')}:</span> {info.server_url}</span>
        <button type="button" onclick={() => copy(info!.server_url, 'URL')} class="sr-btn-secondary font-sans px-2 py-0.5 text-[11px] rounded-lg shrink-0 cursor-pointer">{tr('Copy')}</button>
      </div>
      <div class="flex items-center justify-between gap-2 font-mono">
        <span class="truncate"><span class="font-sans sr-muted font-medium">{tr('Username')}:</span> {info.username}</span>
        <button type="button" onclick={() => copy(info!.username, 'username')} class="sr-btn-secondary font-sans px-2 py-0.5 text-[11px] rounded-lg shrink-0 cursor-pointer">{tr('Copy')}</button>
      </div>
      <div class="text-[11px] sr-muted pt-1 border-t sr-border">
        {tr('Use Login (not Register) in KOReader or Readest. Download books from ShelfRS or OPDS for instant auto-matching.')}
      </div>
    </div>

    <!-- Per-device sync passwords -->
    <div class="space-y-2.5">
      <div class="flex items-center justify-between gap-2">
        <div class="text-xs font-semibold uppercase tracking-wide sr-muted">{tr('Device sync passwords')}</div>
      </div>
      <div class="flex gap-2">
        <input
          bind:value={newDeviceName}
          placeholder={tr('e.g. Kobo Libra 2, Boox Poke 5…')}
          class="sr-input flex-1 min-w-0 px-3 py-1.5 text-xs"
          onkeydown={(e) => { if (e.key === 'Enter') { e.preventDefault(); addDevicePassword(); } }}
        />
        <button
          type="button"
          disabled={!info.enabled}
          onclick={addDevicePassword}
          class="sr-accent-btn px-3.5 py-1.5 text-xs font-semibold rounded-xl disabled:opacity-50 shrink-0 cursor-pointer"
        >+ {tr('Add device')}</button>
      </div>

      {#if createdSecret}
        <div class="rounded-xl bg-emerald-50 dark:bg-emerald-950/30 border border-emerald-300 dark:border-emerald-800 p-3 text-xs space-y-1.5">
          <div class="font-medium text-emerald-800 dark:text-emerald-300">
            {tr('Save this password for')} <strong>{createdSecret.name}</strong> ({tr('shown once')}):
          </div>
          <div class="flex items-center justify-between gap-2 font-mono bg-white dark:bg-stone-900 rounded-lg px-2.5 py-1.5 border border-emerald-200 dark:border-emerald-800">
            <span class="select-all break-all">{createdSecret.password}</span>
            <button type="button" onclick={() => copy(createdSecret!.password, 'password')} class="sr-accent-btn font-sans px-2.5 py-1 text-[11px] font-semibold rounded-lg shrink-0 cursor-pointer">{tr('Copy')}</button>
          </div>
        </div>
      {/if}

      {#if info.passwords.length > 0}
        <div class="grid grid-cols-1 sm:grid-cols-2 gap-2">
          {#each info.passwords as d}
            <div class="rounded-xl border sr-border bg-[var(--sr-surface)] p-3 flex flex-col justify-between gap-2 text-xs">
              <div class="flex items-start justify-between gap-2 min-w-0">
                {#if editingId === d.id}
                  <div class="flex gap-1.5 flex-1 min-w-0">
                    <input bind:value={editingName} class="sr-input flex-1 min-w-0 px-2 py-1 text-xs" />
                    <button type="button" onclick={() => saveRename(d.id)} class="sr-accent-btn px-2 py-1 text-[11px] rounded-lg cursor-pointer">{tr('Save')}</button>
                    <button type="button" onclick={() => (editingId = null)} class="sr-btn-secondary px-2 py-1 text-[11px] rounded-lg cursor-pointer">{tr('Cancel')}</button>
                  </div>
                {:else}
                  <div class="min-w-0 flex-1">
                    <div class="flex items-center gap-1.5">
                      <span class="w-2 h-2 rounded-full shrink-0 {isRecent(d.last_used_at) ? 'bg-emerald-500' : d.last_used_at ? 'bg-amber-400' : 'bg-stone-300 dark:bg-stone-600'}"></span>
                      <span class="font-semibold truncate">{d.name}</span>
                    </div>
                    <div class="text-[11px] sr-muted mt-1 space-y-0.5">
                      {#if d.last_device}
                        <div class="truncate">{d.last_device}</div>
                      {/if}
                      <div title={formatLocalTime(d.last_used_at)}>
                        {tr('Last used')}: {d.last_used_at ? `${formatAgo(d.last_used_at)} (${formatLocalTime(d.last_used_at)})` : tr('never')}
                      </div>
                    </div>
                  </div>
                  <div class="flex items-center gap-1 shrink-0">
                    <button
                      type="button"
                      onclick={() => { editingId = d.id; editingName = d.name; }}
                      class="sr-btn-secondary p-1.5 rounded-lg cursor-pointer"
                      title={tr('Rename')}
                      aria-label={tr('Rename')}
                    >
                      <Icons name="edit" class="w-3.5 h-3.5" />
                    </button>
                    <button
                      type="button"
                      onclick={() => revokeDevice(d.id, d.name)}
                      class="p-1.5 rounded-lg border border-rose-200 dark:border-rose-900/60 text-rose-600 dark:text-rose-400 hover:bg-rose-50 dark:hover:bg-rose-950/30 cursor-pointer"
                      title={tr('Revoke')}
                      aria-label={tr('Revoke')}
                    >
                      <Icons name="trash" class="w-3.5 h-3.5" />
                    </button>
                  </div>
                {/if}
              </div>
            </div>
          {/each}
        </div>
      {:else}
        <div class="rounded-xl border border-dashed sr-border p-3 text-center text-xs sr-muted">
          {tr('No per-device passwords yet. Add one above for each reader so you can revoke devices individually.')}
        </div>
      {/if}

      <details class="text-xs">
        <summary class="cursor-pointer sr-muted hover:text-[var(--sr-ink)] select-none">
          {info.legacy_registered ? tr('Change shared sync password') : tr('Or set a custom shared password')}
        </summary>
        <div class="flex gap-2 mt-2">
          <input type="password" bind:value={legacyPw} placeholder={tr('Custom KOReader sync password')} class="sr-input flex-1 min-w-0 px-3 py-1.5 text-xs" />
          <button type="button" onclick={saveLegacyPassword} class="sr-btn-secondary px-3 py-1.5 text-xs font-semibold rounded-xl shrink-0 cursor-pointer">{tr('Save')}</button>
        </div>
      </details>
    </div>

    <!-- Connected e-reader devices (click to filter progress) -->
    {#if info.devices.length > 0}
      <div class="space-y-2 text-xs">
        <div class="text-xs font-semibold uppercase tracking-wide sr-muted">{tr('Connected e-readers')}</div>
        <div class="flex flex-wrap gap-1.5">
          {#each info.devices as dev}
            {@const selected = progDeviceFilter === dev.device}
            <button
              type="button"
              onclick={() => toggleDeviceFilter(dev.device)}
              class="inline-flex items-center gap-1.5 px-2.5 py-1.5 rounded-xl border text-xs transition cursor-pointer {selected ? 'sr-chip-active border-transparent' : 'sr-btn-secondary'}"
              title={formatLocalTime(dev.last_sync)}
            >
              <span class="w-1.5 h-1.5 rounded-full {isRecent(dev.last_sync) ? 'bg-emerald-500' : 'bg-stone-400'}"></span>
              <span class="font-semibold">{dev.device}</span>
              {#if dev.device_id === 'shelf-web'}
                <span class="px-1.5 py-0.2 rounded text-[9px] font-semibold bg-[var(--sr-accent-soft)] text-[var(--sr-accent-text)]">{tr('Server')}</span>
              {:else}
                <span class="px-1.5 py-0.2 rounded text-[9px] font-semibold bg-sky-100 text-sky-800 dark:bg-sky-900/40 dark:text-sky-300">{tr('Client')}</span>
              {/if}
              <span class="opacity-75">· {dev.books} {tr('books')} · {formatAgo(dev.last_sync)}</span>
            </button>
          {/each}
        </div>
      </div>
    {/if}

    <!-- Synced Progress List -->
    {#if info.progress.length > 0}
      <div class="space-y-2.5">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <div class="text-xs font-semibold uppercase tracking-wide sr-muted">{tr('Synced Books')} ({filteredProgress.length}/{info.progress.length})</div>
          <div class="flex flex-wrap items-center gap-1.5">
            {#each [
              { id: 'all', label: `${tr('All')} (${info.progress.length})` },
              { id: 'linked', label: `${tr('Linked')} (${info.progress.length - unlinkedCount})` },
              { id: 'unlinked', label: `${tr('Unlinked')} (${unlinkedCount})` },
            ] as f}
              <button
                type="button"
                onclick={() => (progFilter = f.id as 'all' | 'linked' | 'unlinked')}
                class="px-2.5 py-1 text-[11px] font-semibold rounded-full border cursor-pointer transition {progFilter === f.id ? 'sr-chip-active border-transparent' : 'sr-btn-secondary'}"
              >{f.label}</button>
            {/each}
            {#if unlinkedCount > 0}
              <button
                type="button"
                onclick={() => void doClearUnlinked()}
                class="inline-flex items-center gap-1 px-2.5 py-1 text-[11px] font-semibold rounded-full border border-rose-300 dark:border-rose-800 text-rose-600 dark:text-rose-400 hover:bg-rose-50 dark:hover:bg-rose-950/30 cursor-pointer"
                title={tr('Delete all unlinked progress records')}
              >
                <Icons name="trash" class="w-3 h-3" />
                <span>{tr('Clean unlinked')} ({unlinkedCount})</span>
              </button>
            {/if}
          </div>
        </div>

        <div class="flex flex-wrap gap-2">
          <input
            type="search"
            bind:value={progSearch}
            placeholder={tr('Filter by title, hash, or device…')}
            class="sr-input flex-1 min-w-[180px] px-3 py-1.5 text-xs"
          />
          {#if uniqueProgressDevices.length > 1}
            <select bind:value={progDeviceFilter} class="sr-input px-2.5 py-1.5 text-xs">
              <option value="all">{tr('All devices')}</option>
              {#each uniqueProgressDevices as d}
                <option value={d}>{d}</option>
              {/each}
            </select>
          {/if}
        </div>

        <div class="max-h-96 overflow-y-auto rounded-xl border sr-border bg-[var(--sr-surface)] divide-y sr-border text-xs">
          {#each filteredProgress as p}
            {@const pct = Math.min(100, Math.round(p.percentage * 100))}
            <div class="px-3.5 py-2.5 space-y-2">
              <div class="flex items-start justify-between gap-3">
                <div class="min-w-0 flex-1 space-y-1">
                  <div class="flex flex-wrap items-center gap-1.5 min-w-0">
                    {#if p.book_id && p.title}
                      <button
                        type="button"
                        onclick={() => onOpenBook?.(p.book_id!)}
                        class="font-semibold truncate text-left hover:text-[var(--sr-accent-text)] hover:underline max-w-full cursor-pointer"
                      >{p.title}</button>
                    {:else}
                      <span class="font-semibold text-amber-800 dark:text-amber-300 truncate">{tr('Unknown book (not linked)')}</span>
                      <span
                        class="font-mono text-[10px] sr-muted px-1.5 py-0.2 rounded bg-[var(--sr-surface-alt)] border sr-border shrink-0"
                        title={p.document}
                      >{p.document.slice(0, 8)}…</span>
                    {/if}
                  </div>
                  <div class="flex flex-wrap items-center gap-x-2 gap-y-0.5 text-[11px] sr-muted">
                    <span class="inline-flex items-center gap-1 font-medium text-[var(--sr-ink)]/80">
                      <span>{p.device}</span>
                      {#if p.device_id === 'shelf-web'}
                        <span class="px-1 py-0.2 rounded text-[9px] font-semibold bg-[var(--sr-accent-soft)] text-[var(--sr-accent-text)]">{tr('Server')}</span>
                      {:else}
                        <span class="px-1 py-0.2 rounded text-[9px] font-semibold bg-sky-100 text-sky-800 dark:bg-sky-900/40 dark:text-sky-300">{tr('Client')}</span>
                      {/if}
                    </span>
                    <span title={formatLocalTime(p.timestamp)}>· {formatAgo(p.timestamp)} ({formatLocalTime(p.timestamp)})</span>
                  </div>
                  <div class="h-1.5 max-w-xs rounded-full bg-[#e5dccd] dark:bg-[#312b24] overflow-hidden">
                    <div class="h-full rounded-full {pct >= 99 ? 'bg-emerald-500' : 'bg-amber-500'}" style="width: {pct}%"></div>
                  </div>
                </div>
                <div class="flex items-center gap-1.5 shrink-0 pt-0.5">
                  <span class="font-bold text-xs {pct >= 99 ? 'text-emerald-700 dark:text-emerald-400' : 'text-amber-700 dark:text-amber-400'}">{pct}%</span>
                  {#if p.book_id && p.device_id !== 'shelf-web'}
                    <button
                      type="button"
                      onclick={() => void doUnlinkBook(p.document)}
                      title={tr('Unlink hash from book (keeps book & progress)')}
                      aria-label={tr('Unlink')}
                      class="px-1.5 py-0.5 text-[11px] rounded text-stone-400 hover:text-rose-600 dark:hover:text-rose-400 hover:bg-rose-50 dark:hover:bg-rose-950/30 cursor-pointer"
                    >×</button>
                  {:else if !p.book_id}
                    <button
                      type="button"
                      onclick={() => openLinkPicker(p.document)}
                      class="sr-btn-secondary px-2.5 py-1 text-[11px] font-semibold rounded-lg cursor-pointer"
                    >{tr('Link to book')}</button>
                    <button
                      type="button"
                      onclick={() => void doDeleteProgress(p.document)}
                      title={tr('Delete this unlinked progress record')}
                      aria-label={tr('Delete')}
                      class="p-1.5 rounded-lg border border-rose-200 dark:border-rose-900/60 text-rose-600 dark:text-rose-400 hover:bg-rose-50 dark:hover:bg-rose-950/30 cursor-pointer"
                    >
                      <Icons name="trash" class="w-3.5 h-3.5" />
                    </button>
                  {/if}
                </div>
              </div>

              {#if linkingDoc === p.document}
                <div class="rounded-xl border sr-border bg-[var(--sr-surface-alt)]/55 p-2.5 space-y-2">
                  <div class="flex items-center gap-1.5">
                    <input
                      type="search"
                      bind:value={linkQuery}
                      oninput={onLinkQueryInput}
                      placeholder={tr('Search book to link…')}
                      class="sr-input flex-1 min-w-0 px-2.5 py-1 text-xs"
                    />
                    <button
                      type="button"
                      onclick={() => (linkingDoc = null)}
                      class="sr-btn-secondary px-2 py-1 text-[11px] rounded-lg cursor-pointer"
                    >{tr('Close')}</button>
                  </div>
                  {#if linkSearching}
                    <div class="text-[11px] sr-muted px-1">{tr('Searching…')}</div>
                  {:else if linkResults.length === 0}
                    <div class="text-[11px] sr-muted px-1">{tr('No books found')}</div>
                  {:else}
                    <div class="max-h-44 overflow-y-auto divide-y sr-border rounded-lg border sr-border bg-[var(--sr-surface)]">
                      {#each linkResults as bk (bk.id)}
                        <div class="px-2 py-1.5 flex items-center justify-between gap-2">
                          <div class="min-w-0 flex items-center gap-2">
                            <img src={`/cover/${bk.id}`} alt="" class="w-6 h-9 rounded object-cover shrink-0 bg-[var(--sr-surface-alt)]" loading="lazy" />
                            <div class="min-w-0">
                              <div class="font-medium truncate">{bk.title}</div>
                              <div class="text-[10px] sr-muted truncate">{bk.authors.map((a) => a.name).join(', ') || tr('Unknown Author')}</div>
                            </div>
                          </div>
                          <button
                            type="button"
                            onclick={() => void doLinkBook(p.document, bk)}
                            class="sr-accent-btn px-2.5 py-1 text-[11px] font-semibold rounded-lg shrink-0 cursor-pointer"
                          >{tr('Link')}</button>
                        </div>
                      {/each}
                    </div>
                  {/if}
                </div>
              {/if}
            </div>
          {:else}
            <div class="p-6 text-center sr-muted">{tr('No items found.')}</div>
          {/each}
        </div>
      </div>
    {/if}

    <!-- Send to device OPDS -->
    <div class="rounded-xl border sr-border bg-[var(--sr-surface-alt)]/50 p-3.5 text-xs space-y-2">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <div class="min-w-0">
          <div class="font-semibold text-sm">{tr('Send to device (OPDS catalog)')}</div>
          <p class="text-[11px] sr-muted mt-0.5">
            {tr('Add books to the dedicated "Send to device" shelf on the web, then open this OPDS URL on your e-reader to download only your queued books.')}
          </p>
        </div>
        {#if !info.send_shelf}
          <button type="button" onclick={createSendShelf} class="sr-accent-btn px-3 py-1.5 text-[11px] font-semibold rounded-xl shrink-0 cursor-pointer">+ {tr('Create shelf')}</button>
        {:else}
          <span class="px-2 py-0.5 rounded-full sr-badge-accent text-[11px] font-semibold shrink-0">{info.send_shelf.books} {tr('books')}</span>
        {/if}
      </div>
      <div class="flex items-center justify-between gap-2 font-mono text-[11px] rounded-lg border sr-border bg-[var(--sr-surface)] px-2.5 py-1.5">
        <span class="truncate">{info.opds_send_url}</span>
        <button type="button" onclick={() => copy(info!.opds_send_url, 'OPDS URL')} class="sr-btn-secondary font-sans px-2 py-0.5 rounded-lg shrink-0 cursor-pointer">{tr('Copy')}</button>
      </div>
    </div>
  </div>
{/if}
