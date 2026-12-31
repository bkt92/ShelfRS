<script lang="ts">
  import { onMount } from 'svelte';
  import { api } from '../api';
  import { tr } from '../i18n.svelte';
  import Icons from './Icons.svelte';

  type ProviderRow = {
    id: string;
    name: string;
    version: string;
    description: string;
    manifest_enabled: boolean;
    enabled: boolean;
    include_in_all: boolean;
    requires_api_key: boolean;
    has_api_key: boolean;
    capabilities: string[];
    touched_fields: string[];
    kind: 'json' | 'atom' | 'plugin' | 'builtin';
  };

  let {
    notify,
  }: {
    notify: (kind: 'success' | 'error' | 'info', msg: string) => void;
  } = $props();

  let loading = $state(true);
  let saving = $state(false);
  let pluginsDir = $state('');
  let providers = $state<ProviderRow[]>([]);
  let defaultProvider = $state('all');
  let fallbackOrder = $state<string[]>([]);
  let disabledProviders = $state<string[]>([]);
  let apiKeyDrafts = $state<Record<string, string>>({});
  let clearedKeys = $state<string[]>([]);
  let revealKeys = $state<Record<string, boolean>>({});
  let addFallbackId = $state('');

  // Quick test search
  let testQuery = $state('');
  let testProvider = $state('');
  let testing = $state(false);
  let testResult = $state<{
    ok: boolean;
    count?: number;
    used_provider?: string;
    fallback_used?: boolean;
    attempted?: string[];
    sample?: string[];
    error?: string;
  } | null>(null);

  function hasEffectiveKey(p: ProviderRow): boolean {
    const saved = p.has_api_key && !clearedKeys.includes(p.id);
    const drafted = Boolean(apiKeyDrafts[p.id]?.trim());
    return saved || drafted;
  }

  function isRowEnabled(p: ProviderRow): boolean {
    return (
      p.manifest_enabled &&
      !disabledProviders.includes(p.id) &&
      (!p.requires_api_key || hasEffectiveKey(p))
    );
  }

  const enabledProviders = $derived(providers.filter((p) => isRowEnabled(p)));

  const enabledInAll = $derived(
    enabledProviders.filter((p) => p.include_in_all)
  );

  const availableForFallback = $derived(
    providers.filter(
      (p) =>
        !fallbackOrder.includes(p.id) &&
        p.manifest_enabled &&
        p.id !== defaultProvider &&
        (!p.requires_api_key || hasEffectiveKey(p))
    )
  );

  const kindBadge = (k: ProviderRow['kind']) => {
    if (k === 'atom') return { label: 'Atom XML', cls: 'bg-sky-100 text-sky-800 dark:bg-sky-900/40 dark:text-sky-300' };
    if (k === 'json') return { label: 'HTTP JSON', cls: 'bg-emerald-100 text-emerald-800 dark:bg-emerald-900/40 dark:text-emerald-300' };
    if (k === 'plugin') return { label: 'Plugin Bin', cls: 'bg-amber-100 text-amber-800 dark:bg-amber-900/40 dark:text-amber-300' };
    return { label: 'Built-in', cls: 'sr-card-alt sr-muted' };
  };

  function providerName(id: string): string {
    if (id === 'all') return 'All included sources';
    return providers.find((p) => p.id === id)?.name || id;
  }

  async function load() {
    loading = true;
    try {
      const res = await api.adminGetMetadataSettings();
      pluginsDir = res.plugins_dir || '';
      providers = res.providers || [];
      defaultProvider = res.default_provider || 'all';
      fallbackOrder = res.fallback_order || [];
      disabledProviders = res.disabled_providers || [];
      apiKeyDrafts = {};
      clearedKeys = [];
      testProvider = defaultProvider;
    } catch (e) {
      notify('error', e instanceof Error ? e.message : 'Failed loading metadata settings');
    } finally {
      loading = false;
    }
  }

  onMount(() => {
    void load();
  });

  function ensureValidDefault() {
    const activeIds = providers.filter((p) => isRowEnabled(p)).map((p) => p.id);
    const hasInAll = providers.some((p) => isRowEnabled(p) && p.include_in_all);
    if (defaultProvider === 'all') {
      if (!hasInAll && activeIds.length > 0) defaultProvider = activeIds[0];
    } else if (!activeIds.includes(defaultProvider)) {
      defaultProvider = hasInAll ? 'all' : activeIds[0] || 'all';
    }
  }

  function toggleEnabled(id: string) {
    const p = providers.find((x) => x.id === id);
    if (disabledProviders.includes(id)) {
      if (p?.requires_api_key && !hasEffectiveKey(p)) {
        notify('error', `Enter an API key for ${p.name} before enabling it.`);
        return;
      }
      disabledProviders = disabledProviders.filter((x) => x !== id);
    } else {
      disabledProviders = [...disabledProviders, id];
      if (defaultProvider === id) {
        ensureValidDefault();
        notify('info', `Default provider switched to "${providerName(defaultProvider)}" because "${providerName(id)}" was disabled.`);
      } else {
        ensureValidDefault();
      }
    }
  }

  function onDefaultProviderChange(next: string) {
    defaultProvider = next;
    if (next !== 'all') {
      fallbackOrder = fallbackOrder.filter((x) => x !== next);
    }
  }

  function addFallback() {
    const id = addFallbackId;
    if (!id || fallbackOrder.includes(id)) return;
    fallbackOrder = [...fallbackOrder, id];
    addFallbackId = '';
  }

  function resetFallbackChain() {
    const inAll = enabledProviders.filter((p) => p.include_in_all && p.id !== defaultProvider).map((p) => p.id);
    const others = enabledProviders.filter((p) => !p.include_in_all && p.id !== defaultProvider).map((p) => p.id);
    fallbackOrder = [...inAll, ...others];
    notify('info', 'Fallback chain reset to enabled providers');
  }

  function moveFallback(idx: number, dir: -1 | 1) {
    const nextIdx = idx + dir;
    if (nextIdx < 0 || nextIdx >= fallbackOrder.length) return;
    const next = [...fallbackOrder];
    const tmp = next[idx];
    next[idx] = next[nextIdx];
    next[nextIdx] = tmp;
    fallbackOrder = next;
  }

  function removeFallback(idx: number) {
    fallbackOrder = fallbackOrder.filter((_, i) => i !== idx);
  }

  function markClearKey(id: string) {
    if (!clearedKeys.includes(id)) clearedKeys = [...clearedKeys, id];
    const next = { ...apiKeyDrafts };
    delete next[id];
    apiKeyDrafts = next;
    const p = providers.find((x) => x.id === id);
    if (p?.requires_api_key) {
      if (!disabledProviders.includes(id)) {
        disabledProviders = [...disabledProviders, id];
      }
      ensureValidDefault();
      notify('info', `${p.name} requires an API key — it will be disabled when you save.`);
    }
  }

  async function save() {
    saving = true;
    try {
      const api_keys: Record<string, string> = {};
      for (const [k, v] of Object.entries(apiKeyDrafts)) {
        if (v && v.trim()) api_keys[k] = v.trim();
      }
      const res = await api.adminSaveMetadataSettings({
        default_provider: defaultProvider,
        fallback_order: fallbackOrder,
        disabled_providers: disabledProviders,
        api_keys,
        clear_api_keys: clearedKeys,
      });
      pluginsDir = res.plugins_dir || pluginsDir;
      providers = res.providers || providers;
      defaultProvider = res.default_provider;
      fallbackOrder = res.fallback_order;
      disabledProviders = res.disabled_providers;
      apiKeyDrafts = {};
      clearedKeys = [];
      testProvider = res.default_provider;
      notify('success', 'Metadata provider settings saved');
    } catch (e) {
      notify('error', e instanceof Error ? e.message : 'Failed saving metadata settings');
    } finally {
      saving = false;
    }
  }

  async function runTestSearch() {
    const q = testQuery.trim();
    if (!q) return;
    testing = true;
    testResult = null;
    try {
      const res = await api.metadataSearch(testProvider || defaultProvider, q, true);
      testResult = {
        ok: (res.items || []).length > 0,
        count: (res.items || []).length,
        used_provider: res.used_provider,
        fallback_used: res.fallback_used,
        attempted: res.attempted,
        sample: (res.items || []).slice(0, 3).map((x) => `${x.title}${x.authors?.length ? ` — ${x.authors[0]}` : ''}`),
      };
    } catch (e) {
      testResult = {
        ok: false,
        error: e instanceof Error ? e.message : 'Search failed',
      };
    } finally {
      testing = false;
    }
  }
