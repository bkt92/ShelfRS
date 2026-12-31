<script lang="ts">
  import { onDestroy, onMount } from 'svelte';
  import type { FoliateViewElement } from '../vendor/foliate-js/view.js';
  import { api, type CustomFontItem, type ReaderBgItem } from '../api';
  import { tr } from '../i18n.svelte';
  import Icons from './Icons.svelte';

  type ReaderTheme = 'light' | 'paper' | 'sepia' | 'sage' | 'lavender' | 'warm' | 'slate' | 'dark' | 'oled';
  type FontFamily = string;
  type BgTexture = 'none' | 'grain' | 'grid' | 'ruled';
  type TextAlign = 'auto' | 'justify' | 'left';
  type ChromeMode = 'show' | 'autohide' | 'hide';
  type PdfSpread = 'auto' | 'none' | 'both';
  type AnnColor = 'yellow' | 'green' | 'blue' | 'pink';
  type AnnStyle = 'highlight' | 'underline';
  type TocItem = { label: string; href: string; depth: number };
  type SearchHit = { cfi: string; label: string; pre: string; match: string; post: string };
  type Annotation = {
    id: number;
    book_id: number;
    format: string;
    cfi: string;
    text: string;
    note: string;
    color: AnnColor;
    style: AnnStyle;
    created_at?: number;
  };

  let {
    bookId,
    format,
    title = '',
    initialDark = false,
    onClose,
  }: {
    bookId: number;
    format: string;
    title?: string;
    initialDark?: boolean;
    onClose: () => void;
  } = $props();

  const fmt = $derived(format.toLowerCase());
  const srcUrl = $derived(`/show/${bookId}/${fmt}`);
  const isAudio = $derived(['mp3', 'm4a', 'm4b', 'ogg', 'opus', 'wav', 'flac'].includes(fmt));
  const isComic = $derived(fmt === 'cbz');
  const isPdf = $derived(fmt === 'pdf');
  const isFoliate = $derived(
    ['epub', 'kepub', 'mobi', 'azw', 'azw3', 'kf8', 'fb2', 'fbz', 'cbz', 'pdf'].includes(fmt)
  );

  let rootEl = $state<HTMLDivElement | null>(null);
  let hostEl = $state<HTMLDivElement | null>(null);
  let footnoteHostEl = $state<HTMLDivElement | null>(null);
  let view: FoliateViewElement | null = null;
  let overlayerMod: { Overlayer: typeof import('../vendor/foliate-js/overlayer.js').Overlayer } | null = null;

  let loading = $state(true);
  let error = $state('');
  let bookTitle = $state('');
  let toc = $state<TocItem[]>([]);
  let currentTocHref = $state('');

  // Drawers & chrome visibility
  let chromeVisible = $state(true);
  let showToc = $state(false);
  let showSettings = $state(false);
  let showSearch = $state(false);
  let showNotes = $state(false);
  let showTts = $state(false);
  let isFullscreen = $state(false);
  let canBack = $state(false);
  let canForward = $state(false);
  let rtlMode = $state(false);

  // Reading progress & KOReader Sync
  let progress = $state(0);
  let locationLabel = $state('');
  let pageCurrent = $state(0);
  let pageTotal = $state(0);
  let kosyncEnabled = $state(false);
  let kosyncSyncedFlash = $state(false);
  let kosyncPrompt = $state<{ progress: string; percentage: number; device: string } | null>(null);

  // Search state
  let searchQuery = $state('');
  let searchResults = $state<SearchHit[]>([]);
  let searching = $state(false);
  let searchPct = $state(0);
  let searchAbort = false;

  // Annotations / Highlights / Notes
  let annotations = $state<Annotation[]>([]);
  let selMenu = $state<{ x: number; y: number; text: string; cfi: string } | null>(null);
  let noteDraftOpen = $state(false);
  let noteDraftText = $state('');
  let noteDraftColor = $state<AnnColor>('yellow');
  let editingAnnId = $state<number | null>(null);
  let editingAnnNote = $state('');

  // Dictionary popup (local MDX/BGL/JSON + online EN fallback)
  let dictPopup = $state<{
    word: string;
    loading: boolean;
    phonetic: string;
    localResults: { dict_id: number; dict_name: string; format: string; entries: { headword: string; html: string }[] }[];
    meanings: { partOfSpeech: string; definition: string }[];
    error: string;
  } | null>(null);
  let customFonts = $state<CustomFontItem[]>([]);
  let customBgs = $state<ReaderBgItem[]>([]);
  let localDictCount = $state(0);

  // Footnote popup
  let footnoteOpen = $state(false);
  let footnoteHref = $state('');

  // Read-Aloud TTS state
  let ttsPlaying = $state(false);
  let ttsVoices = $state<SpeechSynthesisVoice[]>([]);
  let ttsVoiceUri = $state('');
  let ttsRate = $state(1.0);
  let ttsSentence = $state('');
  let ttsStopped = true;

  // Preferences (persisted in localStorage)
  let theme = $state<ReaderTheme>('light');
  let bgTexture = $state<BgTexture>('none');
  let bgImageUrl = $state('');
  let bgImageOpacity = $state(0.18);
  let fontFamily = $state<FontFamily>('default');
  let fontSize = $state(110);
  let lineHeight = $state(1.6);
  let textAlign = $state<TextAlign>('auto');
  let letterSpacing = $state(0);
  let paragraphSpacing = $state(0.5);
  let overrideFont = $state(false);
  let fixBookCss = $state(false);
  let flow = $state<'paginated' | 'scrolled'>('paginated');
  let columns = $state<1 | 2>(2);
  let pageWidth = $state(760);
  let margin = $state(40);
  let pdfZoom = $state(100);
  let pdfSpread = $state<PdfSpread>('auto');
  let lastAppliedPdfZoom = -1;
  let lastAppliedPdfSpread = '';
  let brightness = $state(100);
  let chromeMode = $state<ChromeMode>('show');
  let wheelTurn = $state(true);
  let clickEdgeTurn = $state(true);
  let arrowButtons = $state(true);

  let saveTimer: ReturnType<typeof setTimeout> | null = null;
  let autoHideTimer: ReturnType<typeof setTimeout> | null = null;
  let hoveringChrome = false;
  const AUTOHIDE_MS = 2500;
  let lastWheelTs = 0;
  let touchStartX = 0;
  let touchStartY = 0;

  const PREF_KEY = 'cw_reader_prefs_v2';

  const annColors: Record<AnnColor, { label: string; bg: string; stroke: string; badge: string }> = {
    yellow: { label: 'Yellow', bg: 'rgba(253, 224, 71, 0.45)', stroke: '#ca8a04', badge: 'bg-yellow-300 text-yellow-950' },
    green: { label: 'Green', bg: 'rgba(134, 239, 172, 0.45)', stroke: '#16a34a', badge: 'bg-emerald-300 text-emerald-950' },
    blue: { label: 'Blue', bg: 'rgba(147, 197, 253, 0.45)', stroke: '#2563eb', badge: 'bg-sky-300 text-sky-950' },
    pink: { label: 'Pink', bg: 'rgba(249, 168, 212, 0.45)', stroke: '#db2777', badge: 'bg-pink-300 text-pink-950' },
  };

  const themePalette: Record<ReaderTheme, { label: string; bg: string; fg: string; link: string; chrome: string; swatch: string }> = {
    light: { label: 'Light', bg: '#ffffff', fg: '#1e293b', link: '#4f46e5', chrome: 'bg-white/95 text-slate-900 border-slate-200', swatch: '#ffffff' },
    paper: { label: 'Paper', bg: '#faf6ee', fg: '#2f2a22', link: '#6d4c41', chrome: 'bg-[#f4eee2]/95 text-[#2f2a22] border-[#e2d9c8]', swatch: '#faf6ee' },
    sepia: { label: 'Sepia', bg: '#f2e4c4', fg: '#3f3121', link: '#8b4513', chrome: 'bg-[#ecdbb4]/95 text-[#3f3121] border-[#d8c395]', swatch: '#f2e4c4' },
    sage: { label: 'Sage', bg: '#e8f0e4', fg: '#223026', link: '#2f6f4e', chrome: 'bg-[#dde8d8]/95 text-[#223026] border-[#c4d5bc]', swatch: '#e8f0e4' },
    lavender: { label: 'Sky', bg: '#eef1f6', fg: '#1f2937', link: '#4338ca', chrome: 'bg-[#e4e9f2]/95 text-[#1f2937] border-[#cfd8e6]', swatch: '#eef1f6' },
    warm: { label: 'Warm', bg: '#f7ede2', fg: '#3b2f2f', link: '#9a3412', chrome: 'bg-[#efe2d4]/95 text-[#3b2f2f] border-[#decbb7]', swatch: '#f7ede2' },
    slate: { label: 'Slate', bg: '#1f2937', fg: '#e5e7eb', link: '#93c5fd', chrome: 'bg-slate-800/95 text-slate-100 border-slate-700', swatch: '#1f2937' },
    dark: { label: 'Dark', bg: '#0f172a', fg: '#e2e8f0', link: '#818cf8', chrome: 'bg-slate-900/95 text-slate-100 border-slate-800', swatch: '#0f172a' },
    oled: { label: 'OLED', bg: '#000000', fg: '#d4d4d8', link: '#93c5fd', chrome: 'bg-black/95 text-zinc-200 border-zinc-800', swatch: '#000000' },
  };

  const builtinFontStacks: Record<string, { label: string; css: string }> = {
    default: { label: 'Book Default', css: '' },
    serif: { label: 'Serif (Georgia)', css: 'Georgia, "Noto Serif", "Times New Roman", serif' },
    palatino: { label: 'Palatino', css: '"Palatino Linotype", Palatino, "Book Antiqua", serif' },
    sans: { label: 'Sans-Serif', css: 'Inter, system-ui, -apple-system, "Segoe UI", sans-serif' },
    mono: { label: 'Monospace', css: '"JetBrains Mono", ui-monospace, SFMono-Regular, monospace' },
  };

  function resolveFontCss(key: string): string {
    if (key in builtinFontStacks) return builtinFontStacks[key].css;
    const cf = customFonts.find((f) => f.family === key);
    return cf ? `"${cf.family}", Georgia, serif` : '';
  }

  const customFontFamilies = $derived.by(() => {
    const seen = new Set<string>();
    const out: { family: string; name: string }[] = [];
    for (const f of customFonts) {
      if (!seen.has(f.family)) {
        seen.add(f.family);
        out.push({ family: f.family, name: f.name });
      }
    }
    return out;
  });

  function buildFontFaceRules(absolute: boolean): string {
    const origin = absolute && typeof window !== 'undefined' ? window.location.origin : '';
    return customFonts
      .map((f) => {
        const fmt = f.format === 'ttf' ? 'truetype' : f.format === 'otf' ? 'opentype' : f.format;
        const weight = f.weight === 0 ? '100 900' : String(f.weight || 400);
        const style = f.style || 'normal';
        return `@font-face { font-family: "${f.family}"; src: url("${origin}${f.url}") format("${fmt}"); font-weight: ${weight}; font-style: ${style}; font-display: swap; }`;
      })
      .join('\n');
  }

  function textureCss(isDarkTheme: boolean): string {
    const stroke = isDarkTheme ? 'rgba(255,255,255,0.06)' : 'rgba(0,0,0,0.05)';
    if (bgTexture === 'grid') {
      return `background-image: linear-gradient(${stroke} 1px, transparent 1px), linear-gradient(90deg, ${stroke} 1px, transparent 1px); background-size: 24px 24px;`;
    }
    if (bgTexture === 'ruled') {
      return `background-image: linear-gradient(${stroke} 1px, transparent 1px); background-size: 100% 28px;`;
    }
    if (bgTexture === 'grain') {
      const opacity = isDarkTheme ? '0.06' : '0.04';
      const svg = `<svg xmlns='http://www.w3.org/2000/svg' width='120' height='120'><filter id='n'><feTurbulence type='fractalNoise' baseFrequency='0.85' numOctaves='2' stitchTiles='stitch'/></filter><rect width='100%' height='100%' filter='url(%23n)' opacity='${opacity}'/></svg>`;
      return `background-image: url("data:image/svg+xml,${encodeURIComponent(svg)}");`;
    }
    return '';
  }

  function flattenToc(items: Array<Record<string, unknown>> | undefined, depth = 0): TocItem[] {
    if (!Array.isArray(items)) return [];
    const out: TocItem[] = [];
    for (const item of items) {
      const label = typeof item.label === 'string' ? item.label.trim() : '';
      const href = typeof item.href === 'string' ? item.href : '';
      if (label && href) out.push({ label, href, depth });
      if (Array.isArray(item.subitems)) {
        out.push(...flattenToc(item.subitems as Array<Record<string, unknown>>, depth + 1));
      }
    }
    return out;
  }

  function closeDrawers() {
    showToc = false;
    showSettings = false;
    showSearch = false;
    showNotes = false;
  }

  function loadPrefs() {
    try {
      const raw = localStorage.getItem(PREF_KEY);
      if (raw) {
        const p = JSON.parse(raw);
        if (p.theme in themePalette) theme = p.theme;
        if (p.bgTexture === 'none' || p.bgTexture === 'grain' || p.bgTexture === 'grid' || p.bgTexture === 'ruled') bgTexture = p.bgTexture;
        if (typeof p.bgImageUrl === 'string') bgImageUrl = p.bgImageUrl;
        if (typeof p.bgImageOpacity === 'number') bgImageOpacity = Math.max(0.05, Math.min(0.6, p.bgImageOpacity));
        if (typeof p.fontFamily === 'string' && p.fontFamily) fontFamily = p.fontFamily;
        if (typeof p.fontSize === 'number') fontSize = Math.max(70, Math.min(200, p.fontSize));
        if (typeof p.lineHeight === 'number') lineHeight = Math.max(1.1, Math.min(2.4, p.lineHeight));
        if (p.textAlign === 'auto' || p.textAlign === 'justify' || p.textAlign === 'left') textAlign = p.textAlign;
        if (typeof p.letterSpacing === 'number') letterSpacing = Math.max(0, Math.min(0.15, p.letterSpacing));
        if (typeof p.paragraphSpacing === 'number') paragraphSpacing = Math.max(0, Math.min(2, p.paragraphSpacing));
        if (typeof p.overrideFont === 'boolean') overrideFont = p.overrideFont;
        if (typeof p.fixBookCss === 'boolean') fixBookCss = p.fixBookCss;
        if (p.flow === 'paginated' || p.flow === 'scrolled') flow = p.flow;
        if (p.columns === 1 || p.columns === 2) columns = p.columns;
        if (typeof p.pageWidth === 'number') pageWidth = Math.max(480, Math.min(1400, p.pageWidth));
        if (typeof p.margin === 'number') margin = Math.max(12, Math.min(96, p.margin));
        if (typeof p.pdfZoom === 'number') pdfZoom = Math.max(50, Math.min(300, Math.round(p.pdfZoom)));
        if (p.pdfSpread === 'auto' || p.pdfSpread === 'none' || p.pdfSpread === 'both') pdfSpread = p.pdfSpread;
        if (typeof p.brightness === 'number') brightness = Math.max(50, Math.min(100, p.brightness));
        if (p.chromeMode === 'show' || p.chromeMode === 'autohide' || p.chromeMode === 'hide') chromeMode = p.chromeMode;
        if (typeof p.wheelTurn === 'boolean') wheelTurn = p.wheelTurn;
        if (typeof p.clickEdgeTurn === 'boolean') clickEdgeTurn = p.clickEdgeTurn;
        if (typeof p.arrowButtons === 'boolean') arrowButtons = p.arrowButtons;
        if (typeof p.ttsRate === 'number') ttsRate = Math.max(0.75, Math.min(2.0, p.ttsRate));
        if (typeof p.ttsVoiceUri === 'string') ttsVoiceUri = p.ttsVoiceUri;
        chromeVisible = chromeMode !== 'hide';
        return;
      }
    } catch {}
    theme = initialDark ? 'dark' : 'light';
    chromeVisible = chromeMode !== 'hide';
  }

  function savePrefs() {
    try {
      localStorage.setItem(
        PREF_KEY,
        JSON.stringify({
          theme, bgTexture, bgImageUrl, bgImageOpacity, fontFamily, fontSize, lineHeight, textAlign, letterSpacing,
          paragraphSpacing, overrideFont, fixBookCss, flow, columns, pageWidth, margin, pdfZoom, pdfSpread, brightness,
          chromeMode, wheelTurn, clickEdgeTurn, arrowButtons, ttsRate, ttsVoiceUri,
        })
      );
    } catch {}
  }

  function resetPrefs() {
    theme = initialDark ? 'dark' : 'light';
    bgTexture = 'none';
    bgImageUrl = '';
    bgImageOpacity = 0.18;
    fontFamily = 'default';
    fontSize = 110;
    lineHeight = 1.6;
    textAlign = 'auto';
    letterSpacing = 0;
    paragraphSpacing = 0.5;
    overrideFont = false;
    fixBookCss = false;
    flow = 'paginated';
    columns = 2;
    pageWidth = 760;
    margin = 40;
    pdfZoom = 100;
    pdfSpread = 'auto';
    brightness = 100;
    chromeMode = 'show';
    chromeVisible = true;
    clearAutoHideTimer();
    wheelTurn = true;
    clickEdgeTurn = true;
    arrowButtons = true;
    savePrefs();
    applyReaderStyles();
  }

  function hasOpenDrawer() {
    return showToc || showSettings || showSearch || showNotes || showTts;
  }

  function clearAutoHideTimer() {
    if (autoHideTimer) {
      clearTimeout(autoHideTimer);
      autoHideTimer = null;
    }
  }

  function scheduleChromeAutoHide() {
    clearAutoHideTimer();
    if (chromeMode !== 'autohide' || !isFoliate || error) return;
    if (hoveringChrome || hasOpenDrawer()) return;
    autoHideTimer = setTimeout(() => {
      autoHideTimer = null;
      if (chromeMode === 'autohide' && !hoveringChrome && !hasOpenDrawer()) {
        chromeVisible = false;
      }
    }, AUTOHIDE_MS);
  }

  function setChromeMode(mode: ChromeMode) {
    chromeMode = mode;
    clearAutoHideTimer();
    if (mode === 'show') {
      chromeVisible = true;
    } else if (mode === 'hide') {
      chromeVisible = false;
    } else {
      chromeVisible = true;
      scheduleChromeAutoHide();
    }
    savePrefs();
  }

  function hideChromeNow() {
    closeDrawers();
    if (chromeMode === 'show') {
      chromeMode = 'hide';
      savePrefs();
    }
    hoveringChrome = false;
    clearAutoHideTimer();
    chromeVisible = false;
  }

  function handlePointerMoveY(clientY: number) {
    if (chromeMode !== 'autohide' || !isFoliate || error) return;
    const nearEdge = clientY <= 56 || clientY >= window.innerHeight - 52;
    if (nearEdge) {
      if (!chromeVisible) chromeVisible = true;
      scheduleChromeAutoHide();
    } else if (chromeVisible && !hoveringChrome && !hasOpenDrawer() && !autoHideTimer) {
      scheduleChromeAutoHide();
    }
  }

  function onWindowMouseMove(e: MouseEvent) {
    handlePointerMoveY(e.clientY);
  }

  $effect(() => {
    const mode = chromeMode;
    const vis = chromeVisible;
    const drawer = showToc || showSettings || showSearch || showNotes || showTts;
    if (!vis && !drawer) hoveringChrome = false;
    if (mode === 'autohide' && vis && !drawer && !error && isFoliate) {
      if (!hoveringChrome && !autoHideTimer) scheduleChromeAutoHide();
    } else {
      clearAutoHideTimer();
    }
  });

  function applyReaderStyles() {
    if (!view) return;
    const r = view.renderer;
    if (!r) return;
    r.setAttribute('flow', flow);
    if (isPdf) {
      const rEl = r as unknown as HTMLElement;
      if (pdfZoom !== lastAppliedPdfZoom || !rEl.getAttribute?.('scale-factor')) {
        r.setAttribute('scale-factor', String(pdfZoom));
        lastAppliedPdfZoom = pdfZoom;
      }
      const desiredSpread = pdfSpread === 'auto' ? '' : pdfSpread;
      if (desiredSpread !== lastAppliedPdfSpread) {
        if (desiredSpread) r.setAttribute('spread', desiredSpread);
        else rEl.removeAttribute?.('spread');
        lastAppliedPdfSpread = desiredSpread;
      }
      return;
    }
    const p = themePalette[theme];
    r?.setAttribute?.('margin-top', `${margin}px`);
    r?.setAttribute?.('margin-bottom', `${margin}px`);
    r?.setAttribute?.('margin-left', `${margin}px`);
    r?.setAttribute?.('margin-right', `${margin}px`);
    r?.setAttribute?.('gap', flow === 'paginated' ? '6%' : '4%');
    r?.setAttribute?.('max-inline-size', `${pageWidth}px`);
    r?.setAttribute?.('max-column-count', String(columns));

    const resolvedFont = resolveFontCss(fontFamily);
    const fontRule = resolvedFont && !overrideFont && !fixBookCss
      ? `font-family: ${resolvedFont} !important;`
      : '';
    const alignRule = textAlign !== 'auto'
      ? `text-align: ${textAlign} !important; hyphens: ${textAlign === 'justify' ? 'auto' : 'none'};`
      : '';
    const letterRule = letterSpacing > 0 ? `letter-spacing: ${letterSpacing}em !important;` : '';
    const isDarkTheme = theme === 'dark' || theme === 'oled' || theme === 'slate';
    const fontFaces = buildFontFaceRules(true);
    const bgSurface = bgImageUrl ? 'background-color: transparent !important;' : `background-color: ${p.bg} !important;`;
    const strongSel = ':root:not(#shelfrs-a):not(#shelfrs-b):not(#shelfrs-c)';
    const strongFont = resolvedFont ? `font-family: ${resolvedFont} !important;` : '';

    let overrideCss = '';
    if ((overrideFont || fixBookCss) && resolvedFont) {
      overrideCss += `
        ${strongSel} body, ${strongSel} body * {
          font-family: ${resolvedFont} !important;
        }
      `;
    }
    if (fixBookCss) {
      const strongAlign = textAlign !== 'auto'
        ? `text-align: ${textAlign} !important; hyphens: ${textAlign === 'justify' ? 'auto' : 'none'} !important;`
        : '';
      const strongPadding = flow === 'scrolled'
        ? 'padding: 0 var(--page-margin-right, 0px) 0 var(--page-margin-left, 0px) !important;'
        : 'padding: var(--page-margin-top, 0px) var(--page-margin-right, 0px) var(--page-margin-bottom, 0px) var(--page-margin-left, 0px) !important;';
      overrideCss += `
        ${strongSel} {
          font-size: ${fontSize}% !important;
          line-height: ${lineHeight} !important;
          ${strongFont}
          ${letterRule}
          ${strongAlign}
          ${strongPadding}
          ${bgSurface}
          color: ${p.fg} !important;
          box-sizing: border-box !important;
        }
        ${strongSel} body {
          font-size: inherit !important;
          line-height: ${lineHeight} !important;
          ${strongFont}
          ${letterRule}
          ${strongAlign}
          ${bgSurface}
          color: ${p.fg} !important;
          padding: 0 !important;
        }
        ${strongSel} body * {
          line-height: ${lineHeight} !important;
          ${strongFont}
          ${letterRule}
        }
        ${strongSel} body *:not(h1):not(h2):not(h3):not(h4):not(h5):not(h6):not(small):not(sub):not(sup) {
          font-size: inherit !important;
        }
        ${strongSel} body p, ${strongSel} body div, ${strongSel} body li, ${strongSel} body blockquote,
        ${strongSel} body dd, ${strongSel} body dt, ${strongSel} body td, ${strongSel} body th,
        ${strongSel} body h1, ${strongSel} body h2, ${strongSel} body h3,
        ${strongSel} body h4, ${strongSel} body h5, ${strongSel} body h6 {
          ${strongAlign}
        }
        ${strongSel} body p {
          margin-top: 0 !important;
          margin-bottom: ${paragraphSpacing}em !important;
        }
        ${strongSel} body img, ${strongSel} body svg, ${strongSel} body image {
          max-width: 100% !important;
          height: auto !important;
        }
      `;
    }

    r?.setStyles?.(`
      ${fontFaces}
      :root { color-scheme: ${isDarkTheme ? 'dark' : 'light'}; }
      html, body {
        ${bgSurface}
        color: ${p.fg} !important;
        font-size: ${fontSize}% !important;
        line-height: ${lineHeight} !important;
        ${fontRule}
        ${letterRule}
      }
      p, li, blockquote, dd, dt {
        line-height: ${lineHeight} !important;
        ${fontRule}
        ${alignRule}
        ${letterRule}
      }
      p { margin-bottom: ${paragraphSpacing}em !important; }
      h1, h2, h3, h4, h5, h6 { ${fontRule} color: ${p.fg} !important; }
      a:any-link { color: ${p.link} !important; }
      img, svg { max-width: 100%; }
      ${overrideCss}
    `);
  }

  function updatePref<T>(apply: (v: T) => void, val: T) {
    apply(val);
    savePrefs();
    applyReaderStyles();
  }

  function turnLeft() {
    if (!view) return;
    if (chromeMode === 'autohide' && !hoveringChrome && !hasOpenDrawer()) chromeVisible = false;
    if (rtlMode) void view.goRight();
    else void view.goLeft();
  }

  function turnRight() {
    if (!view) return;
    if (chromeMode === 'autohide' && !hoveringChrome && !hasOpenDrawer()) chromeVisible = false;
    if (rtlMode) void view.goLeft();
    else void view.goRight();
  }

  function scheduleSyncSave(cfi: string, pct: number) {
    if (!cfi) return;
    if (saveTimer) clearTimeout(saveTimer);
    saveTimer = setTimeout(async () => {
      try {
        const res = await api.saveSyncProgress(bookId, fmt, cfi, pct);
        if (res.synced_kosync) {
          kosyncSyncedFlash = true;
          setTimeout(() => (kosyncSyncedFlash = false), 1500);
        }
      } catch {}
    }, 550);
  }

  async function jumpToKosync() {
    if (!view || !kosyncPrompt) return;
    const p = kosyncPrompt;
    kosyncPrompt = null;
    if (p.progress && p.progress.startsWith('epubcfi(')) {
      await view.goTo(p.progress).catch(() => view?.goToFraction(p.percentage));
    } else if (p.percentage > 0) {
      await view.goToFraction(p.percentage);
    }
  }

  function handleWheelTurn(e: WheelEvent) {
    if (!view || flow !== 'paginated' || !wheelTurn) return;
    if (showToc || showSettings || showSearch || showNotes || footnoteOpen) return;
    const dominant = Math.abs(e.deltaY) >= Math.abs(e.deltaX) ? e.deltaY : e.deltaX;
    if (Math.abs(dominant) < 6) return;
    e.preventDefault();
    const now = Date.now();
    if (now - lastWheelTs < 240) return;
    lastWheelTs = now;
    if (dominant > 0) void view.next();
    else void view.prev();
  }

  // ---- Annotations / Highlights ----
  async function drawAllAnnotations() {
    if (!view) return;
    for (const ann of annotations) {
      try {
        await view.addAnnotation({ value: ann.cfi, color: ann.color, style: ann.style });
      } catch {}
    }
  }

  async function saveSelectionAnnotation(color: AnnColor, style: AnnStyle, note = '') {
    if (!selMenu) return;
    const { cfi, text } = selMenu;
    selMenu = null;
    noteDraftOpen = false;
    noteDraftText = '';
    try {
      const created = await api.createAnnotation(bookId, {
        format: fmt,
        cfi,
        text,
        note,
        color,
        style,
      });
      annotations = [created, ...annotations];
      await view?.addAnnotation({ value: created.cfi, color: created.color, style: created.style });
      if (note) showNotes = true;
    } catch {}
  }

  async function saveEditedNote(ann: Annotation) {
    try {
      await api.updateAnnotation(bookId, ann.id, {
        note: editingAnnNote,
        color: ann.color,
        style: ann.style,
      });
      annotations = annotations.map((a) => (a.id === ann.id ? { ...a, note: editingAnnNote } : a));
      editingAnnId = null;
    } catch {}
  }

  async function removeAnnotation(ann: Annotation) {
    try {
      await api.deleteAnnotation(bookId, ann.id);
      annotations = annotations.filter((a) => a.id !== ann.id);
      await view?.deleteAnnotation({ value: ann.cfi });
    } catch {}
  }

  // ---- Dictionary (Offline MDX/BGL/JSON first, online EN fallback) ----
  async function lookupWord(rawText: string) {
    const cleaned = rawText.trim().split(/\s+/)[0].replace(/^[^a-zA-Z\p{L}]+|[^a-zA-Z\p{L}]+$/gu, '');
    if (!cleaned) return;
    selMenu = null;
    dictPopup = { word: cleaned, loading: true, phonetic: '', localResults: [], meanings: [], error: '' };

    // 1. Query admin-uploaded offline dictionaries (MDX / BGL / JSON)
    let localResults: { dict_id: number; dict_name: string; format: string; entries: { headword: string; html: string }[] }[] = [];
    if (localDictCount > 0) {
      try {
        const local = await api.lookupDict(cleaned);
        localResults = local.results || [];
      } catch {}
    }

    if (localResults.length > 0) {
      dictPopup = {
        word: cleaned,
        loading: false,
        phonetic: '',
        localResults,
        meanings: [],
        error: '',
      };
      return;
    }

    // 2. Fallback to online English dictionary
    try {
      const res = await fetch(`https://api.dictionaryapi.dev/api/v2/entries/en/${encodeURIComponent(cleaned)}`);
      if (!res.ok) throw new Error(localDictCount > 0 ? 'No entry found in uploaded or online dictionaries.' : 'No English dictionary entry found.');
      const data = await res.json();
      const first = data[0] || {};
      const meanings: { partOfSpeech: string; definition: string }[] = [];
      for (const m of first.meanings || []) {
        const def = m.definitions?.[0]?.definition;
        if (def) meanings.push({ partOfSpeech: m.partOfSpeech || '', definition: def });
        if (meanings.length >= 4) break;
      }
      dictPopup = {
        word: cleaned,
        loading: false,
        phonetic: first.phonetic || '',
        localResults: [],
        meanings,
        error: meanings.length ? '' : 'No definitions found.',
      };
    } catch (e) {
      dictPopup = {
        word: cleaned,
        loading: false,
        phonetic: '',
        localResults: [],
        meanings: [],
        error: e instanceof Error ? e.message : 'Lookup unavailable',
      };
    }
  }

  // ---- TTS Read-Aloud ----
  function loadVoices() {
    if (typeof window === 'undefined' || !('speechSynthesis' in window)) return;
    const vs = window.speechSynthesis.getVoices();
    ttsVoices = vs;
    if (!ttsVoiceUri && vs.length > 0) {
      const vi = vs.find((v) => v.lang.toLowerCase().startsWith('vi'));
      const en = vs.find((v) => v.lang.toLowerCase().startsWith('en'));
      ttsVoiceUri = (vi || en || vs[0]).voiceURI;
    }
  }

  function speakText(text: string | undefined) {
    if (!text || !text.trim() || !('speechSynthesis' in window)) {
      stopTts();
      return;
    }
    const clean = text.replace(/<[^>]+>/g, ' ').replace(/\s+/g, ' ').trim();
    if (!clean) {
      void ttsNext();
      return;
    }
    ttsSentence = clean.slice(0, 220);
    window.speechSynthesis.cancel();
    const utter = new SpeechSynthesisUtterance(clean);
    utter.rate = ttsRate;
    const voice = ttsVoices.find((v) => v.voiceURI === ttsVoiceUri);
    if (voice) utter.voice = voice;
    utter.onend = () => {
      if (!ttsStopped && ttsPlaying) void ttsNext();
    };
    utter.onerror = () => {
      if (!ttsStopped) {
        ttsPlaying = false;
      }
    };
    window.speechSynthesis.speak(utter);
  }

  async function toggleTtsPlay() {
    if (!view || !('speechSynthesis' in window)) return;
    if (ttsPlaying) {
      ttsPlaying = false;
      ttsStopped = true;
      window.speechSynthesis.cancel();
      return;
    }
    ttsStopped = false;
    ttsPlaying = true;
    await view.initTTS('sentence');
    const ssml = view.tts?.start();
    speakText(ssml);
  }

  async function ttsNext() {
    if (!view) return;
    await view.initTTS('sentence');
    const ssml = view.tts?.next();
    if (ssml) {
      speakText(ssml);
    } else if (!ttsStopped) {
      // Auto-advance to next chapter/page
      await view.next();
      setTimeout(async () => {
        if (ttsStopped || !view) return;
        await view.initTTS('sentence');
        speakText(view.tts?.start());
      }, 300);
    }
  }

  async function ttsPrev() {
    if (!view) return;
    await view.initTTS('sentence');
    const ssml = view.tts?.prev();
    if (ssml) speakText(ssml);
  }

  function stopTts() {
    ttsPlaying = false;
    ttsStopped = true;
    ttsSentence = '';
    if (typeof window !== 'undefined' && 'speechSynthesis' in window) {
      window.speechSynthesis.cancel();
    }
  }

  function attachChapterListeners(doc: Document, index: number) {
    // 1. Mouse wheel page turning
    doc.addEventListener(
      'wheel',
      (e: WheelEvent) => {
        if (!view || flow !== 'paginated' || !wheelTurn) return;
        const target = e.target as HTMLElement | null;
        if (target?.closest?.('pre, table, [data-scrollable]')) return;
        handleWheelTurn(e);
      },
      { passive: false }
    );

    // 2. Text selection -> floating Highlight / Note / Dict / Copy toolbar
    doc.addEventListener('mouseup', () => {
      if (!view || !hostEl) return;
      setTimeout(() => {
        const sel = doc.getSelection();
        const text = sel?.toString().trim() || '';
        if (!text || !sel || sel.rangeCount === 0) {
          if (!noteDraftOpen) selMenu = null;
          return;
        }
        const range = sel.getRangeAt(0);
        let cfi = '';
        try {
          cfi = view!.getCFI(index, range);
        } catch {}
        if (!cfi) return;
        const r = range.getBoundingClientRect();
        const frameEl = doc.defaultView?.frameElement as HTMLElement | null;
        const frameRect = frameEl ? frameEl.getBoundingClientRect() : { left: 0, top: 0 };
        const x = Math.max(16, Math.min(window.innerWidth - 280, frameRect.left + r.left + r.width / 2 - 130));
        const y = Math.max(56, Math.min(window.innerHeight - 130, frameRect.top + r.top - 52));
        selMenu = { x, y, text: text.slice(0, 1000), cfi };
        noteDraftOpen = false;
      }, 20);
    });

    // 3. Click left/right side to turn page, center to toggle chrome
    doc.addEventListener('click', (e: MouseEvent) => {
      if (!view || !hostEl) return;
      const target = e.target as HTMLElement | null;
      if (target?.closest?.('a[href], button, input, select, textarea, audio, video, summary')) return;
      const sel = doc.getSelection?.()?.toString().trim();
      if (sel) return;
      selMenu = null;
      noteDraftOpen = false;

      const frameEl = doc.defaultView?.frameElement as HTMLElement | null;
      const hostRect = hostEl.getBoundingClientRect();
      const frameLeft = frameEl ? frameEl.getBoundingClientRect().left : 0;
      const relX = frameLeft + e.clientX - hostRect.left;
      const ratio = relX / Math.max(1, hostRect.width);

      if (showToc || showSettings || showSearch || showNotes) {
        closeDrawers();
        return;
      }

      if (flow === 'paginated' && clickEdgeTurn) {
        if (ratio < 0.25) { turnLeft(); return; }
        if (ratio > 0.75) { turnRight(); return; }
      }
      if (chromeMode !== 'show') {
        chromeVisible = !chromeVisible;
        if (chromeVisible && chromeMode === 'autohide') scheduleChromeAutoHide();
      }
    });

    // 4. Auto-hide hover detection inside iframe
    doc.addEventListener(
      'mousemove',
      (e: MouseEvent) => {
        if (chromeMode !== 'autohide') return;
        const frameEl = doc.defaultView?.frameElement as HTMLElement | null;
        const top = frameEl ? frameEl.getBoundingClientRect().top : 0;
        handlePointerMoveY(top + e.clientY);
      },
      { passive: true }
    );

    // 5. Keyboard navigation inside iframe
    doc.addEventListener('keydown', handleKeydown);

    // 6. Touch swipe
    doc.addEventListener('touchstart', (e: TouchEvent) => {
      if (e.touches.length === 1) {
        touchStartX = e.touches[0].clientX;
        touchStartY = e.touches[0].clientY;
      }
    }, { passive: true });
    doc.addEventListener('touchend', (e: TouchEvent) => {
      if (!view || flow !== 'paginated' || e.changedTouches.length !== 1) return;
      const dx = e.changedTouches[0].clientX - touchStartX;
      const dy = e.changedTouches[0].clientY - touchStartY;
      if (Math.abs(dx) > 50 && Math.abs(dx) > Math.abs(dy) * 1.5) {
        if (dx < 0) turnRight();
        else turnLeft();
      }
    }, { passive: true });
  }

  function handleKeydown(e: KeyboardEvent) {
    const tag = (e.target as HTMLElement | null)?.tagName;
    if (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT') {
      if (e.key === 'Escape') { closeDrawers(); dictPopup = null; }
      return;
    }
    if (e.key === 'Escape') {
      if (footnoteOpen) { footnoteOpen = false; return; }
      if (dictPopup) { dictPopup = null; return; }
      if (selMenu) { selMenu = null; noteDraftOpen = false; return; }
      if (showToc || showSettings || showSearch || showNotes) { closeDrawers(); return; }
      onClose();
      return;
    }
    if (e.key === 'f' || e.key === 'F') {
      if (!e.ctrlKey && !e.metaKey && !e.altKey) {
        e.preventDefault();
        void toggleFullscreen();
      }
      return;
    }
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'f') {
      e.preventDefault();
      closeDrawers();
      showSearch = true;
      chromeVisible = true;
      return;
    }
    if (!view) return;
    if (e.key === 'ArrowRight' || e.key === 'PageDown') {
      e.preventDefault();
      turnRight();
    } else if (e.key === 'ArrowLeft' || e.key === 'PageUp') {
      e.preventDefault();
      turnLeft();
    } else if (e.key === ' ' && flow === 'paginated') {
      e.preventDefault();
      if (e.shiftKey) void view.prev();
      else void view.next();
    }
  }

  async function toggleFullscreen() {
    try {
      if (!document.fullscreenElement) await rootEl?.requestFullscreen?.();
      else await document.exitFullscreen?.();
    } catch {}
  }

  function onFullscreenChange() {
    isFullscreen = Boolean(document.fullscreenElement);
  }

  async function runSearch(e?: SubmitEvent) {
    e?.preventDefault();
    const q = searchQuery.trim();
    if (!view || !q) return;
    searchAbort = true;
    await Promise.resolve();
    searchAbort = false;
    searchResults = [];
    searching = true;
    searchPct = 0;
    try {
      for await (const res of view.search({ query: q })) {
        if (searchAbort) break;
        if (!res || typeof res !== 'object') continue;
        if (typeof res.progress === 'number') searchPct = Math.round(res.progress * 100);
        if (res.subitems?.length) {
          const additions: SearchHit[] = res.subitems.map((m) => ({
            cfi: m.cfi,
            label: res.label || '',
            pre: m.excerpt?.pre || '',
            match: m.excerpt?.match || q,
            post: m.excerpt?.post || '',
          }));
          searchResults = [...searchResults, ...additions];
          if (searchResults.length >= 200) break;
        }
      }
    } catch {}
    searching = false;
    searchPct = 100;
  }

  function clearSearch() {
    searchAbort = true;
    searchQuery = '';
    searchResults = [];
    searching = false;
    searchPct = 0;
    try { view?.clearSearch?.(); } catch {}
  }

  async function initFoliate() {
    if (!hostEl) return;
    loading = true;
    error = '';
    try {
      const [syncState, annList, resp] = await Promise.all([
        api.getSyncProgress(bookId, fmt).catch(() => ({ bookmark: '', partial_md5: null, kosync_enabled: false, kosync: null })),
        api.listAnnotations(bookId, fmt).catch(() => [] as Annotation[]),
        fetch(srcUrl, { credentials: 'same-origin' }),
      ]);
      if (!resp.ok) throw new Error(`Failed loading book (HTTP ${resp.status})`);
      annotations = annList;
      kosyncEnabled = syncState.kosync_enabled;

      const blob = await resp.blob();
      const mime = blob.type || (fmt === 'epub' || fmt === 'kepub' ? 'application/epub+zip' : fmt === 'pdf' ? 'application/pdf' : 'application/octet-stream');
      const file = new File([blob], `book-${bookId}.${fmt}`, { type: mime });

      await import('../vendor/foliate-js/view.js');
      overlayerMod = await import('../vendor/foliate-js/overlayer.js');
      const { FootnoteHandler } = await import('../vendor/foliate-js/footnotes.js');

      const el = document.createElement('foliate-view') as FoliateViewElement;
      el.style.width = '100%';
      el.style.height = '100%';
      el.style.display = 'block';
      hostEl.innerHTML = '';
      hostEl.appendChild(el);
      view = el;
      lastAppliedPdfZoom = -1;
      lastAppliedPdfSpread = '';

      // Popup Footnotes handler
      const fh = new FootnoteHandler();
      fh.addEventListener('before-render', (ev: Event) => {
        const sub = (ev as CustomEvent).detail?.view as HTMLElement | undefined;
        if (sub && footnoteHostEl) {
          sub.style.width = '100%';
          sub.style.maxHeight = '45vh';
          sub.style.display = 'block';
          footnoteHostEl.innerHTML = '';
          footnoteHostEl.appendChild(sub);
        }
      });
      fh.addEventListener('render', () => {
        footnoteOpen = true;
      });
      el.addEventListener('link', (ev: Event) => {
        const detail = (ev as CustomEvent).detail;
        footnoteHref = detail?.href || '';
        try {
          void fh.handle(el.book, ev);
        } catch {}
      });

      // Draw saved highlights & underlines
      el.addEventListener('draw-annotation', (ev: Event) => {
        if (!overlayerMod) return;
        const { draw, annotation } = (ev as CustomEvent).detail || {};
        const colorKey = (annotation?.color || 'yellow') as AnnColor;
        const pal = annColors[colorKey] || annColors.yellow;
        if (annotation?.style === 'underline') {
          draw?.(overlayerMod.Overlayer.underline, { color: pal.stroke, width: 2 });
        } else {
          draw?.(overlayerMod.Overlayer.highlight, { color: pal.bg });
        }
      });

      // Clicking a highlight opens Notes drawer
      el.addEventListener('show-annotation', (ev: Event) => {
        const cfi = (ev as CustomEvent).detail?.value as string | undefined;
        if (!cfi) return;
        const found = annotations.find((a) => a.cfi === cfi);
        if (found) {
          closeDrawers();
          showNotes = true;
          editingAnnId = found.id;
          editingAnnNote = found.note;
        }
      });

      // Redraw highlights whenever a new chapter overlay is created
      el.addEventListener('create-overlay', () => {
        void drawAllAnnotations();
      });

      el.addEventListener('relocate', (ev: Event) => {
        const detail = (ev as CustomEvent).detail || {};
        if (typeof detail.fraction === 'number') {
          progress = Math.max(0, Math.min(1, detail.fraction));
        }
        if (detail.location) {
          pageCurrent = Number(detail.location.current ?? 0) + 1;
          pageTotal = Number(detail.location.total ?? 0);
        }
        if (detail.tocItem?.label) locationLabel = String(detail.tocItem.label);
        if (detail.tocItem?.href) currentTocHref = String(detail.tocItem.href);
        canBack = Boolean(el.history?.canGoBack);
        canForward = Boolean(el.history?.canGoForward);
        if (typeof detail.cfi === 'string') {
          scheduleSyncSave(detail.cfi, progress);
        }
      });

      el.addEventListener('load', (ev: Event) => {
        const d = (ev as CustomEvent).detail || {};
        applyReaderStyles();
        if (d.doc) attachChapterListeners(d.doc as Document, Number(d.index ?? 0));
      });

      await el.open(file);
      bookTitle = title || el.book?.metadata?.title || `Book #${bookId}`;
      toc = flattenToc(el.book?.toc as Array<Record<string, unknown>> | undefined);
      rtlMode = el.book?.dir === 'rtl' || isComic;
      await el.init({
        lastLocation: syncState.bookmark || undefined,
        showTextStart: !syncState.bookmark,
      });
      applyReaderStyles();
      await drawAllAnnotations();

      // Show KOReader Sync prompt if remote KOReader progress is available & differs
      if (syncState.kosync && syncState.kosync.device_id !== 'cw-web') {
        const remotePct = Number(syncState.kosync.percentage ?? 0);
        if (!syncState.bookmark || Math.abs(remotePct - progress) > 0.01) {
          kosyncPrompt = {
            progress: syncState.kosync.progress,
            percentage: remotePct,
            device: syncState.kosync.device || 'KOReader',
          };
        }
      }
    } catch (e) {
      error = e instanceof Error ? e.message : 'Unable to open book with foliate-js';
    } finally {
      loading = false;
    }
  }

  async function loadReaderAssets() {
    try {
      const [fRes, bRes, dRes] = await Promise.all([
        api.listFonts(),
        api.listReaderBgs(),
        api.listDicts(),
      ]);
      customFonts = fRes.items;
      customBgs = bRes.items;
      localDictCount = dRes.items.length;
      if (typeof document !== 'undefined' && customFonts.length > 0) {
        let styleEl = document.getElementById('shelfrs-reader-fonts');
        if (!styleEl) {
          styleEl = document.createElement('style');
          styleEl.id = 'shelfrs-reader-fonts';
          document.head.appendChild(styleEl);
        }
        styleEl.textContent = buildFontFaceRules(false);
      }
      applyReaderStyles();
    } catch {}
  }

  onMount(() => {
    bookTitle = title || `Book #${bookId}`;
    loadPrefs();
    loadVoices();
    void loadReaderAssets();
    if (typeof window !== 'undefined' && 'speechSynthesis' in window) {
      window.speechSynthesis.onvoiceschanged = loadVoices;
    }
    window.addEventListener('keydown', handleKeydown);
    window.addEventListener('mousemove', onWindowMouseMove, { passive: true });
    document.addEventListener('fullscreenchange', onFullscreenChange);
    if (isFoliate) void initFoliate();
    else loading = false;
  });

  onDestroy(() => {
    searchAbort = true;
    stopTts();
    clearAutoHideTimer();
    window.removeEventListener('keydown', handleKeydown);
    window.removeEventListener('mousemove', onWindowMouseMove);
    document.removeEventListener('fullscreenchange', onFullscreenChange);
    if (saveTimer) clearTimeout(saveTimer);
    try { view?.close?.(); } catch {}
    view = null;
  });

  async function jumpToToc(href: string) {
    if (!view) return;
    showToc = false;
    await view.goTo(href);
  }

  async function scrubProgress(e: Event) {
    if (!view) return;
    const val = Number((e.currentTarget as HTMLInputElement).value);
    progress = val;
    await view.goToFraction(val);
  }
