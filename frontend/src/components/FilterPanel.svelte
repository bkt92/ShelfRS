<script lang="ts">
  import type { FacetItem } from '../types';
  import { tr } from '../i18n.svelte';
  import Icons from './Icons.svelte';

  type TriFilter = 'any' | 'yes' | 'no';
  type QuickFilter = 'all' | 'recent' | 'rated4' | 'unrated' | 'nocover' | 'custom';

  interface CatalogFilters {
    authorIds: string[];
    tagIds: string[];
    seriesIds: string[];
    publisherIds: string[];
    languageIds: string[];
    recentDays: number;
    addedFrom: string;
    addedTo: string;
    modifiedFrom: string;
    modifiedTo: string;
    publishedFrom: string;
    publishedTo: string;
    rating: string;
    cover: TriFilter;
    description: TriFilter;
    isbn: TriFilter;
    tags: TriFilter;
    series: TriFilter;
    languageState: TriFilter;
    format: string;
    minSizeMb: string;
    maxSizeMb: string;
  }

  let {
    filters,
    activeFilterCount,
    showFilters,
    filterAuthors,
    filterTags,
    filterSeries,
    filterPublishers,
    filterFormats,
    filterLanguages,
    total,
    onTogglePanel,
    onApplyQuick,
    onUpdate,
    onReset,
  }: {
    filters: CatalogFilters;
    quickFilter: QuickFilter;
    activeFilterCount: number;
    showFilters: boolean;
    filterAuthors: FacetItem[];
    filterTags: FacetItem[];
    filterSeries: FacetItem[];
    filterPublishers: FacetItem[];
    filterFormats: FacetItem[];
    filterLanguages: FacetItem[];
    total: number;
    onTogglePanel: () => void;
    onApplyQuick: (id: 'all' | 'recent' | 'rated4' | 'unrated' | 'nocover') => void;
    onUpdate: (patch: Partial<CatalogFilters>) => void;
    onReset: () => void;
  } = $props();

  type FacetKey = 'authorIds' | 'tagIds' | 'seriesIds' | 'publisherIds' | 'languageIds';
  const MAX_VISIBLE = 80;
  let openFacet = $state<FacetKey | null>(null);
  let facetSearch = $state('');
  let facetGridEl = $state<HTMLDivElement | null>(null);

  function autofocus(node: HTMLInputElement) {
    queueMicrotask(() => node.focus());
  }

  const facetDefs = $derived<
    { key: FacetKey; label: string; anyLabel: string; items: FacetItem[]; icon: string }[]
  >([
    { key: 'authorIds', label: tr('Author'), anyLabel: tr('Any author'), items: filterAuthors, icon: 'user' },
    { key: 'tagIds', label: tr('Category / Tag'), anyLabel: tr('Any category'), items: filterTags, icon: 'tag' },
    { key: 'seriesIds', label: tr('Series'), anyLabel: tr('Any series'), items: filterSeries, icon: 'layers' },
    { key: 'publisherIds', label: tr('Publisher'), anyLabel: tr('Any publisher'), items: filterPublishers, icon: 'building' },
    { key: 'languageIds', label: tr('Language'), anyLabel: tr('Any language'), items: filterLanguages, icon: 'globe' },
  ]);

  function facetName(items: FacetItem[], id: string): string {
    return items.find((x) => String(x.id) === id)?.name || `#${id}`;
  }

  function triggerLabel(items: FacetItem[], ids: string[], anyLabel: string): string {
    if (ids.length === 0) return anyLabel;
    const first = facetName(items, ids[0]);
    return ids.length === 1 ? first : `${first} +${ids.length - 1}`;
  }

  function toggleFacetValue(key: FacetKey, id: string) {
    const cur = filters[key];
    const next = cur.includes(id) ? cur.filter((x) => x !== id) : [...cur, id];
    onUpdate({ [key]: next } as Partial<CatalogFilters>);
  }

  function filteredMeta(
    items: FacetItem[],
    selectedIds: string[]
  ): { shown: FacetItem[]; totalMatches: number } {
    const q = facetSearch.trim().toLowerCase();
    const selSet = new Set(selectedIds);
    const list = q ? items.filter((x) => x.name.toLowerCase().includes(q)) : items;
    // Float selected items to the top so users immediately see what's checked
    const ordered = q
      ? list
      : [...list.filter((x) => selSet.has(String(x.id))), ...list.filter((x) => !selSet.has(String(x.id)))];
    return { shown: ordered.slice(0, MAX_VISIBLE), totalMatches: list.length };
  }

  $effect(() => {
    if (!openFacet) return;
    const onClick = (e: MouseEvent) => {
      if (facetGridEl && !facetGridEl.contains(e.target as Node)) openFacet = null;
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') openFacet = null;
    };
    document.addEventListener('click', onClick);
    window.addEventListener('keydown', onKey);
    return () => {
      document.removeEventListener('click', onClick);
      window.removeEventListener('keydown', onKey);
    };
  });

  const ratingOptions = [
    { value: '', label: 'Any' },
    { value: '9', label: '5★' },
    { value: '7', label: '4★+' },
    { value: '5', label: '3★+' },
    { value: '3', label: '2★+' },
    { value: '1', label: '1★+' },
    { value: 'unrated', label: 'Unrated' },
  ];

  const metaFields: { key: 'cover' | 'description' | 'isbn' | 'tags' | 'series' | 'languageState'; label: string }[] = [
    { key: 'cover', label: 'Cover' },
    { key: 'description', label: 'Description' },
    { key: 'isbn', label: 'ISBN' },
    { key: 'tags', label: 'Tags' },
    { key: 'series', label: 'Series' },
    { key: 'languageState', label: 'Language' },
  ];

  const sizePresets = [
    { label: '< 1 MB', min: '', max: '1' },
    { label: '1–10 MB', min: '1', max: '10' },
    { label: '10–50 MB', min: '10', max: '50' },
    { label: '> 50 MB', min: '50', max: '' },
  ];

  const hasMetaActive = $derived(metaFields.some((mf) => filters[mf.key] !== 'any'));
  const hasAdvancedActive = $derived(
    filters.recentDays > 0 ||
      Boolean(
        filters.addedFrom ||
          filters.addedTo ||
          filters.modifiedFrom ||
          filters.modifiedTo ||
          filters.publishedFrom ||
          filters.publishedTo ||
          filters.minSizeMb ||
          filters.maxSizeMb
      )
  );

  function isQuickActive(id: 'all' | 'recent' | 'rated4' | 'unrated' | 'nocover'): boolean {
    if (id === 'all') return activeFilterCount === 0;
    if (id === 'recent') return filters.recentDays === 30;
    if (id === 'rated4') return filters.rating === '7';
    if (id === 'unrated') return filters.rating === 'unrated';
    if (id === 'nocover') return filters.cover === 'no';
    return false;
  }

  const activeChips = $derived.by(() => {
    const chips: { key: string; label: string; remove: () => void }[] = [];
    for (const fd of facetDefs) {
      for (const id of filters[fd.key]) {
        chips.push({
          key: `${fd.key}:${id}`,
          label: `${fd.label}: ${facetName(fd.items, id)}`,
          remove: () => onUpdate({ [fd.key]: filters[fd.key].filter((x) => x !== id) } as Partial<CatalogFilters>),
        });
      }
    }
    if (filters.format) {
      const f = filterFormats.find((x) => String(x.id) === filters.format);
      chips.push({ key: 'format', label: f ? f.name : filters.format, remove: () => onUpdate({ format: '' }) });
    }
    if (filters.rating) {
      const r = ratingOptions.find((x) => x.value === filters.rating);
      chips.push({ key: 'rating', label: r ? `${tr('Rating')}: ${tr(r.label)}` : filters.rating, remove: () => onUpdate({ rating: '' }) });
    }
    for (const mf of metaFields) {
      if (filters[mf.key] === 'yes') {
        chips.push({ key: mf.key, label: `${tr('Has')}: ${tr(mf.label)}`, remove: () => onUpdate({ [mf.key]: 'any' } as Partial<CatalogFilters>) });
      } else if (filters[mf.key] === 'no') {
        chips.push({ key: mf.key, label: `${tr('Missing')}: ${tr(mf.label)}`, remove: () => onUpdate({ [mf.key]: 'any' } as Partial<CatalogFilters>) });
      }
    }
    if (filters.recentDays > 0) {
      chips.push({ key: 'recent', label: `${tr('Date Added')}: ${filters.recentDays}d`, remove: () => onUpdate({ recentDays: 0 }) });
    }
    if (filters.addedFrom || filters.addedTo) {
      chips.push({ key: 'added', label: `${tr('Date Added')}: ${filters.addedFrom || '…'} → ${filters.addedTo || '…'}`, remove: () => onUpdate({ addedFrom: '', addedTo: '' }) });
    }
    if (filters.modifiedFrom || filters.modifiedTo) {
      chips.push({ key: 'mod', label: `${tr('Last Modified')}: ${filters.modifiedFrom || '…'} → ${filters.modifiedTo || '…'}`, remove: () => onUpdate({ modifiedFrom: '', modifiedTo: '' }) });
    }
    if (filters.publishedFrom || filters.publishedTo) {
      chips.push({ key: 'pub', label: `${tr('Publish Date')}: ${filters.publishedFrom || '…'} → ${filters.publishedTo || '…'}`, remove: () => onUpdate({ publishedFrom: '', publishedTo: '' }) });
    }
    if (filters.minSizeMb || filters.maxSizeMb) {
      chips.push({ key: 'size', label: `${tr('File Size')}: ${filters.minSizeMb || '0'}–${filters.maxSizeMb || '∞'} MB`, remove: () => onUpdate({ minSizeMb: '', maxSizeMb: '' }) });
    }
    return chips;
  });

  function isSizePresetActive(min: string, max: string): boolean {
    return filters.minSizeMb === min && filters.maxSizeMb === max;
  }