</script>

<div class="space-y-5">
  {#if loading}
    <div class="sr-card py-12 text-center text-sm sr-muted">{tr('Loading metadata providers…')}</div>
  {:else}
    <!-- Default Provider & Fallback Order -->
    <section class="sr-card p-5 space-y-5">
      <div class="flex flex-wrap items-start justify-between gap-2">
        <div>
          <h2 class="font-editorial font-bold text-lg">{tr('Default Provider & Fallback Order')}</h2>
          <p class="text-xs sr-muted mt-0.5">
            {tr('Choose which source Fetch Metadata selects first, and which providers run automatically if it errors or finds no results.')}
          </p>
        </div>
        <button type="button" onclick={load} class="sr-btn-secondary inline-flex items-center gap-1.5 px-3 py-1.5 text-xs font-medium rounded-xl">
          <Icons name="refresh" class="w-3.5 h-3.5" />
          <span>{tr('Reload Plugins')}</span>
        </button>
      </div>

      <div class="grid grid-cols-1 md:grid-cols-2 gap-4 text-sm">
        <label class="block">
          <span class="text-xs font-medium sr-muted">{tr('Default Provider')}</span>
          <select
            value={defaultProvider}
            onchange={(e) => onDefaultProviderChange((e.currentTarget as HTMLSelectElement).value)}
            class="mt-1 sr-input w-full px-3 py-2 text-sm"
          >
            {#if enabledInAll.length > 0}
              <option value="all">
                {tr('All included')} ({enabledInAll.length})
              </option>
            {/if}
            {#each enabledProviders as p (p.id)}
              <option value={p.id}>{p.name}</option>
            {/each}
          </select>
          <span class="block mt-1 text-[11px] sr-muted">
            {#if defaultProvider === 'all'}
              Queries {enabledInAll.length} enabled <strong>In All</strong> source(s) in parallel, then falls back down the chain below.
            {:else}
              Queries <strong>{providerName(defaultProvider)}</strong> first, then walks the fallback chain below if empty or failing.
            {/if}
          </span>
        </label>

        <div class="sr-card-alt p-3 text-xs space-y-1 flex flex-col justify-center">
          <div class="font-semibold">{tr('Hot-reload Plugins Folder')}</div>
          <code class="font-mono break-all sr-muted text-[11px]">{pluginsDir || '(using built-in providers only)'}</code>
          <div class="sr-muted text-[11px]">Add/edit manifests inside <code>metadata_plugins/</code> and click Reload Plugins.</div>
        </div>
      </div>

      <!-- Fallback Chain -->
      <div class="pt-4 border-t sr-border space-y-3">
        <div class="flex flex-wrap items-center justify-between gap-2">
          <div>
            <h3 class="text-xs font-semibold uppercase tracking-wide sr-muted">{tr('Fallback Chain (tried in order)')}</h3>
            <p class="text-[11px] sr-muted mt-0.5">{tr('Skipped automatically if disabled, already tried, or missing a required API key.')}</p>
          </div>
          <div class="flex flex-wrap items-center gap-2">
            <button
              type="button"
              onclick={resetFallbackChain}
              class="sr-btn-secondary px-2.5 py-1.5 text-xs font-medium rounded-xl"
              title={tr('Fill fallback chain with all enabled providers')}
            >{tr('Reset Chain')}</button>
            <select bind:value={addFallbackId} class="sr-input px-2.5 py-1.5 text-xs">
              <option value="">+ {tr('Add provider…')}</option>
              {#each availableForFallback as p (p.id)}
                <option value={p.id}>{p.name}</option>
              {/each}
            </select>
            <button
              type="button"
              onclick={addFallback}
              disabled={!addFallbackId}
              class="sr-btn-secondary px-3 py-1.5 text-xs font-semibold rounded-xl disabled:opacity-50"
            >{tr('Add')}</button>
          </div>
        </div>

        {#if fallbackOrder.length === 0}
          <div class="sr-card-alt p-4 text-xs sr-muted text-center">
            No fallback providers configured. Pick providers from the dropdown above to enable automatic fallback.
          </div>
        {:else}
          <div class="space-y-1.5">
            {#each fallbackOrder as fid, idx (fid)}
              {@const isDis = disabledProviders.includes(fid)}
              <div class="sr-card-alt px-3 py-2 flex items-center justify-between gap-2 text-xs">
                <div class="flex items-center gap-2.5 min-w-0">
                  <span class="w-5 h-5 rounded-full sr-badge-accent flex items-center justify-center font-bold text-[10px] shrink-0">{idx + 1}</span>
                  <span class="font-semibold truncate {isDis ? 'line-through sr-muted' : ''}">{providerName(fid)}</span>
                  <code class="font-mono sr-muted text-[10px] hidden sm:inline">{fid}</code>
                  {#if isDis}
                    <span class="px-1.5 py-0.5 rounded text-[10px] bg-amber-100 text-amber-800 dark:bg-amber-900/40 dark:text-amber-300">Disabled</span>
                  {/if}
                </div>
                <div class="flex items-center gap-1 shrink-0">
                  <button
                    type="button"
                    disabled={idx === 0}
                    onclick={() => moveFallback(idx, -1)}
                    class="sr-btn-secondary px-2 py-1 rounded-lg disabled:opacity-35"
                    title="Move up"
                    aria-label="Move up"
                  >↑</button>
                  <button
                    type="button"
                    disabled={idx === fallbackOrder.length - 1}
                    onclick={() => moveFallback(idx, 1)}
                    class="sr-btn-secondary px-2 py-1 rounded-lg disabled:opacity-35"
                    title="Move down"
                    aria-label="Move down"
                  >↓</button>
                  <button
                    type="button"
                    onclick={() => removeFallback(idx)}
                    class="px-2 py-1 rounded-lg text-rose-600 dark:text-rose-400 hover:bg-rose-50 dark:hover:bg-rose-950/30 font-bold"
                    title="Remove"
                    aria-label="Remove"
                  >✕</button>
                </div>
              </div>
            {/each}
          </div>
        {/if}
      </div>
    </section>

    <!-- Providers & API Keys -->
    <section class="sr-card p-5 space-y-4">
      <div>
        <h2 class="font-editorial font-bold text-lg">{tr('Providers & API Keys')}</h2>
        <p class="text-xs sr-muted mt-0.5">
          All API keys are encrypted with Fernet before saving to <code>app.db</code>. Leave an input blank to keep its saved key.
        </p>
      </div>

      <div class="space-y-2.5">
        {#each providers as p (p.id)}
          {@const badge = kindBadge(p.kind)}
          {@const hasKeyNow = hasEffectiveKey(p)}
          {@const blockedByKey = p.requires_api_key && !hasKeyNow}
          {@const isEnabled = isRowEnabled(p)}
          {@const keyCleared = clearedKeys.includes(p.id)}
          {@const hasSavedKey = p.has_api_key && !keyCleared}
          <div class="rounded-xl border sr-border p-3.5 space-y-2.5 transition {isEnabled ? 'bg-[var(--sr-surface-alt)]/40' : 'opacity-70 bg-[var(--sr-surface-alt)]/20'}">
            <div class="flex flex-wrap items-center justify-between gap-2">
              <div class="flex flex-wrap items-center gap-2 min-w-0">
                <span class="font-semibold text-sm">{p.name}</span>
                <code class="text-[10px] font-mono sr-muted">{p.id}</code>
                <span class="px-2 py-0.5 rounded-full text-[10px] font-semibold {badge.cls}">{badge.label}</span>
                {#if p.include_in_all}
                  <span class="px-2 py-0.5 rounded-full text-[10px] sr-badge-accent font-medium">{tr('In All')}</span>
                {/if}
                {#if p.requires_api_key}
                  <span class="px-2 py-0.5 rounded-full text-[10px] font-semibold {hasKeyNow ? 'bg-emerald-100 text-emerald-800 dark:bg-emerald-900/40 dark:text-emerald-300' : 'bg-rose-100 text-rose-700 dark:bg-rose-900/40 dark:text-rose-300'}">
                    {hasSavedKey ? tr('API Key OK') : hasKeyNow ? tr('API Key ready (save to apply)') : tr('API Key required')}
                  </span>
                {/if}
              </div>

              <label class="inline-flex items-center gap-2 text-xs font-medium shrink-0 {!p.manifest_enabled || blockedByKey ? 'cursor-not-allowed opacity-70' : 'cursor-pointer'}" title={blockedByKey ? tr('Enter an API key below to enable this provider') : ''}>
                <input
                  type="checkbox"
                  checked={isEnabled}
                  disabled={!p.manifest_enabled || blockedByKey}
                  onchange={() => toggleEnabled(p.id)}
                  class="sr-accent-check w-4 h-4 rounded disabled:opacity-50"
                />
                <span>{!p.manifest_enabled ? tr('Disabled in manifest') : blockedByKey ? tr('Key required to enable') : isEnabled ? tr('Enabled') : tr('Disabled')}</span>
              </label>
            </div>

            {#if p.description}
              <p class="text-[11px] sr-muted leading-relaxed">{p.description}</p>
            {/if}

            <div class="flex flex-wrap items-center gap-2">
              <div class="relative flex-1 min-w-[220px]">
                <input
                  type={revealKeys[p.id] ? 'text' : 'password'}
                  bind:value={apiKeyDrafts[p.id]}
                  placeholder={hasSavedKey ? tr('Key saved — enter new value to replace') : p.requires_api_key ? tr('Enter required API key…') : tr('Optional API key')}
                  class="sr-input w-full px-3 py-1.5 pr-9 font-mono text-xs"
                />
                <button
                  type="button"
                  onclick={() => (revealKeys = { ...revealKeys, [p.id]: !revealKeys[p.id] })}
                  class="absolute right-2 top-1/2 -translate-y-1/2 p-1 sr-muted hover:text-[var(--sr-ink)]"
                  aria-label={revealKeys[p.id] ? tr('Hide key') : tr('Show key')}
                >
                  <Icons name={revealKeys[p.id] ? 'eye-off' : 'eye'} class="w-3.5 h-3.5" />
                </button>
              </div>
              {#if hasSavedKey}
                <button
                  type="button"
                  onclick={() => markClearKey(p.id)}
                  class="px-2.5 py-1.5 text-xs rounded-xl border border-rose-300 dark:border-rose-800 text-rose-600 dark:text-rose-400 hover:bg-rose-50 dark:hover:bg-rose-950/30"
                >{tr('Clear Key')}</button>
              {:else if keyCleared}
                <span class="text-[11px] text-amber-700 dark:text-amber-400">{tr('Will clear on save')}</span>
              {/if}
            </div>
          </div>
        {/each}
      </div>

      <div class="pt-4 border-t sr-border flex justify-end">
        <button type="button" onclick={save} disabled={saving} class="sr-accent-btn px-5 py-2 text-sm font-semibold rounded-xl disabled:opacity-50">
          {saving ? tr('Saving…') : tr('Save Metadata Settings')}
        </button>
      </div>
    </section>

    <!-- Live Test Search -->
    <section class="sr-card p-5 space-y-3">
      <div>
        <h2 class="font-editorial font-bold text-base">{tr('Test Metadata Search')}</h2>
        <p class="text-xs sr-muted mt-0.5">{tr('Save your settings above first, then test how default provider & fallback behave.')}</p>
      </div>
      <div class="flex flex-wrap gap-2">
        <select bind:value={testProvider} class="sr-input px-3 py-1.5 text-xs">
          <option value="all">{tr('All included')}</option>
          {#each enabledProviders as p (p.id)}
            <option value={p.id}>{p.name}</option>
          {/each}
        </select>
        <input
          bind:value={testQuery}
          placeholder="e.g. Dune, Nhà giả kim, 9780441172719…"
          class="sr-input flex-1 min-w-[200px] px-3 py-1.5 text-xs"
          onkeydown={(e) => { if (e.key === 'Enter') void runTestSearch(); }}
        />
        <button type="button" onclick={runTestSearch} disabled={testing || !testQuery.trim()} class="sr-btn-secondary px-4 py-1.5 text-xs font-semibold rounded-xl disabled:opacity-50">
          {testing ? tr('Searching…') : tr('Test Search')}
        </button>
      </div>

      {#if testResult}
        <div class="rounded-xl border px-3.5 py-2.5 text-xs space-y-1.5 {testResult.ok ? 'bg-emerald-50 dark:bg-emerald-950/30 border-emerald-200 dark:border-emerald-800 text-emerald-900 dark:text-emerald-200' : 'bg-rose-50 dark:bg-rose-950/30 border-rose-200 dark:border-rose-800 text-rose-800 dark:text-rose-200'}">
          {#if testResult.error}
            <div><strong>{tr('Error')}:</strong> {testResult.error}</div>
          {:else}
            <div class="font-semibold">
              {tr('Found')} {testResult.count} {tr('results via')} <code>{testResult.used_provider}</code>
              {#if testResult.fallback_used}
                <span class="ml-1 px-1.5 py-0.5 rounded bg-amber-200/80 dark:bg-amber-900/60 text-amber-900 dark:text-amber-200 text-[10px]">{tr('Fallback triggered')}</span>
              {/if}
            </div>
            {#if testResult.attempted && testResult.attempted.length > 0}
              <div class="text-[11px] opacity-80">{tr('Attempted')}: {testResult.attempted.join(' → ')}</div>
            {/if}
            {#if testResult.sample && testResult.sample.length > 0}
              <ul class="list-disc pl-4 space-y-0.5 text-[11px]">
                {#each testResult.sample as line}<li>{line}</li>{/each}
              </ul>
            {/if}
          {/if}
        </div>
      {/if}
    </section>
  {/if}
</div>
