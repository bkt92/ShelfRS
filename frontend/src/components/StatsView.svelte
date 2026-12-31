<script lang="ts">
  import { onMount } from 'svelte';
  import { api, formatBytes, type StatsResponse } from '../api';
  import { tr } from '../i18n.svelte';

  let {
    isAdmin = false,
    personalOnly = false,
    libraryOnly = false,
    onQuickFilter,
    onOpenFacet,
    onOpenAdminDuplicates,
    onOpenBook,
    notify,
  }: {
    isAdmin?: boolean;
    personalOnly?: boolean;
    libraryOnly?: boolean;
    onQuickFilter: (filter: 'all' | 'recent' | 'rated4' | 'unrated' | 'nocover') => void;
    onOpenFacet: (kind: string, id: number, name: string) => void;
    onOpenAdminDuplicates?: () => void;
    onOpenBook?: (bookId: number) => void;
    notify: (kind: 'success' | 'error' | 'info', msg: string) => void;
  } = $props();

  let data = $state<StatsResponse | null>(null);
  let loading = $state(true);
  let err = $state('');
  let editingGoal = $state(false);
  let goalInput = $state('');
  let savingGoal = $state(false);

  async function loadStats() {
    loading = true;
    err = '';
    try {
      data = await api.stats();
      goalInput = data.reading?.goal.target ? String(data.reading.goal.target) : '';
    } catch (e) {
      err = e instanceof Error ? e.message : String(e);
    } finally {
      loading = false;
    }
  }

  onMount(() => {
    loadStats();
  });

  async function saveGoal() {
    savingGoal = true;
    try {
      const trimmed = goalInput.trim();
      const target = trimmed === '' ? null : Math.max(1, Math.min(1000, parseInt(trimmed, 10) || 1));
      const res = await api.setReadingGoal(target);
      if (data?.reading) {
        data.reading.goal.target = res.target;
      }
      editingGoal = false;
      notify('success', res.target ? `${tr('Reading goal set')}: ${res.target}` : tr('Reading goal cleared'));
    } catch (e) {
      notify('error', e instanceof Error ? e.message : String(e));
    } finally {
      savingGoal = false;
    }
  }

  function pct(part: number, total: number): number {
    if (!total) return 0;
    return Math.round((part / total) * 100);
  }

  function shortMonth(ym: string): string {
    const [, m] = ym.split('-');
    const names = ['', 'Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'];
    return names[parseInt(m || '0', 10)] || ym;
  }

  const maxAdded = $derived(Math.max(1, ...(data?.library.added_by_month.map((x) => x.count) ?? [1])));
  const maxFinished = $derived(Math.max(1, ...(data?.reading?.finished_by_month.map((x) => x.count) ?? [1])));
  const maxFmt = $derived(Math.max(1, ...(data?.library.formats.map((x) => x.count) ?? [1])));
  const maxLang = $derived(Math.max(1, ...(data?.library.languages.map((x) => x.count) ?? [1])));
  const maxRating = $derived(
    Math.max(
      1,
      data?.library.unrated ?? 0,
      ...(data?.library.ratings.map((x) => x.count) ?? [1])
    )
  );
  const maxDecade = $derived(Math.max(1, ...(data?.library.decades.map((x) => x.count) ?? [1])));

  // Build 20-week activity heatmap (140 days ending today)
  const heatmapWeeks = $derived.by(() => {
    const map = data?.reading?.activity_days ?? {};
    const today = new Date();
    today.setHours(0, 0, 0, 0);
    const totalWeeks = 20;
    const endDow = (today.getDay() + 6) % 7; // Monday = 0
    const start = new Date(today);
    start.setDate(today.getDate() - (totalWeeks - 1) * 7 - endDow);

    const weeks: { date: string; count: number; future: boolean }[][] = [];
    const cur = new Date(start);
    for (let w = 0; w < totalWeeks; w++) {
      const col: { date: string; count: number; future: boolean }[] = [];
      for (let d = 0; d < 7; d++) {
        const y = cur.getFullYear();
        const m = String(cur.getMonth() + 1).padStart(2, '0');
        const day = String(cur.getDate()).padStart(2, '0');
        const key = `${y}-${m}-${day}`;
        col.push({
          date: key,
          count: map[key] ?? 0,
          future: cur > today,
        });
        cur.setDate(cur.getDate() + 1);
      }
      weeks.push(col);
    }
    return weeks;
  });

  function heatColor(count: number, future: boolean): string {
    if (future) return 'bg-transparent';
    if (count <= 0) return 'bg-stone-100 dark:bg-stone-800/80';
    if (count === 1) return 'bg-emerald-200 dark:bg-emerald-900/80';
    if (count === 2) return 'bg-emerald-400 dark:bg-emerald-700';
    return 'bg-emerald-600 dark:bg-emerald-500';
  }

  const yearSharePct = $derived.by(() => {
    const now = new Date();
    const start = new Date(now.getFullYear(), 0, 1);
    const dayOfYear = Math.floor((now.getTime() - start.getTime()) / 86400000) + 1;
    return Math.min(100, Math.round((dayOfYear / 365) * 100));
  });

  const headline = $derived.by(() => {
    if (!data) return '';
    const ov = data.library.overview;
    const coverPct = pct(data.library.health.with_cover, ov.books);
    const parts = [
      `${ov.books.toLocaleString()} books`,
      formatBytes(ov.total_bytes),
      `${coverPct}% with covers`,
    ];
    if (data.reading) {
      parts.push(`${data.reading.finished} read`);
      if (data.reading.streak.current > 0) {
        parts.push(`${data.reading.streak.current}-day streak`);
      }
    }
    return parts.join(' · ');
  });
