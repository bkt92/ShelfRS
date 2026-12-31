<script lang="ts">
  import { api } from '../api';
  import Icons from './Icons.svelte';

  let {
    label,
    value = $bindable(''),
    placeholder = '',
    folderOnly = false,
    showMetadataHint = false,
    mono = true,
  }: {
    label: string;
    value: string;
    placeholder?: string;
    folderOnly?: boolean;
    showMetadataHint?: boolean;
    mono?: boolean;
  } = $props();

  type Entry = { name: string; path: string; is_dir: boolean };

  let openSuggest = $state(false);
  let suggestItems = $state<Entry[]>([]);
  let modalOpen = $state(false);
  let browseCwd = $state('');
  let browseParent = $state('/');
  let browseEntries = $state<Entry[]>([]);
  let browseHasDb = $state(false);
  let browseLoading = $state(false);
  let timer: ReturnType<typeof setTimeout> | null = null;

  async function fetchSuggest(q: string) {
    try {
      const res = await api.browsePath(q, folderOnly);
      suggestItems = res.entries.slice(0, 12);
      openSuggest = suggestItems.length > 0;
    } catch {
      suggestItems = [];
      openSuggest = false;
    }
  }

  function onInput() {
    if (timer) clearTimeout(timer);
    timer = setTimeout(() => fetchSuggest(value), 120);
  }

  function pickSuggest(entry: Entry) {
    value = entry.is_dir ? `${entry.path}/` : entry.path;
    if (entry.is_dir) {
      fetchSuggest(value);
    } else {
      openSuggest = false;
    }
  }

  async function loadDir(dir: string) {
    browseLoading = true;
    try {
      const res = await api.browsePath(dir, folderOnly);
      browseCwd = res.cwd;
      browseParent = res.parent;
      browseEntries = res.entries;
      browseHasDb = res.has_metadata_db;
    } catch {
      browseEntries = [];
    } finally {
      browseLoading = false;
    }
  }

  function openModal() {
    openSuggest = false;
    modalOpen = true;
    loadDir(value.trim() || '');
  }

  function chooseEntry(entry: Entry) {
    if (entry.is_dir) {
      loadDir(entry.path);
    } else {
      value = entry.path;
      modalOpen = false;
    }
  }

  function selectCurrentFolder() {
    value = browseCwd;
    modalOpen = false;
  }
</script>