</script>

<div class="space-y-2.5 mb-4">
  <!-- Quick Filter Bar + Filters Toggle -->
  <div class="flex flex-wrap items-center justify-between gap-2 text-xs">
    <div class="flex flex-wrap items-center gap-1.5">
      {#each [
        { id: 'all', label: tr('All') },
        { id: 'recent', label: tr('Last 30 days') },
        { id: 'rated4', label: '4★+' },
        { id: 'unrated', label: tr('Unrated') },
        { id: 'nocover', label: tr('No Cover') },
      ] as chip (chip.id)}
        {@const id = chip.id as 'all' | 'recent' | 'rated4' | 'unrated' | 'nocover'}
        <button
          type="button"
          onclick={() => onApplyQuick(id)}
          class="px-3 py-1.5 rounded-full border font-medium transition {isQuickActive(id)
            ? 'sr-chip-active shadow-xs'
            : 'bg-[var(--sr-surface)] border-[var(--sr-border)] text-[var(--sr-ink)] hover:border-[var(--sr-accent)] hover:text-[var(--sr-accent-text)]'}"
        >
          {chip.label}
        </button>
      {/each}
    </div>

    <div class="flex items-center gap-2">
      {#if activeFilterCount > 0}
        <button type="button" onclick={onReset} class="px-2 py-1 text-xs sr-accent-text font-medium hover:underline">
          {tr('Clear filters')}
        </button>
      {/if}
      <button
        type="button"
        onclick={onTogglePanel}
        class="inline-flex items-center gap-1.5 px-3.5 py-1.5 rounded-xl text-xs font-semibold transition {showFilters || activeFilterCount > 0 ? 'sr-chip-active' : 'sr-btn-secondary'}"
      >
        <Icons name="sliders" class="w-3.5 h-3.5" />
        <span>{tr('Filters')}</span>
        {#if activeFilterCount > 0}
          <span class="px-1.5 py-0.5 leading-none rounded-full bg-black/20 text-white text-[10px] font-bold">{activeFilterCount}</span>
        {/if}
      </button>
    </div>
  </div>

  <!-- Active Filter Summary Pills (always visible when any filter is active) -->
  {#if activeChips.length > 0}
    <div class="flex flex-wrap items-center gap-1.5 text-[11px]">
      <span class="sr-muted font-medium mr-0.5">{tr('Active')}:</span>
      {#each activeChips as ch (ch.key)}
        <button
          type="button"
          onclick={ch.remove}
          class="inline-flex items-center gap-1 px-2.5 py-0.5 rounded-full sr-badge-accent font-medium hover:opacity-85 transition"
          title={tr('Remove filter')}
        >
          <span>{ch.label}</span>
          <span class="opacity-70 font-bold">×</span>
        </button>
      {/each}
    </div>
  {/if}

  <!-- Expanded Compact Filter Panel -->
  {#if showFilters}
    <div class="sr-card p-4 sm:p-5 space-y-4 text-xs">
      <!-- 1. Five Multi-Select Searchable Dropdowns: Author, Category / Tag, Series, Publisher, Language -->
      <div bind:this={facetGridEl} class="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-5 gap-2.5">
        {#each facetDefs as fd (fd.key)}
          {@const selectedIds = filters[fd.key]}
          {@const hasSel = selectedIds.length > 0}
          {@const isOpen = openFacet === fd.key}
          <div class="relative space-y-1.5">
            <div class="text-[11px] font-semibold uppercase tracking-wide sr-muted flex items-center justify-between gap-1">
              <span class="inline-flex items-center gap-1">
                <Icons name={fd.icon} class="w-3 h-3 opacity-80" />
                <span>{fd.label}</span>
              </span>
              {#if hasSel}
                <span class="px-1.5 rounded-full sr-badge-accent text-[10px] font-bold">{selectedIds.length}</span>
              {/if}
            </div>
            <div class="flex items-stretch gap-1">
              <button
                type="button"
                onclick={() => {
                  if (isOpen) {
                    openFacet = null;
                  } else {
                    openFacet = fd.key;
                    facetSearch = '';
                  }
                }}
                aria-expanded={isOpen}
                class="flex-1 min-w-0 flex items-center justify-between gap-1.5 px-2.5 py-1.5 rounded-xl border text-left transition {hasSel
                  ? 'border-[var(--sr-accent)] bg-[var(--sr-accent-soft)]/50 font-semibold text-[var(--sr-ink)]'
                  : 'border-[var(--sr-border-strong)] bg-[var(--sr-surface)] hover:border-[var(--sr-accent)]'}"
              >
                <span class="truncate">{triggerLabel(fd.items, selectedIds, fd.anyLabel)}</span>
                <Icons name="chevron-down" class="w-3.5 h-3.5 shrink-0 sr-muted transition-transform {isOpen ? 'rotate-180' : ''}" />
              </button>
              {#if hasSel}
                <button
                  type="button"
                  onclick={() => onUpdate({ [fd.key]: [] } as Partial<CatalogFilters>)}
                  class="px-2 rounded-xl border sr-border bg-[var(--sr-surface)] hover:text-rose-600 font-bold"
                  title={tr('Clear')}
                  aria-label="{tr('Clear')} {fd.label}"
                >×</button>
              {/if}
            </div>

            {#if isOpen}
              {@const res = filteredMeta(fd.items, selectedIds)}
              <div class="absolute left-0 right-0 mt-1 z-40 min-w-52 rounded-xl border border-[var(--sr-border-strong)] bg-[var(--sr-surface)] shadow-xl p-2 space-y-1.5">
                <input
                  use:autofocus
                  type="search"
                  bind:value={facetSearch}
                  placeholder={tr('Filter list…')}
                  class="sr-input w-full px-2.5 py-1.5 text-xs"
                />
                <div class="max-h-56 overflow-y-auto space-y-0.5 pr-0.5">
                  {#each res.shown as item (item.id)}
                    {@const idStr = String(item.id)}
                    {@const picked = selectedIds.includes(idStr)}
                    <button
                      type="button"
                      onclick={() => toggleFacetValue(fd.key, idStr)}
                      class="w-full flex items-center justify-between gap-2 px-2 py-1.5 rounded-lg text-left transition {picked
                        ? 'bg-[var(--sr-accent-soft)] text-[var(--sr-ink)] font-semibold'
                        : 'hover:bg-[var(--sr-surface-alt)]'}"
                    >
                      <span class="flex items-center gap-2 min-w-0">
                        <input
                          type="checkbox"
                          checked={picked}
                          tabindex="-1"
                          readonly
                          class="sr-accent-check w-3.5 h-3.5 rounded pointer-events-none shrink-0"
                        />
                        <span class="truncate">{item.name}</span>
                      </span>
                      <span class="px-1.5 py-0.5 text-[10px] rounded-full shrink-0 bg-[var(--sr-surface-alt)] sr-muted">{item.count}</span>
                    </button>
                  {:else}
                    <div class="px-2 py-3 text-center text-[11px] sr-muted">{tr('No items found.')}</div>
                  {/each}
                </div>
                {#if res.totalMatches > MAX_VISIBLE}
                  <div class="pt-1 border-t sr-border text-[10px] sr-muted text-center">
                    {tr('Showing')} {MAX_VISIBLE}/{res.totalMatches} — {tr('type to narrow results')}
                  </div>
                {/if}
                <div class="pt-1.5 border-t sr-border flex items-center justify-between gap-2">
                  {#if hasSel}
                    <button
                      type="button"
                      onclick={() => onUpdate({ [fd.key]: [] } as Partial<CatalogFilters>)}
                      class="text-[11px] text-rose-600 dark:text-rose-400 hover:underline font-medium"
                    >{tr('Clear')} ({selectedIds.length})</button>
                  {:else}
                    <span class="text-[10px] sr-muted">{fd.items.length} items</span>
                  {/if}
                  <button
                    type="button"
                    onclick={() => (openFacet = null)}
                    class="sr-accent-btn px-2.5 py-1 text-[11px] font-semibold rounded-lg"
                  >{tr('Done')}</button>
                </div>
              </div>
            {/if}
          </div>
        {/each}
      </div>

      <!-- 2. Format & Rating -->
      <div class="pt-3.5 border-t sr-border grid grid-cols-1 lg:grid-cols-12 gap-4">
        <div class="lg:col-span-7 space-y-2">
          <div class="text-[11px] font-semibold uppercase tracking-wide sr-muted">{tr('Format')}</div>
          {#if filterFormats.length <= 12}
            <div class="flex flex-wrap gap-1.5">
              <button
                type="button"
                onclick={() => onUpdate({ format: '' })}
                class="px-2.5 py-1 rounded-lg border font-medium transition {filters.format === '' ? 'sr-chip-active' : 'sr-btn-secondary'}"
              >{tr('Any')}</button>
              {#each filterFormats as fmtOpt}
                <button
                  type="button"
                  onclick={() => onUpdate({ format: filters.format === String(fmtOpt.id) ? '' : String(fmtOpt.id) })}
                  class="px-2.5 py-1 rounded-lg border font-medium uppercase transition {filters.format === String(fmtOpt.id) ? 'sr-chip-active' : 'sr-btn-secondary'}"
                >
                  {fmtOpt.name} <span class="opacity-65 font-normal">({fmtOpt.count})</span>
                </button>
              {/each}
            </div>
          {:else}
            <select
              value={filters.format}
              onchange={(e) => onUpdate({ format: (e.currentTarget as HTMLSelectElement).value })}
              class="sr-input w-full px-3 py-2 text-xs"
            >
              <option value="">{tr('Any')}</option>
              {#each filterFormats as fmtOpt}
                <option value={String(fmtOpt.id)}>{fmtOpt.name} ({fmtOpt.count})</option>
              {/each}
            </select>
          {/if}
        </div>

        <div class="lg:col-span-5 space-y-2">
          <div class="text-[11px] font-semibold uppercase tracking-wide sr-muted">{tr('Rating')}</div>
          <div class="flex flex-wrap gap-1.5">
            {#each ratingOptions as ro}
              <button
                type="button"
                onclick={() => onUpdate({ rating: filters.rating === ro.value && ro.value !== '' ? '' : ro.value })}
                class="px-2.5 py-1 rounded-lg border font-medium transition {filters.rating === ro.value ? 'sr-chip-active' : 'sr-btn-secondary'}"
              >{tr(ro.label)}</button>
            {/each}
          </div>
        </div>
      </div>

      <!-- 3. Metadata Completeness (collapsible accordion) -->
      <details class="pt-3 border-t sr-border" open={hasMetaActive}>
        <summary class="cursor-pointer select-none text-[11px] font-semibold uppercase tracking-wide sr-muted hover:text-[var(--sr-ink)] flex items-center gap-2">
          <span>{tr('Metadata Completeness')}</span>
          {#if hasMetaActive}
            <span class="px-1.5 py-0.5 rounded-full sr-badge-accent text-[10px] normal-case font-semibold">{tr('Active')}</span>
          {/if}
        </summary>
        <div class="mt-3 grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 xl:grid-cols-6 gap-2.5">
          {#each metaFields as mf}
            <div class="sr-card-alt p-2 space-y-1.5">
              <div class="text-[11px] font-semibold px-0.5">{tr(mf.label)}</div>
              <div class="grid grid-cols-3 rounded-lg overflow-hidden border sr-border bg-[var(--sr-surface)] text-[11px]">
                {#each ([['any', 'Any'], ['yes', 'Has'], ['no', 'Missing']] as [TriFilter, string][]) as [val, lbl]}
                  <button
                    type="button"
                    onclick={() => onUpdate({ [mf.key]: val } as Partial<CatalogFilters>)}
                    class="py-1 font-medium transition {filters[mf.key] === val
                      ? val === 'no'
                        ? 'bg-amber-700 text-white'
                        : 'sr-chip-active'
                      : 'sr-muted hover:bg-[var(--sr-surface-alt)] hover:text-[var(--sr-ink)]'}"
                  >{tr(lbl)}</button>
                {/each}
              </div>
            </div>
          {/each}
        </div>
      </details>

      <!-- 4. Dates & File Size (collapsible accordion) -->
      <details class="pt-3 border-t sr-border" open={hasAdvancedActive}>
        <summary class="cursor-pointer select-none text-[11px] font-semibold uppercase tracking-wide sr-muted hover:text-[var(--sr-ink)] flex items-center gap-2">
          <span>{tr('Dates & File Size')}</span>
          {#if hasAdvancedActive}
            <span class="px-1.5 py-0.5 rounded-full sr-badge-accent text-[10px] normal-case font-semibold">{tr('Active')}</span>
          {/if}
        </summary>

        <div class="mt-3 grid grid-cols-1 md:grid-cols-2 gap-4">
          <div class="sr-card-alt p-3 space-y-2">
            <div class="flex flex-wrap items-center justify-between gap-2">
              <span class="font-semibold text-xs">{tr('Date Added')}</span>
              <div class="flex gap-1">
                {#each [7, 30, 90, 365] as d}
                  <button
                    type="button"
                    onclick={() => onUpdate({ recentDays: filters.recentDays === d ? 0 : d, addedFrom: '', addedTo: '' })}
                    class="px-2 py-0.5 rounded-md border text-[10px] font-medium transition {filters.recentDays === d ? 'sr-chip-active' : 'sr-btn-secondary'}"
                  >{d === 365 ? '1y' : `${d}d`}</button>
                {/each}
              </div>
            </div>
            <div class="grid grid-cols-2 gap-2">
              <label class="space-y-0.5">
                <span class="text-[10px] sr-muted">{tr('From')}</span>
                <input type="date" value={filters.addedFrom} onchange={(e) => onUpdate({ addedFrom: (e.currentTarget as HTMLInputElement).value, recentDays: 0 })} class="sr-input w-full px-2 py-1.5 text-[11px]" />
              </label>
              <label class="space-y-0.5">
                <span class="text-[10px] sr-muted">{tr('To')}</span>
                <input type="date" value={filters.addedTo} onchange={(e) => onUpdate({ addedTo: (e.currentTarget as HTMLInputElement).value, recentDays: 0 })} class="sr-input w-full px-2 py-1.5 text-[11px]" />
              </label>
            </div>
          </div>

          <div class="sr-card-alt p-3 space-y-2">
            <div class="flex flex-wrap items-center justify-between gap-2">
              <span class="font-semibold text-xs">{tr('File Size')} (MB)</span>
              <div class="flex flex-wrap gap-1">
                {#each sizePresets as sp}
                  <button
                    type="button"
                    onclick={() =>
                      onUpdate(
                        isSizePresetActive(sp.min, sp.max)
                          ? { minSizeMb: '', maxSizeMb: '' }
                          : { minSizeMb: sp.min, maxSizeMb: sp.max }
                      )}
                    class="px-2 py-0.5 rounded-md border text-[10px] font-medium transition {isSizePresetActive(sp.min, sp.max) ? 'sr-chip-active' : 'sr-btn-secondary'}"
                  >{sp.label}</button>
                {/each}
              </div>
            </div>
            <div class="grid grid-cols-2 gap-2">
              <label class="space-y-0.5">
                <span class="text-[10px] sr-muted">{tr('Min')} (MB)</span>
                <input type="number" min="0" step="0.5" placeholder="0" value={filters.minSizeMb} onchange={(e) => onUpdate({ minSizeMb: (e.currentTarget as HTMLInputElement).value })} class="sr-input w-full px-2 py-1.5 text-[11px]" />
              </label>
              <label class="space-y-0.5">
                <span class="text-[10px] sr-muted">{tr('Max')} (MB)</span>
                <input type="number" min="0" step="0.5" placeholder="∞" value={filters.maxSizeMb} onchange={(e) => onUpdate({ maxSizeMb: (e.currentTarget as HTMLInputElement).value })} class="sr-input w-full px-2 py-1.5 text-[11px]" />
              </label>
            </div>
          </div>

          <div class="sr-card-alt p-3 space-y-2">
            <div class="font-semibold text-xs">{tr('Last Modified')}</div>
            <div class="grid grid-cols-2 gap-2">
              <label class="space-y-0.5">
                <span class="text-[10px] sr-muted">{tr('From')}</span>
                <input type="date" value={filters.modifiedFrom} onchange={(e) => onUpdate({ modifiedFrom: (e.currentTarget as HTMLInputElement).value })} class="sr-input w-full px-2 py-1.5 text-[11px]" />
              </label>
              <label class="space-y-0.5">
                <span class="text-[10px] sr-muted">{tr('To')}</span>
                <input type="date" value={filters.modifiedTo} onchange={(e) => onUpdate({ modifiedTo: (e.currentTarget as HTMLInputElement).value })} class="sr-input w-full px-2 py-1.5 text-[11px]" />
              </label>
            </div>
          </div>

          <div class="sr-card-alt p-3 space-y-2">
            <div class="font-semibold text-xs">{tr('Publish Date')}</div>
            <div class="grid grid-cols-2 gap-2">
              <label class="space-y-0.5">
                <span class="text-[10px] sr-muted">{tr('From')}</span>
                <input type="date" value={filters.publishedFrom} onchange={(e) => onUpdate({ publishedFrom: (e.currentTarget as HTMLInputElement).value })} class="sr-input w-full px-2 py-1.5 text-[11px]" />
              </label>
              <label class="space-y-0.5">
                <span class="text-[10px] sr-muted">{tr('To')}</span>
                <input type="date" value={filters.publishedTo} onchange={(e) => onUpdate({ publishedTo: (e.currentTarget as HTMLInputElement).value })} class="sr-input w-full px-2 py-1.5 text-[11px]" />
              </label>
            </div>
          </div>
        </div>
      </details>

      <!-- Footer -->
      <div class="pt-3 border-t sr-border flex flex-wrap items-center justify-between gap-2">
        <span class="sr-muted text-[11px]">
          <strong class="text-[var(--sr-ink)]">{total}</strong> {tr('books match')}{activeFilterCount > 0 ? ` (${activeFilterCount})` : ''}
        </span>
        <div class="flex items-center gap-2">
          {#if activeFilterCount > 0}
            <button type="button" onclick={onReset} class="sr-btn-secondary px-3 py-1.5 text-xs font-medium rounded-xl">
              {tr('Reset filters')}
            </button>
          {/if}
          <button type="button" onclick={onTogglePanel} class="sr-accent-btn px-4 py-1.5 text-xs font-semibold rounded-xl">
            {tr('Done')}
          </button>
        </div>
      </div>
    </div>
  {/if}
</div>
