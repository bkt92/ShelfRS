<script lang="ts">
  import { onMount } from 'svelte';
  import { api, type KosyncMeResponse } from '../api';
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
  let legacyPw = $state('');
  let newDeviceName = $state('');
  let createdSecret = $state<{ name: string; password: string } | null>(null);
  let editingId = $state<number | null>(null);
  let editingName = $state('');

  const isLocalhost = $derived.by(() => {
    const url = info?.server_url ?? '';
    return /:\/\/(localhost|127\.0\.0\.1|\[::1\])(:|\/|$)/i.test(url);
  });

  async function refresh() {
    loading = true;
    try {
      info = await api.kosyncMe();
    } catch {
      info = null;
    } finally {
      loading = false;
    }
  }

  onMount(() => {
    void refresh();
  });

  async function copy(text: string, label: string) {
    try {
      await navigator.clipboard.writeText(text);
      notify('success', `${tr('Copied')} ${label}`);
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
      await refresh();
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
      await refresh();
    } catch (e) {
      notify('error', e instanceof Error ? e.message : String(e));
    }
  }

  async function revokeDevice(id: number, name: string) {
    if (!confirm(`Revoke sync password for "${name}"?`)) return;
    try {
      await api.kosyncRevokeDevice(id);
      await refresh();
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
      await refresh();
      notify('success', tr('KOReader sync password updated'));
    } catch (e) {
      notify('error', e instanceof Error ? e.message : String(e));
    }
  }

  async function createSendShelf() {
    try {
      await api.kosyncCreateSendShelf();
      await refresh();
      notify('success', tr('Send to device shelf ready'));
    } catch (e) {
      notify('error', e instanceof Error ? e.message : String(e));
    }
  }

  function formatRelative(ts: number | null): string {
    if (!ts) return 'never';
    const d = new Date(ts * 1000);
    return d.toISOString().slice(0, 16).replace('T', ' ');
  }
</script>

