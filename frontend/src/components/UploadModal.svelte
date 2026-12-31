<script lang="ts">
  import { uploadWithProgress, formatBytes } from '../api';
  import { tr } from '../i18n.svelte';
  import Icons from './Icons.svelte';

  let {
    allowedFormats = 'epub,pdf,mobi,azw3,fb2,cbz,cbr,cb7,txt,docx,rtf,mp3,m4a,m4b,ogg,flac,djvu',
    onClose,
    onUploaded,
    notify,
  }: {
    allowedFormats?: string;
    onClose: () => void;
    onUploaded: () => void;
    notify: (kind: 'success' | 'error' | 'info', msg: string) => void;
  } = $props();

  let dragging = $state(false);
  let files = $state<File[]>([]);
  let uploading = $state(false);
  let progress = $state(0);
  let errors = $state<string[]>([]);
  let inputEl: HTMLInputElement;

  const acceptAttr = $derived(
    allowedFormats
      .split(',')
      .map((f) => `.${f.trim()}`)
      .filter((f) => f.length > 1)
      .join(',')
  );

  function addFiles(list: FileList | null) {
    if (!list) return;
    const next = [...files];
    for (const f of Array.from(list)) {
      if (!next.some((x) => x.name === f.name && x.size === f.size)) {
        next.push(f);
      }
    }
    files = next;
  }

  function removeFile(idx: number) {
    files = files.filter((_, i) => i !== idx);
  }

  async function startUpload() {
    if (!files.length || uploading) return;
    uploading = true;
    progress = 0;
    errors = [];
    try {
      const res = await uploadWithProgress(files, (pct) => (progress = pct));
      if (res.errors?.length) errors = res.errors;
      if (res.book_ids?.length) {
        notify('success', `Uploaded ${res.book_ids.length} book(s) successfully!`);
        onUploaded();
        if (!res.errors?.length) onClose();
      } else if (!res.errors?.length) {
        notify('error', 'No valid ebook file uploaded');
      }
    } catch (e) {
      notify('error', e instanceof Error ? e.message : 'Upload failed');
    } finally {
      uploading = false;
    }
  }
</script>

<div class="fixed inset-0 z-50 flex items-center justify-center bg-black/50 backdrop-blur-xs p-4" role="dialog" aria-modal="true">
  <div class="w-full max-w-xl rounded-2xl bg-white dark:bg-stone-900 shadow-2xl border border-stone-200 dark:border-stone-800 overflow-hidden">
    <div class="flex items-center justify-between px-5 py-4 border-b border-stone-200 dark:border-stone-800">
      <div class="flex items-center gap-2 font-semibold text-lg">
        <Icons name="upload" class="w-5 h-5 text-orange-800 dark:text-amber-400" />
        <span>{tr('Upload Books')}</span>
      </div>
      <button onclick={onClose} class="p-1.5 rounded-lg hover:bg-stone-100 dark:hover:bg-stone-800" aria-label={tr('Close')}>
        <Icons name="x" class="w-5 h-5" />
      </button>
    </div>

    <div class="p-5 space-y-4">
      <button
        type="button"
        class="w-full rounded-xl border-2 border-dashed p-8 text-center transition cursor-pointer {dragging
          ? 'border-orange-700 dark:border-amber-500 bg-orange-50 dark:bg-amber-950/40'
          : 'border-stone-300 dark:border-stone-700 hover:border-amber-600'}"
        ondragover={(e) => {
          e.preventDefault();
          dragging = true;
        }}
        ondragleave={() => (dragging = false)}
        ondrop={(e) => {
          e.preventDefault();
          dragging = false;
          addFiles(e.dataTransfer?.files || null);
        }}
        onclick={() => inputEl?.click()}
      >
        <Icons name="upload" class="w-9 h-9 mx-auto mb-2 text-amber-700" />
        <div class="font-medium">{tr('Drag & drop ebooks here, or click to browse')}</div>
        <div class="text-xs text-stone-500 dark:text-stone-400 mt-1 break-all">
          {tr('Supported')}: {allowedFormats}
        </div>
        <input
          bind:this={inputEl}
          type="file"
          multiple
          accept={acceptAttr}
          class="hidden"
          onchange={(e) => addFiles((e.currentTarget as HTMLInputElement).files)}
        />
      </button>

      {#if files.length > 0}
        <ul class="max-h-48 overflow-y-auto divide-y divide-stone-200 dark:divide-stone-800 rounded-xl border border-stone-200 dark:border-stone-800">
          {#each files as f, i}
            <li class="flex items-center justify-between px-3 py-2 text-sm">
              <div class="min-w-0 pr-3">
                <div class="truncate font-medium">{f.name}</div>
                <div class="text-xs text-stone-500">{formatBytes(f.size)}</div>
              </div>
              <button
                type="button"
                disabled={uploading}
                onclick={() => removeFile(i)}
                class="p-1 text-stone-400 hover:text-rose-500 disabled:opacity-40"
              >
                <Icons name="x" class="w-4 h-4" />
              </button>
            </li>
          {/each}
        </ul>
      {/if}

      {#if uploading}
        <div class="space-y-1">
          <div class="flex justify-between text-xs font-medium text-stone-600 dark:text-stone-300">
            <span>Uploading &amp; extracting metadata…</span>
            <span>{progress}%</span>
          </div>
          <div class="h-2.5 w-full rounded-full bg-stone-200 dark:bg-stone-800 overflow-hidden">
            <div class="h-full bg-orange-800 dark:bg-amber-600 transition-all duration-150" style="width: {progress}%"></div>
          </div>
        </div>
      {/if}

      {#if errors.length > 0}
        <div class="rounded-xl bg-rose-50 dark:bg-rose-950/40 border border-rose-200 dark:border-rose-800 p-3 text-sm text-rose-700 dark:text-rose-300 space-y-1">
          {#each errors as err}
            <div>• {err}</div>
          {/each}
        </div>
      {/if}
    </div>

    <div class="flex justify-end gap-2 px-5 py-3 border-t border-stone-200 dark:border-stone-800 bg-stone-50 dark:bg-stone-900/60">
      <button
        type="button"
        onclick={onClose}
        class="px-4 py-2 text-sm rounded-lg border border-stone-300 dark:border-stone-700 hover:bg-stone-100 dark:hover:bg-stone-800"
      >
        Cancel
      </button>
      <button
        type="button"
        disabled={!files.length || uploading}
        onclick={startUpload}
        class="px-4 py-2 text-sm font-medium rounded-lg bg-orange-800 dark:bg-amber-600 text-white hover:bg-orange-900 dark:hover:bg-amber-700 disabled:opacity-50"
      >
        {uploading ? 'Uploading…' : `Upload ${files.length || ''} File${files.length === 1 ? '' : 's'}`}
      </button>
    </div>
  </div>
</div>
