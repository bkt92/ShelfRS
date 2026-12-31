<script lang="ts">
  import { onMount } from 'svelte';
  import {
    api,
    formatBytes,
    type CustomFontItem,
    type DictionaryItem,
    type ReaderBgItem,
  } from '../api';
  import { i18nState, tr } from '../i18n.svelte';
  import Icons from './Icons.svelte';

  const FONT_SAMPLES: Record<string, string> = {
    en: 'The quick brown fox jumps over the lazy dog 0123456789',
    vi: 'Trăm năm trong cõi người ta — Tiếng Việt đẹp 0123456789',
    fr: 'Portez ce vieux whisky au juge blond qui fume 0123456789',
    de: 'Victor jagt zwölf Boxkämpfer quer über den großen Sylter Deich 0123',
    es: 'El veloz murciélago hindú comía feliz cardillo y kiwi 0123',
    it: 'Ma la volpe col suo balzo ha raggiunto il quieto Fido 0123',
    pt: 'Zebras caolhas de Java querem passar fax para moças 0123',
    pt_BR: 'Zebras caolhas de Java querem passar fax para moças 0123',
    ja: 'いろはにほへと ちりぬるを 日本語のフォント見本 0123',
    ko: '다람쥐 헌 쳇바퀴에 타고파 한글 글꼴 미리보기 0123',
    zh_Hans_CN: '天地玄黄 宇宙洪荒 中文字体预览 0123456789',
    zh_Hant_TW: '天地玄黃 宇宙洪荒 繁體中文字型預覽 0123456789',
    ru: 'Съешь же ещё этих мягких французских булок, да выпей чаю 0123',
    uk: 'Чуєш їх, доцю, га? Кумедна ж ти, прощайся без ґольфів 0123',
    pl: 'Pchnąć w tę łódź jeża lub ośm skrzyń fig 0123',
    tr: 'Pijamalı hasta yağız şoföre çabucak güvendi 0123',
    cs: 'Příliš žluťoučký kůň úpěl ďábelské ódy 0123',
    ar: 'نص تجريبي لمعاينة الخط العربي الجميل 0123456789',
  };

  const sampleText = $derived(
    FONT_SAMPLES[i18nState.locale] ||
      FONT_SAMPLES[i18nState.locale.split('_')[0]] ||
      FONT_SAMPLES.en
  );

  let {
    notify,
  }: {
    notify: (kind: 'success' | 'error' | 'info', msg: string) => void;
  } = $props();

  let fonts = $state<CustomFontItem[]>([]);
  let bgs = $state<ReaderBgItem[]>([]);
  let dicts = $state<DictionaryItem[]>([]);

  let fontName = $state('');
  let fontFiles = $state<File[]>([]);
  let fontInputEl = $state<HTMLInputElement | null>(null);
  let fontDrag = $state(false);
  let fontProgress = $state<{
    current: number;
    total: number;
    name: string;
    percent: number;
    loaded: number;
    size: number;
  } | null>(null);
  let fontAbort: AbortController | null = null;

  let bgName = $state('');
  let bgFiles = $state<File[]>([]);
  let bgInputEl = $state<HTMLInputElement | null>(null);
  let bgDrag = $state(false);
  let bgProgress = $state<{ current: number; total: number; name: string } | null>(null);

  let dictName = $state('');
  let dictFiles = $state<File[]>([]);
  let dictInputEl = $state<HTMLInputElement | null>(null);
  let dictDrag = $state(false);
  let dictProgress = $state<{ current: number; total: number; name: string } | null>(null);

  let testWord = $state('');
  let testResults = $state<
    { dict_id: number; dict_name: string; format: string; entries: { headword: string; html: string }[] }[] | null
  >(null);
  let testing = $state(false);

  function addFiles(existing: File[], incoming: FileList | null, allowedExts: string[]): File[] {
    if (!incoming || incoming.length === 0) return existing;
    const seen = new Set(existing.map((f) => `${f.name}:${f.size}`));
    const next = [...existing];
    let skipped = 0;
    for (const f of Array.from(incoming)) {
      const ext = '.' + (f.name.split('.').pop() || '').toLowerCase();
      if (!allowedExts.includes(ext)) {
        skipped++;
        continue;
      }
      const key = `${f.name}:${f.size}`;
      if (!seen.has(key)) {
        seen.add(key);
        next.push(f);
      }
    }
    if (skipped > 0) {
      notify('info', `Skipped ${skipped} unsupported file(s) (allowed: ${allowedExts.join(', ')})`);
    }
    return next;
  }

  function fontWeightCss(w?: number): string {
    return w === 0 ? '100 900' : String(w || 400);
  }

  function variantLabel(f: CustomFontItem): string {
    const w = f.weight ?? 400;
    const isItalic = f.style === 'italic';
    if (w === 0) return isItalic ? 'Variable Italic' : 'Variable';
    const names: Record<number, string> = {
      100: 'Thin',
      200: 'ExtraLight',
      300: 'Light',
      400: 'Regular',
      500: 'Medium',
      600: 'SemiBold',
      700: 'Bold',
      800: 'ExtraBold',
      900: 'Black',
    };
    const base = names[w] || `w${w}`;
    if (isItalic) return w === 400 ? 'Italic' : `${base} Italic`;
    return base;
  }

  const groupedFonts = $derived.by(() => {
    const map = new Map<string, { family: string; name: string; totalBytes: number; variants: CustomFontItem[] }>();
    for (const f of fonts) {
      let grp = map.get(f.family);
      if (!grp) {
        grp = { family: f.family, name: f.name, totalBytes: 0, variants: [] };
        map.set(f.family, grp);
      }
      grp.totalBytes += f.size_bytes || 0;
      grp.variants.push(f);
    }
    return Array.from(map.values());
  });

  function injectFontPreview(list: CustomFontItem[]) {
    if (typeof document === 'undefined') return;
    let el = document.getElementById('shelfrs-admin-font-previews');
    if (!el) {
      el = document.createElement('style');
      el.id = 'shelfrs-admin-font-previews';
      document.head.appendChild(el);
    }
    el.textContent = list
      .map(
        (f) =>
          `@font-face { font-family: "${f.family}"; src: url("${f.url}") format("${
            f.format === 'ttf' ? 'truetype' : f.format === 'otf' ? 'opentype' : f.format
          }"); font-weight: ${fontWeightCss(f.weight)}; font-style: ${f.style || 'normal'}; font-display: swap; }`
      )
      .join('\n');
  }

  async function loadAll() {
    try {
      const [fRes, bRes, dRes] = await Promise.all([
        api.listFonts(),
        api.listReaderBgs(),
        api.adminListDicts(),
      ]);
      fonts = fRes.items;
      bgs = bRes.items;
      dicts = dRes.items;
      injectFontPreview(fonts);
    } catch (e) {
      notify('error', e instanceof Error ? e.message : String(e));
    }
  }

  onMount(() => {
    void loadAll();
  });

  async function doUploadFonts() {
    if (fontFiles.length === 0) return;
    const queue = [...fontFiles];
    const customName = fontName.trim();
    let ok = 0;
    const errs: string[] = [];
    fontAbort = new AbortController();
    for (let i = 0; i < queue.length; i++) {
      if (fontAbort.signal.aborted) break;
      const f = queue[i];
      fontProgress = { current: i + 1, total: queue.length, name: f.name, percent: 0, loaded: 0, size: f.size };
      try {
        await api.uploadFont(f, customName, {
          signal: fontAbort.signal,
          onProgress: (p) => {
            fontProgress = {
              current: i + 1,
              total: queue.length,
              name: f.name,
              percent: p.percent,
              loaded: p.loaded,
              size: p.total,
            };
          },
        });
        ok++;
      } catch (e) {
        const msg = e instanceof Error ? e.message : String(e);
        errs.push(`${f.name}: ${msg}`);
        if (fontAbort.signal.aborted) break;
      }
    }
    fontAbort = null;
    fontProgress = null;
    fontFiles = [];
    fontName = '';
    if (fontInputEl) fontInputEl.value = '';
    if (ok > 0) notify('success', `Uploaded ${ok} font${ok > 1 ? 's' : ''}`);
    if (errs.length > 0) notify('error', `Failed (${errs.length}): ${errs[0]}`);
    await loadAll();
  }

  async function doDeleteFont(f: CustomFontItem) {
    if (!confirm(`Delete variant "${f.name} — ${variantLabel(f)}"?`)) return;
    try {
      await api.deleteFont(f.id);
      notify('success', `${tr('Deleted')}: ${f.name} (${variantLabel(f)})`);
      await loadAll();
    } catch (e) {
      notify('error', e instanceof Error ? e.message : String(e));
    }
  }

  async function doDeleteFontFamily(fam: { family: string; name: string; variants: CustomFontItem[] }) {
    if (!confirm(`Delete entire font family "${fam.name}" (${fam.variants.length} file(s))?`)) return;
    try {
      await api.deleteFontFamily(fam.family);
      notify('success', `${tr('Deleted')}: ${fam.name}`);
      await loadAll();
    } catch (e) {
      notify('error', e instanceof Error ? e.message : String(e));
    }
  }

  async function doUploadBgs() {
    if (bgFiles.length === 0) return;
    const queue = [...bgFiles];
    const customName = queue.length === 1 ? bgName : '';
    let ok = 0;
    const errs: string[] = [];
    for (let i = 0; i < queue.length; i++) {
      const f = queue[i];
      bgProgress = { current: i + 1, total: queue.length, name: f.name };
      try {
        await api.uploadReaderBg(f, customName);
        ok++;
      } catch (e) {
        errs.push(`${f.name}: ${e instanceof Error ? e.message : String(e)}`);
      }
    }
    bgProgress = null;
    bgFiles = [];
    bgName = '';
    if (bgInputEl) bgInputEl.value = '';
    if (ok > 0) notify('success', `Uploaded ${ok} background${ok > 1 ? 's' : ''}`);
    if (errs.length > 0) notify('error', `Failed (${errs.length}): ${errs[0]}`);
    await loadAll();
  }

  async function doDeleteBg(b: ReaderBgItem) {
    if (!confirm(`Delete background "${b.name}"?`)) return;
    try {
      await api.deleteReaderBg(b.id);
      notify('success', `${tr('Deleted')}: ${b.name}`);
      await loadAll();
    } catch (e) {
      notify('error', e instanceof Error ? e.message : String(e));
    }
  }

  async function doUploadDicts() {
    if (dictFiles.length === 0) return;
    const queue = [...dictFiles];
    const customName = queue.length === 1 ? dictName : '';
    let ok = 0;
    let totalEntries = 0;
    const errs: string[] = [];
    for (let i = 0; i < queue.length; i++) {
      const f = queue[i];
      dictProgress = { current: i + 1, total: queue.length, name: f.name };
      try {
        const res = await api.adminUploadDict(f, customName);
        ok++;
        totalEntries += res.entries_count || 0;
      } catch (e) {
        errs.push(`${f.name}: ${e instanceof Error ? e.message : String(e)}`);
      }
    }
    dictProgress = null;
    dictFiles = [];
    dictName = '';
    if (dictInputEl) dictInputEl.value = '';
    if (ok > 0) {
      notify(
        'success',
        `Indexed ${ok} dictionar${ok > 1 ? 'ies' : 'y'} (${totalEntries.toLocaleString()} entries)`
      );
    }
    if (errs.length > 0) notify('error', `Failed (${errs.length}): ${errs[0]}`);
    await loadAll();
  }

  async function toggleDict(d: DictionaryItem) {
    try {
      await api.adminUpdateDict(d.id, { enabled: !d.enabled });
      await loadAll();
    } catch (e) {
      notify('error', e instanceof Error ? e.message : String(e));
    }
  }

  async function doDeleteDict(d: DictionaryItem) {
    if (!confirm(`Delete dictionary "${d.name}"?`)) return;
    try {
      await api.adminDeleteDict(d.id);
      notify('success', `${tr('Deleted')}: ${d.name}`);
      await loadAll();
    } catch (e) {
      notify('error', e instanceof Error ? e.message : String(e));
    }
  }

  async function runTestLookup() {
    if (!testWord.trim()) return;
    testing = true;
    try {
      const res = await api.lookupDict(testWord.trim());
      testResults = res.results;
    } catch (e) {
      notify('error', e instanceof Error ? e.message : String(e));
    } finally {
      testing = false;
    }
  }