{#if loading && !info}
  <div class="{embedded ? '' : 'pt-4 border-t sr-border'} text-xs sr-muted">{tr('Loading KOReader Sync…')}</div>
{:else if info}
  <div class="{embedded ? '' : 'pt-4 border-t sr-border'} space-y-4 text-sm">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <div>
        <h4 class="font-semibold flex items-center gap-2">
          <Icons name="refresh" class="w-4 h-4 text-amber-700" />
          KOReader Sync
        </h4>
        <p class="text-[11px] text-stone-500">
          {tr('Works with KOReader built-in Progress sync & OPDS — no external plugin needed.')}
        </p>
      </div>
      <span class="px-2 py-0.5 text-[11px] rounded-full font-medium {!info.enabled
        ? 'bg-rose-100 text-rose-700 dark:bg-rose-900/40 dark:text-rose-300'
        : info.registered
          ? 'bg-emerald-100 text-emerald-800 dark:bg-emerald-900/40 dark:text-emerald-300'
          : 'bg-stone-100 text-stone-600 dark:bg-stone-800 dark:text-stone-400'}">
        {!info.enabled ? tr('Disabled') : info.registered ? tr('Active') : tr('Not Configured')}
      </span>
    </div>

    {#if isLocalhost}
      <div class="rounded-lg bg-amber-50 dark:bg-amber-950/30 border border-amber-200 dark:border-amber-800 px-3 py-2 text-[11px] text-amber-800 dark:text-amber-300">
        You are opening this via <code>localhost</code>. On your e-reader, replace it with your server LAN IP or domain.
      </div>
    {/if}

    <!-- Connection info -->
    <div class="rounded-xl bg-stone-50 dark:bg-stone-800/70 p-3 text-xs space-y-1.5 font-mono">
      <div class="flex items-center justify-between gap-2">
        <span class="truncate"><span class="text-stone-500">Sync URL:</span> {info.server_url}</span>
        <button type="button" onclick={() => copy(info!.server_url, 'URL')} class="font-sans text-[11px] text-orange-800 dark:text-amber-400 hover:underline shrink-0">{tr('Copy')}</button>
      </div>
      <div class="flex items-center justify-between gap-2">
        <span class="truncate"><span class="text-stone-500">{tr('Username')}:</span> {info.username}</span>
        <button type="button" onclick={() => copy(info!.username, 'username')} class="font-sans text-[11px] text-orange-800 dark:text-amber-400 hover:underline shrink-0">{tr('Copy')}</button>
      </div>
    </div>

    <!-- Per-device sync passwords -->
    <div class="space-y-2">
      <div class="text-xs font-semibold text-stone-600 dark:text-stone-300">{tr('Device sync passwords')}</div>
      <div class="flex gap-2">
        <input
          bind:value={newDeviceName}
          placeholder="e.g. Kobo Libra 2, Boox Poke 5…"
          class="flex-1 min-w-0 px-3 py-1.5 text-xs rounded-lg border border-stone-300 dark:border-stone-700 bg-transparent"
          onkeydown={(e) => { if (e.key === 'Enter') { e.preventDefault(); addDevicePassword(); } }}
        />
        <button
          type="button"
          disabled={!info.enabled}
          onclick={addDevicePassword}
          class="px-3 py-1.5 text-xs font-medium rounded-lg bg-orange-800 dark:bg-amber-600 text-white hover:bg-orange-900 dark:hover:bg-amber-700 disabled:opacity-50 shrink-0"
        >+ {tr('Add device')}</button>
      </div>

      {#if createdSecret}
        <div class="rounded-xl bg-emerald-50 dark:bg-emerald-950/30 border border-emerald-300 dark:border-emerald-800 p-3 text-xs space-y-1">
          <div class="font-medium text-emerald-800 dark:text-emerald-300">
            Save this password for <strong>{createdSecret.name}</strong> (shown once):
          </div>
          <div class="flex items-center justify-between gap-2 font-mono bg-white dark:bg-stone-900 rounded-lg px-2.5 py-1.5 border border-emerald-200 dark:border-emerald-800">
            <span>{createdSecret.password}</span>
            <button type="button" onclick={() => copy(createdSecret!.password, 'password')} class="font-sans text-orange-800 dark:text-amber-400 hover:underline">{tr('Copy')}</button>
          </div>
        </div>
      {/if}

      {#if info.passwords.length > 0}
        <div class="rounded-xl border border-stone-200 dark:border-stone-800 divide-y divide-stone-200 dark:divide-stone-800 text-xs">
          {#each info.passwords as d}
            <div class="px-3 py-2 flex items-center justify-between gap-2">
              <div class="min-w-0 flex-1">
                {#if editingId === d.id}
                  <div class="flex gap-1.5">
                    <input bind:value={editingName} class="px-2 py-0.5 text-xs rounded border border-stone-300 dark:border-stone-700 bg-transparent" />
                    <button type="button" onclick={() => saveRename(d.id)} class="text-orange-800 hover:underline">{tr('Save')}</button>
                    <button type="button" onclick={() => (editingId = null)} class="text-stone-400 hover:underline">{tr('Cancel')}</button>
                  </div>
                {:else}
                  <div class="font-medium truncate">{d.name}</div>
                  <div class="text-[11px] text-stone-400">
                    {d.last_device ? `${d.last_device} · ` : ''}{tr('Last used')}: {formatRelative(d.last_used_at)}
                  </div>
                {/if}
              </div>
              {#if editingId !== d.id}
                <div class="flex gap-2 shrink-0">
                  <button type="button" onclick={() => { editingId = d.id; editingName = d.name; }} class="text-stone-500 hover:text-orange-800">Rename</button>
                  <button type="button" onclick={() => revokeDevice(d.id, d.name)} class="text-rose-600 dark:text-rose-400 hover:underline">Revoke</button>
                </div>
              {/if}
            </div>
          {/each}
        </div>
      {/if}
    </div>

    <!-- Custom password (legacy single password) -->
    <details class="text-xs">
      <summary class="cursor-pointer text-stone-500 hover:text-stone-700 dark:hover:text-stone-300">
        {info.legacy_registered ? tr('Change shared sync password') : tr('Or set a custom shared password')}
      </summary>
      <div class="flex gap-2 mt-2">
        <input type="password" bind:value={legacyPw} placeholder="Custom KOReader sync password" class="flex-1 min-w-0 px-3 py-1.5 text-xs rounded-lg border border-stone-300 dark:border-stone-700 bg-transparent" />
        <button type="button" onclick={saveLegacyPassword} class="px-3 py-1.5 text-xs font-medium rounded-lg border border-stone-300 dark:border-stone-700 hover:bg-stone-100 dark:hover:bg-stone-800 shrink-0">Save</button>
      </div>
    </details>

    <!-- Send to device OPDS -->
    <div class="rounded-xl bg-stone-50 dark:bg-stone-800/50 border border-stone-200 dark:border-stone-800 p-3 text-xs space-y-1.5">
      <div class="flex items-center justify-between gap-2">
        <span class="font-semibold">{tr('Send to device (OPDS catalog)')}</span>
        {#if !info.send_shelf}
          <button type="button" onclick={createSendShelf} class="text-orange-800 dark:text-amber-400 font-medium hover:underline">+ {tr('Create shelf')}</button>
        {:else}
          <span class="text-stone-500">{info.send_shelf.books} {tr('books')}</span>
        {/if}
      </div>
      <div class="flex items-center justify-between gap-2 font-mono text-[11px] text-stone-600 dark:text-stone-400">
        <span class="truncate">{info.opds_send_url}</span>
        <button type="button" onclick={() => copy(info!.opds_send_url, 'OPDS URL')} class="font-sans text-orange-800 dark:text-amber-400 hover:underline shrink-0">Copy</button>
      </div>
    </div>

    <!-- Connected e-reader devices -->
    {#if info.devices.length > 0}
      <div class="space-y-1.5 text-xs">
        <div class="font-semibold text-stone-600 dark:text-stone-300">{tr('Connected e-readers')}</div>
        <div class="flex flex-wrap gap-1.5">
          {#each info.devices as dev}
            <span class="px-2.5 py-1 rounded-full bg-stone-100 dark:bg-stone-800 text-stone-700 dark:text-stone-300">
              {dev.device} · {dev.books} {tr('books')} · {formatRelative(dev.last_sync)}
            </span>
          {/each}
        </div>
      </div>
    {/if}

    <!-- Synced progress -->
    {#if info.progress.length > 0}
      <div class="max-h-40 overflow-y-auto rounded-xl border border-stone-200 dark:border-stone-800 divide-y divide-stone-200 dark:divide-stone-800 text-xs">
        {#each info.progress as p}
          <div class="px-3 py-2 flex items-center justify-between gap-2">
            <div class="min-w-0 flex-1">
              {#if p.book_id && p.title}
                <button
                  type="button"
                  onclick={() => onOpenBook?.(p.book_id!)}
                  class="font-medium truncate block text-left hover:text-orange-800 dark:hover:text-amber-500 hover:underline max-w-full"
                >{p.title}</button>
              {:else}
                <div class="font-mono truncate">{p.document}</div>
              {/if}
              <div class="text-[11px] text-stone-400">{p.device} · {formatRelative(p.timestamp)}</div>
            </div>
            <span class="font-semibold text-orange-800 dark:text-amber-400 shrink-0">{Math.round(p.percentage * 100)}%</span>
          </div>
        {/each}
      </div>
    {/if}
  </div>
{/if}
