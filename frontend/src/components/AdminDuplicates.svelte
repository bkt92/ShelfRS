<script lang="ts">
  import { onMount } from 'svelte';
  import { api, formatBytes, type DuplicateBookItem, type DuplicateGroup } from '../api';
  import { tr } from '../i18n.svelte';
  import Icons from './Icons.svelte';

  let {
    notify,
    onOpenBook,
    onChanged,
  }: {
    notify: (kind: 'success' | 'error' | 'info', msg: string) => void;
    onOpenBook?: (bookId: number) => void;
    onChanged?: () => void;
  } = $props();

  let loading = $state(true);
  let groups = $state<DuplicateGroup[]>([]);
  let reasonFilter = $state<'all' | 'isbn' | 'title_author'>('all');
  let query = $state('');
  let selectedIds = $state<Set<number>>(new Set());
  let deletingIds = $state<Set<number>>(new Set());
  let bulkDeleting = $state(false);

  const totalGroups = $derived(groups.length);
  const totalDuplicates = $derived(
    groups.reduce((acc, g) => acc + Math.max(0, g.books.length - 1), 0)
  );
  const isbnGroupCount = $derived(groups.filter((g) => g.reason === 'isbn').length);
  const taGroupCount = $derived(groups.filter((g) => g.reason === 'title_author').length);

  const filteredGroups = $derived.by(() => {
    const q = query.trim().toLowerCase();
    return groups.filter((g) => {
      if (reasonFilter !== 'all' && g.reason !== reasonFilter) return false;
      if (!q) return true;
      if (g.key.toLowerCase().includes(q)) return true;
      return g.books.some(
        (b) =>
          b.title.toLowerCase().includes(q) ||
          b.author.toLowerCase().includes(q) ||
          b.isbn.toLowerCase().includes(q) ||
          String(b.id) === q
      );
    });
  });

  function suggestedKeepId(g: DuplicateGroup): number {
    if (g.books.length === 0) return -1;
    const sorted = [...g.books].sort((a, b) => {
      if (b.formats.length !== a.formats.length) return b.formats.length - a.formats.length;
      if (b.has_cover !== a.has_cover) return b.has_cover ? 1 : -1;
      if (b.max_size !== a.max_size) return b.max_size - a.max_size;
      return a.id - b.id;
    });
    return sorted[0].id;
  }

  function groupLabel(g: DuplicateGroup): string {
    if (g.reason === 'isbn') return `ISBN: ${g.key}`;
    const first = g.books[0];
    if (first) {
      return first.author ? `${first.title} — ${first.author}` : first.title;
    }
    return g.key.replace('||', ' — ');
  }

  async function loadDuplicates() {
    loading = true;
    try {
      const res = await api.adminDuplicates();
      groups = res.groups ?? [];
      const validIds = new Set(groups.flatMap((g) => g.books.map((b) => b.id)));
      selectedIds = new Set([...selectedIds].filter((id) => validIds.has(id)));
    } catch (e) {
      notify('error', e instanceof Error ? e.message : String(e));
    } finally {
      loading = false;
    }
  }

  onMount(() => {
    void loadDuplicates();
  });

  function toggleSelect(id: number) {
    const next = new Set(selectedIds);
    if (next.has(id)) next.delete(id);
    else next.add(id);
    selectedIds = next;
  }

  function selectExtrasInGroup(g: DuplicateGroup) {
    const keepId = suggestedKeepId(g);
    const next = new Set(selectedIds);
    for (const b of g.books) {
      if (b.id !== keepId) next.add(b.id);
    }
    selectedIds = next;
  }

  function clearGroupSelection(g: DuplicateGroup) {
    const next = new Set(selectedIds);
    for (const b of g.books) next.delete(b.id);
    selectedIds = next;
  }

  function selectAllExtras() {
    const next = new Set<number>();
    for (const g of filteredGroups) {
      const keepId = suggestedKeepId(g);
      for (const b of g.books) {
        if (b.id !== keepId) next.add(b.id);
      }
    }
    selectedIds = next;
  }

  function pruneDeleted(ids: Set<number>) {
    groups = groups
      .map((g) => ({ ...g, books: g.books.filter((b) => !ids.has(b.id)) }))
      .filter((g) => g.books.length >= 2);
    selectedIds = new Set([...selectedIds].filter((id) => !ids.has(id)));
  }

  async function deleteSingle(b: DuplicateBookItem) {
    if (!confirm(`${tr('Delete book')} "${b.title}" (#${b.id})?`)) return;
    deletingIds = new Set([...deletingIds, b.id]);
    try {
      await api.deleteBook(b.id);
      pruneDeleted(new Set([b.id]));
      notify('success', `${tr('Deleted')} "${b.title}"`);
      onChanged?.();
    } catch (e) {
      notify('error', e instanceof Error ? e.message : String(e));
    } finally {
      const next = new Set(deletingIds);
      next.delete(b.id);
      deletingIds = next;
    }
  }

  async function deleteSelected() {
    const ids = [...selectedIds];
    if (ids.length === 0) return;
    // Safety warning if any group would have ALL copies removed
    const fullyRemoved = groups.filter((g) => g.books.every((b) => selectedIds.has(b.id)));
    const msg =
      fullyRemoved.length > 0
        ? `${tr('Delete')} ${ids.length} ${tr('books')}? (${fullyRemoved.length} ${tr('group(s) will have all copies deleted')})`
        : `${tr('Delete')} ${ids.length} ${tr('selected duplicate books')}?`;
    if (!confirm(msg)) return;

    bulkDeleting = true;
    const removed = new Set<number>();
    let failed = 0;
    try {
      for (const id of ids) {
        try {
          await api.deleteBook(id);
          removed.add(id);
        } catch {
          failed++;
        }
      }
      if (removed.size > 0) {
        pruneDeleted(removed);
        onChanged?.();
      }
      if (failed > 0) {
        notify('error', `${tr('Deleted')} ${removed.size}, ${tr('failed')} ${failed}`);
      } else {
        notify('success', `${tr('Deleted')} ${removed.size} ${tr('duplicate books')}`);
      }
    } finally {
      bulkDeleting = false;
    }
  }
