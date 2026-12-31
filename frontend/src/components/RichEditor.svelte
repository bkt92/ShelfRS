<script lang="ts">
  import { onMount } from 'svelte';

  let {
    id = 'rich-editor',
    value = $bindable(''),
    placeholder = 'Write book description…',
  }: {
    id?: string;
    value: string;
    placeholder?: string;
  } = $props();

  let editorEl = $state<HTMLDivElement | null>(null);
  let sourceMode = $state(false);
  let initialized = false;

  onMount(() => {
    if (editorEl) {
      editorEl.innerHTML = value || '';
      initialized = true;
    }
  });

  // Sync external updates (e.g., when applying fetched metadata) into contenteditable
  $effect(() => {
    if (initialized && !sourceMode && editorEl && editorEl.innerHTML !== value) {
      if (document.activeElement !== editorEl) {
        editorEl.innerHTML = value || '';
      }
    }
  });

  function syncFromEditor() {
    if (editorEl) value = editorEl.innerHTML;
  }

  function exec(cmd: string, arg?: string) {
    if (sourceMode || !editorEl) return;
    editorEl.focus();
    document.execCommand(cmd, false, arg);
    syncFromEditor();
  }

  function insertLink() {
    const url = prompt('Enter URL (https://…):', 'https://');
    if (url && (url.startsWith('http://') || url.startsWith('https://') || url.startsWith('/'))) {
      exec('createLink', url);
    }
  }

  function toggleSource() {
    if (sourceMode) {
      sourceMode = false;
      requestAnimationFrame(() => {
        if (editorEl) editorEl.innerHTML = value || '';
      });
    } else {
      syncFromEditor();
      sourceMode = true;
    }
  }
</script>

<div class="rounded-lg border border-stone-300 dark:border-stone-700 bg-white dark:bg-stone-800 overflow-hidden">
  <!-- Toolbar -->
  <div class="flex flex-wrap items-center gap-1 px-2 py-1.5 border-b border-stone-200 dark:border-stone-700 bg-stone-50 dark:bg-stone-900/60 text-xs">
    <button type="button" disabled={sourceMode} onclick={() => exec('bold')} class="px-2 py-1 rounded font-bold hover:bg-stone-200 dark:hover:bg-stone-700 disabled:opacity-40" title="Bold (Ctrl+B)">B</button>
    <button type="button" disabled={sourceMode} onclick={() => exec('italic')} class="px-2 py-1 rounded italic hover:bg-stone-200 dark:hover:bg-stone-700 disabled:opacity-40" title="Italic (Ctrl+I)">I</button>
    <button type="button" disabled={sourceMode} onclick={() => exec('underline')} class="px-2 py-1 rounded underline hover:bg-stone-200 dark:hover:bg-stone-700 disabled:opacity-40" title="Underline (Ctrl+U)">U</button>
    <button type="button" disabled={sourceMode} onclick={() => exec('strikeThrough')} class="px-2 py-1 rounded line-through hover:bg-stone-200 dark:hover:bg-stone-700 disabled:opacity-40" title="Strikethrough">S</button>
    <span class="w-px h-4 bg-stone-300 dark:bg-stone-700 mx-0.5"></span>
    <button type="button" disabled={sourceMode} onclick={() => exec('formatBlock', 'P')} class="px-2 py-1 rounded hover:bg-stone-200 dark:hover:bg-stone-700 disabled:opacity-40" title="Paragraph">P</button>
    <button type="button" disabled={sourceMode} onclick={() => exec('formatBlock', 'H2')} class="px-2 py-1 rounded font-semibold hover:bg-stone-200 dark:hover:bg-stone-700 disabled:opacity-40" title="Heading 2">H2</button>
    <button type="button" disabled={sourceMode} onclick={() => exec('formatBlock', 'H3')} class="px-2 py-1 rounded font-semibold hover:bg-stone-200 dark:hover:bg-stone-700 disabled:opacity-40" title="Heading 3">H3</button>
    <button type="button" disabled={sourceMode} onclick={() => exec('formatBlock', 'BLOCKQUOTE')} class="px-2 py-1 rounded hover:bg-stone-200 dark:hover:bg-stone-700 disabled:opacity-40" title="Quote">❝</button>
    <span class="w-px h-4 bg-stone-300 dark:bg-stone-700 mx-0.5"></span>
    <button type="button" disabled={sourceMode} onclick={() => exec('insertUnorderedList')} class="px-2 py-1 rounded hover:bg-stone-200 dark:hover:bg-stone-700 disabled:opacity-40" title="Bullet List">• List</button>
    <button type="button" disabled={sourceMode} onclick={() => exec('insertOrderedList')} class="px-2 py-1 rounded hover:bg-stone-200 dark:hover:bg-stone-700 disabled:opacity-40" title="Numbered List">1. List</button>
    <button type="button" disabled={sourceMode} onclick={insertLink} class="px-2 py-1 rounded hover:bg-stone-200 dark:hover:bg-stone-700 disabled:opacity-40" title="Insert Link">Link</button>
    <button type="button" disabled={sourceMode} onclick={() => exec('removeFormat')} class="px-2 py-1 rounded hover:bg-stone-200 dark:hover:bg-stone-700 disabled:opacity-40" title="Clear Formatting">Tx</button>
    <button
      type="button"
      onclick={toggleSource}
      class="ml-auto px-2 py-1 rounded font-mono border {sourceMode ? 'border-orange-700 dark:border-amber-500 bg-orange-800 dark:bg-amber-600 text-white' : 'border-stone-300 dark:border-stone-600 hover:bg-stone-200 dark:hover:bg-stone-700'}"
      title="Toggle HTML source"
    >
      {sourceMode ? 'Visual' : '</> HTML'}
    </button>
  </div>

  {#if sourceMode}
    <textarea
      {id}
      rows="7"
      bind:value
      {placeholder}
      class="w-full px-3 py-2 text-xs font-mono bg-transparent focus:outline-none resize-y"
    ></textarea>
  {:else}
    <div
      {id}
      bind:this={editorEl}
      contenteditable="true"
      role="textbox"
      aria-multiline="true"
      tabindex="0"
      oninput={syncFromEditor}
      onblur={syncFromEditor}
      data-placeholder={placeholder}
      class="rich-editor-body min-h-36 max-h-72 overflow-y-auto px-3 py-2 text-sm leading-relaxed focus:outline-none"
    ></div>
  {/if}
</div>

<style>
  .rich-editor-body:empty::before {
    content: attr(data-placeholder);
    color: rgb(148 163 184);
    pointer-events: none;
  }
  .rich-editor-body :global(p) { margin: 0.35rem 0; }
  .rich-editor-body :global(ul) { list-style: disc; padding-left: 1.4rem; margin: 0.35rem 0; }
  .rich-editor-body :global(ol) { list-style: decimal; padding-left: 1.4rem; margin: 0.35rem 0; }
  .rich-editor-body :global(blockquote) { border-left: 3px solid rgb(99 102 241); padding-left: 0.75rem; margin: 0.4rem 0; opacity: 0.85; }
  .rich-editor-body :global(h2) { font-size: 1.15rem; font-weight: 700; margin: 0.45rem 0; }
  .rich-editor-body :global(h3) { font-size: 1.05rem; font-weight: 600; margin: 0.4rem 0; }
  .rich-editor-body :global(a) { color: rgb(79 70 229); text-decoration: underline; }
</style>
