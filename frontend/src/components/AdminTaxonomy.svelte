<script lang="ts">
  import { onMount } from 'svelte';
  import { api } from '../api';
  import type { Book } from '../types';
  import { tr } from '../i18n.svelte';
  import Icons from './Icons.svelte';

  type TaxonomyKind = 'authors' | 'tags' | 'series' | 'publishers' | 'languages' | 'ratings';
  type TaxonomyRow = { id: number; name: string; raw: string; count: number };
  type AssignedBook = { id: number; title: string; has_cover: boolean; authors: string };

  let {
    notify,
    onChanged,
  }: {
    notify: (kind: 'success' | 'error' | 'info', msg: string) => void;
    onChanged?: () => void;
  } = $props();

  const tabs: { id: TaxonomyKind; label: string; icon: string; placeholder: string; hint: string }[] = [
    { id: 'authors', label: 'Authors', icon: 'user', placeholder: 'e.g. Frank Herbert', hint: 'Renaming updates all linked books (or merges if the name already exists).' },
    { id: 'tags', label: 'Categories / Tags', icon: 'tag', placeholder: 'e.g. Science Fiction', hint: 'Deleting removes the tag from every book that had it.' },
    { id: 'series', label: 'Series', icon: 'layers', placeholder: 'e.g. Dune Chronicles', hint: 'Each book belongs to at most one series.' },
    { id: 'publishers', label: 'Publishers', icon: 'building', placeholder: 'e.g. Ace Books', hint: 'Each book has at most one publisher.' },
    { id: 'languages', label: 'Languages', icon: 'globe', placeholder: 'e.g. eng, vie, jpn, fra', hint: 'Use ISO 639 codes (e.g. vie, eng, jpn).' },
    { id: 'ratings', label: 'Ratings', icon: 'star', placeholder: '1–5 stars', hint: 'Stored in Calibre scale (1★=2 … 5★=10). Each book has one rating.' },
  ];

  let kind = $state<TaxonomyKind>('authors');
  let items = $state<TaxonomyRow[]>([]);
  let loading = $state(true);
  let filter = $state('');
  let newValue = $state('');
  let newRating = $state('5');
  let creating = $state(false);

  // Inline rename
  let editingId = $state<number | null>(null);
  let editValue = $state('');
  let savingId = $state<number | null>(null);

  // Selected item for book assignment panel
  let selectedItem = $state<TaxonomyRow | null>(null);
  let assignedBooks = $state<AssignedBook[]>([]);
  let booksLoading = $state(false);
  let bookSearch = $state('');
  let searchResults = $state<Book[]>([]);
  let searchingBooks = $state(false);
  let searchTimer: ReturnType<typeof setTimeout> | null = null;

  const activeTab = $derived(tabs.find((t) => t.id === kind) ?? tabs[0]);

  const filteredItems = $derived.by(() => {
    const q = filter.trim().toLowerCase();
    if (!q) return items;
    return items.filter(
      (it) => it.name.toLowerCase().includes(q) || it.raw.toLowerCase().includes(q)
    );
  });

  const assignedIdSet = $derived(new Set(assignedBooks.map((b) => b.id)));

  async function loadKind(nextKind: TaxonomyKind = kind, keepSelectionId?: number) {
    kind = nextKind;
    loading = true;
    try {
      const res = await api.adminListTaxonomy(nextKind);
      items = res.items;
      if (keepSelectionId) {
        selectedItem = items.find((x) => x.id === keepSelectionId) ?? null;
      } else if (selectedItem) {
        selectedItem = items.find((x) => x.id === selectedItem?.id) ?? null;
      }
      if (selectedItem) {
        await loadAssignedBooks(selectedItem.id);
      } else {
        assignedBooks = [];
      }
    } catch (e) {
      notify('error', e instanceof Error ? e.message : 'Failed loading items');
    } finally {
      loading = false;
    }
  }

  async function switchKind(nextKind: TaxonomyKind) {
    editingId = null;
    selectedItem = null;
    assignedBooks = [];
    filter = '';
    newValue = '';
    bookSearch = '';
    searchResults = [];
    await loadKind(nextKind);
  }

  async function loadAssignedBooks(id: number) {
    booksLoading = true;
    try {
      const res = await api.adminListTaxonomyBooks(kind, id);
      assignedBooks = res.items;
    } catch (e) {
      notify('error', e instanceof Error ? e.message : 'Failed loading books');
    } finally {
      booksLoading = false;
    }
  }

  async function selectRow(row: TaxonomyRow) {
    selectedItem = row;
    bookSearch = '';
    searchResults = [];
    await loadAssignedBooks(row.id);
  }

  async function createItem(e: SubmitEvent) {
    e.preventDefault();
    const val = kind === 'ratings' ? newRating : newValue.trim();
    if (!val) return;
    creating = true;
    try {
      const res = await api.adminCreateTaxonomy(kind, val);
      newValue = '';
      notify('success', res.created ? 'Created' : 'Already exists — selected');
      await loadKind(kind, res.id);
      onChanged?.();
    } catch (err) {
      notify('error', err instanceof Error ? err.message : 'Create failed');
    } finally {
      creating = false;
    }
  }

  function startEdit(row: TaxonomyRow) {
    editingId = row.id;
    editValue = kind === 'ratings' ? String(Math.round(Number(row.raw) / 2)) : row.raw;
  }

  async function saveRename(row: TaxonomyRow) {
    const val = editValue.trim();
    if (!val) return;
    savingId = row.id;
    try {
      const res = await api.adminRenameTaxonomy(kind, row.id, val);
      editingId = null;
      if (res.merged) {
        notify('success', `Merged into existing item (${res.affected_books} book(s) updated)`);
      } else {
        notify('success', `Updated (${res.affected_books} book(s) updated)`);
      }
      await loadKind(kind, res.id);
      onChanged?.();
    } catch (err) {
      notify('error', err instanceof Error ? err.message : 'Rename failed');
    } finally {
      savingId = null;
    }
  }

  async function deleteItem(row: TaxonomyRow) {
    const msg =
      row.count > 0
        ? `Delete "${row.name}"? It will be removed from ${row.count} book(s). The books themselves will NOT be deleted.`
        : `Delete "${row.name}"?`;
    if (!confirm(msg)) return;
    try {
      const res = await api.adminDeleteTaxonomy(kind, row.id);
      notify('success', `Deleted (removed from ${res.affected_books} book(s))`);
      if (selectedItem?.id === row.id) {
        selectedItem = null;
        assignedBooks = [];
      }
      await loadKind(kind);
      onChanged?.();
    } catch (err) {
      notify('error', err instanceof Error ? err.message : 'Delete failed');
    }
  }

  function onBookSearchInput() {
    if (searchTimer) clearTimeout(searchTimer);
    const q = bookSearch.trim();
    if (!q) {
      searchResults = [];
      return;
    }
    searchTimer = setTimeout(async () => {
      searchingBooks = true;
      try {
        const res = await api.catalog({ q, per_page: 12, page: 1, library_id: 'all' });
        searchResults = res.items;
      } catch {
        searchResults = [];
      } finally {
        searchingBooks = false;
      }
    }, 220);
  }

  async function assignBook(bookId: number) {
    if (!selectedItem) return;
    try {
      await api.adminAssignTaxonomyBooks(kind, selectedItem.id, [bookId]);
      notify('success', 'Book assigned');
      await loadKind(kind, selectedItem.id);
      onChanged?.();
    } catch (err) {
      notify('error', err instanceof Error ? err.message : 'Assign failed');
    }
  }

  async function unassignBook(bookId: number) {
    if (!selectedItem) return;
    try {
      await api.adminUnassignTaxonomyBook(kind, selectedItem.id, bookId);
      notify('info', 'Book removed');
      await loadKind(kind, selectedItem.id);
      onChanged?.();
    } catch (err) {
      notify('error', err instanceof Error ? err.message : 'Remove failed');
    }
  }

  onMount(() => {
    void loadKind('authors');
  });
