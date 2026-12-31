<script lang="ts">
  import { onMount } from 'svelte';
  import { api, formatBytes, type PerfStatusResponse } from '../api';
  import { tr } from '../i18n.svelte';

  let {
    notify,
  }: {
    notify: (kind: 'success' | 'error' | 'info', msg: string) => void;
  } = $props();

  let status = $state<PerfStatusResponse | null>(null);
  let loading = $state(true);
  let testQ = $state('');
  let testHits = $state<{ book_id: number; title: string; authors: string; snippet: string }[] | null>(null);
  let searching = $state(false);

  async function load() {
    loading = true;
    try {
      status = await api.adminGetPerf();
    } catch (e) {
      notify('error', e instanceof Error ? e.message : String(e));
    } finally {
      loading = false;
    }
  }

  onMount(() => {
    void load();
  });

  async function updateToggle(patch: {
    network_share_mode?: boolean;
    local_cover_cache?: boolean;
    async_book_relocate?: boolean;
  }) {
    try {
      await api.adminSavePerf(patch);
      await load();
      notify('success', tr('Performance settings updated'));
    } catch (e) {
      notify('error', e instanceof Error ? e.message : String(e));
    }
  }

  async function warmCovers() {
    try {
      await api.adminWarmCovers();
      notify('info', tr('Cover cache warm-up started in background (see Tasks tab).'));
      setTimeout(() => void load(), 1500);
    } catch (e) {
      notify('error', e instanceof Error ? e.message : String(e));
    }
  }

  async function clearCovers() {
    try {
      const res = await api.adminClearCovers();
      notify('success', `${tr('Cleared')} ${res.removed} cached cover(s)`);
      await load();
    } catch (e) {
      notify('error', e instanceof Error ? e.message : String(e));
    }
  }

  async function reindexFts(force: boolean) {
    try {
      await api.adminReindexFts(force);
      notify('info', force ? tr('Full FTS rebuild started in background.') : tr('FTS indexing started in background.'));
      setTimeout(() => void load(), 1500);
    } catch (e) {
      notify('error', e instanceof Error ? e.message : String(e));
    }
  }

  async function clearFts() {
    if (!confirm('Clear the entire full-text search index?')) return;
    try {
      await api.adminClearFts();
      notify('success', tr('FTS index cleared'));
      await load();
    } catch (e) {
      notify('error', e instanceof Error ? e.message : String(e));
    }
  }

  async function runTest() {
    if (!testQ.trim()) return;
    searching = true;
    try {
      const res = await api.searchFts(testQ.trim(), 10);
      testHits = res.items;
    } catch (e) {
      notify('error', e instanceof Error ? e.message : String(e));
    } finally {
      searching = false;
    }
  }
</script>

