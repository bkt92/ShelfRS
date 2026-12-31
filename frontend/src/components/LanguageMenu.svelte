<script lang="ts">
  import { onMount } from 'svelte';
  import { i18nState, isRtlLocale, SUPPORTED_LOCALES, tr } from '../i18n.svelte';
  import Icons from './Icons.svelte';

  let {
    onSelect,
    compact = false,
    align = 'end',
  }: {
    onSelect: (code: string) => void | Promise<void>;
    compact?: boolean;
    align?: 'start' | 'end';
  } = $props();

  let open = $state(false);
  let query = $state('');
  let rootEl = $state<HTMLDivElement | null>(null);
  let searchEl = $state<HTMLInputElement | null>(null);

  const currentOpt = $derived(
    SUPPORTED_LOCALES.find((l) => l.code === i18nState.locale) ?? SUPPORTED_LOCALES[0]
  );

  const shortBadge = $derived.by(() => {
    const c = currentOpt.code;
    if (c === 'zh_Hans_CN') return '简';
    if (c === 'zh_Hant_TW') return '繁';
    if (c === 'pt_BR') return 'PT-BR';
    return c.toUpperCase().slice(0, 2);
  });

  const filtered = $derived.by(() => {
    const q = query.trim().toLowerCase();
    if (!q) return SUPPORTED_LOCALES;
    return SUPPORTED_LOCALES.filter(
      (l) =>
        l.label.toLowerCase().includes(q) ||
        l.code.toLowerCase().includes(q)
    );
  });

  function toggle() {
    open = !open;
    if (open) {
      query = '';
      setTimeout(() => searchEl?.focus(), 0);
    }
  }

  async function pick(code: string) {
    open = false;
    query = '';
    if (code !== i18nState.locale) {
      await onSelect(code);
    }
  }

  onMount(() => {
    const onDocClick = (e: MouseEvent) => {
      if (open && rootEl && !rootEl.contains(e.target as Node)) open = false;
    };
    const onEsc = (e: KeyboardEvent) => {
      if (e.key === 'Escape' && open) open = false;
    };
    document.addEventListener('click', onDocClick);
    window.addEventListener('keydown', onEsc);
    return () => {
      document.removeEventListener('click', onDocClick);
      window.removeEventListener('keydown', onEsc);
    };
  });
</script>

<div bind:this={rootEl} class="relative inline-block">
  <button
    type="button"
    onclick={toggle}
    class="inline-flex items-center gap-1 rounded-xl border transition cursor-pointer {compact
      ? 'px-2 py-1.5 text-[11px] font-semibold border-[#e5dccd] dark:border-[#312b24] hover:bg-[#f4eee4] dark:hover:bg-[#2a241d]'
      : 'px-2 py-1.5 text-xs font-medium border-transparent hover:bg-[#e5dccd]/60 dark:hover:bg-[#312b24]'}"
    title={`${tr('Language')}: ${currentOpt.label}`}
    aria-label={`${tr('Language')}: ${currentOpt.label}`}
    aria-expanded={open}
    aria-haspopup="listbox"
  >
    <Icons name="globe" class="w-4 h-4 shrink-0" />
    <span class="{compact ? 'inline' : 'hidden xl:inline'} tracking-tight">{shortBadge}</span>
  </button>

  {#if open}
    <div
      class="absolute z-50 mt-1.5 w-60 rounded-2xl border sr-border bg-[var(--sr-surface)] shadow-xl overflow-hidden {align === 'start' ? 'start-0' : 'end-0'}"
      role="listbox"
      aria-label={tr('Language')}
    >
      <div class="p-2 border-b sr-border">
        <div class="relative">
          <Icons name="search" class="w-3.5 h-3.5 sr-muted absolute start-2.5 top-1/2 -translate-y-1/2 pointer-events-none" />
          <input
            bind:this={searchEl}
            type="text"
            bind:value={query}
            placeholder={tr('Search language…')}
            class="sr-input w-full ps-8 pe-2.5 py-1.5 text-xs"
          />
        </div>
      </div>
      <div class="max-h-72 overflow-y-auto p-1.5 space-y-0.5">
        {#each filtered as loc (loc.code)}
          {@const active = loc.code === i18nState.locale}
          <button
            type="button"
            role="option"
            aria-selected={active}
            onclick={() => void pick(loc.code)}
            class="w-full flex items-center justify-between gap-2 px-2.5 py-1.5 rounded-lg text-xs text-start transition cursor-pointer {active
              ? 'sr-option-active font-semibold'
              : 'hover:bg-[var(--sr-surface-alt)]'}"
          >
            <span class="truncate">{loc.label.replace(/\s*\([^)]+\)\s*$/, '')}</span>
            <span class="inline-flex items-center gap-1 shrink-0">
              {#if isRtlLocale(loc.code)}
                <span class="px-1 py-0.2 rounded text-[9px] font-semibold border sr-border sr-muted">RTL</span>
              {/if}
              <span class="text-[10px] font-mono sr-muted">{loc.code}</span>
              {#if active}
                <Icons name="check" class="w-3.5 h-3.5 text-[var(--sr-accent-text)]" />
              {/if}
            </span>
          </button>
        {:else}
          <div class="px-3 py-4 text-center text-xs sr-muted">{tr('No items found.')}</div>
        {/each}
      </div>
    </div>
  {/if}
</div>