</script>

<div class="space-y-5">
  <!-- Custom Fonts -->
  <section class="sr-card p-5 space-y-4">
    <div>
      <h2 class="font-editorial text-lg font-bold">{tr('Custom Reader Fonts')}</h2>
      <p class="text-xs sr-muted mt-0.5">
        {tr('Upload .ttf, .otf, .woff, or .woff2 fonts (max 25 MB each). Select multiple files or drag & drop.')}
      </p>
    </div>

    <!-- Drop Zone & Prominent Browse Button -->
    <div
      class="rounded-xl border-2 border-dashed p-4 transition space-y-3 {fontDrag ? 'border-[var(--sr-accent)] bg-[var(--sr-accent-soft)]/50' : 'border-[var(--sr-border-strong)] bg-[var(--sr-surface-alt)]/50'}"
      ondragover={(e) => { e.preventDefault(); fontDrag = true; }}
      ondragleave={() => (fontDrag = false)}
      ondrop={(e) => {
        e.preventDefault();
        fontDrag = false;
        fontFiles = addFiles(fontFiles, e.dataTransfer?.files ?? null, ['.ttf', '.otf', '.woff', '.woff2']);
      }}
      role="region"
      aria-label="Font upload drop zone"
    >
      <div class="flex flex-wrap items-center gap-2.5">
        <input
          bind:this={fontInputEl}
          type="file"
          multiple
          accept=".ttf,.otf,.woff,.woff2"
          onchange={(e) => {
            const el = e.currentTarget as HTMLInputElement;
            fontFiles = addFiles(fontFiles, el.files, ['.ttf', '.otf', '.woff', '.woff2']);
            el.value = '';
          }}
          class="hidden"
        />
        <button
          type="button"
          onclick={() => fontInputEl?.click()}
          disabled={Boolean(fontProgress)}
          class="sr-btn-secondary inline-flex items-center gap-2 px-4 py-2 text-xs font-semibold rounded-xl shrink-0 disabled:opacity-50"
        >
          <Icons name="upload" class="w-4 h-4 sr-accent-text" />
          <span>{tr('Choose font files…')}</span>
        </button>

        <input
          bind:value={fontName}
          placeholder={tr('Family name (optional — auto-grouped from filenames)')}
          class="sr-input px-3 py-1.5 text-xs flex-1 min-w-52"
        />

        <button
          type="button"
          disabled={fontFiles.length === 0 || Boolean(fontProgress)}
          onclick={doUploadFonts}
          class="sr-accent-btn inline-flex items-center gap-1.5 px-4 py-2 text-xs font-semibold rounded-xl shrink-0 disabled:opacity-50 ml-auto"
        >
          {fontProgress
            ? `Uploading ${fontProgress.current}/${fontProgress.total}…`
            : fontFiles.length > 1
              ? `Upload ${fontFiles.length} fonts`
              : tr('Upload font')}
        </button>
      </div>

      {#if fontFiles.length > 0}
        <div class="flex flex-wrap items-center gap-1.5 pt-1">
          {#each fontFiles as f, idx}
            <span class="inline-flex items-center gap-1.5 px-2.5 py-1 rounded-lg bg-[var(--sr-surface)] border sr-border text-xs">
              <span class="truncate max-w-48 font-medium">{f.name}</span>
              <span class="sr-muted text-[10px]">{formatBytes(f.size)}</span>
              <button
                type="button"
                onclick={() => (fontFiles = fontFiles.filter((_, i) => i !== idx))}
                class="sr-muted hover:text-rose-600 font-bold"
                aria-label="Remove {f.name}"
              >✕</button>
            </span>
          {/each}
          {#if fontFiles.length > 1 && !fontProgress}
            <button type="button" onclick={() => (fontFiles = [])} class="text-[11px] sr-muted hover:underline ml-1">Clear</button>
          {/if}
        </div>
      {:else}
        <div class="text-[11px] sr-muted">{tr('Drag & drop one or more')} <code>.ttf</code>, <code>.otf</code>, <code>.woff</code>, <code>.woff2</code> {tr('files here.')}</div>
      {/if}

      {#if fontProgress}
        <div class="space-y-1.5">
          <div class="flex items-center justify-between gap-2 text-[11px] sr-muted">
            <span class="truncate">{fontProgress.name} ({formatBytes(fontProgress.loaded)} / {formatBytes(fontProgress.size)})</span>
            <span class="flex items-center gap-2 shrink-0">
              <span class="font-mono font-semibold">{fontProgress.percent}% ({fontProgress.current}/{fontProgress.total})</span>
              <button
                type="button"
                onclick={() => fontAbort?.abort()}
                class="text-rose-600 dark:text-rose-400 hover:underline font-medium"
              >Cancel</button>
            </span>
          </div>
          <div class="h-1.5 rounded-full bg-[var(--sr-surface)] border sr-border overflow-hidden">
            <div class="h-full sr-accent-bg transition-all duration-150" style="width: {fontProgress.percent}%"></div>
          </div>
        </div>
      {/if}
    </div>

    <div class="grid grid-cols-1 gap-3">
      {#each groupedFonts as fam (fam.family)}
        <div class="px-4 py-3 rounded-xl border sr-border bg-[var(--sr-surface-alt)]/50 space-y-2">
          <div class="flex flex-wrap items-start justify-between gap-2">
            <div class="min-w-0">
              <div class="flex flex-wrap items-center gap-2">
                <span class="text-sm font-semibold">{fam.name}</span>
                <span class="px-2 py-0.5 text-[10px] font-medium rounded-full sr-badge-accent">
                  {fam.variants.length} {fam.variants.length > 1 ? 'variants' : 'variant'}
                </span>
                <span class="text-[10px] font-mono sr-muted">{formatBytes(fam.totalBytes)}</span>
              </div>
              <div class="mt-1.5 space-y-0.5 text-xs sr-muted" style="font-family: '{fam.family}', serif;">
                <div>{sampleText}</div>
                <div class="flex flex-wrap gap-x-4 gap-y-0.5 opacity-90">
                  <span class="font-bold">Bold: {sampleText.slice(0, 32)}</span>
                  <span class="italic">Italic: {sampleText.slice(0, 32)}</span>
                  <span class="font-bold italic">Bold Italic: {sampleText.slice(0, 26)}</span>
                </div>
              </div>
            </div>
            <button type="button" onclick={() => doDeleteFontFamily(fam)} class="text-xs text-rose-600 dark:text-rose-400 hover:underline shrink-0">
              {fam.variants.length > 1 ? 'Delete family' : tr('Delete')}
            </button>
          </div>
          <div class="flex flex-wrap gap-1.5 pt-1 border-t sr-border">
            {#each fam.variants as v (v.id)}
              <span class="inline-flex items-center gap-1.5 px-2 py-0.5 rounded-lg bg-[var(--sr-surface)] border sr-border text-[11px]">
                <span class="font-medium">{variantLabel(v)}</span>
                <span class="font-mono text-[10px] uppercase sr-muted">.{v.format} · {formatBytes(v.size_bytes)}</span>
                <button
                  type="button"
                  onclick={() => doDeleteFont(v)}
                  class="sr-muted hover:text-rose-600 font-bold leading-none"
                  title="Delete {variantLabel(v)}"
                  aria-label="Delete {variantLabel(v)}"
                >✕</button>
              </span>
            {/each}
          </div>
        </div>
      {:else}
        <p class="text-xs sr-muted">{tr('No custom fonts uploaded yet.')}</p>
      {/each}
    </div>
  </section>

  <!-- Reader Backgrounds -->
  <section class="sr-card p-5 space-y-4">
    <div>
      <h2 class="font-editorial text-lg font-bold">{tr('Custom Reader Backgrounds')}</h2>
      <p class="text-xs sr-muted mt-0.5">
        {tr('Upload subtle paper textures or background images (.png, .jpg, .webp, max 15 MB each). Select multiple files or drag & drop.')}
      </p>
    </div>

    <div
      class="rounded-xl border-2 border-dashed p-4 transition space-y-3 {bgDrag ? 'border-[var(--sr-accent)] bg-[var(--sr-accent-soft)]/50' : 'border-[var(--sr-border-strong)] bg-[var(--sr-surface-alt)]/50'}"
      ondragover={(e) => { e.preventDefault(); bgDrag = true; }}
      ondragleave={() => (bgDrag = false)}
      ondrop={(e) => {
        e.preventDefault();
        bgDrag = false;
        bgFiles = addFiles(bgFiles, e.dataTransfer?.files ?? null, ['.png', '.jpg', '.jpeg', '.webp']);
      }}
      role="region"
      aria-label="Background upload drop zone"
    >
      <div class="flex flex-wrap items-center gap-2.5">
        <input
          bind:this={bgInputEl}
          type="file"
          multiple
          accept=".png,.jpg,.jpeg,.webp"
          onchange={(e) => {
            const el = e.currentTarget as HTMLInputElement;
            bgFiles = addFiles(bgFiles, el.files, ['.png', '.jpg', '.jpeg', '.webp']);
            el.value = '';
          }}
          class="hidden"
        />
        <button
          type="button"
          onclick={() => bgInputEl?.click()}
          disabled={Boolean(bgProgress)}
          class="sr-btn-secondary inline-flex items-center gap-2 px-4 py-2 text-xs font-semibold rounded-xl shrink-0 disabled:opacity-50"
        >
          <Icons name="upload" class="w-4 h-4 sr-accent-text" />
          <span>{tr('Choose image files…')}</span>
        </button>

        {#if bgFiles.length <= 1}
          <input
            bind:value={bgName}
            placeholder={tr('Background name (optional)')}
            class="sr-input px-3 py-1.5 text-xs flex-1 min-w-44"
          />
        {:else}
          <span class="text-xs sr-muted">{tr('Names auto-detected from filenames')}</span>
        {/if}

        <button
          type="button"
          disabled={bgFiles.length === 0 || Boolean(bgProgress)}
          onclick={doUploadBgs}
          class="sr-accent-btn inline-flex items-center gap-1.5 px-4 py-2 text-xs font-semibold rounded-xl shrink-0 disabled:opacity-50 ml-auto"
        >
          {bgProgress
            ? `Uploading ${bgProgress.current}/${bgProgress.total}…`
            : bgFiles.length > 1
              ? `Upload ${bgFiles.length} images`
              : tr('Upload background')}
        </button>
      </div>

      {#if bgFiles.length > 0}
        <div class="flex flex-wrap items-center gap-1.5 pt-1">
          {#each bgFiles as f, idx}
            <span class="inline-flex items-center gap-1.5 px-2.5 py-1 rounded-lg bg-[var(--sr-surface)] border sr-border text-xs">
              <span class="truncate max-w-48 font-medium">{f.name}</span>
              <span class="sr-muted text-[10px]">{formatBytes(f.size)}</span>
              <button
                type="button"
                onclick={() => (bgFiles = bgFiles.filter((_, i) => i !== idx))}
                class="sr-muted hover:text-rose-600 font-bold"
                aria-label="Remove {f.name}"
              >✕</button>
            </span>
          {/each}
          {#if bgFiles.length > 1 && !bgProgress}
            <button type="button" onclick={() => (bgFiles = [])} class="text-[11px] sr-muted hover:underline ml-1">Clear</button>
          {/if}
        </div>
      {:else}
        <div class="text-[11px] sr-muted">{tr('Drag & drop one or more')} <code>.png</code>, <code>.jpg</code>, <code>.webp</code> {tr('images here.')}</div>
      {/if}

      {#if bgProgress}
        <div class="space-y-1">
          <div class="flex justify-between text-[11px] sr-muted">
            <span class="truncate">{bgProgress.name}</span>
            <span>{bgProgress.current}/{bgProgress.total}</span>
          </div>
          <div class="h-1.5 rounded-full bg-[var(--sr-surface)] border sr-border overflow-hidden">
            <div class="h-full sr-accent-bg transition-all" style="width: {(bgProgress.current / bgProgress.total) * 100}%"></div>
          </div>
        </div>
      {/if}
    </div>

    <div class="grid grid-cols-2 sm:grid-cols-3 md:grid-cols-4 gap-2.5">
      {#each bgs as b}
        <div class="rounded-xl border sr-border overflow-hidden bg-[var(--sr-surface-alt)]/50">
          <div class="h-16 bg-cover bg-center" style="background-image: url('{b.url}')"></div>
          <div class="px-2.5 py-1.5 flex items-center justify-between gap-2 text-xs">
            <span class="truncate font-medium">{b.name}</span>
            <button type="button" onclick={() => doDeleteBg(b)} class="text-rose-600 dark:text-rose-400 hover:underline shrink-0">✕</button>
          </div>
        </div>
      {:else}
        <p class="text-xs sr-muted col-span-full">{tr('No custom background images uploaded yet.')}</p>
      {/each}
    </div>
  </section>

  <!-- Offline Dictionaries (MDX / BGL / JSON) -->
  <section class="sr-card p-5 space-y-4">
    <div>
      <h2 class="font-editorial text-lg font-bold">{tr('Offline Dictionaries (MDX / BGL / JSON)')}</h2>
      <p class="text-xs sr-muted mt-0.5">
        {tr('Upload unencrypted MDict (.mdx), Babylon (.bgl), or JSON glossaries. Select multiple files or drag & drop to index them into fast SQLite tables.')}
      </p>
    </div>

    <div
      class="rounded-xl border-2 border-dashed p-4 transition space-y-3 {dictDrag ? 'border-[var(--sr-accent)] bg-[var(--sr-accent-soft)]/50' : 'border-[var(--sr-border-strong)] bg-[var(--sr-surface-alt)]/50'}"
      ondragover={(e) => { e.preventDefault(); dictDrag = true; }}
      ondragleave={() => (dictDrag = false)}
      ondrop={(e) => {
        e.preventDefault();
        dictDrag = false;
        dictFiles = addFiles(dictFiles, e.dataTransfer?.files ?? null, ['.mdx', '.bgl', '.json']);
      }}
      role="region"
      aria-label="Dictionary upload drop zone"
    >
      <div class="flex flex-wrap items-center gap-2.5">
        <input
          bind:this={dictInputEl}
          type="file"
          multiple
          accept=".mdx,.bgl,.json"
          onchange={(e) => {
            const el = e.currentTarget as HTMLInputElement;
            dictFiles = addFiles(dictFiles, el.files, ['.mdx', '.bgl', '.json']);
            el.value = '';
          }}
          class="hidden"
        />
        <button
          type="button"
          onclick={() => dictInputEl?.click()}
          disabled={Boolean(dictProgress)}
          class="sr-btn-secondary inline-flex items-center gap-2 px-4 py-2 text-xs font-semibold rounded-xl shrink-0 disabled:opacity-50"
        >
          <Icons name="upload" class="w-4 h-4 sr-accent-text" />
          <span>{tr('Choose dictionary files…')}</span>
        </button>

        {#if dictFiles.length <= 1}
          <input
            bind:value={dictName}
            placeholder={tr('Dictionary name (auto-detected if blank)')}
            class="sr-input px-3 py-1.5 text-xs flex-1 min-w-52"
          />
        {:else}
          <span class="text-xs sr-muted">{tr('Names auto-detected from each file')}</span>
        {/if}

        <button
          type="button"
          disabled={dictFiles.length === 0 || Boolean(dictProgress)}
          onclick={doUploadDicts}
          class="sr-accent-btn inline-flex items-center gap-1.5 px-4 py-2 text-xs font-semibold rounded-xl shrink-0 disabled:opacity-50 ml-auto"
        >
          {dictProgress
            ? `Indexing ${dictProgress.current}/${dictProgress.total}…`
            : dictFiles.length > 1
              ? `Upload & Index (${dictFiles.length})`
              : tr('Upload & Index')}
        </button>
      </div>

      {#if dictFiles.length > 0}
        <div class="flex flex-wrap items-center gap-1.5 pt-1">
          {#each dictFiles as f, idx}
            <span class="inline-flex items-center gap-1.5 px-2.5 py-1 rounded-lg bg-[var(--sr-surface)] border sr-border text-xs">
              <span class="truncate max-w-52 font-medium">{f.name}</span>
              <span class="sr-muted text-[10px]">{formatBytes(f.size)}</span>
              <button
                type="button"
                onclick={() => (dictFiles = dictFiles.filter((_, i) => i !== idx))}
                class="sr-muted hover:text-rose-600 font-bold"
                aria-label="Remove {f.name}"
              >✕</button>
            </span>
          {/each}
          {#if dictFiles.length > 1 && !dictProgress}
            <button type="button" onclick={() => (dictFiles = [])} class="text-[11px] sr-muted hover:underline ml-1">Clear</button>
          {/if}
        </div>
      {:else}
        <div class="text-[11px] sr-muted">{tr('Drag & drop one or more')} <code>.mdx</code>, <code>.bgl</code>, <code>.json</code> {tr('files here.')}</div>
      {/if}

      {#if dictProgress}
        <div class="space-y-1">
          <div class="flex justify-between text-[11px] sr-muted">
            <span class="truncate">{dictProgress.name}</span>
            <span>{dictProgress.current}/{dictProgress.total}</span>
          </div>
          <div class="h-1.5 rounded-full bg-[var(--sr-surface)] border sr-border overflow-hidden">
            <div class="h-full sr-accent-bg transition-all" style="width: {(dictProgress.current / dictProgress.total) * 100}%"></div>
          </div>
        </div>
      {/if}
    </div>

    <div class="space-y-2">
      {#each dicts as d}
        <div class="flex flex-wrap items-center justify-between gap-2 px-3.5 py-2.5 rounded-xl border sr-border bg-[var(--sr-surface-alt)]/50 text-sm">
          <div class="min-w-0">
            <div class="font-medium truncate">
              {d.name}
              <span class="ml-1.5 px-1.5 py-0.5 text-[10px] font-mono uppercase rounded bg-stone-200 dark:bg-stone-800 text-stone-600 dark:text-stone-300">{d.format}</span>
            </div>
            <div class="text-[11px] sr-muted">
              {d.entries_count.toLocaleString()} {tr('entries')} · {formatBytes(d.size_bytes)}
            </div>
          </div>
          <div class="flex items-center gap-3 text-xs">
            <label class="inline-flex items-center gap-1.5 cursor-pointer">
              <input type="checkbox" checked={d.enabled} onchange={() => toggleDict(d)} class="sr-accent-check rounded" />
              <span>{d.enabled ? tr('Enabled') : tr('Disabled')}</span>
            </label>
            <button type="button" onclick={() => doDeleteDict(d)} class="text-rose-600 dark:text-rose-400 hover:underline">{tr('Delete')}</button>
          </div>
        </div>
      {:else}
        <p class="text-xs sr-muted">{tr('No offline dictionaries uploaded yet.')}</p>
      {/each}
    </div>

    {#if dicts.length > 0}
      <div class="pt-3 border-t sr-border space-y-2">
        <div class="flex gap-2">
          <input
            bind:value={testWord}
            placeholder={tr('Test lookup word…')}
            class="sr-input px-3 py-1.5 text-xs flex-1 max-w-xs"
            onkeydown={(e) => { if (e.key === 'Enter') runTestLookup(); }}
          />
          <button type="button" onclick={runTestLookup} disabled={testing} class="sr-btn-secondary px-3 py-1.5 text-xs font-medium rounded-xl">
            {testing ? '…' : tr('Test Lookup')}
          </button>
        </div>
        {#if testResults}
          <div class="sr-card-alt p-3 text-xs max-h-48 overflow-y-auto space-y-2">
            {#each testResults as g}
              <div>
                <div class="font-semibold sr-accent-text">{g.dict_name}</div>
                {#each g.entries as e}
                  <div class="mt-1 pl-2 border-l-2 border-orange-300 dark:border-amber-700">
                    <div class="font-medium">{e.headword}</div>
                    <div class="text-stone-600 dark:text-stone-300 leading-relaxed">{@html e.html}</div>
                  </div>
                {/each}
              </div>
            {:else}
              <span class="sr-muted">No entries matched "{testWord}".</span>
            {/each}
          </div>
        {/if}
      </div>
    {/if}
  </section>
</div>