</script>

<div
  bind:this={rootEl}
  class="fixed inset-0 z-50 flex flex-col select-none"
  style="background-color:{themePalette[theme].bg};{textureCss(theme === 'dark' || theme === 'oled' || theme === 'slate')}color:{themePalette[theme].fg};filter:brightness({brightness}%);"
>
  {#if bgImageUrl}
    <div
      class="pointer-events-none absolute inset-0 bg-cover bg-center z-0"
      style="background-image:url('{bgImageUrl}');opacity:{bgImageOpacity};"
    ></div>
  {/if}
  <!-- Top Bar -->
  {#if chromeVisible || showToc || showSettings || showSearch || showNotes || showTts || !isFoliate}
    <header
      class="absolute top-0 inset-x-0 z-30 h-12 px-3 flex items-center justify-between gap-2 border-b backdrop-blur-md {themePalette[theme].chrome}"
      onmouseenter={() => { hoveringChrome = true; clearAutoHideTimer(); }}
      onmouseleave={() => { hoveringChrome = false; if (chromeMode === 'autohide') scheduleChromeAutoHide(); }}
    >
      <div class="flex items-center gap-1.5 min-w-0">
        <button onclick={onClose} class="px-2.5 py-1 text-xs font-medium rounded-lg border border-current/20 hover:bg-black/5 dark:hover:bg-white/10 shrink-0">
          ← {tr('Back')}
        </button>
        {#if isFoliate}
          <button
            onclick={() => { const v = !showToc; closeDrawers(); showToc = v; }}
            class="px-2 py-1 text-xs font-medium rounded-lg border shrink-0 {showToc ? 'border-orange-800 dark:border-amber-600 bg-orange-800 dark:bg-amber-600 text-white' : 'border-current/20 hover:bg-black/5 dark:hover:bg-white/10'}"
            title="Table of Contents"
          >TOC</button>
          <button
            onclick={() => { const v = !showNotes; closeDrawers(); showNotes = v; }}
            class="px-2 py-1 text-xs font-medium rounded-lg border shrink-0 {showNotes ? 'border-orange-800 dark:border-amber-600 bg-orange-800 dark:bg-amber-600 text-white' : 'border-current/20 hover:bg-black/5 dark:hover:bg-white/10'}"
            title="Highlights & Notes"
          >
            ✎{#if annotations.length > 0}<span class="ml-1 text-[10px]">{annotations.length}</span>{/if}
          </button>
          <button
            onclick={() => { const v = !showSearch; closeDrawers(); showSearch = v; }}
            class="p-1.5 rounded-lg border shrink-0 {showSearch ? 'border-orange-800 dark:border-amber-600 bg-orange-800 dark:bg-amber-600 text-white' : 'border-current/20 hover:bg-black/5 dark:hover:bg-white/10'}"
            title="Search in book (Ctrl+F)"
            aria-label="Search in book"
          >
            <Icons name="search" class="w-3.5 h-3.5" />
          </button>
        {/if}
        <div class="truncate text-sm font-semibold ml-1">{bookTitle}</div>
        {#if kosyncEnabled}
          <span
            class="hidden lg:inline-flex items-center gap-1 px-1.5 py-0.5 text-[10px] rounded-full shrink-0 transition {kosyncSyncedFlash ? 'bg-emerald-500 text-white' : 'bg-emerald-500/15 text-emerald-700 dark:text-emerald-300'}"
            title="Auto-syncing reading progress with KOReader Sync"
          >
            {kosyncSyncedFlash ? '✓ Synced' : 'KOSync'}
          </span>
        {/if}
      </div>

      <div class="flex items-center gap-1 shrink-0">
        {#if isFoliate}
          {#if canBack}
            <button onclick={() => view?.history.back()} class="px-2 py-1 text-xs rounded-lg border border-current/20" title="Back">↩</button>
          {/if}
          {#if canForward}
            <button onclick={() => view?.history.forward()} class="px-2 py-1 text-xs rounded-lg border border-current/20" title="Forward">↪</button>
          {/if}
          {#if isComic}
            <button
              onclick={() => (rtlMode = !rtlMode)}
              class="px-2 py-1 text-[11px] font-mono rounded-lg border {rtlMode ? 'border-orange-800 dark:border-amber-600 bg-orange-800 dark:bg-amber-600 text-white' : 'border-current/20'}"
              title="Reading direction (Manga RTL / LTR)"
            >{rtlMode ? 'RTL' : 'LTR'}</button>
          {/if}
          <button
            onclick={() => { showTts = !showTts; }}
            class="px-2 py-1 text-xs rounded-lg border {showTts || ttsPlaying ? 'border-orange-800 dark:border-amber-600 bg-orange-800 dark:bg-amber-600 text-white' : 'border-current/20 hover:bg-black/5 dark:hover:bg-white/10'}"
            title="Read Aloud (TTS)"
          >🔊</button>
          <button
            onclick={() => { const v = !showSettings; closeDrawers(); showSettings = v; }}
            class="px-2.5 py-1 text-xs font-semibold rounded-lg border {showSettings ? 'border-orange-800 dark:border-amber-600 bg-orange-800 dark:bg-amber-600 text-white' : 'border-current/20 hover:bg-black/5 dark:hover:bg-white/10'}"
            title="Typography & Layout"
          >Aa</button>
          <button
            onclick={hideChromeNow}
            class="p-1.5 rounded-lg border border-current/20 hover:bg-black/5 dark:hover:bg-white/10"
            title="Hide toolbar (click page center to show)"
            aria-label="Hide toolbar"
          >
            <Icons name="eye-off" class="w-3.5 h-3.5" />
          </button>
          <button onclick={toggleFullscreen} class="hidden sm:inline-flex px-2 py-1 text-xs rounded-lg border border-current/20" title="Fullscreen (F)">
            {isFullscreen ? '⤢' : '⛶'}
          </button>
        {/if}
        <a href="/download/{bookId}/{fmt}" class="p-1.5 rounded-lg border border-current/20" title={tr('Download')}>
          <Icons name="download" class="w-3.5 h-3.5" />
        </a>
      </div>
    </header>
  {/if}

  <!-- KOReader Sync Resume Banner -->
  {#if kosyncPrompt}
    <div class="fixed top-14 left-1/2 -translate-x-1/2 z-40 flex items-center gap-3 px-4 py-2 rounded-xl bg-orange-800 dark:bg-amber-600 text-white shadow-xl text-xs">
      <span>Synced from <strong>{kosyncPrompt.device}</strong> ({Math.round(kosyncPrompt.percentage * 100)}%)</span>
      <button onclick={jumpToKosync} class="px-2.5 py-1 rounded-lg bg-white text-orange-900 font-semibold hover:bg-orange-50">Jump</button>
      <button onclick={() => (kosyncPrompt = null)} class="opacity-80 hover:opacity-100">✕</button>
    </div>
  {/if}

  <!-- Floating Text Selection Toolbar -->
  {#if selMenu}
    <div
      class="fixed z-40 rounded-xl border shadow-2xl p-2 space-y-2 text-xs {themePalette[theme].chrome}"
      style="left:{selMenu.x}px;top:{selMenu.y}px;max-width:290px;"
    >
      <div class="flex items-center gap-1.5">
        {#each (['yellow', 'green', 'blue', 'pink'] as AnnColor[]) as c}
          <button
            onclick={() => saveSelectionAnnotation(c, 'highlight')}
            class="w-6 h-6 rounded-full border border-black/20 hover:scale-110 transition"
            style="background:{annColors[c].stroke};"
            title="Highlight {annColors[c].label}"
            aria-label="Highlight {annColors[c].label}"
          ></button>
        {/each}
        <button onclick={() => saveSelectionAnnotation('blue', 'underline')} class="px-2 py-1 rounded border border-current/20 font-semibold underline" title="Underline">U</button>
        <button onclick={() => (noteDraftOpen = !noteDraftOpen)} class="px-2 py-1 rounded border border-current/20" title="Add Note">Note</button>
        <button onclick={() => selMenu && lookupWord(selMenu.text)} class="px-2 py-1 rounded border border-current/20" title="Dictionary">Def</button>
        <button
          onclick={() => { if (selMenu) { void navigator.clipboard.writeText(selMenu.text); selMenu = null; } }}
          class="px-2 py-1 rounded border border-current/20"
          title="Copy"
        >Copy</button>
      </div>
      {#if noteDraftOpen}
        <div class="flex gap-1.5">
          <input bind:value={noteDraftText} placeholder="Write a note…" class="flex-1 min-w-0 px-2 py-1 rounded border border-current/25 bg-transparent" />
          <button onclick={() => saveSelectionAnnotation(noteDraftColor, 'highlight', noteDraftText)} class="px-2.5 py-1 rounded bg-orange-800 dark:bg-amber-600 text-white font-medium">Save</button>
        </div>
      {/if}
    </div>
  {/if}

  <!-- Dictionary Popup -->
  {#if dictPopup}
    <div class="fixed bottom-14 right-3 z-40 w-80 max-w-[92vw] rounded-2xl border p-4 shadow-2xl space-y-2 text-xs {themePalette[theme].chrome}">
      <div class="flex items-center justify-between">
        <div>
          <span class="font-bold text-sm">{dictPopup.word}</span>
          {#if dictPopup.phonetic}<span class="ml-1.5 opacity-60 font-mono">{dictPopup.phonetic}</span>{/if}
        </div>
        <button onclick={() => (dictPopup = null)} class="p-1 opacity-70 hover:opacity-100">✕</button>
      </div>
      {#if dictPopup.loading}
        <div class="py-3 opacity-70">Looking up definition…</div>
      {:else if dictPopup.localResults.length > 0}
        <div class="space-y-3 max-h-60 overflow-y-auto">
          {#each dictPopup.localResults as group}
            <div class="space-y-1">
              <div class="flex items-center justify-between text-[10px] font-semibold uppercase tracking-wide text-orange-800 dark:text-amber-400">
                <span>{group.dict_name}</span>
                <span class="font-mono opacity-70">{group.format}</span>
              </div>
              {#each group.entries as entry}
                <div class="pl-2 border-l-2 border-amber-600/60 space-y-0.5">
                  <div class="font-semibold text-xs">{entry.headword}</div>
                  <div class="text-xs leading-relaxed opacity-90">{@html entry.html}</div>
                </div>
              {/each}
            </div>
          {/each}
        </div>
      {:else if dictPopup.meanings.length > 0}
        <div class="space-y-2 max-h-52 overflow-y-auto">
          {#each dictPopup.meanings as m}
            <div>
              <span class="italic text-orange-800 dark:text-amber-400 mr-1">{m.partOfSpeech}</span>
              <span>{m.definition}</span>
            </div>
          {/each}
        </div>
      {:else}
        <div class="opacity-70">{dictPopup.error}</div>
      {/if}
      <div class="pt-1.5 border-t border-current/15 flex gap-3 text-[11px]">
        <a href="https://en.wiktionary.org/wiki/{encodeURIComponent(dictPopup.word)}" target="_blank" rel="noreferrer" class="text-orange-800 dark:text-amber-400 hover:underline">Wiktionary ↗</a>
        <a href="https://vi.wiktionary.org/wiki/{encodeURIComponent(dictPopup.word)}" target="_blank" rel="noreferrer" class="text-orange-800 dark:text-amber-400 hover:underline">Wiktionary VI ↗</a>
      </div>
    </div>
  {/if}

  <!-- Footnote Popup -->
  {#if footnoteOpen}
    <div class="fixed inset-0 z-40 flex items-end sm:items-center justify-center bg-black/30 p-4" role="dialog" aria-modal="true">
      <div class="w-full max-w-lg rounded-2xl border shadow-2xl overflow-hidden {themePalette[theme].chrome}">
        <div class="px-4 py-2 border-b border-current/15 flex items-center justify-between text-xs font-semibold">
          <span>Footnote</span>
          <div class="flex items-center gap-2">
            {#if footnoteHref}
              <button onclick={() => { footnoteOpen = false; void view?.goTo(footnoteHref); }} class="text-orange-800 dark:text-amber-400 hover:underline">Go to note →</button>
            {/if}
            <button onclick={() => (footnoteOpen = false)} class="p-1 opacity-70 hover:opacity-100">✕</button>
          </div>
        </div>
        <div bind:this={footnoteHostEl} class="p-3 bg-white dark:bg-stone-900 min-h-24 max-h-[50vh] overflow-auto"></div>
      </div>
    </div>
  {/if}

  <!-- Read-Aloud TTS Floating Bar -->
  {#if showTts && isFoliate}
    <div class="fixed bottom-14 left-1/2 -translate-x-1/2 z-30 flex flex-wrap items-center gap-2 px-3 py-2 rounded-2xl border shadow-2xl text-xs max-w-[94vw] {themePalette[theme].chrome}">
      <button onclick={ttsPrev} class="px-2 py-1 rounded-lg border border-current/20" title="Previous sentence">⏮</button>
      <button onclick={toggleTtsPlay} class="px-3 py-1 rounded-lg bg-orange-800 dark:bg-amber-600 text-white font-semibold hover:bg-orange-900 dark:hover:bg-amber-700">
        {ttsPlaying ? '⏸ Pause' : '▶ Speak'}
      </button>
      <button onclick={ttsNext} class="px-2 py-1 rounded-lg border border-current/20" title="Next sentence">⏭</button>
      <button onclick={stopTts} class="px-2 py-1 rounded-lg border border-current/20" title="Stop">⏹</button>
      <select
        value={ttsVoiceUri}
        onchange={(e) => { ttsVoiceUri = (e.currentTarget as HTMLSelectElement).value; savePrefs(); }}
        class="max-w-40 px-2 py-1 rounded-lg border border-current/20 bg-transparent"
      >
        {#each ttsVoices as v}
          <option value={v.voiceURI} class="text-stone-900 bg-white">{v.name} ({v.lang})</option>
        {/each}
      </select>
      <select
        value={ttsRate}
        onchange={(e) => { ttsRate = Number((e.currentTarget as HTMLSelectElement).value); savePrefs(); }}
        class="px-2 py-1 rounded-lg border border-current/20 bg-transparent font-mono"
      >
        {#each [0.75, 1.0, 1.25, 1.5, 1.75, 2.0] as r}
          <option value={r} class="text-stone-900 bg-white">{r}x</option>
        {/each}
      </select>
      {#if ttsSentence}
        <span class="hidden xl:inline truncate max-w-64 opacity-70">{ttsSentence}</span>
      {/if}
    </div>
  {/if}

  <!-- Main Reader Area -->
  <div
    class="relative flex-1 min-h-0 flex {isFoliate ? (chromeMode === 'show' && !error ? 'pt-12 pb-11' : '') : 'pt-12'}"
    onwheel={handleWheelTurn}
    role="region"
    aria-label="Ebook reader"
  >
    <!-- TOC Drawer -->
    {#if showToc && isFoliate}
      <aside class="absolute inset-y-0 left-0 top-12 bottom-11 z-20 w-76 max-w-[85vw] border-r overflow-y-auto shadow-2xl {themePalette[theme].chrome}">
        <div class="sticky top-0 px-3 py-2.5 border-b border-current/15 flex items-center justify-between text-xs font-semibold uppercase tracking-wide backdrop-blur-md">
          <span>{tr('Table of Contents')}</span>
          <button onclick={() => (showToc = false)} class="p-1 opacity-70 hover:opacity-100">✕</button>
        </div>
        {#if toc.length === 0}
          <div class="p-4 text-xs opacity-70">{tr('No table of contents available.')}</div>
        {:else}
          <div class="py-1">
            {#each toc as item}
              <button
                onclick={() => jumpToToc(item.href)}
                class="w-full text-left px-3 py-1.5 text-sm hover:bg-orange-800 dark:bg-amber-600/10 truncate block {currentTocHref === item.href ? 'font-semibold text-orange-800 dark:text-amber-400 bg-orange-800 dark:bg-amber-600/10' : ''}"
                style="padding-left:{12 + item.depth * 14}px;"
              >{item.label}</button>
            {/each}
          </div>
        {/if}
      </aside>
    {/if}

    <!-- Highlights & Notes Drawer -->
    {#if showNotes && isFoliate}
      <aside class="absolute inset-y-0 left-0 top-12 bottom-11 z-20 w-80 max-w-[90vw] border-r flex flex-col shadow-2xl {themePalette[theme].chrome}">
        <div class="px-3 py-2.5 border-b border-current/15 flex items-center justify-between text-xs font-semibold uppercase tracking-wide">
          <span>{tr('Highlights & Notes')} ({annotations.length})</span>
          <button onclick={() => (showNotes = false)} class="p-1 opacity-70 hover:opacity-100">✕</button>
        </div>
        <div class="flex-1 overflow-y-auto divide-y divide-current/10">
          {#each annotations as ann (ann.id)}
            <div class="p-3 space-y-2 text-xs">
              <div class="flex items-start justify-between gap-2">
                <button onclick={() => { void view?.goTo(ann.cfi); }} class="text-left flex-1 space-y-1 hover:opacity-80">
                  <span class="inline-block px-1.5 py-0.5 text-[10px] rounded font-medium capitalize {annColors[ann.color]?.badge || annColors.yellow.badge}">
                    {ann.style}
                  </span>
                  <div class="leading-relaxed border-l-2 pl-2" style="border-color:{annColors[ann.color]?.stroke || '#ca8a04'};">
                    {ann.text || '(No text)'}
                  </div>
                </button>
                <button onclick={() => removeAnnotation(ann)} class="p-1 opacity-60 hover:text-rose-500 hover:opacity-100" title={tr('Delete')}>✕</button>
              </div>
              {#if editingAnnId === ann.id}
                <div class="flex gap-1.5">
                  <input bind:value={editingAnnNote} placeholder={tr('Note…')} class="flex-1 min-w-0 px-2 py-1 rounded border border-current/25 bg-transparent" />
                  <button onclick={() => saveEditedNote(ann)} class="px-2 py-1 rounded bg-orange-800 dark:bg-amber-600 text-white">{tr('Save')}</button>
                </div>
              {:else if ann.note}
                <button onclick={() => { editingAnnId = ann.id; editingAnnNote = ann.note; }} class="block text-left opacity-80 italic hover:underline">
                  {ann.note}
                </button>
              {:else}
                <button onclick={() => { editingAnnId = ann.id; editingAnnNote = ''; }} class="opacity-60 hover:underline">+ {tr('Add note')}</button>
              {/if}
            </div>
          {:else}
            <div class="p-6 text-center text-xs opacity-60">{tr('Select any text in the book to highlight, underline, add notes, or look up definitions.')}</div>
          {/each}
        </div>
      </aside>
    {/if}

    <!-- Search Drawer -->
    {#if showSearch && isFoliate}
      <aside class="absolute inset-y-0 left-0 top-12 bottom-11 z-20 w-80 max-w-[90vw] border-r flex flex-col shadow-2xl {themePalette[theme].chrome}">
        <form onsubmit={runSearch} class="p-3 border-b border-current/15 flex gap-1.5">
          <input bind:value={searchQuery} placeholder={tr('Search in book…')} class="flex-1 min-w-0 px-2.5 py-1.5 text-xs rounded-lg border border-current/25 bg-transparent focus:outline-none focus:ring-2 focus:ring-amber-600" />
          <button type="submit" disabled={searching} class="px-2.5 py-1.5 text-xs font-medium rounded-lg bg-orange-800 dark:bg-amber-600 text-white hover:bg-orange-900 dark:hover:bg-amber-700 disabled:opacity-50">{tr('Find')}</button>
          {#if searchResults.length > 0 || searchQuery}
            <button type="button" onclick={clearSearch} class="px-2 py-1.5 text-xs rounded-lg border border-current/20">✕</button>
          {/if}
        </form>
        <div class="px-3 py-1.5 text-[11px] opacity-70 border-b border-current/10 flex justify-between">
          <span>{searching ? `${tr('Searching…')} ${searchPct}%` : `${searchResults.length} ${tr('matches')}`}</span>
          <button onclick={() => (showSearch = false)} class="hover:underline">{tr('Close')}</button>
        </div>
        <div class="flex-1 overflow-y-auto divide-y divide-current/10">
          {#each searchResults as hit}
            <button onclick={() => { view?.goTo(hit.cfi); }} class="w-full text-left p-3 text-xs hover:bg-orange-800 dark:bg-amber-600/10 space-y-1">
              {#if hit.label}<div class="font-semibold opacity-70 truncate">{hit.label}</div>{/if}
              <div class="leading-relaxed">{hit.pre}<mark class="bg-amber-300 text-stone-900 rounded px-0.5">{hit.match}</mark>{hit.post}</div>
            </button>
          {:else}
            <div class="p-6 text-center text-xs opacity-60">{searching ? tr('Scanning chapters…') : tr('Type a keyword and press Find.')}</div>
          {/each}
        </div>
      </aside>
    {/if}

    <!-- Typography & Layout Settings Popover -->
    {#if showSettings && isFoliate}
      <div class="absolute top-14 right-3 z-20 w-80 max-w-[92vw] max-h-[calc(100vh-7rem)] overflow-y-auto rounded-2xl border p-4 shadow-2xl space-y-4 text-xs {themePalette[theme].chrome}">
        {#if isPdf}
          <div>
            <div class="flex items-center justify-between mb-1.5">
              <span class="font-semibold opacity-75">{tr('Zoom')}</span>
              <span class="font-mono">{pdfZoom}%</span>
            </div>
            <div class="flex items-center gap-2">
              <button onclick={() => updatePref((v: number) => (pdfZoom = v), Math.max(50, pdfZoom - 10))} class="px-2.5 py-1 rounded-lg border border-current/20 font-semibold">−</button>
              <input type="range" min="50" max="300" step="5" value={pdfZoom} oninput={(e) => updatePref((v: number) => (pdfZoom = v), Number((e.currentTarget as HTMLInputElement).value))} class="flex-1 accent-orange-800 dark:accent-amber-500" />
              <button onclick={() => updatePref((v: number) => (pdfZoom = v), Math.min(300, pdfZoom + 10))} class="px-2.5 py-1 rounded-lg border border-current/20 font-semibold">+</button>
            </div>
            <div class="mt-1.5 grid grid-cols-4 gap-1">
              {#each [100, 125, 150, 200] as pz}
                <button onclick={() => updatePref((v: number) => (pdfZoom = v), pz)} class="py-1 rounded-lg border text-[10px] {pdfZoom === pz ? 'border-orange-800 dark:border-amber-600 bg-orange-800 dark:bg-amber-600 text-white' : 'border-current/20'}">{pz}%</button>
              {/each}
            </div>
            <div class="mt-1 text-[10px] opacity-65">
              100% fits width in Scroll mode (pan horizontally when zoomed in) and fits the page in Pages mode.
            </div>
          </div>

          <div>
            <div class="font-semibold opacity-75 mb-1.5">{tr('Reading Flow')}</div>
            <div class="grid grid-cols-2 gap-1">
              <button onclick={() => updatePref((v: 'paginated' | 'scrolled') => (flow = v), 'paginated')} class="py-1.5 rounded-lg border {flow === 'paginated' ? 'border-orange-800 dark:border-amber-600 bg-orange-800 dark:bg-amber-600 text-white' : 'border-current/20'}">{tr('Pages')}</button>
              <button onclick={() => updatePref((v: 'paginated' | 'scrolled') => (flow = v), 'scrolled')} class="py-1.5 rounded-lg border {flow === 'scrolled' ? 'border-orange-800 dark:border-amber-600 bg-orange-800 dark:bg-amber-600 text-white' : 'border-current/20'}">{tr('Scroll')}</button>
            </div>
          </div>

          {#if flow === 'paginated'}
            <div>
              <div class="font-semibold opacity-75 mb-1.5">{tr('Page Spread')}</div>
              <div class="grid grid-cols-3 gap-1">
                {#each ([['auto', tr('Auto')], ['none', tr('Single')], ['both', tr('Double')]] as [PdfSpread, string][]) as [sp, sl]}
                  <button onclick={() => updatePref((v: PdfSpread) => (pdfSpread = v), sp)} class="py-1.5 rounded-lg border text-[11px] {pdfSpread === sp ? 'border-orange-800 dark:border-amber-600 bg-orange-800 dark:bg-amber-600 text-white' : 'border-current/20'}">{sl}</button>
                {/each}
              </div>
            </div>
          {/if}
        {:else}
        <div>
          <div class="font-semibold opacity-75 mb-2">{tr('Theme')}</div>
          <div class="grid grid-cols-3 gap-1.5">
            {#each Object.entries(themePalette) as [key, p]}
              <button onclick={() => updatePref((v: ReaderTheme) => (theme = v), key as ReaderTheme)} class="flex items-center gap-1.5 px-2 py-1.5 rounded-lg border transition {theme === key ? 'border-orange-800 dark:border-amber-600 ring-2 ring-amber-600/40' : 'border-current/20'}">
                <span class="w-4 h-4 rounded-full border border-black/20 shrink-0" style="background:{p.swatch};"></span>
                <span class="text-[10px] truncate">{p.label}</span>
              </button>
            {/each}
          </div>
        </div>

        <div>
          <div class="font-semibold opacity-75 mb-1.5">{tr('Background Texture')}</div>
          <div class="grid grid-cols-4 gap-1">
            {#each ([['none', tr('None')], ['grain', tr('Paper')], ['grid', tr('Grid')], ['ruled', tr('Ruled')]] as [BgTexture, string][]) as [tk, tl]}
              <button onclick={() => updatePref((v: BgTexture) => (bgTexture = v), tk)} class="py-1 rounded-lg border text-[10px] {bgTexture === tk ? 'border-orange-800 dark:border-amber-600 bg-orange-800 dark:bg-amber-600 text-white' : 'border-current/20'}">{tl}</button>
            {/each}
          </div>
          {#if customBgs.length > 0}
            <div class="mt-2 grid grid-cols-4 gap-1.5">
              <button onclick={() => updatePref((v: string) => (bgImageUrl = v), '')} class="h-9 rounded-lg border text-[10px] {!bgImageUrl ? 'border-orange-800 dark:border-amber-600 ring-1 ring-amber-600' : 'border-current/20'}">No img</button>
              {#each customBgs as b}
                <button
                  onclick={() => updatePref((v: string) => (bgImageUrl = v), b.url)}
                  title={b.name}
                  class="h-9 rounded-lg border bg-cover bg-center {bgImageUrl === b.url ? 'border-orange-800 dark:border-amber-600 ring-2 ring-amber-600/50' : 'border-current/20'}"
                  style="background-image:url('{b.url}');"
                  aria-label={b.name}
                ></button>
              {/each}
            </div>
            {#if bgImageUrl}
              <div class="mt-1.5 flex items-center gap-2 text-[10px]">
                <span class="opacity-70">Img opacity</span>
                <input type="range" min="0.05" max="0.5" step="0.05" value={bgImageOpacity} oninput={(e) => { bgImageOpacity = Number((e.currentTarget as HTMLInputElement).value); savePrefs(); }} class="flex-1 accent-orange-800 dark:accent-amber-500" />
                <span class="font-mono">{Math.round(bgImageOpacity * 100)}%</span>
              </div>
            {/if}
          {/if}
        </div>

        <label class="block">
          <span class="font-semibold opacity-75">{tr('Font Family')}</span>
          <select value={fontFamily} onchange={(e) => updatePref((v: FontFamily) => (fontFamily = v), (e.currentTarget as HTMLSelectElement).value)} class="mt-1.5 w-full px-2.5 py-1.5 rounded-lg border border-current/25 bg-transparent">
            <optgroup label={tr('Built-in')} class="text-stone-900 bg-white">
              {#each Object.entries(builtinFontStacks) as [k, f]}
                <option value={k} class="text-stone-900 bg-white">{f.label}</option>
              {/each}
            </optgroup>
            {#if customFontFamilies.length > 0}
              <optgroup label={tr('Custom Fonts')} class="text-stone-900 bg-white">
                {#each customFontFamilies as cf}
                  <option value={cf.family} class="text-stone-900 bg-white">{cf.name}</option>
                {/each}
              </optgroup>
            {/if}
          </select>
        </label>

        <label class="flex items-start gap-2 cursor-pointer rounded-lg border border-current/20 p-2.5">
          <input
            type="checkbox"
            checked={overrideFont}
            disabled={!resolveFontCss(fontFamily)}
            onchange={(e) => updatePref((v: boolean) => (overrideFont = v), (e.currentTarget as HTMLInputElement).checked)}
            class="rounded accent-orange-800 dark:accent-amber-500 mt-0.5"
          />
          <span>
            <span class="block font-semibold">{tr('Override book font')}</span>
            <span class="block text-[10px] opacity-65 mt-0.5">
              {tr('Force the selected font family on all content, ignoring fonts defined by the book.')}
            </span>
          </span>
        </label>

        <div>
          <div class="flex items-center justify-between mb-1.5"><span class="font-semibold opacity-75">{tr('Font Size')}</span><span class="font-mono">{fontSize}%</span></div>
          <div class="flex items-center gap-2">
            <button onclick={() => updatePref((v: number) => (fontSize = v), Math.max(70, fontSize - 10))} class="px-2.5 py-1 rounded-lg border border-current/20 font-semibold">A−</button>
            <input type="range" min="70" max="200" step="5" value={fontSize} oninput={(e) => updatePref((v: number) => (fontSize = v), Number((e.currentTarget as HTMLInputElement).value))} class="flex-1 accent-orange-800 dark:accent-amber-500" />
            <button onclick={() => updatePref((v: number) => (fontSize = v), Math.min(200, fontSize + 10))} class="px-2.5 py-1 rounded-lg border border-current/20 font-semibold">A+</button>
          </div>
        </div>

        <div class="grid grid-cols-2 gap-3">
          <div>
            <div class="flex justify-between mb-1"><span class="font-semibold opacity-75">{tr('Line Height')}</span><span class="font-mono">{lineHeight.toFixed(1)}</span></div>
            <input type="range" min="1.1" max="2.4" step="0.1" value={lineHeight} oninput={(e) => updatePref((v: number) => (lineHeight = v), Number((e.currentTarget as HTMLInputElement).value))} class="w-full accent-orange-800 dark:accent-amber-500" />
          </div>
          <div>
            <div class="flex justify-between mb-1"><span class="font-semibold opacity-75">{tr('Paragraph Gap')}</span><span class="font-mono">{paragraphSpacing.toFixed(1)}em</span></div>
            <input type="range" min="0" max="2" step="0.1" value={paragraphSpacing} oninput={(e) => updatePref((v: number) => (paragraphSpacing = v), Number((e.currentTarget as HTMLInputElement).value))} class="w-full accent-orange-800 dark:accent-amber-500" />
          </div>
        </div>

        <div>
          <div class="font-semibold opacity-75 mb-1.5">{tr('Text Alignment')}</div>
          <div class="grid grid-cols-3 gap-1.5">
            {#each (['auto', 'justify', 'left'] as TextAlign[]) as al}
              <button onclick={() => updatePref((v: TextAlign) => (textAlign = v), al)} class="py-1.5 rounded-lg border capitalize {textAlign === al ? 'border-orange-800 dark:border-amber-600 bg-orange-800 dark:bg-amber-600 text-white' : 'border-current/20'}">{tr(al)}</button>
            {/each}
          </div>
        </div>

        <label class="flex items-start gap-2 cursor-pointer rounded-lg border border-current/20 p-2.5">
          <input
            type="checkbox"
            checked={fixBookCss}
            onchange={(e) => updatePref((v: boolean) => (fixBookCss = v), (e.currentTarget as HTMLInputElement).checked)}
            class="rounded accent-orange-800 dark:accent-amber-500 mt-0.5"
          />
          <span>
            <span class="block font-semibold">{tr('Fix book CSS')}</span>
            <span class="block text-[10px] opacity-65 mt-0.5">
              {tr('Force reader font, size, line height, alignment, spacing and page margins to override the book CSS.')}
            </span>
          </span>
        </label>

        <div class="grid grid-cols-2 gap-3">
          <div>
            <div class="font-semibold opacity-75 mb-1.5">{tr('Reading Flow')}</div>
            <div class="grid grid-cols-2 gap-1">
              <button onclick={() => updatePref((v: 'paginated' | 'scrolled') => (flow = v), 'paginated')} class="py-1.5 rounded-lg border {flow === 'paginated' ? 'border-orange-800 dark:border-amber-600 bg-orange-800 dark:bg-amber-600 text-white' : 'border-current/20'}">{tr('Pages')}</button>
              <button onclick={() => updatePref((v: 'paginated' | 'scrolled') => (flow = v), 'scrolled')} class="py-1.5 rounded-lg border {flow === 'scrolled' ? 'border-orange-800 dark:border-amber-600 bg-orange-800 dark:bg-amber-600 text-white' : 'border-current/20'}">{tr('Scroll')}</button>
            </div>
          </div>
          <div>
            <div class="font-semibold opacity-75 mb-1.5">{tr('Columns')}</div>
            <div class="grid grid-cols-2 gap-1">
              <button onclick={() => updatePref((v: 1 | 2) => (columns = v), 1)} class="py-1.5 rounded-lg border {columns === 1 ? 'border-orange-800 dark:border-amber-600 bg-orange-800 dark:bg-amber-600 text-white' : 'border-current/20'}">1 {tr('col')}</button>
              <button onclick={() => updatePref((v: 1 | 2) => (columns = v), 2)} class="py-1.5 rounded-lg border {columns === 2 ? 'border-orange-800 dark:border-amber-600 bg-orange-800 dark:bg-amber-600 text-white' : 'border-current/20'}">2 {tr('col')}</button>
            </div>
          </div>
        </div>

        <div class="grid grid-cols-2 gap-3">
          <div>
            <div class="flex justify-between mb-1"><span class="font-semibold opacity-75">{tr('Width')}</span><span class="font-mono">{pageWidth}px</span></div>
            <input type="range" min="500" max="1280" step="40" value={pageWidth} oninput={(e) => updatePref((v: number) => (pageWidth = v), Number((e.currentTarget as HTMLInputElement).value))} class="w-full accent-orange-800 dark:accent-amber-500" />
          </div>
          <div>
            <div class="flex justify-between mb-1"><span class="font-semibold opacity-75">{tr('Margin')}</span><span class="font-mono">{margin}px</span></div>
            <input type="range" min="16" max="88" step="8" value={margin} oninput={(e) => updatePref((v: number) => (margin = v), Number((e.currentTarget as HTMLInputElement).value))} class="w-full accent-orange-800 dark:accent-amber-500" />
          </div>
        </div>
        {/if}

        <div>
          <div class="flex justify-between mb-1"><span class="font-semibold opacity-75">{tr('Brightness')}</span><span class="font-mono">{brightness}%</span></div>
          <input type="range" min="50" max="100" step="5" value={brightness} oninput={(e) => { brightness = Number((e.currentTarget as HTMLInputElement).value); savePrefs(); }} class="w-full accent-orange-800 dark:accent-amber-500" />
        </div>

        <div>
          <div class="font-semibold opacity-75 mb-1.5">{tr('Toolbar / Frame')}</div>
          <div class="grid grid-cols-3 gap-1">
            {#each ([['show', tr('Show')], ['autohide', tr('Auto-hide')], ['hide', tr('Hide')]] as [ChromeMode, string][]) as [cm, cl]}
              <button
                onclick={() => setChromeMode(cm)}
                class="py-1.5 rounded-lg border text-[11px] {chromeMode === cm ? 'border-orange-800 dark:border-amber-600 bg-orange-800 dark:bg-amber-600 text-white' : 'border-current/20 hover:bg-black/5 dark:hover:bg-white/10'}"
              >{cl}</button>
            {/each}
          </div>
          <div class="mt-1 text-[10px] opacity-65">
            {#if chromeMode === 'show'}
              {tr('Always keeps top and bottom bars visible.')}
            {:else if chromeMode === 'autohide'}
              {tr('Hides automatically; hover top/bottom edge or click center to show.')}
            {:else}
              {tr('Hidden while reading; click center of page to toggle.')}
            {/if}
          </div>
        </div>

        <div class="space-y-1.5 pt-2 border-t border-current/15">
          <label class="flex items-center gap-2 cursor-pointer">
            <input type="checkbox" checked={wheelTurn} onchange={(e) => { wheelTurn = (e.currentTarget as HTMLInputElement).checked; savePrefs(); }} class="rounded accent-orange-800 dark:accent-amber-500" />
            <span>{tr('Mouse wheel turns pages')}</span>
          </label>
          <label class="flex items-center gap-2 cursor-pointer">
            <input type="checkbox" checked={clickEdgeTurn} onchange={(e) => { clickEdgeTurn = (e.currentTarget as HTMLInputElement).checked; savePrefs(); }} class="rounded accent-orange-800 dark:accent-amber-500" />
            <span>{tr('Click page edges to turn pages')}</span>
          </label>
          <label class="flex items-center gap-2 cursor-pointer">
            <input type="checkbox" checked={arrowButtons} onchange={(e) => { arrowButtons = (e.currentTarget as HTMLInputElement).checked; savePrefs(); }} class="rounded accent-orange-800 dark:accent-amber-500" />
            <span>{tr('Show left/right arrow buttons')}</span>
          </label>
          <label class="flex items-center gap-2 cursor-pointer">
            <input type="checkbox" bind:checked={rtlMode} class="rounded accent-orange-800 dark:accent-amber-500" />
            <span>{tr('RTL direction (Manga / Arabic)')}</span>
          </label>
        </div>

        <button onclick={resetPrefs} class="w-full py-1.5 rounded-lg border border-current/25 hover:bg-black/5 dark:hover:bg-white/10 font-medium">
          {tr('Reset Reader Defaults')}
        </button>
      </div>
    {/if}

    {#if isFoliate}
      {#if loading}
        <div class="absolute inset-0 z-10 flex items-center justify-center text-sm opacity-75">Loading book with foliate-js…</div>
      {/if}
      {#if error}
        <div class="absolute inset-0 z-10 flex flex-col items-center justify-center gap-3 p-6 text-center">
          <div class="text-sm font-semibold text-rose-500">{error}</div>
          <a href="/download/{bookId}/{fmt}" class="px-4 py-2 text-xs font-medium rounded-lg bg-orange-800 dark:bg-amber-600 text-white hover:bg-orange-900 dark:hover:bg-amber-700">
            Download {fmt.toUpperCase()} instead
          </a>
        </div>
      {/if}

      <div bind:this={hostEl} class="w-full h-full"></div>

      {#if flow === 'paginated' && arrowButtons && !loading && !error}
        <button
          type="button"
          onclick={turnLeft}
          class="flex fixed left-2 top-1/2 -translate-y-1/2 z-10 w-8 h-14 sm:w-9 sm:h-16 md:w-10 md:h-20 items-center justify-center rounded-xl text-2xl opacity-35 hover:opacity-95 focus-visible:opacity-95 border border-current/15 bg-black/10 hover:bg-black/20 dark:bg-white/10 dark:hover:bg-white/20 backdrop-blur-sm transition"
          title={tr('Previous page')}
          aria-label={tr('Previous page')}
        >‹</button>
        <button
          type="button"
          onclick={turnRight}
          class="flex fixed right-2 top-1/2 -translate-y-1/2 z-10 w-8 h-14 sm:w-9 sm:h-16 md:w-10 md:h-20 items-center justify-center rounded-xl text-2xl opacity-35 hover:opacity-95 focus-visible:opacity-95 border border-current/15 bg-black/10 hover:bg-black/20 dark:bg-white/10 dark:hover:bg-white/20 backdrop-blur-sm transition"
          title={tr('Next page')}
          aria-label={tr('Next page')}
        >›</button>
      {/if}
    {:else if isAudio}
      <div class="flex-1 flex flex-col items-center justify-center p-6 gap-4">
        <div class="text-lg font-semibold text-center">{bookTitle}</div>
        <audio controls src={srcUrl} class="w-full max-w-xl"></audio>
      </div>
    {:else}
      <iframe src={srcUrl} title={bookTitle} class="w-full h-full border-0 bg-white"></iframe>
    {/if}
  </div>

  <!-- Bottom Progress Bar -->
  {#if isFoliate && !error && (chromeVisible || showToc || showSettings || showSearch || showNotes || showTts)}
    <footer
      class="absolute bottom-0 inset-x-0 z-30 h-11 px-3 flex items-center gap-3 border-t text-xs backdrop-blur-md {themePalette[theme].chrome}"
      onmouseenter={() => { hoveringChrome = true; clearAutoHideTimer(); }}
      onmouseleave={() => { hoveringChrome = false; if (chromeMode === 'autohide') scheduleChromeAutoHide(); }}
    >
      <button onclick={turnLeft} class="px-2.5 py-1 rounded-lg border border-current/20 hover:bg-black/5 dark:hover:bg-white/10 shrink-0">← {tr('Previous')}</button>
      <div class="flex-1 flex items-center gap-2 min-w-0">
        <input type="range" min="0" max="1" step="0.001" value={progress} oninput={scrubProgress} class="flex-1 accent-orange-800 dark:accent-amber-500" aria-label="Reading progress" />
        <span class="font-mono shrink-0">{Math.round(progress * 100)}%{#if pageTotal > 0} · {pageCurrent}/{pageTotal}{/if}</span>
        {#if locationLabel}<span class="hidden md:inline truncate opacity-70 max-w-52">{locationLabel}</span>{/if}
      </div>
      <button onclick={turnRight} class="px-2.5 py-1 rounded-lg border border-current/20 hover:bg-black/5 dark:hover:bg-white/10 shrink-0">{tr('Next')} →</button>
    </footer>
  {/if}
</div>