</script>

<div class="max-w-6xl space-y-6">
  <!-- Header -->
  <div class="flex flex-wrap items-start justify-between gap-3">
    <div>
      <h1 class="text-2xl font-bold tracking-tight">{tr('Library & Reading Stats')}</h1>
      {#if data}
        <p class="text-sm text-stone-500 dark:text-stone-400 mt-0.5">{headline}</p>
      {/if}
    </div>
    <button
      onclick={loadStats}
      disabled={loading}
      class="px-3 py-1.5 text-xs font-medium rounded-xl border border-stone-300 dark:border-stone-700 bg-white dark:bg-stone-900 hover:border-amber-600 transition disabled:opacity-50"
    >
      {loading ? tr('Loading…') : tr('Refresh')}
    </button>
  </div>

  {#if loading && !data}
    <div class="grid grid-cols-2 sm:grid-cols-4 gap-3">
      {#each Array(8) as _}
        <div class="h-20 rounded-2xl bg-stone-200/60 dark:bg-stone-800/60 animate-pulse"></div>
      {/each}
    </div>
  {:else if err}
    <div class="rounded-2xl p-5 bg-rose-50 dark:bg-rose-950/30 border border-rose-200 dark:border-rose-900 text-sm text-rose-700 dark:text-rose-300">
      {err}
    </div>
  {:else if data}
    {@const ov = data.library.overview}
    {@const h = data.library.health}
    {@const r = data.reading}

    <!-- KPI Cards -->
    <div class="grid grid-cols-2 sm:grid-cols-4 gap-3">
      {#if !personalOnly}
      <div class="rounded-2xl p-4 bg-white dark:bg-stone-900 border border-stone-200 dark:border-stone-800">
        <div class="text-xs text-stone-500">{tr('Books')}</div>
        <div class="text-2xl font-bold mt-1">{ov.books.toLocaleString()}</div>
        <div class="text-[11px] text-stone-400 mt-0.5">{ov.total_files.toLocaleString()} {tr('files')}</div>
      </div>
      <div class="rounded-2xl p-4 bg-white dark:bg-stone-900 border border-stone-200 dark:border-stone-800">
        <div class="text-xs text-stone-500">{tr('Authors')}</div>
        <div class="text-2xl font-bold mt-1">{ov.authors.toLocaleString()}</div>
        <div class="text-[11px] text-stone-400 mt-0.5">{ov.series.toLocaleString()} {tr('series')} · {ov.publishers.toLocaleString()} {tr('publishers')}</div>
      </div>
      <div class="rounded-2xl p-4 bg-white dark:bg-stone-900 border border-stone-200 dark:border-stone-800">
        <div class="text-xs text-stone-500">{tr('Storage')}</div>
        <div class="text-2xl font-bold mt-1">{formatBytes(ov.total_bytes)}</div>
        <div class="text-[11px] text-stone-400 mt-0.5">{ov.tags.toLocaleString()} {tr('tags')}</div>
      </div>
      <button
        type="button"
        onclick={() => { if (isAdmin && onOpenAdminDuplicates) onOpenAdminDuplicates(); }}
        class="text-left rounded-2xl p-4 bg-white dark:bg-stone-900 border border-stone-200 dark:border-stone-800 {isAdmin && onOpenAdminDuplicates ? (data.library.duplicates.duplicates > 0 ? 'hover:border-amber-400 cursor-pointer' : 'hover:border-[var(--sr-accent)] cursor-pointer') : 'cursor-default'} transition"
      >
        <div class="flex items-center justify-between gap-1">
          <span class="text-xs text-stone-500">{tr('Duplicates')}</span>
          {#if isAdmin && onOpenAdminDuplicates}
            <span class="text-[10px] font-semibold text-[var(--sr-accent-text)]">{tr('Manage')} →</span>
          {/if}
        </div>
        <div class="text-2xl font-bold mt-1 {data.library.duplicates.duplicates > 0 ? 'text-amber-600 dark:text-amber-400' : 'text-emerald-600 dark:text-emerald-400'}">
          {data.library.duplicates.duplicates}
        </div>
        <div class="text-[11px] text-stone-400 mt-0.5">{data.library.duplicates.groups} {tr('groups')}</div>
      </button>
      {/if}

      {#if r && !libraryOnly}
        <div class="rounded-2xl p-4 bg-white dark:bg-stone-900 border border-stone-200 dark:border-stone-800">
          <div class="text-xs text-stone-500">{tr('Finished')}</div>
          <div class="text-2xl font-bold mt-1 text-orange-800 dark:text-amber-400">{r.finished}</div>
          <div class="text-[11px] text-stone-400 mt-0.5">{pct(r.finished, ov.books)}% {tr('of library')}</div>
        </div>
        <div class="rounded-2xl p-4 bg-white dark:bg-stone-900 border border-stone-200 dark:border-stone-800">
          <div class="text-xs text-stone-500">{tr('In Progress')}</div>
          <div class="text-2xl font-bold mt-1">{r.in_progress}</div>
          <div class="text-[11px] text-stone-400 mt-0.5">{r.bookmarks} {tr('bookmarks')} · {r.kosync_docs} KOSync</div>
        </div>
        <div class="rounded-2xl p-4 bg-white dark:bg-stone-900 border border-stone-200 dark:border-stone-800">
          <div class="text-xs text-stone-500">{tr('Highlights & Notes')}</div>
          <div class="text-2xl font-bold mt-1">{r.highlights}</div>
          <div class="text-[11px] text-stone-400 mt-0.5">{r.notes} {tr('with notes')} · {r.shelves} {tr('shelves')}</div>
        </div>
        <div class="rounded-2xl p-4 bg-white dark:bg-stone-900 border border-stone-200 dark:border-stone-800">
          <div class="text-xs text-stone-500">{tr('Reading Streak')}</div>
          <div class="text-2xl font-bold mt-1 text-emerald-600 dark:text-emerald-400">{r.streak.current}<span class="text-sm font-normal text-stone-400 ml-1">d</span></div>
          <div class="text-[11px] text-stone-400 mt-0.5">{tr('Best')}: {r.streak.longest}d · {r.active_days_year} {tr('active days')}</div>
        </div>
      {/if}
    </div>

    <!-- Reading Goal + Activity Heatmap -->
    {#if r && !libraryOnly}
      <div class="grid grid-cols-1 lg:grid-cols-3 gap-4">
        <div class="rounded-2xl p-5 bg-white dark:bg-stone-900 border border-stone-200 dark:border-stone-800 flex flex-col justify-between gap-4">
          <div class="flex items-start justify-between gap-2">
            <div>
              <h2 class="text-sm font-semibold">{r.goal.year} {tr('Reading Goal')}</h2>
              <p class="text-xs text-stone-500 mt-0.5">
                {#if r.goal.target}
                  {r.goal.finished} / {r.goal.target} {tr('books')} ({pct(r.goal.finished, r.goal.target)}%)
                {:else}
                  {r.goal.finished} {tr('finished this year — set a target')}
                {/if}
              </p>
            </div>
            {#if !editingGoal}
              <button
                onclick={() => { editingGoal = true; goalInput = r.goal.target ? String(r.goal.target) : ''; }}
                class="text-xs text-orange-800 dark:text-amber-400 hover:underline"
              >
                {r.goal.target ? tr('Edit') : tr('Set goal')}
              </button>
            {/if}
          </div>

          {#if editingGoal}
            <div class="flex items-center gap-2">
              <input
                type="number"
                min="1"
                max="1000"
                bind:value={goalInput}
                placeholder="e.g. 24"
                class="w-28 px-3 py-1.5 text-sm rounded-xl border border-stone-300 dark:border-stone-700 bg-transparent"
                onkeydown={(e) => { if (e.key === 'Enter') saveGoal(); if (e.key === 'Escape') editingGoal = false; }}
              />
              <button
                onclick={saveGoal}
                disabled={savingGoal}
                class="px-3 py-1.5 text-xs font-medium rounded-xl bg-orange-800 dark:bg-amber-600 text-white hover:bg-orange-900 dark:hover:bg-amber-700 disabled:opacity-50"
              >{tr('Save')}</button>
              <button
                onclick={() => editingGoal = false}
                class="px-2.5 py-1.5 text-xs rounded-xl border border-stone-300 dark:border-stone-700"
              >{tr('Cancel')}</button>
            </div>
          {:else if r.goal.target}
            {@const gPct = Math.min(100, pct(r.goal.finished, r.goal.target))}
            <div class="space-y-2">
              <div class="relative h-3 rounded-full bg-stone-100 dark:bg-stone-800 overflow-hidden">
                <div class="h-full rounded-full bg-orange-800 dark:bg-amber-600 transition-all" style="width: {gPct}%"></div>
                <div
                  class="absolute top-0 bottom-0 w-0.5 bg-stone-900/50 dark:bg-white/60"
                  style="left: {yearSharePct}%"
                  title="Year elapsed: {yearSharePct}%"
                ></div>
              </div>
              <div class="flex justify-between text-[11px] text-stone-400">
                <span>{gPct >= yearSharePct ? tr('On track or ahead!') : tr('Slightly behind pace')}</span>
                <span>{yearSharePct}% {tr('of year elapsed')}</span>
              </div>
            </div>
          {:else}
            <div class="text-xs text-stone-400">{tr('Track how many books you want to finish this year.')}</div>
          {/if}
        </div>

        <div class="lg:col-span-2 rounded-2xl p-5 bg-white dark:bg-stone-900 border border-stone-200 dark:border-stone-800">
          <div class="flex items-center justify-between mb-3">
            <h2 class="text-sm font-semibold">{tr('Reading Activity')} <span class="text-xs font-normal text-stone-400">(20 {tr('weeks')})</span></h2>
            <div class="flex items-center gap-1 text-[10px] text-stone-400">
              <span>{tr('Less')}</span>
              <span class="w-2.5 h-2.5 rounded-xs bg-stone-100 dark:bg-stone-800/80"></span>
              <span class="w-2.5 h-2.5 rounded-xs bg-emerald-200 dark:bg-emerald-900/80"></span>
              <span class="w-2.5 h-2.5 rounded-xs bg-emerald-400 dark:bg-emerald-700"></span>
              <span class="w-2.5 h-2.5 rounded-xs bg-emerald-600 dark:bg-emerald-500"></span>
              <span>{tr('More')}</span>
            </div>
          </div>
          <div class="overflow-x-auto pb-1">
            <div class="inline-grid grid-flow-col gap-1">
              {#each heatmapWeeks as week}
                <div class="grid grid-rows-7 gap-1">
                  {#each week as cell}
                    <div
                      class="w-3 h-3 rounded-[3px] {heatColor(cell.count, cell.future)}"
                      title="{cell.date}: {cell.count} {tr('events')}"
                    ></div>
                  {/each}
                </div>
              {/each}
            </div>
          </div>
        </div>
      </div>
    {/if}

    <!-- Monthly Charts -->
    <div class="grid grid-cols-1 {personalOnly ? '' : 'lg:grid-cols-2'} gap-4">
      {#if !personalOnly}
      <div class="rounded-2xl p-5 bg-white dark:bg-stone-900 border border-stone-200 dark:border-stone-800">
        <h2 class="text-sm font-semibold mb-4">{tr('Books Added')} <span class="text-xs font-normal text-stone-400">(12 {tr('months')})</span></h2>
        <div class="h-36 flex items-end gap-1.5">
          {#each data.library.added_by_month as m}
            <div class="flex-1 flex flex-col items-center gap-1 h-full justify-end group">
              <div class="text-[10px] text-stone-400 opacity-0 group-hover:opacity-100 transition">{m.count}</div>
              <div
                class="w-full rounded-t-md bg-amber-700/85 hover:bg-orange-800 dark:bg-amber-600 transition min-h-[2px]"
                style="height: {Math.max(m.count > 0 ? 6 : 2, Math.round((m.count / maxAdded) * 100))}%"
                title="{m.month}: {m.count}"
              ></div>
              <div class="text-[10px] text-stone-400 truncate max-w-full">{shortMonth(m.month)}</div>
            </div>
          {/each}
        </div>
      </div>
      {/if}

      {#if r && !libraryOnly}
        <div class="rounded-2xl p-5 bg-white dark:bg-stone-900 border border-stone-200 dark:border-stone-800">
          <h2 class="text-sm font-semibold mb-4">{tr('Books Finished')} <span class="text-xs font-normal text-stone-400">(12 {tr('months')})</span></h2>
          <div class="h-36 flex items-end gap-1.5">
            {#each r.finished_by_month as m}
              <div class="flex-1 flex flex-col items-center gap-1 h-full justify-end group">
                <div class="text-[10px] text-stone-400 opacity-0 group-hover:opacity-100 transition">{m.count}</div>
                <div
                  class="w-full rounded-t-md bg-emerald-500/85 hover:bg-emerald-600 transition min-h-[2px]"
                  style="height: {Math.max(m.count > 0 ? 6 : 2, Math.round((m.count / maxFinished) * 100))}%"
                  title="{m.month}: {m.count}"
                ></div>
                <div class="text-[10px] text-stone-400 truncate max-w-full">{shortMonth(m.month)}</div>
              </div>
            {/each}
          </div>
        </div>
      {:else if data.library.decades.length > 0}
        <div class="rounded-2xl p-5 bg-white dark:bg-stone-900 border border-stone-200 dark:border-stone-800">
          <h2 class="text-sm font-semibold mb-4">{tr('Publication Decades')}</h2>
          <div class="h-36 flex items-end gap-1.5">
            {#each data.library.decades as d}
              <div class="flex-1 flex flex-col items-center gap-1 h-full justify-end group">
                <div class="text-[10px] text-stone-400 opacity-0 group-hover:opacity-100 transition">{d.count}</div>
                <div
                  class="w-full rounded-t-md bg-sky-500/85 hover:bg-sky-600 transition min-h-[2px]"
                  style="height: {Math.max(d.count > 0 ? 6 : 2, Math.round((d.count / maxDecade) * 100))}%"
                  title="{d.decade}s: {d.count}"
                ></div>
                <div class="text-[10px] text-stone-400">{String(d.decade).slice(2)}s</div>
              </div>
            {/each}
          </div>
        </div>
      {/if}
    </div>

    <!-- Metadata Health + Formats + Languages -->
    {#if !personalOnly}
    <div class="grid grid-cols-1 lg:grid-cols-3 gap-4">
      <div class="rounded-2xl p-5 bg-white dark:bg-stone-900 border border-stone-200 dark:border-stone-800 space-y-3">
        <h2 class="text-sm font-semibold">{tr('Metadata Health')}</h2>
        {#each [
          { label: tr('Covers'), have: h.with_cover, miss: h.missing_cover, filter: 'nocover' as const, color: 'bg-amber-700' },
          { label: tr('Descriptions'), have: h.with_description, miss: h.missing_description, filter: null, color: 'bg-sky-500' },
          { label: 'ISBN', have: h.with_isbn, miss: h.missing_isbn, filter: null, color: 'bg-violet-500' },
          { label: tr('Tags'), have: h.with_tags, miss: h.missing_tags, filter: null, color: 'bg-emerald-500' },
          { label: tr('Ratings'), have: Math.max(0, ov.books - data.library.unrated), miss: data.library.unrated, filter: 'unrated' as const, color: 'bg-amber-500' },
        ] as row}
          <div class="space-y-1">
            <div class="flex items-center justify-between text-xs">
              <span class="font-medium">{row.label}</span>
              <span class="text-stone-500">
                {pct(row.have, ov.books)}%
                {#if row.miss > 0 && row.filter}
                  <button
                    onclick={() => onQuickFilter(row.filter!)}
                    class="ml-1.5 text-amber-600 dark:text-amber-400 hover:underline"
                  >({row.miss} {tr('missing')})</button>
                {:else if row.miss > 0}
                  <span class="ml-1 text-stone-400">({row.miss} {tr('missing')})</span>
                {/if}
              </span>
            </div>
            <div class="h-2 rounded-full bg-stone-100 dark:bg-stone-800 overflow-hidden">
              <div class="h-full rounded-full {row.color}" style="width: {pct(row.have, ov.books)}%"></div>
            </div>
          </div>
        {/each}
      </div>

      <div class="rounded-2xl p-5 bg-white dark:bg-stone-900 border border-stone-200 dark:border-stone-800 space-y-2.5">
        <h2 class="text-sm font-semibold">{tr('Formats')}</h2>
        {#each data.library.formats as f}
          <div class="space-y-1">
            <div class="flex items-center justify-between text-xs">
              <span class="font-mono font-semibold">{f.format}</span>
              <span class="text-stone-500">{f.count} · {formatBytes(f.bytes)}</span>
            </div>
            <div class="h-2 rounded-full bg-stone-100 dark:bg-stone-800 overflow-hidden">
              <div class="h-full rounded-full bg-stone-700 dark:bg-stone-300" style="width: {Math.round((f.count / maxFmt) * 100)}%"></div>
            </div>
          </div>
        {:else}
          <p class="text-xs text-stone-400">{tr('No files yet.')}</p>
        {/each}
      </div>

      <div class="rounded-2xl p-5 bg-white dark:bg-stone-900 border border-stone-200 dark:border-stone-800 space-y-2.5">
        <h2 class="text-sm font-semibold">{tr('Languages')}</h2>
        {#each data.library.languages.slice(0, 8) as lang}
          <div class="space-y-1">
            <div class="flex items-center justify-between text-xs">
              <span class="truncate pr-2">{lang.name} <span class="text-stone-400 font-mono">({lang.code})</span></span>
              <span class="text-stone-500 shrink-0">{lang.count}</span>
            </div>
            <div class="h-2 rounded-full bg-stone-100 dark:bg-stone-800 overflow-hidden">
              <div class="h-full rounded-full bg-teal-500" style="width: {Math.round((lang.count / maxLang) * 100)}%"></div>
            </div>
          </div>
        {:else}
          <p class="text-xs text-stone-400">{tr('No language data yet.')}</p>
        {/each}
      </div>
    </div>

    <!-- Ratings + Top Lists -->
    <div class="grid grid-cols-1 lg:grid-cols-2 gap-4">
      <div class="rounded-2xl p-5 bg-white dark:bg-stone-900 border border-stone-200 dark:border-stone-800 space-y-2.5">
        <h2 class="text-sm font-semibold">{tr('Ratings Distribution')}</h2>
        {#each data.library.ratings as rt}
          <div class="flex items-center gap-3 text-xs">
            <span class="w-12 text-amber-500 font-medium">{'★'.repeat(rt.stars)}</span>
            <div class="flex-1 h-2.5 rounded-full bg-stone-100 dark:bg-stone-800 overflow-hidden">
              <div class="h-full rounded-full bg-amber-400" style="width: {Math.round((rt.count / maxRating) * 100)}%"></div>
            </div>
            <span class="w-10 text-right text-stone-500">{rt.count}</span>
          </div>
        {/each}
        <div class="flex items-center gap-3 text-xs pt-1 border-t border-stone-100 dark:border-stone-800">
          <button onclick={() => onQuickFilter('unrated')} class="w-12 text-left text-stone-400 hover:text-orange-800 hover:underline">{tr('None')}</button>
          <div class="flex-1 h-2.5 rounded-full bg-stone-100 dark:bg-stone-800 overflow-hidden">
            <div class="h-full rounded-full bg-stone-300 dark:bg-stone-600" style="width: {Math.round((data.library.unrated / maxRating) * 100)}%"></div>
          </div>
          <span class="w-10 text-right text-stone-500">{data.library.unrated}</span>
        </div>
      </div>

      <div class="rounded-2xl p-5 bg-white dark:bg-stone-900 border border-stone-200 dark:border-stone-800 space-y-4">
        <div>
          <h2 class="text-sm font-semibold mb-2">{tr('Top Authors')}</h2>
          <div class="flex flex-wrap gap-1.5">
            {#each data.library.top_authors as a}
              <button
                onclick={() => onOpenFacet('authors', a.id, a.name)}
                class="px-2.5 py-1 text-xs rounded-full bg-stone-100 dark:bg-stone-800 hover:bg-orange-100 dark:hover:bg-amber-950/50 hover:text-orange-900 dark:hover:text-amber-300 transition"
              >{a.name} <span class="text-stone-400 ml-0.5">{a.count}</span></button>
            {:else}
              <span class="text-xs text-stone-400">—</span>
            {/each}
          </div>
        </div>
        <div>
          <h2 class="text-sm font-semibold mb-2">{tr('Top Tags')}</h2>
          <div class="flex flex-wrap gap-1.5">
            {#each data.library.top_tags as t}
              <button
                onclick={() => onOpenFacet('tags', t.id, t.name)}
                class="px-2.5 py-1 text-xs rounded-full bg-orange-50 dark:bg-amber-950/40 text-orange-900 dark:text-amber-300 hover:bg-orange-100 dark:hover:bg-amber-950/60 transition"
              >{t.name} <span class="opacity-60 ml-0.5">{t.count}</span></button>
            {:else}
              <span class="text-xs text-stone-400">—</span>
            {/each}
          </div>
        </div>
        {#if data.library.top_series.length > 0}
          <div>
            <h2 class="text-sm font-semibold mb-2">{tr('Top Series')}</h2>
            <div class="flex flex-wrap gap-1.5">
              {#each data.library.top_series as s}
                <button
                  onclick={() => onOpenFacet('series', s.id, s.name)}
                  class="px-2.5 py-1 text-xs rounded-full bg-emerald-50 dark:bg-emerald-950/40 text-emerald-700 dark:text-emerald-300 hover:bg-emerald-100 dark:hover:bg-emerald-900/60 transition"
                >{s.name} <span class="opacity-60 ml-0.5">{s.count}</span></button>
              {/each}
            </div>
          </div>
        {/if}
      </div>
    </div>
    {/if}

    <!-- Recent Reading Activity -->
    {#if r && !libraryOnly && r.recent.length > 0}
      <div class="rounded-2xl p-5 bg-white dark:bg-stone-900 border border-stone-200 dark:border-stone-800">
        <h2 class="text-sm font-semibold mb-3">{tr('Recent Reading Activity')}</h2>
        <div class="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-4 gap-3">
          {#each r.recent as item}
            <button
              type="button"
              onclick={() => { if (onOpenBook) onOpenBook(item.book_id); }}
              class="flex items-center gap-3 p-2.5 rounded-xl border border-stone-200 dark:border-stone-800 hover:border-amber-600 text-left transition"
            >
              {#if item.has_cover}
                <img src="/cover/{item.book_id}/og" alt="" class="w-10 h-14 object-cover rounded-md shrink-0 bg-stone-100 dark:bg-stone-800" loading="lazy" />
              {:else}
                <div class="w-10 h-14 rounded-md bg-stone-100 dark:bg-stone-800 shrink-0 flex items-center justify-center text-[10px] text-stone-400">?</div>
              {/if}
              <div class="min-w-0 flex-1">
                <div class="text-xs font-medium truncate">{item.title || `Book #${item.book_id}`}</div>
                <div class="text-[11px] text-stone-500 truncate">{item.authors?.join(', ') || ''}</div>
                <div class="mt-1 flex items-center gap-1.5">
                  <span class="px-1.5 py-0.5 text-[10px] rounded-full {item.status === 'finished' ? 'bg-emerald-100 dark:bg-emerald-900/40 text-emerald-700 dark:text-emerald-300' : 'bg-orange-100 dark:bg-amber-950/40 text-orange-900 dark:text-amber-300'}">{item.status}</span>
                  {#if item.timestamp}
                    <span class="text-[10px] text-stone-400">{item.timestamp.slice(0, 10)}</span>
                  {/if}
                </div>
              </div>
            </button>
          {/each}
        </div>
      </div>
    {/if}

    <!-- About -->
    {#if !personalOnly}
    <div class="rounded-2xl p-5 bg-white dark:bg-stone-900 border border-stone-200 dark:border-stone-800 text-sm text-stone-600 dark:text-stone-400">
      Powered by <strong>{data.app.title} — ShelfRS v{data.app.version}</strong> (Rust + Axum + Svelte 5 + Tailwind CSS),
      licensed under <strong>GNU GPL v3.0+</strong>. Drop-in compatible with Calibre <code>metadata.db</code>.
    </div>
    {/if}
  {/if}
</div>