<div class="space-y-6">
  {#if loading && !status}
    <p class="text-sm sr-muted">{tr('Loading…')}</p>
  {:else if status}
    <!-- SMB / NFS Network Share Mode -->
    <section class="sr-card p-5 space-y-4">
      <div>
        <h2 class="text-base font-semibold">{tr('SMB / NFS Performance Mode')}</h2>
        <p class="text-xs sr-muted mt-0.5">
          {tr('Optimize ShelfRS when your Calibre library lives on Samba/SMB or NFS network storage (keeps database locks safe and moves slow file I/O off the UI thread).')}
        </p>
      </div>

      <div class="space-y-3 text-sm">
        <label class="flex items-start gap-3 p-3 rounded-xl border border-stone-200 dark:border-stone-800 cursor-pointer hover:border-amber-600">
          <input
            type="checkbox"
            checked={status.network_share_mode}
            onchange={() => updateToggle({ network_share_mode: !status!.network_share_mode })}
            class="mt-1 rounded accent-orange-800 dark:accent-amber-500"
          />
          <div>
            <div class="font-medium">{tr('Network Share Mode (SMB / NFS)')}</div>
            <div class="text-xs sr-muted">
              {tr('Disables SQLite mmap (prevents hangs/SIGBUS on NFS), widens busy timeout to 15s, raises SQLite read cache to 64 MB, and enables local cover cache + async file moves.')}
            </div>
          </div>
        </label>

        <label class="flex items-start gap-3 p-3 rounded-xl border border-stone-200 dark:border-stone-800 cursor-pointer hover:border-amber-600">
          <input
            type="checkbox"
            checked={status.local_cover_cache}
            onchange={() => updateToggle({ local_cover_cache: !status!.local_cover_cache })}
            class="mt-1 rounded accent-orange-800 dark:accent-amber-500"
          />
          <div class="flex-1 min-w-0">
            <div class="flex flex-wrap items-center justify-between gap-2">
              <span class="font-medium">{tr('Local SSD Cover Cache')}</span>
              <span class="text-xs font-mono sr-muted">{status.cover_cache.files} files · {formatBytes(status.cover_cache.bytes)}</span>
            </div>
            <div class="text-xs sr-muted">
              {tr('Caches book covers on local disk beside app.db so grid browsing never reads cover.jpg over SMB/NFS.')}
            </div>
          </div>
        </label>

        <div class="flex flex-wrap gap-2 pl-1">
          <button type="button" onclick={warmCovers} class="px-3 py-1.5 text-xs font-medium rounded-xl sr-accent-btn">
            {tr('Warm Cover Cache (Background)')}
          </button>
          <button type="button" onclick={clearCovers} class="px-3 py-1.5 text-xs font-medium rounded-xl border border-stone-300 dark:border-stone-700 hover:bg-stone-100 dark:hover:bg-stone-800">
            {tr('Clear Cache')}
          </button>
        </div>

        <label class="flex items-start gap-3 p-3 rounded-xl border border-stone-200 dark:border-stone-800 cursor-pointer hover:border-amber-600">
          <input
            type="checkbox"
            checked={status.async_book_relocate}
            onchange={() => updateToggle({ async_book_relocate: !status!.async_book_relocate })}
            class="mt-1 rounded accent-orange-800 dark:accent-amber-500"
          />
          <div>
            <div class="font-medium">{tr('Async Folder Rename & Metadata Sync')}</div>
            <div class="text-xs sr-muted">
              {tr('When editing a book title or author, saves metadata.db immediately and moves/renames library folders + writes metadata.opf in the background without blocking the UI.')}
            </div>
          </div>
        </label>
      </div>
    </section>

    <!-- Full-Text Search (SQLite FTS5) -->
    <section class="sr-card p-5 space-y-4">
      <div class="flex flex-wrap items-start justify-between gap-2">
        <div>
          <h2 class="text-base font-semibold">{tr('Full-Text Search (Inside Books — FTS5)')}</h2>
          <p class="text-xs sr-muted mt-0.5">
            {tr('Local SQLite FTS5 index beside app.db (does NOT modify Calibre metadata.db). Fast even when books live on SMB/NFS. Supports EPUB, FB2, TXT, MD, HTML, and text PDFs.')}
          </p>
        </div>
        <div class="text-right text-xs font-mono sr-muted">
          <div>{status.fts.indexed_books} / {status.fts.total_books} books</div>
          <div>{formatBytes(status.fts.db_bytes)}</div>
        </div>
      </div>

      <div class="flex flex-wrap gap-2">
        <button type="button" onclick={() => reindexFts(false)} class="px-3.5 py-1.5 text-xs font-semibold rounded-xl sr-accent-btn">
          {tr('Index New Books (Background)')}
        </button>
        <button type="button" onclick={() => reindexFts(true)} class="px-3.5 py-1.5 text-xs font-medium rounded-xl border border-stone-300 dark:border-stone-700 hover:bg-stone-100 dark:hover:bg-stone-800">
          {tr('Rebuild Entire Index')}
        </button>
        <button type="button" onclick={clearFts} class="px-3 py-1.5 text-xs font-medium rounded-xl text-rose-600 dark:text-rose-400 border border-rose-300 dark:border-rose-800 hover:bg-rose-50 dark:hover:bg-rose-950/30">
          {tr('Clear Index')}
        </button>
        <button type="button" onclick={load} class="px-3 py-1.5 text-xs rounded-xl border border-stone-300 dark:border-stone-700">
          {tr('Refresh Stats')}
        </button>
      </div>

      <div class="pt-3 border-t border-stone-100 dark:border-stone-800 space-y-2">
        <div class="flex gap-2">
          <input
            bind:value={testQ}
            placeholder={tr('Test search phrase inside books…')}
            class="flex-1 max-w-sm px-3 py-1.5 text-xs rounded-xl border border-[var(--sr-border-strong)] bg-transparent focus:outline-none focus:border-[var(--sr-accent)]"
            onkeydown={(e) => { if (e.key === 'Enter') runTest(); }}
          />
          <button type="button" onclick={runTest} disabled={searching} class="px-3 py-1.5 text-xs rounded-xl border border-stone-300 dark:border-stone-700 hover:bg-stone-100 dark:hover:bg-stone-800">
            {searching ? '…' : tr('Search')}
          </button>
        </div>
        {#if testHits}
          <div class="rounded-xl border border-stone-200 dark:border-stone-800 divide-y divide-stone-200 dark:divide-stone-800 text-xs max-h-56 overflow-y-auto">
            {#each testHits as hit}
              <div class="p-3 space-y-1">
                <div class="font-semibold">{hit.title} <span class="font-normal sr-muted">— {hit.authors}</span></div>
                <div class="text-stone-600 dark:text-stone-300 leading-relaxed fts-snippet">{@html hit.snippet}</div>
              </div>
            {:else}
              <div class="p-3 sr-muted">{tr('No matches inside indexed books.')}</div>
            {/each}
          </div>
        {/if}
      </div>
    </section>
  {/if}
</div>

<style>
  :global(.fts-snippet mark) {
    background-color: rgb(253 224 71 / 0.65);
    color: inherit;
    padding: 0 2px;
    border-radius: 3px;
  }
</style>
