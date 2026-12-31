<script lang="ts">
  import { onMount } from 'svelte';
  import { api } from '../api';
  import { tr } from '../i18n.svelte';
  import type { Book } from '../types';
  import Icons from './Icons.svelte';

  export interface MetaResult {
    id: string;
    title: string;
    authors: string[];
    url?: string;
    publisher: string;
    published_date?: string;
    description: string;
    tags: string[];
    languages?: string[];
    rating: number;
    source: string;
    cover: string;
  }

  let {
    book,
    canUploadCover = false,
    onClose,
    onApply,
    notify,
  }: {
    book: Book;
    canUploadCover?: boolean;
    onClose: () => void;
    onApply: (fields: Partial<{
      title: string;
      authors: string;
      publisher: string;
      tags: string;
      languages: string;
      rating: number;
      comments: string;
      coverUrl: string;
    }>) => void;
    notify: (kind: 'success' | 'error' | 'info', msg: string) => void;
  } = $props();

  type ProviderOption = {
    id: string;
    name: string;
    version: string;
    description: string;
    enabled: boolean;
    include_in_all: boolean;
    requires_api_key: boolean;
    kind: 'json' | 'atom' | 'plugin' | 'builtin';
  };

  const fallbackProviders: ProviderOption[] = [
    { id: 'google_atom', name: 'Google Books (Calibre Atom)', version: '1.1.0', description: '', enabled: true, include_in_all: true, requires_api_key: false, kind: 'atom' },
    { id: 'openlibrary', name: 'Open Library', version: '1.1.0', description: '', enabled: true, include_in_all: true, requires_api_key: false, kind: 'json' },
    { id: 'goodreads', name: 'Goodreads', version: '1.0.0', description: '', enabled: true, include_in_all: true, requires_api_key: false, kind: 'json' },
    { id: 'itunes', name: 'Apple Books (iTunes)', version: '1.0.0', description: '', enabled: true, include_in_all: true, requires_api_key: false, kind: 'json' },
    { id: 'ibdb', name: 'IBDb (Internet Book Database)', version: '1.0.0', description: '', enabled: true, include_in_all: true, requires_api_key: false, kind: 'json' },
    { id: 'google_books', name: 'Google Books (API v1)', version: '1.1.0', description: '', enabled: false, include_in_all: false, requires_api_key: true, kind: 'json' },
    { id: 'amazon', name: 'Amazon', version: '1.2.0', description: '', enabled: true, include_in_all: false, requires_api_key: false, kind: 'plugin' },
    { id: 'douban', name: 'Douban', version: '1.2.0', description: '', enabled: true, include_in_all: false, requires_api_key: false, kind: 'json' },
    { id: 'comicvine', name: 'ComicVine', version: '1.1.0', description: '', enabled: false, include_in_all: false, requires_api_key: true, kind: 'json' },
    { id: 'scholar', name: 'Scholar (CrossRef)', version: '1.2.0', description: '', enabled: true, include_in_all: false, requires_api_key: false, kind: 'plugin' },
  ];

  let provider = $state('all');
  let defaultProvider = $state('all');
  let allowFallback = $state(true);
  let fallbackNotice = $state('');
  let providers = $state<ProviderOption[]>(fallbackProviders);
  const inAllProviders = $derived(providers.filter((p) => p.include_in_all));
  function providerLabel(id: string): string {
    if (id === 'all') return 'All included';
    return providers.find((p) => p.id === id)?.name || id;
  }
  let query = $state('');
  let loading = $state(false);
  let error = $state('');
  let results = $state<MetaResult[]>([]);
  let selected = $state<MetaResult | null>(null);

  let picks = $state({
    title: true,
    authors: true,
    publisher: true,
    tags: true,
    languages: true,
    rating: true,
    description: true,
    cover: true,
  });

  async function doSearch(e?: SubmitEvent) {
    e?.preventDefault();
    const q = query.trim();
    if (!q) return;
    loading = true;
    error = '';
    fallbackNotice = '';
    results = [];
    selected = null;
    try {
      const res = await api.metadataSearch(provider, q, allowFallback);
      results = res.items || [];
      if (res.fallback_used && res.used_provider) {
        const tried = (res.attempted || []).map(providerLabel).join(' → ');
        fallbackNotice = `No results from selected source — showing results from "${providerLabel(res.used_provider)}" (${tried}).`;
      }
      if (results.length > 0) {
        selected = results[0];
        picks = {
          title: Boolean(results[0].title),
          authors: Boolean(results[0].authors?.length),
          publisher: Boolean(results[0].publisher),
          tags: Boolean(results[0].tags?.length),
          languages: Boolean(results[0].languages?.length),
          rating: results[0].rating > 0,
          description: Boolean(results[0].description),
          cover: Boolean(results[0].cover) && canUploadCover,
        };
      } else {
        error = 'No matching books found. Try shortening the title or switching provider.';
      }
    } catch (err) {
      error = err instanceof Error ? err.message : 'Metadata search failed';
    } finally {
      loading = false;
    }
  }

  function selectResult(m: MetaResult) {
    selected = m;
    picks = {
      title: Boolean(m.title),
      authors: Boolean(m.authors?.length),
      publisher: Boolean(m.publisher),
      tags: Boolean(m.tags?.length),
      languages: Boolean(m.languages?.length),
      rating: m.rating > 0,
      description: Boolean(m.description),
      cover: Boolean(m.cover) && canUploadCover,
    };
  }

  function applySelected() {
    if (!selected) return;
    const out: Parameters<typeof onApply>[0] = {};
    if (picks.title && selected.title) out.title = selected.title;
    if (picks.authors && selected.authors?.length) out.authors = selected.authors.join(', ');
    if (picks.publisher && selected.publisher) out.publisher = selected.publisher;
    if (picks.tags && selected.tags?.length) out.tags = selected.tags.join(', ');
    if (picks.languages && selected.languages?.length) out.languages = selected.languages.join(', ');
    if (picks.rating && selected.rating > 0) out.rating = Math.min(5, Math.max(1, Math.round(selected.rating / 2)));
    if (picks.description && selected.description) out.comments = selected.description;
    if (picks.cover && selected.cover && canUploadCover) out.coverUrl = selected.cover;
    onApply(out);
    notify('success', `Applied metadata from ${selected.source}`);
    onClose();
  }

  onMount(() => {
    void api.metadataProviders()
      .then((res) => {
        if (Array.isArray(res?.items) && res.items.length > 0) {
          providers = res.items.filter((p) => p.enabled);
          const def = res.default_provider || 'all';
          if (def === 'all' && providers.some((p) => p.include_in_all)) {
            defaultProvider = 'all';
            provider = 'all';
          } else if (providers.some((p) => p.id === def)) {
            defaultProvider = def;
            provider = def;
          } else if (providers.some((p) => p.include_in_all)) {
            defaultProvider = 'all';
            provider = 'all';
          } else if (providers.length > 0) {
            defaultProvider = providers[0].id;
            provider = providers[0].id;
          }
        }
        query = book.title || '';
        if (query.trim()) void doSearch();
      })
      .catch(() => {
        query = book.title || '';
        if (query.trim()) void doSearch();
      });
  });