</script>

<div class="space-y-4">
  <!-- Category Pills -->
  <div class="flex flex-wrap gap-1.5">
    {#each tabs as t (t.id)}
      <button
        type="button"
        onclick={() => void switchKind(t.id)}
        class="inline-flex items-center gap-1.5 px-3 py-1.5 text-xs font-semibold rounded-xl border transition {kind === t.id
          ? 'sr-chip-active border-transparent shadow-xs'
          : 'sr-btn-secondary'}"
      >
        <Icons name={t.icon} class="w-3.5 h-3.5" />
        <span>{tr(t.label)}</span>
      </button>
    {/each}
  </div>

  <!-- Create + Filter Toolbar -->
  <section class="sr-card p-4 space-y-3">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <div>
        <h2 class="font-editorial font-bold text-lg">{tr(activeTab.label)}</h2>
        <p class="text-[11px] sr-muted">{activeTab.hint}</p>
      </div>
      <span class="px-2.5 py-0.5 text-xs rounded-full sr-badge-accent font-semibold">{items.length}</span>
    </div>

    <div class="flex flex-wrap gap-2">
      <form onsubmit={createItem} class="flex flex-1 min-w-[260px] gap-2">
        {#if kind === 'ratings'}
          <select bind:value={newRating} class="sr-input px-3 py-1.5 text-xs flex-1">
            {#each [5, 4, 3, 2, 1] as star}
              <option value={String(star)}>{'★'.repeat(star)} ({star} stars)</option>
            {/each}
          </select>
        {:else}
          <input
            bind:value={newValue}
            placeholder={activeTab.placeholder}
            class="sr-input flex-1 px-3 py-1.5 text-xs"
          />
        {/if}
        <button type="submit" disabled={creating || (kind !== 'ratings' && !newValue.trim())} class="sr-accent-btn px-3.5 py-1.5 text-xs font-semibold rounded-xl disabled:opacity-50 shrink-0">
          + {tr('Add')}
        </button>
      </form>

      <input
        type="search"
        bind:value={filter}
        placeholder={tr('Filter list…')}
        class="sr-input w-full sm:w-56 px-3 py-1.5 text-xs"
      />
    </div>
  </section>

  <!-- 2-Column Manager: Left List | Right Book Assignment -->
  <div class="grid grid-cols-1 xl:grid-cols-12 gap-4 items-start">
    <div class="xl:col-span-7 sr-card overflow-hidden">
      {#if loading}
        <div class="p-8 text-center text-xs sr-muted">{tr('Loading…')}</div>
      {:else if filteredItems.length === 0}
        <div class="p-8 text-center text-xs sr-muted">{tr('No items found.')}</div>
      {:else}
        <div class="max-h-[62vh] overflow-y-auto divide-y sr-border">
          {#each filteredItems as row (row.id)}
            {@const isSelected = selectedItem?.id === row.id}
            <div class="px-3.5 py-2.5 flex flex-wrap items-center justify-between gap-2 transition {isSelected ? 'bg-[var(--sr-accent-soft)]/50' : 'hover:bg-[var(--sr-surface-alt)]/50'}">
              {#if editingId === row.id}
                <form onsubmit={(e) => { e.preventDefault(); void saveRename(row); }} class="flex-1 flex items-center gap-2 min-w-0">
                  {#if kind === 'ratings'}
                    <select bind:value={editValue} class="sr-input px-2 py-1 text-xs">
                      {#each [5, 4, 3, 2, 1] as star}
                        <option value={String(star)}>{'★'.repeat(star)} ({star})</option>
                      {/each}
                    </select>
                  {:else}
                    <input bind:value={editValue} class="sr-input flex-1 px-2.5 py-1 text-xs min-w-0" />
                  {/if}
                  <button type="submit" disabled={savingId === row.id} class="sr-accent-btn px-2.5 py-1 text-[11px] font-semibold rounded-lg">{tr('Save')}</button>
                  <button type="button" onclick={() => (editingId = null)} class="sr-btn-secondary px-2 py-1 text-[11px] rounded-lg">{tr('Cancel')}</button>
                </form>
              {:else}
                <button
                  type="button"
                  onclick={() => void selectRow(row)}
                  class="flex-1 min-w-0 flex items-center gap-2 text-left"
                >
                  <span class="font-medium text-sm truncate">{row.name}</span>
                  {#if kind === 'languages' && row.raw !== row.name}
                    <code class="text-[10px] font-mono sr-muted">{row.raw}</code>
                  {/if}
                  <span class="px-2 py-0.5 text-[10px] font-semibold rounded-full shrink-0 {row.count > 0 ? 'bg-[var(--sr-surface-alt)] sr-muted' : 'bg-amber-100 text-amber-800 dark:bg-amber-900/40 dark:text-amber-300'}">
                    {row.count} {row.count === 1 ? 'book' : 'books'}
                  </span>
                </button>
                <div class="flex items-center gap-1 shrink-0">
                  <button
                    type="button"
                    onclick={() => void selectRow(row)}
                    class="sr-btn-secondary px-2 py-1 text-[11px] font-medium rounded-lg"
                    title={tr('Assign / view books')}
                  >{tr('Books')}</button>
                  <button
                    type="button"
                    onclick={() => startEdit(row)}
                    class="sr-btn-secondary px-2 py-1 text-[11px] rounded-lg"
                    title={tr('Rename / merge')}
                    aria-label={tr('Rename')}
                  >
                    <Icons name="edit" class="w-3.5 h-3.5" />
                  </button>
                  <button
                    type="button"
                    onclick={() => void deleteItem(row)}
                    class="px-2 py-1 text-[11px] rounded-lg border border-rose-300 dark:border-rose-800 text-rose-600 dark:text-rose-400 hover:bg-rose-50 dark:hover:bg-rose-950/30"
                    title={tr('Delete and unlink from all books')}
                    aria-label={tr('Delete')}
                  >
                    <Icons name="trash" class="w-3.5 h-3.5" />
                  </button>
                </div>
              {/if}
            </div>
          {/each}
        </div>
      {/if}
    </div>

    <!-- Right Column: Book Assignment -->
    <div class="xl:col-span-5 sr-card p-4 space-y-3">
      {#if !selectedItem}
        <div class="py-10 text-center space-y-1.5 text-xs sr-muted">
          <Icons name="book" class="w-8 h-8 mx-auto opacity-50" />
          <div class="font-semibold text-[var(--sr-ink)]">{tr('Select an item to manage its books')}</div>
          <p>View, remove, or assign books to any {activeTab.label.toLowerCase()} entry.</p>
        </div>
      {:else}
        <div class="flex items-center justify-between gap-2 pb-2.5 border-b sr-border">
          <div class="min-w-0">
            <div class="text-[10px] font-semibold uppercase tracking-wide sr-muted">{tr(activeTab.label)}</div>
            <div class="font-editorial font-bold text-base truncate">{selectedItem.name}</div>
          </div>
          <span class="px-2 py-0.5 text-[11px] rounded-full sr-badge-accent font-semibold shrink-0">{assignedBooks.length}</span>
        </div>

        <!-- Search & Assign Books -->
        <div class="space-y-1.5">
          <label for="tax-book-search" class="block text-[11px] font-semibold uppercase tracking-wide sr-muted">Add book to this {kind.slice(0, -1)}</label>
          <input
            id="tax-book-search"
            type="search"
            bind:value={bookSearch}
            oninput={onBookSearchInput}
            placeholder={tr('Search books by title or author…')}
            class="sr-input w-full px-3 py-1.5 text-xs"
          />
          {#if searchingBooks}
            <div class="text-[11px] sr-muted px-1">{tr('Searching…')}</div>
          {:else if searchResults.length > 0}
            <div class="max-h-44 overflow-y-auto rounded-xl border sr-border bg-[var(--sr-surface-alt)]/40 divide-y sr-border">
              {#each searchResults as bk (bk.id)}
                {@const already = assignedIdSet.has(bk.id)}
                <div class="px-2.5 py-2 flex items-center justify-between gap-2 text-xs">
                  <div class="min-w-0 flex items-center gap-2">
                    <img src="/cover/{bk.id}" alt="" class="w-6 h-9 rounded object-cover shrink-0 bg-[var(--sr-surface-alt)]" loading="lazy" />
                    <div class="min-w-0">
                      <div class="font-medium truncate">{bk.title}</div>
                      <div class="text-[10px] sr-muted truncate">{bk.authors.map((a) => a.name).join(', ')}</div>
                    </div>
                  </div>
                  {#if already}
                    <span class="text-[10px] px-2 py-0.5 rounded-full bg-emerald-100 text-emerald-800 dark:bg-emerald-900/40 dark:text-emerald-300 font-semibold shrink-0">{tr('Added')}</span>
                  {:else}
                    <button
                      type="button"
                      onclick={() => void assignBook(bk.id)}
                      class="sr-accent-btn px-2.5 py-1 text-[11px] font-semibold rounded-lg shrink-0"
                    >+ {tr('Assign')}</button>
                  {/if}
                </div>
              {/each}
            </div>
          {/if}
        </div>

        <!-- Currently Assigned Books -->
        <div class="pt-2 border-t sr-border space-y-1.5">
          <div class="text-[11px] font-semibold uppercase tracking-wide sr-muted">{tr('Assigned books')}</div>
          {#if booksLoading}
            <div class="py-4 text-center text-xs sr-muted">{tr('Loading…')}</div>
          {:else if assignedBooks.length === 0}
            <div class="py-4 text-center text-xs sr-muted">{tr('No books assigned yet.')}</div>
          {:else}
            <div class="max-h-72 overflow-y-auto divide-y sr-border rounded-xl border sr-border">
              {#each assignedBooks as ab (ab.id)}
                <div class="px-2.5 py-2 flex items-center justify-between gap-2 text-xs">
                  <div class="min-w-0 flex items-center gap-2">
                    <img src="/cover/{ab.id}" alt="" class="w-6 h-9 rounded object-cover shrink-0 bg-[var(--sr-surface-alt)]" loading="lazy" />
                    <div class="min-w-0">
                      <div class="font-medium truncate">{ab.title}</div>
                      <div class="text-[10px] sr-muted truncate">{ab.authors}</div>
                    </div>
                  </div>
                  <button
                    type="button"
                    onclick={() => void unassignBook(ab.id)}
                    class="px-2 py-1 text-rose-600 dark:text-rose-400 hover:bg-rose-50 dark:hover:bg-rose-950/30 rounded-lg font-bold shrink-0"
                    title="Remove from this item"
                    aria-label="Remove book"
                  >×</button>
                </div>
              {/each}
            </div>
          {/if}
        </div>
      {/if}
    </div>
  </div>
</div>
