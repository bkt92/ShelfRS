<script lang="ts">
  import { api } from '../api';

  let {
    id = 'tag-picker',
    value = $bindable(''),
    suggestKind = 'tags',
    placeholder = 'Type to search or add tag…',
  }: {
    id?: string;
    value: string;
    suggestKind?: 'tags' | 'authors' | 'publishers' | 'series';
    placeholder?: string;
  } = $props();

  let query = $state('');
  let suggestions = $state<string[]>([]);
  let open = $state(false);
  let timer: ReturnType<typeof setTimeout> | null = null;

  const chips = $derived(
    value
      .split(',')
      .map((s) => s.trim())
      .filter(Boolean)
  );

  function addChip(raw: string) {
    const clean = raw.trim().replace(/^,+|,+$/g, '');
    if (!clean) return;
    if (!chips.some((c) => c.toLowerCase() === clean.toLowerCase())) {
      value = [...chips, clean].join(', ');
    }
    query = '';
    suggestions = [];
  }

  function removeChip(chip: string) {
    value = chips.filter((c) => c !== chip).join(', ');
  }

  function fetchSuggestions() {
    if (timer) clearTimeout(timer);
    const q = query.trim();
    timer = setTimeout(async () => {
      try {
        const res = await api.suggest(suggestKind, q);
        suggestions = res.filter((s) => !chips.some((c) => c.toLowerCase() === s.toLowerCase())).slice(0, 20);
      } catch {
        suggestions = [];
      }
    }, 120);
  }

  function onInput() {
    if (query.includes(',')) {
      const parts = query.split(',');
      const last = parts.pop() || '';
      for (const p of parts) addChip(p);
      query = last;
    }
    open = true;
    fetchSuggestions();
  }

  function onKeydown(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      open = false;
    } else if (e.key === 'Enter' || e.key === ',') {
      if (query.trim()) {
        e.preventDefault();
        addChip(query);
      }
    } else if (e.key === 'Backspace' && !query && chips.length > 0) {
      removeChip(chips[chips.length - 1]);
    }
  }
</script>

<div class="relative">
  <div
    class="flex flex-wrap items-center gap-1.5 min-h-[38px] px-2 py-1 rounded-lg border border-stone-300 dark:border-stone-700 bg-white dark:bg-stone-800 focus-within:ring-2 focus-within:ring-amber-600"
  >
    {#each chips as chip (chip)}
      <span class="inline-flex items-center gap-1 px-2 py-0.5 text-xs rounded-md bg-stone-200/90 text-stone-800 dark:bg-stone-700 dark:text-stone-100 font-medium">
        <span class="truncate max-w-44">{chip}</span>
        <button
          type="button"
          onclick={() => removeChip(chip)}
          class="hover:text-rose-600 leading-none ml-0.5"
          aria-label="Remove {chip}"
        >×</button>
      </span>
    {/each}
    <input
      {id}
      bind:value={query}
      {placeholder}
      onfocus={() => { open = true; fetchSuggestions(); }}
      onblur={() => setTimeout(() => { if (query.trim()) addChip(query); open = false; }, 160)}
      oninput={onInput}
      onkeydown={onKeydown}
      autocomplete="off"
      class="flex-1 min-w-[120px] py-0.5 px-1 text-sm bg-transparent focus:outline-none"
    />
  </div>

  {#if open && (suggestions.length > 0 || (query.trim() && !chips.some((c) => c.toLowerCase() === query.trim().toLowerCase())))}
    <div class="absolute z-20 w-full mt-1 max-h-48 overflow-y-auto rounded-xl bg-white dark:bg-stone-800 border border-stone-200 dark:border-stone-700 shadow-xl divide-y divide-stone-100 dark:divide-stone-700/60">
      {#each suggestions as s}
        <button
          type="button"
          onmousedown={(e) => { e.preventDefault(); addChip(s); }}
          class="w-full px-3 py-1.5 text-left text-sm hover:bg-orange-50 dark:hover:bg-stone-700"
        >
          {s}
        </button>
      {/each}
      {#if query.trim() && !suggestions.some((s) => s.toLowerCase() === query.trim().toLowerCase()) && !chips.some((c) => c.toLowerCase() === query.trim().toLowerCase())}
        <button
          type="button"
          onmousedown={(e) => { e.preventDefault(); addChip(query); }}
          class="w-full px-3 py-1.5 text-left text-sm text-orange-800 dark:text-amber-400 hover:bg-orange-50 dark:hover:bg-stone-700"
        >
          + Add “{query.trim()}”
        </button>
      {/if}
    </div>
  {/if}
</div>