</script>

<div class="fixed inset-0 z-[60] flex items-center justify-center bg-black/60 backdrop-blur-xs p-3 sm:p-6" role="dialog" aria-modal="true">
  <div class="w-full max-w-5xl max-h-[90vh] rounded-2xl bg-white dark:bg-stone-900 border border-stone-200 dark:border-stone-800 shadow-2xl flex flex-col overflow-hidden">
    <!-- Header -->
    <div class="px-5 py-3.5 border-b border-stone-200 dark:border-stone-800 flex items-center justify-between gap-2 shrink-0">
      <div class="flex items-center gap-2 font-semibold">
        <Icons name="search" class="w-4 h-4 text-orange-800 dark:text-amber-400" />
        <span>{tr('Fetch Metadata')} — {book.title}</span>
      </div>
      <button type="button" onclick={onClose} class="p-1.5 rounded-lg hover:bg-stone-100 dark:hover:bg-stone-800" aria-label={tr('Close')}>
        <Icons name="x" class="w-4 h-4" />
      </button>
    </div>

    <!-- Search Bar -->
    {#if fallbackNotice}
      <div class="px-5 py-2 bg-amber-50 dark:bg-amber-950/30 border-b border-amber-200 dark:border-amber-800 text-xs text-amber-800 dark:text-amber-200 shrink-0">
        {fallbackNotice}
      </div>
    {/if}
    <form onsubmit={doSearch} class="px-5 py-3 border-b border-stone-200 dark:border-stone-800 flex flex-wrap gap-2 bg-stone-50 dark:bg-stone-950/40 shrink-0">
      <select bind:value={provider} class="px-2.5 py-2 text-sm rounded-lg border border-stone-300 dark:border-stone-700 bg-white dark:bg-stone-800">
        {#if inAllProviders.length > 0}
          <option value="all">
            All included ({inAllProviders.length}){defaultProvider === 'all' ? ' ★' : ''}
          </option>
        {/if}
        {#each providers as p (p.id)}
          <option value={p.id}>{p.name}{defaultProvider === p.id ? ' ★' : ''}{p.kind === 'builtin' ? ' (built-in)' : ''}</option>
        {/each}
      </select>
      <label class="inline-flex items-center gap-1.5 text-xs sr-muted px-2 cursor-pointer" title="Automatically try configured fallback providers if this source fails or returns empty">
        <input type="checkbox" bind:checked={allowFallback} class="sr-accent-check rounded" />
        <span>{tr('Fallback')}</span>
      </label>
      <input
        bind:value={query}
        placeholder={tr('Search title, author, or ISBN…')}
        class="flex-1 min-w-[200px] px-3 py-2 text-sm rounded-lg border border-stone-300 dark:border-stone-700 bg-white dark:bg-stone-900"
      />
      <button
        type="submit"
        disabled={loading}
        class="px-4 py-2 text-sm font-medium rounded-lg bg-orange-800 dark:bg-amber-600 text-white hover:bg-orange-900 dark:hover:bg-amber-700 disabled:opacity-50"
      >
        {loading ? tr('Searching…') : tr('Search')}
      </button>
      {#if book.authors?.length}
        <button
          type="button"
          onclick={() => { query = `${book.title} ${book.authors[0].name}`; void doSearch(); }}
          class="px-3 py-2 text-xs rounded-lg border border-stone-300 dark:border-stone-700 hover:bg-stone-100 dark:hover:bg-stone-800"
        >
          + {tr('Author')}
        </button>
      {/if}
    </form>

    {#if error}
      <div class="mx-5 mt-3 rounded-xl border border-amber-300 dark:border-amber-800 bg-amber-50 dark:bg-amber-950/30 px-3.5 py-2.5 text-xs text-amber-800 dark:text-amber-300 shrink-0">
        {error}
      </div>
    {/if}

    <!-- Body: 2-column Calibre-style compare -->
    <div class="flex-1 min-h-0 grid grid-cols-1 md:grid-cols-12 overflow-hidden">
      <!-- Left: Results list -->
      <div class="md:col-span-5 border-b md:border-b-0 md:border-r border-stone-200 dark:border-stone-800 overflow-y-auto divide-y divide-stone-200 dark:divide-stone-800">
        {#if loading}
          <div class="p-8 text-center text-sm text-stone-500">{tr('Searching metadata providers…')}</div>
        {:else}
          {#each results as m (`${m.source}-${m.id}`)}
            <button
              type="button"
              onclick={() => selectResult(m)}
              class="w-full p-3 flex gap-3 text-left transition {selected === m ? 'bg-orange-50 dark:bg-amber-950/40' : 'hover:bg-stone-50 dark:hover:bg-stone-800/50'}"
            >
              <div class="w-12 h-16 rounded overflow-hidden bg-stone-200 dark:bg-stone-800 shrink-0 flex items-center justify-center text-[10px] text-stone-400">
                {#if m.cover}
                  <img src={m.cover} alt={m.title} class="w-full h-full object-cover" loading="lazy" />
                {:else}
                  No cover
                {/if}
              </div>
              <div class="min-w-0 flex-1 space-y-0.5">
                <div class="text-sm font-semibold line-clamp-2 leading-snug">{m.title}</div>
                <div class="text-xs text-stone-500 truncate">{m.authors.join(', ') || tr('Unknown Author')}</div>
                <div class="flex flex-wrap items-center gap-1.5 pt-0.5 text-[10px]">
                  <span class="px-1.5 py-0.5 rounded bg-orange-100 text-orange-900 dark:bg-amber-950/50 dark:text-amber-300 font-medium">{m.source}</span>
                  {#if m.published_date}<span class="text-stone-500">{m.published_date}</span>{/if}
                  {#if m.rating > 0}<span class="text-amber-500 font-semibold">★ {(m.rating / 2).toFixed(1)}</span>{/if}
                </div>
              </div>
            </button>
          {:else}
            {#if !error}
              <div class="p-8 text-center text-sm text-stone-500">{tr('Enter a query and click Search.')}</div>
            {/if}
          {/each}
        {/if}
      </div>

      <!-- Right: Preview & field checkboxes -->
      <div class="md:col-span-7 overflow-y-auto p-5 space-y-3 text-xs">
        {#if !selected}
          <div class="h-full flex items-center justify-center text-stone-400 text-sm py-12">
            {tr('Select a result on the left to preview & choose fields.')}
          </div>
        {:else}
          <div class="flex gap-4">
            {#if selected.cover}
              <label class="shrink-0 space-y-1.5 cursor-pointer">
                <img src={selected.cover} alt={selected.title} class="w-24 h-36 object-cover rounded-lg shadow border border-stone-200 dark:border-stone-700" />
                {#if canUploadCover}
                  <div class="flex items-center gap-1.5 justify-center"><input type="checkbox" bind:checked={picks.cover} class="accent-orange-800 dark:accent-amber-500" /> <span>{tr('Cover')}</span></div>
                {/if}
              </label>
            {/if}
            <div class="min-w-0 flex-1 space-y-2">
              <label class="flex items-start gap-2 cursor-pointer">
                <input type="checkbox" bind:checked={picks.title} disabled={!selected.title} class="mt-0.5 accent-orange-800 dark:accent-amber-500" />
                <div>
                  <div class="text-[10px] uppercase text-stone-400 font-semibold">{tr('Title')}</div>
                  <div class="text-sm font-bold">{selected.title}</div>
                  {#if book.title && book.title !== selected.title}<div class="text-stone-400 line-through">{book.title}</div>{/if}
                </div>
              </label>
              <label class="flex items-start gap-2 cursor-pointer">
                <input type="checkbox" bind:checked={picks.authors} disabled={!selected.authors?.length} class="mt-0.5 accent-orange-800 dark:accent-amber-500" />
                <div>
                  <div class="text-[10px] uppercase text-stone-400 font-semibold">{tr('Authors')}</div>
                  <div class="font-medium">{selected.authors.join(', ') || '—'}</div>
                </div>
              </label>
              <label class="flex items-start gap-2 cursor-pointer">
                <input type="checkbox" bind:checked={picks.publisher} disabled={!selected.publisher} class="mt-0.5 accent-orange-800 dark:accent-amber-500" />
                <div>
                  <div class="text-[10px] uppercase text-stone-400 font-semibold">{tr('Publisher')}</div>
                  <div>{selected.publisher || '—'} {selected.published_date ? `(${selected.published_date})` : ''}</div>
                </div>
              </label>
              <label class="flex items-start gap-2 cursor-pointer">
                <input type="checkbox" bind:checked={picks.languages} disabled={!selected.languages?.length} class="mt-0.5 accent-orange-800 dark:accent-amber-500" />
                <div>
                  <div class="text-[10px] uppercase text-stone-400 font-semibold">Languages</div>
                  <div>{selected.languages?.join(', ') || '—'}</div>
                </div>
              </label>
              <label class="flex items-start gap-2 cursor-pointer">
                <input type="checkbox" bind:checked={picks.rating} disabled={!(selected.rating > 0)} class="mt-0.5 accent-orange-800 dark:accent-amber-500" />
                <div>
                  <div class="text-[10px] uppercase text-stone-400 font-semibold">Rating</div>
                  <div>{selected.rating > 0 ? `★ ${(selected.rating / 2).toFixed(1)} / 5` : '—'}</div>
                </div>
              </label>
            </div>
          </div>

          <label class="flex items-start gap-2 cursor-pointer pt-2 border-t border-stone-200 dark:border-stone-800">
            <input type="checkbox" bind:checked={picks.tags} disabled={!selected.tags?.length} class="mt-0.5 accent-orange-800 dark:accent-amber-500" />
            <div class="min-w-0 flex-1">
              <div class="text-[10px] uppercase text-stone-400 font-semibold mb-1">Tags</div>
              <div class="flex flex-wrap gap-1">
                {#each selected.tags as t}
                  <span class="px-1.5 py-0.5 rounded bg-stone-100 dark:bg-stone-800">{t}</span>
                {:else}
                  <span class="text-stone-400">—</span>
                {/each}
              </div>
            </div>
          </label>

          <label class="flex items-start gap-2 cursor-pointer pt-2 border-t border-stone-200 dark:border-stone-800">
            <input type="checkbox" bind:checked={picks.description} disabled={!selected.description} class="mt-0.5 accent-orange-800 dark:accent-amber-500" />
            <div class="min-w-0 flex-1">
              <div class="text-[10px] uppercase text-stone-400 font-semibold mb-1">Description</div>
              <div class="leading-relaxed text-stone-600 dark:text-stone-300 max-h-36 overflow-y-auto whitespace-pre-line">
                {selected.description || '—'}
              </div>
            </div>
          </label>

          {#if selected.url}
            <div class="pt-1 text-right">
              <a href={selected.url} target="_blank" rel="noreferrer" class="text-orange-800 dark:text-amber-400 hover:underline">
                View on {selected.source} ↗
              </a>
            </div>
          {/if}
        {/if}
      </div>
    </div>

    <!-- Footer -->
    <div class="px-5 py-3 border-t border-stone-200 dark:border-stone-800 flex justify-end gap-2 shrink-0 bg-stone-50 dark:bg-stone-950/40">
      <button type="button" onclick={onClose} class="px-4 py-2 text-sm rounded-lg border border-stone-300 dark:border-stone-700 hover:bg-stone-100 dark:hover:bg-stone-800">Cancel</button>
      <button
        type="button"
        disabled={!selected}
        onclick={applySelected}
        class="px-4 py-2 text-sm font-medium rounded-lg bg-orange-800 dark:bg-amber-600 text-white hover:bg-orange-900 dark:hover:bg-amber-700 disabled:opacity-40"
      >
        Apply Selected Fields
      </button>
    </div>
  </div>
</div>