</script>

<div class="space-y-4">
  <!-- Header & KPI Summary -->
  <div class="sr-card p-4 sm:p-5 space-y-4">
    <div class="flex flex-wrap items-start justify-between gap-3">
      <div>
        <h2 class="font-editorial text-xl font-bold">{tr('Duplicate Books')}</h2>
        <p class="text-xs sr-muted mt-0.5">
          {tr('Find and clean up books sharing the same ISBN or title and author.')}
        </p>
      </div>
      <div class="flex flex-wrap items-center gap-2">
        {#if selectedIds.size > 0}
          <button
            type="button"
            onclick={() => (selectedIds = new Set())}
            class="sr-btn-secondary px-3 py-1.5 text-xs font-medium rounded-xl cursor-pointer"
          >
            {tr('Clear selection')} ({selectedIds.size})
          </button>
          <button
            type="button"
            disabled={bulkDeleting}
            onclick={deleteSelected}
            class="inline-flex items-center gap-1.5 px-3.5 py-1.5 text-xs font-semibold rounded-xl border border-rose-300 bg-rose-50 text-rose-700 hover:bg-rose-100 dark:border-rose-800 dark:bg-rose-950/40 dark:text-rose-300 dark:hover:bg-rose-950/60 cursor-pointer disabled:opacity-50"
          >
            <Icons name="trash" class="w-3.5 h-3.5" />
            {bulkDeleting ? tr('Deleting…') : `${tr('Delete selected')} (${selectedIds.size})`}
          </button>
        {:else if filteredGroups.length > 0}
          <button
            type="button"
            onclick={selectAllExtras}
            class="sr-btn-secondary px-3 py-1.5 text-xs font-semibold rounded-xl cursor-pointer"
          >
            {tr('Select extras to delete')}
          </button>
        {/if}
        <button
          type="button"
          disabled={loading}
          onclick={loadDuplicates}
          class="sr-accent-btn inline-flex items-center gap-1.5 px-3.5 py-1.5 text-xs font-semibold rounded-xl cursor-pointer disabled:opacity-50"
        >
          <Icons name="refresh" class="w-3.5 h-3.5 {loading ? 'animate-spin' : ''}" />
          {tr('Scan Again')}
        </button>
      </div>
    </div>

    <div class="grid grid-cols-2 sm:grid-cols-4 gap-2.5 text-xs">
      <div class="rounded-xl border sr-border bg-[var(--sr-surface-alt)]/50 px-3 py-2.5">
        <div class="sr-muted">{tr('Duplicate Groups')}</div>
        <div class="text-lg font-bold mt-0.5">{totalGroups}</div>
      </div>
      <div class="rounded-xl border sr-border bg-[var(--sr-surface-alt)]/50 px-3 py-2.5">
        <div class="sr-muted">{tr('Extra Copies')}</div>
        <div class="text-lg font-bold mt-0.5 {totalDuplicates > 0 ? 'text-amber-600 dark:text-amber-400' : 'text-emerald-600 dark:text-emerald-400'}">
          {totalDuplicates}
        </div>
      </div>
      <div class="rounded-xl border sr-border bg-[var(--sr-surface-alt)]/50 px-3 py-2.5">
        <div class="sr-muted">{tr('Matched by ISBN')}</div>
        <div class="text-lg font-bold mt-0.5">{isbnGroupCount}</div>
      </div>
      <div class="rounded-xl border sr-border bg-[var(--sr-surface-alt)]/50 px-3 py-2.5">
        <div class="sr-muted">{tr('Matched by Title + Author')}</div>
        <div class="text-lg font-bold mt-0.5">{taGroupCount}</div>
      </div>
    </div>

    <div class="flex flex-wrap items-center justify-between gap-2 pt-1">
      <div class="flex flex-wrap items-center gap-1.5">
        {#each [
          { id: 'all', label: `${tr('All')} (${totalGroups})` },
          { id: 'isbn', label: `ISBN (${isbnGroupCount})` },
          { id: 'title_author', label: `${tr('Title + Author')} (${taGroupCount})` },
        ] as f}
          <button
            type="button"
            onclick={() => (reasonFilter = f.id as 'all' | 'isbn' | 'title_author')}
            class="px-3 py-1 text-xs font-semibold rounded-full border cursor-pointer transition {reasonFilter === f.id ? 'sr-chip-active' : 'sr-btn-secondary'}"
          >
            {f.label}
          </button>
        {/each}
      </div>
      <div class="relative w-full sm:w-64">
        <Icons name="search" class="w-3.5 h-3.5 sr-muted absolute left-2.5 top-1/2 -translate-y-1/2 pointer-events-none" />
        <input
          type="text"
          bind:value={query}
          placeholder={tr('Filter by title, author, ISBN…')}
          class="sr-input w-full pl-8 pr-3 py-1.5 text-xs"
        />
      </div>
    </div>
  </div>

  <!-- Results -->
  {#if loading}
    <div class="sr-card p-8 text-center text-sm sr-muted">{tr('Scanning library for duplicates…')}</div>
  {:else if filteredGroups.length === 0}
    <div class="sr-card p-10 text-center space-y-2">
      <div class="inline-flex items-center justify-center w-10 h-10 rounded-full bg-emerald-100 text-emerald-700 dark:bg-emerald-900/40 dark:text-emerald-300">
        <Icons name="check" class="w-5 h-5" />
      </div>
      <div class="font-editorial text-lg font-bold">
        {groups.length === 0 ? tr('No duplicates found') : tr('No groups match your filter')}
      </div>
      <p class="text-xs sr-muted">
        {groups.length === 0
          ? tr('Your library has no books sharing the same ISBN or title and author.')
          : tr('Try clearing the search query or switching filter tabs.')}
      </p>
    </div>
  {:else}
    <div class="space-y-3">
      {#each filteredGroups as g (g.reason + ':' + g.key)}
        {@const keepId = suggestedKeepId(g)}
        {@const groupHasSelected = g.books.some((b) => selectedIds.has(b.id))}
        <div class="sr-card overflow-hidden">
          <div class="flex flex-wrap items-center justify-between gap-2 px-4 py-2.5 border-b sr-border bg-[var(--sr-surface-alt)]/55">
            <div class="flex flex-wrap items-center gap-2 min-w-0">
              <span class="px-2 py-0.5 text-[10px] font-semibold uppercase tracking-wide rounded-full {g.reason === 'isbn' ? 'bg-amber-100 text-amber-800 dark:bg-amber-900/40 dark:text-amber-300' : 'sr-badge-accent'}">
                {g.reason === 'isbn' ? 'ISBN' : tr('Title + Author')}
              </span>
              <span class="text-sm font-semibold truncate">{groupLabel(g)}</span>
              <span class="text-xs sr-muted">({g.books.length})</span>
            </div>
            <div class="flex items-center gap-1.5">
              {#if groupHasSelected}
                <button
                  type="button"
                  onclick={() => clearGroupSelection(g)}
                  class="sr-btn-secondary px-2.5 py-1 text-[11px] font-medium rounded-lg cursor-pointer"
                >
                  {tr('Clear')}
                </button>
              {/if}
              <button
                type="button"
                onclick={() => selectExtrasInGroup(g)}
                class="sr-btn-secondary px-2.5 py-1 text-[11px] font-semibold rounded-lg cursor-pointer"
              >
                {tr('Select extras')}
              </button>
            </div>
          </div>

          <div class="divide-y sr-border">
            {#each g.books as b (b.id)}
              {@const isKeep = b.id === keepId}
              {@const checked = selectedIds.has(b.id)}
              {@const busy = deletingIds.has(b.id) || (bulkDeleting && checked)}
              <div class="flex items-center gap-3 px-4 py-3 {checked ? 'bg-rose-50/50 dark:bg-rose-950/15' : ''}">
                <input
                  type="checkbox"
                  checked={checked}
                  onchange={() => toggleSelect(b.id)}
                  class="sr-accent-check rounded shrink-0 cursor-pointer"
                  aria-label={`${tr('Select')} ${b.title}`}
                />
                <div class="w-10 h-14 rounded-md overflow-hidden bg-[var(--sr-surface-alt)] border sr-border shrink-0">
                  {#if b.has_cover}
                    <img src={`/cover/${b.id}`} alt={b.title} loading="lazy" class="w-full h-full object-cover" />
                  {:else}
                    <div class="w-full h-full flex items-center justify-center text-[9px] sr-muted p-0.5 text-center leading-tight">
                      {tr('No cover')}
                    </div>
                  {/if}
                </div>
                <div class="flex-1 min-w-0">
                  <div class="flex flex-wrap items-center gap-1.5">
                    {#if onOpenBook}
                      <button
                        type="button"
                        onclick={() => onOpenBook?.(b.id)}
                        class="text-sm font-semibold text-left truncate hover:text-[var(--sr-accent-text)] hover:underline cursor-pointer"
                      >
                        {b.title}
                      </button>
                    {:else}
                      <span class="text-sm font-semibold truncate">{b.title}</span>
                    {/if}
                    <span class="text-[11px] font-mono sr-muted">#{b.id}</span>
                    {#if isKeep}
                      <span class="px-2 py-0.5 text-[10px] font-semibold rounded-full bg-emerald-100 text-emerald-800 dark:bg-emerald-900/40 dark:text-emerald-300">
                        {tr('Suggested keep')}
                      </span>
                    {/if}
                  </div>
                  <div class="flex flex-wrap items-center gap-x-3 gap-y-1 mt-1 text-xs sr-muted">
                    <span>{b.author || tr('Unknown Author')}</span>
                    {#if b.isbn}
                      <span class="font-mono text-[11px]">ISBN {b.isbn}</span>
                    {/if}
                    {#if b.formats.length > 0}
                      <span class="inline-flex flex-wrap gap-1">
                        {#each b.formats as fmt}
                          <span class="px-1.5 py-0.2 rounded border sr-border bg-[var(--sr-surface)] text-[10px] font-semibold">
                            {fmt}
                          </span>
                        {/each}
                      </span>
                    {:else}
                      <span class="text-[11px] italic">{tr('No format files')}</span>
                    {/if}
                    {#if b.max_size > 0}
                      <span class="text-[11px]">{formatBytes(b.max_size)}</span>
                    {/if}
                  </div>
                </div>
                <div class="flex items-center gap-1.5 shrink-0">
                  {#if onOpenBook}
                    <button
                      type="button"
                      onclick={() => onOpenBook?.(b.id)}
                      class="sr-btn-secondary inline-flex items-center gap-1 px-2.5 py-1.5 text-xs font-medium rounded-xl cursor-pointer"
                      title={tr('Open book details')}
                    >
                      <Icons name="eye" class="w-3.5 h-3.5" />
                      <span class="hidden sm:inline">{tr('Open')}</span>
                    </button>
                  {/if}
                  <button
                    type="button"
                    disabled={busy}
                    onclick={() => deleteSingle(b)}
                    class="inline-flex items-center gap-1 px-2.5 py-1.5 text-xs font-medium rounded-xl border border-rose-300 text-rose-600 dark:border-rose-800 dark:text-rose-400 hover:bg-rose-50 dark:hover:bg-rose-950/40 cursor-pointer disabled:opacity-50"
                    title={tr('Delete')}
                  >
                    <Icons name="trash" class="w-3.5 h-3.5" />
                    <span class="hidden sm:inline">{tr('Delete')}</span>
                  </button>
                </div>
              </div>
            {/each}
          </div>
        </div>
      {/each}
    </div>
  {/if}
</div>
