<script lang="ts">
  import { onMount } from 'svelte';
  import { api } from '../api';

  type LangItem = { code: string; name: string };

  let {
    id = 'lang-picker',
    value = $bindable(''),
    multiple = true,
    includeAll = false,
    placeholder = 'Search language (e.g. Vietnamese, English, French)…',
  }: {
    id?: string;
    value: string;
    multiple?: boolean;
    includeAll?: boolean;
    placeholder?: string;
  } = $props();

  let allLangs = $state<LangItem[]>([]);
  let query = $state('');
  let open = $state(false);

  onMount(async () => {
    try {
      const list = await api.isoLanguages();
      allLangs = includeAll ? [{ code: 'all', name: 'All Languages' }, ...list] : list;
    } catch {
      allLangs = [
        { code: 'eng', name: 'English' },
        { code: 'vie', name: 'Vietnamese' },
        { code: 'fra', name: 'French' },
        { code: 'deu', name: 'German' },
        { code: 'spa', name: 'Spanish' },
        { code: 'jpn', name: 'Japanese' },
        { code: 'zho', name: 'Chinese' },
        { code: 'kor', name: 'Korean' },
      ];
    }
  });

  const selectedCodes = $derived(
    value
      .split(',')
      .map((s) => s.trim())
      .filter(Boolean)
  );

  function labelFor(code: string): string {
    const lower = code.toLowerCase();
    const exact = allLangs.find((l) => l.code.toLowerCase() === lower);
    if (exact) return exact.name;
    const base = lower.split(/[-_]/)[0];
    const byBase = allLangs.find((l) => l.code.toLowerCase().startsWith(base));
    return byBase ? byBase.name : code;
  }

  const matches = $derived.by(() => {
    const q = query.trim().toLowerCase();
    return allLangs
      .filter((l) => {
        if (multiple && selectedCodes.some((c) => c.toLowerCase() === l.code.toLowerCase())) return false;
        if (!q) return true;
        return l.name.toLowerCase().includes(q) || l.code.toLowerCase().includes(q);
      })
      .slice(0, 30);
  });

  function pick(code: string) {
    if (multiple) {
      value = [...selectedCodes, code].join(', ');
    } else {
      value = code;
    }
    query = '';
    open = false;
  }

  function remove(code: string) {
    if (multiple) {
      value = selectedCodes.filter((c) => c !== code).join(', ');
    } else {
      value = includeAll ? 'all' : '';
    }
  }

  function onKeydown(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      open = false;
    } else if (e.key === 'Enter' && open && matches.length > 0) {
      e.preventDefault();
      pick(matches[0].code);
    } else if (e.key === 'Backspace' && !query && multiple && selectedCodes.length > 0) {
      remove(selectedCodes[selectedCodes.length - 1]);
    }
  }
</script>

<div class="relative">
  <div
    class="flex flex-wrap items-center gap-1.5 min-h-[38px] px-2 py-1 rounded-lg border border-stone-300 dark:border-stone-700 bg-white dark:bg-stone-800 focus-within:ring-2 focus-within:ring-amber-600"
  >
    {#each selectedCodes as code}
      <span class="inline-flex items-center gap-1 px-2 py-0.5 text-xs rounded-md bg-orange-100 text-orange-900 dark:bg-amber-950/50 dark:text-amber-200 font-medium">
        {labelFor(code)} <span class="opacity-65 font-mono text-[10px]">({code})</span>
        <button
          type="button"
          onclick={() => remove(code)}
          class="hover:text-rose-600 leading-none ml-0.5"
          aria-label="Remove {code}"
        >×</button>
      </span>
    {/each}
    <input
      {id}
      bind:value={query}
      {placeholder}
      onfocus={() => (open = true)}
      onblur={() => setTimeout(() => (open = false), 150)}
      onkeydown={onKeydown}
      autocomplete="off"
      class="flex-1 min-w-[120px] py-0.5 px-1 text-sm bg-transparent focus:outline-none"
    />
  </div>

  {#if open && matches.length > 0}
    <div class="absolute z-20 w-full mt-1 max-h-56 overflow-y-auto rounded-xl bg-white dark:bg-stone-800 border border-stone-200 dark:border-stone-700 shadow-xl divide-y divide-stone-100 dark:divide-stone-700/60">
      {#each matches as item}
        <button
          type="button"
          onmousedown={(e) => { e.preventDefault(); pick(item.code); }}
          class="w-full px-3 py-1.5 text-left text-sm flex items-center justify-between hover:bg-orange-50 dark:hover:bg-stone-700"
        >
          <span class="font-medium">{item.name}</span>
          <span class="text-xs font-mono text-stone-400">{item.code}</span>
        </button>
      {/each}
    </div>
  {/if}
</div>