<div class="relative">
  <span class="text-xs font-medium text-stone-500 block">{label}</span>
  <div class="mt-1 flex rounded-lg border border-stone-300 dark:border-stone-700 overflow-hidden bg-white dark:bg-stone-900 focus-within:ring-2 focus-within:ring-amber-600/40 focus-within:border-orange-700 dark:border-amber-500">
    <input
      type="text"
      bind:value
      {placeholder}
      oninput={onInput}
      onfocus={() => value.trim() && fetchSuggest(value)}
      onblur={() => setTimeout(() => (openSuggest = false), 150)}
      class="flex-1 min-w-0 px-3 py-2 text-sm bg-transparent focus:outline-none {mono ? 'font-mono text-xs' : ''}"
    />
    <button
      type="button"
      onclick={openModal}
      title={folderOnly ? 'Browse folder' : 'Browse file or folder'}
      class="px-3 border-l border-stone-300 dark:border-stone-700 bg-stone-50 dark:bg-stone-800 hover:bg-stone-100 dark:hover:bg-stone-700 text-stone-600 dark:text-stone-300 flex items-center"
    >
      <Icons name="file" class="w-4 h-4" />
    </button>
  </div>

  {#if openSuggest && suggestItems.length > 0}
    <div class="absolute z-30 left-0 right-0 mt-1 rounded-xl bg-white dark:bg-stone-900 border border-stone-200 dark:border-stone-700 shadow-xl max-h-56 overflow-y-auto">
      {#each suggestItems as entry}
        <button
          type="button"
          onmousedown={(e) => {
            e.preventDefault();
            pickSuggest(entry);
          }}
          class="w-full px-3 py-1.5 text-left text-xs font-mono flex items-center gap-2 hover:bg-orange-50 dark:hover:bg-stone-800"
        >
          <span class="{entry.is_dir ? 'text-amber-700' : 'text-stone-400'} shrink-0">
            {entry.is_dir ? '📁' : '📄'}
          </span>
          <span class="truncate">{entry.path}</span>
        </button>
      {/each}
    </div>
  {/if}
</div>

{#if modalOpen}
  <div class="fixed inset-0 z-50 flex items-center justify-center bg-black/50 backdrop-blur-xs p-4" role="dialog" aria-modal="true">
    <div class="w-full max-w-xl max-h-[82vh] flex flex-col rounded-2xl bg-white dark:bg-stone-900 border border-stone-200 dark:border-stone-800 shadow-2xl overflow-hidden">
      <div class="flex items-center justify-between px-4 py-3 border-b border-stone-200 dark:border-stone-800">
        <div class="font-semibold text-sm flex items-center gap-2">
          <span>{folderOnly ? 'Select Folder' : 'Select File or Folder'}</span>
          {#if showMetadataHint && browseHasDb}
            <span class="px-2 py-0.5 text-[11px] rounded-full bg-emerald-100 text-emerald-800 dark:bg-emerald-900/40 dark:text-emerald-300">
              metadata.db found
            </span>
          {/if}
        </div>
        <button type="button" onclick={() => (modalOpen = false)} class="p-1 rounded-lg hover:bg-stone-100 dark:hover:bg-stone-800" aria-label="Close">
          <Icons name="x" class="w-4 h-4" />
        </button>
      </div>

      <div class="px-4 py-2.5 border-b border-stone-200 dark:border-stone-800 flex items-center gap-2 bg-stone-50 dark:bg-stone-900/60">
        <button
          type="button"
          onclick={() => loadDir(browseParent)}
          class="px-2.5 py-1.5 text-xs rounded-lg border border-stone-300 dark:border-stone-700 hover:bg-stone-100 dark:hover:bg-stone-800 shrink-0"
          title="Parent folder"
        >
          ↑ Up
        </button>
        <input
          type="text"
          bind:value={browseCwd}
          onkeydown={(e) => { if (e.key === 'Enter') { e.preventDefault(); loadDir(browseCwd); } }}
          class="flex-1 min-w-0 px-2.5 py-1.5 text-xs font-mono rounded-lg border border-stone-300 dark:border-stone-700 bg-white dark:bg-stone-800"
        />
        <button
          type="button"
          onclick={() => loadDir(browseCwd)}
          class="px-2.5 py-1.5 text-xs rounded-lg border border-stone-300 dark:border-stone-700 hover:bg-stone-100 dark:hover:bg-stone-800 shrink-0"
        >
          Go
        </button>
      </div>

      <div class="flex-1 overflow-y-auto divide-y divide-stone-100 dark:divide-stone-800/70">
        {#if browseLoading}
          <div class="py-10 text-center text-sm text-stone-500">Loading…</div>
        {:else if browseEntries.length === 0}
          <div class="py-10 text-center text-sm text-stone-500">No entries in this directory.</div>
        {:else}
          {#each browseEntries as entry}
            <button
              type="button"
              onclick={() => chooseEntry(entry)}
              class="w-full px-4 py-2 text-left text-sm flex items-center justify-between gap-2 hover:bg-orange-50 dark:hover:bg-stone-800 transition"
            >
              <span class="flex items-center gap-2 min-w-0">
                <span class="shrink-0">{entry.is_dir ? '📁' : '📄'}</span>
                <span class="truncate font-mono text-xs {entry.is_dir ? 'font-semibold text-orange-900 dark:text-amber-300' : 'text-stone-700 dark:text-stone-300'}">
                  {entry.name}
                </span>
              </span>
              {#if entry.is_dir}
                <span class="text-[11px] text-stone-400 shrink-0">Open →</span>
              {/if}
            </button>
          {/each}
        {/if}
      </div>

      <div class="flex items-center justify-between px-4 py-3 border-t border-stone-200 dark:border-stone-800 bg-stone-50 dark:bg-stone-900/60">
        <span class="text-[11px] font-mono text-stone-500 truncate pr-3">{browseCwd}</span>
        <div class="flex gap-2 shrink-0">
          <button type="button" onclick={() => (modalOpen = false)} class="px-3 py-1.5 text-xs rounded-lg border border-stone-300 dark:border-stone-700">
            Cancel
          </button>
          <button type="button" onclick={selectCurrentFolder} class="px-3 py-1.5 text-xs font-medium rounded-lg bg-orange-800 dark:bg-amber-600 text-white hover:bg-orange-900 dark:hover:bg-amber-700">
            Select This Folder
          </button>
        </div>
      </div>
    </div>
  </div>
{/if}
