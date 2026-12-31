<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { api, formatBytes } from './api';
  import {
    ROLE,
    hasRole,
    type AppInfo,
    type Book,
    type DbStats,
    type FacetItem,
    type LibraryInfo,
    type Shelf,
    type Toast,
    type User,
  } from './types';
  import Icons from './components/Icons.svelte';
  import BookModal from './components/BookModal.svelte';
  import UploadModal from './components/UploadModal.svelte';
  import AdminPanel from './components/AdminPanel.svelte';
  import ProfilePanel from './components/ProfilePanel.svelte';
  import LanguageMenu from './components/LanguageMenu.svelte';
  import FoliateReader from './components/FoliateReader.svelte';
  import LibrariesReviewModal from './components/LibrariesReviewModal.svelte';
  import FilterPanel from './components/FilterPanel.svelte';
  import { i18nState, loadLocale, SUPPORTED_LOCALES, tr } from './i18n.svelte';

  type Section =
    | 'books'
    | 'hot'
    | 'rated'
    | 'discover'
    | 'read'
    | 'unread'
    | 'archived'
    | 'downloads'
    | 'facets'
    | 'shelf'
    | 'admin'
    | 'profile'
    | 'book'
    | 'about';

  let loading = $state(true);
  let info = $state<AppInfo | null>(null);
  let user = $state<User | null>(null);
  let shelves = $state<Shelf[]>([]);
  let stats = $state<DbStats | null>(null);
  let readIds = $state<Set<number>>(new Set());
  let archivedIds = $state<Set<number>>(new Set());
  let readingProgress = $state<Record<string, number>>({});

  // Navigation & filter state
  let section = $state<Section>('books');
  let facetKind = $state<string>('authors');
  let activeFacet = $state<{ kind: string; id: number | string; label: string } | null>(null);
  let activeShelf = $state<Shelf | null>(null);
  let search = $state('');
  type SortField = 'added' | 'modified' | 'title' | 'author' | 'published' | 'series' | 'rating' | 'size' | 'random';
  type SortDir = 'asc' | 'desc';

  const SORT_CONFIG: Record<SortField, { label: string; asc: string; desc: string; ascHint: string; descHint: string; defaultDir: SortDir }> = {
    added: { label: 'Date Added', asc: 'old', desc: 'new', ascHint: 'Oldest first', descHint: 'Newest first', defaultDir: 'desc' },
    modified: { label: 'Last Modified', asc: 'modold', desc: 'modnew', ascHint: 'Oldest edit', descHint: 'Recently edited', defaultDir: 'desc' },
    title: { label: 'Title', asc: 'abc', desc: 'zyx', ascHint: 'A → Z', descHint: 'Z → A', defaultDir: 'asc' },
    author: { label: 'Author', asc: 'authaz', desc: 'authza', ascHint: 'A → Z', descHint: 'Z → A', defaultDir: 'asc' },
    published: { label: 'Publish Date', asc: 'pubold', desc: 'pubnew', ascHint: 'Oldest first', descHint: 'Newest first', defaultDir: 'desc' },
    series: { label: 'Series', asc: 'series', desc: 'seriesdesc', ascHint: 'A → Z, #1→', descHint: 'Z → A, ←#1', defaultDir: 'asc' },
    rating: { label: 'Rating', asc: 'ratingasc', desc: 'ratingdesc', ascHint: 'Lowest first', descHint: 'Highest first', defaultDir: 'desc' },
    size: { label: 'File Size', asc: 'sizesmall', desc: 'sizelarge', ascHint: 'Smallest first', descHint: 'Largest first', defaultDir: 'desc' },
    random: { label: 'Random', asc: 'random', desc: 'random', ascHint: 'Shuffle', descHint: 'Shuffle', defaultDir: 'desc' },
  };

  function encodeSort(field: SortField, dir: SortDir): string {
    return SORT_CONFIG[field][dir];
  }

  function decodeSort(code: string): { field: SortField; dir: SortDir } {
    for (const [field, cfg] of Object.entries(SORT_CONFIG) as [SortField, (typeof SORT_CONFIG)[SortField]][]) {
      if (cfg.asc === code) return { field, dir: 'asc' };
      if (cfg.desc === code) return { field, dir: 'desc' };
    }
    return { field: 'added', dir: 'desc' };
  }

  type QuickFilter = 'all' | 'recent' | 'rated4' | 'unrated' | 'nocover';
  type TriFilter = 'any' | 'yes' | 'no';
  type CatalogFilters = {
    authorIds: string[];
    tagIds: string[];
    seriesIds: string[];
    publisherIds: string[];
    languageIds: string[];
    recentDays: number;
    addedFrom: string;
    addedTo: string;
    modifiedFrom: string;
    modifiedTo: string;
    publishedFrom: string;
    publishedTo: string;
    rating: string;
    cover: TriFilter;
    description: TriFilter;
    isbn: TriFilter;
    tags: TriFilter;
    series: TriFilter;
    languageState: TriFilter;
    format: string;
    minSizeMb: string;
    maxSizeMb: string;
  };
  const EMPTY_FILTERS: CatalogFilters = {
    authorIds: [],
    tagIds: [],
    seriesIds: [],
    publisherIds: [],
    languageIds: [],
    recentDays: 0,
    addedFrom: '',
    addedTo: '',
    modifiedFrom: '',
    modifiedTo: '',
    publishedFrom: '',
    publishedTo: '',
    rating: '',
    cover: 'any',
    description: 'any',
    isbn: 'any',
    tags: 'any',
    series: 'any',
    languageState: 'any',
    format: '',
    minSizeMb: '',
    maxSizeMb: '',
  };

  const CATALOG_PREF_KEY = 'cw_catalog_prefs_v1';

  let sortField = $state<SortField>('added');
  let sortDir = $state<SortDir>('desc');
  let sort = $derived(encodeSort(sortField, sortDir));
  let perPageMode = $state<'rows' | 'fixed'>('rows');
  let rowsPerPage = $state<number>(4);
  let perPageOverride = $state<number | null>(null);
  let gridCols = $state<number>(detectGridCols());
  let gridResizeTimer: ReturnType<typeof setTimeout> | null = null;

  function detectGridCols(): number {
    if (typeof window === 'undefined') return 5;
    const w = window.innerWidth;
    if (w >= 1536) return 7;
    if (w >= 1280) return 6;
    if (w >= 1024) return 5;
    if (w >= 768) return 4;
    if (w >= 640) return 3;
    return 1;
  }

  function calcFlexPerPage(cols: number, rows: number): number {
    if (cols <= 1) return Math.max(8, rows * 3);
    return Math.min(200, Math.max(1, cols * rows));
  }

  const defaultPerPage = $derived(
    info?.books_per_page ? Math.max(1, Math.min(200, Math.round(info.books_per_page))) : 24
  );
  const perPage = $derived.by(() => {
    if (perPageMode === 'fixed' || perPageOverride !== null) {
      return perPageOverride ?? defaultPerPage;
    }
    if (viewMode === 'table') return defaultPerPage;
    return calcFlexPerPage(gridCols, rowsPerPage);
  });
  const rowOptions = [3, 4, 5, 6];
  const perPageOptions = $derived.by(() => {
    const s = new Set([12, 24, 48, 96, defaultPerPage]);
    return [...s].sort((a, b) => a - b);
  });
  const perPageSelectValue = $derived(
    perPageMode === 'rows' && perPageOverride === null ? `rows:${rowsPerPage}` : `fixed:${perPage}`
  );

  function observeGridCols(node: HTMLElement) {
    const measure = () => {
      const style = getComputedStyle(node);
      const tracks = style.gridTemplateColumns.trim();
      if (!tracks || tracks === 'none') return;
      const count = tracks.split(/\s+/).filter(Boolean).length;
      if (count < 1 || count === gridCols) return;
      const prevPerPage = perPage;
      const firstIndex = (page - 1) * prevPerPage;
      gridCols = count;
      if (perPageMode === 'rows' && perPageOverride === null && viewMode === 'grid' && user) {
        if (gridResizeTimer) clearTimeout(gridResizeTimer);
        gridResizeTimer = setTimeout(() => {
          const nextPerPage = calcFlexPerPage(gridCols, rowsPerPage);
          if (nextPerPage !== prevPerPage) {
            page = Math.max(1, Math.floor(firstIndex / nextPerPage) + 1);
            void loadCatalog();
          }
        }, 200);
      }
    };
    measure();
    const ro = new ResizeObserver(measure);
    ro.observe(node);
    return {
      destroy() {
        ro.disconnect();
        if (gridResizeTimer) clearTimeout(gridResizeTimer);
      },
    };
  }
  let filters = $state<CatalogFilters>({ ...EMPTY_FILTERS });
  let showFilters = $state(false);
  let filterAuthors = $state<FacetItem[]>([]);
  let filterTags = $state<FacetItem[]>([]);
  let filterSeries = $state<FacetItem[]>([]);
  let filterPublishers = $state<FacetItem[]>([]);
  let filterFormats = $state<FacetItem[]>([]);
  let filterLanguages = $state<FacetItem[]>([]);
  let filterOptionsLoaded = false;

  function matchesOnly(patch: Partial<CatalogFilters>): boolean {
    const base = { ...EMPTY_FILTERS, ...patch };
    return (Object.keys(EMPTY_FILTERS) as (keyof CatalogFilters)[]).every((k) => {
      const a = filters[k];
      const b = base[k];
      if (Array.isArray(a) && Array.isArray(b)) {
        return a.length === b.length && a.every((v, i) => v === b[i]);
      }
      return a === b;
    });
  }

  const quickFilter = $derived<'all' | 'recent' | 'rated4' | 'unrated' | 'nocover' | 'custom'>(
    matchesOnly({})
      ? 'all'
      : matchesOnly({ recentDays: 30 })
        ? 'recent'
        : matchesOnly({ rating: '7' })
          ? 'rated4'
          : matchesOnly({ rating: 'unrated' })
            ? 'unrated'
            : matchesOnly({ cover: 'no' })
              ? 'nocover'
              : 'custom'
  );

  const activeFilterCount = $derived.by(() => {
    let n = 0;
    const f = filters;
    n += f.authorIds.length + f.tagIds.length + f.seriesIds.length + f.publisherIds.length + f.languageIds.length;
    if (f.recentDays > 0) n++;
    for (const k of ['addedFrom', 'addedTo', 'modifiedFrom', 'modifiedTo', 'publishedFrom', 'publishedTo', 'rating', 'format', 'minSizeMb', 'maxSizeMb'] as const) {
      if (String(f[k]).trim() !== '') n++;
    }
    for (const k of ['cover', 'description', 'isbn', 'tags', 'series', 'languageState'] as const) {
      if (f[k] !== 'any') n++;
    }
    return n;
  });

  function filtersForQuick(id: QuickFilter): CatalogFilters {
    if (id === 'recent') return { ...EMPTY_FILTERS, recentDays: 30 };
    if (id === 'rated4') return { ...EMPTY_FILTERS, rating: '7' };
    if (id === 'unrated') return { ...EMPTY_FILTERS, rating: 'unrated' };
    if (id === 'nocover') return { ...EMPTY_FILTERS, cover: 'no' };
    return { ...EMPTY_FILTERS };
  }

  function applyQuickFilter(id: QuickFilter) {
    if (id === 'all') {
      filters = { ...EMPTY_FILTERS };
    } else if (id === 'recent') {
      filters = { ...filters, recentDays: filters.recentDays === 30 ? 0 : 30, addedFrom: '', addedTo: '' };
    } else if (id === 'rated4') {
      filters = { ...filters, rating: filters.rating === '7' ? '' : '7' };
    } else if (id === 'unrated') {
      filters = { ...filters, rating: filters.rating === 'unrated' ? '' : 'unrated' };
    } else if (id === 'nocover') {
      filters = { ...filters, cover: filters.cover === 'no' ? 'any' : 'no' };
    }
    page = 1;
    saveCatalogPrefs();
    void loadCatalog();
  }

  function updateFilters(patch: Partial<CatalogFilters>) {
    filters = { ...filters, ...patch };
    page = 1;
    saveCatalogPrefs();
    void loadCatalog();
  }

  function resetFilters() {
    filters = { ...EMPTY_FILTERS };
    page = 1;
    saveCatalogPrefs();
    void loadCatalog();
  }

  async function loadFilterOptions() {
    if (filterOptionsLoaded) return;
    filterOptionsLoaded = true;
    try {
      const [auths, tgs, sers, pubs, fmts, langs] = await Promise.all([
        api.facets('authors'),
        api.facets('tags'),
        api.facets('series'),
        api.facets('publishers'),
        api.facets('formats'),
        api.facets('languages'),
      ]);
      filterAuthors = auths;
      filterTags = tgs;
      filterSeries = sers;
      filterPublishers = pubs;
      filterFormats = fmts;
      filterLanguages = langs;
    } catch {
      filterOptionsLoaded = false;
    }
  }

  function toggleFiltersPanel() {
    showFilters = !showFilters;
    if (showFilters) void loadFilterOptions();
  }
  let searchInputEl = $state<HTMLInputElement | null>(null);
  let page = $state(1);
  let jumpPageInput = $state('');
  let viewMode = $state<'grid' | 'table'>('grid');
  let sidebarOpen = $state(false);
  let darkMode = $state(false);
  let themeMode = $state<'light' | 'dark' | 'system'>('light');
  let einkMode = $state(false);

  function saveCatalogPrefs() {
    try {
      localStorage.setItem(
        CATALOG_PREF_KEY,
        JSON.stringify({
          sort,
          perPageMode,
          rowsPerPage,
          perPage: perPageOverride,
          perPageCustom: perPageMode === 'fixed' && perPageOverride !== null,
          viewMode,
          filters,
        })
      );
    } catch {}
  }

  function loadCatalogPrefs() {
    try {
      const raw = localStorage.getItem(CATALOG_PREF_KEY);
      if (!raw) return;
      const p = JSON.parse(raw);
      if (typeof p.sort === 'string') {
        const d = decodeSort(p.sort);
        sortField = d.field;
        sortDir = d.dir;
      }
      if (typeof p.rowsPerPage === 'number' && p.rowsPerPage >= 1 && p.rowsPerPage <= 20) {
        rowsPerPage = Math.round(p.rowsPerPage);
      }
      if (p.perPageMode === 'fixed' && typeof p.perPage === 'number' && p.perPage >= 1 && p.perPage <= 200) {
        perPageMode = 'fixed';
        perPageOverride = Math.round(p.perPage);
      } else if (p.perPageMode === 'rows') {
        perPageMode = 'rows';
        perPageOverride = null;
      } else if (p.perPageCustom === true && typeof p.perPage === 'number' && p.perPage >= 1 && p.perPage <= 200) {
        perPageMode = 'fixed';
        perPageOverride = Math.round(p.perPage);
      } else {
        perPageMode = 'rows';
        perPageOverride = null;
      }
      if (p.viewMode === 'grid' || p.viewMode === 'table') viewMode = p.viewMode;
      if (p.filters && typeof p.filters === 'object') {
        const f = p.filters as Record<string, unknown>;
        const next = { ...EMPTY_FILTERS };
        next.recentDays = Math.max(0, Math.min(3650, Number(f.recentDays) || 0));
        for (const [arrKey, legacyKey] of [
          ['authorIds', 'authorId'],
          ['tagIds', 'tagId'],
          ['seriesIds', 'seriesId'],
          ['publisherIds', 'publisherId'],
          ['languageIds', 'language'],
        ] as const) {
          const val = f[arrKey];
          if (Array.isArray(val)) {
            next[arrKey] = val.filter((x): x is string => typeof x === 'string' && x.trim() !== '');
          } else if (typeof f[legacyKey] === 'string' && (f[legacyKey] as string).trim() !== '' && !(f[legacyKey] as string).startsWith('__')) {
            next[arrKey] = [f[legacyKey] as string];
          }
        }
        for (const k of ['addedFrom', 'addedTo', 'modifiedFrom', 'modifiedTo', 'publishedFrom', 'publishedTo', 'rating', 'format', 'minSizeMb', 'maxSizeMb'] as const) {
          if (typeof f[k] === 'string') next[k] = f[k];
        }
        for (const k of ['cover', 'description', 'isbn', 'tags', 'series', 'languageState'] as const) {
          if (f[k] === 'any' || f[k] === 'yes' || f[k] === 'no') next[k] = f[k];
        }
        filters = next;
        if (next.authorIds.length || next.tagIds.length || next.seriesIds.length || next.publisherIds.length || next.languageIds.length || next.format) {
          void loadFilterOptions();
        }
      }
    } catch {}
  }

  function changeSortField(next: SortField) {
    sortField = next;
    sortDir = SORT_CONFIG[next].defaultDir;
    page = 1;
    saveCatalogPrefs();
    void loadCatalog();
  }

  function toggleSortDir() {
    if (sortField !== 'random') {
      sortDir = sortDir === 'asc' ? 'desc' : 'asc';
    }
    page = 1;
    saveCatalogPrefs();
    void loadCatalog();
  }

  function sortByColumn(field: SortField) {
    if (sortField === field) {
      sortDir = sortDir === 'asc' ? 'desc' : 'asc';
    } else {
      sortField = field;
      sortDir = SORT_CONFIG[field].defaultDir;
    }
    page = 1;
    saveCatalogPrefs();
    void loadCatalog();
  }

  // Data
  let books = $state<Book[]>([]);
  let total = $state(0);
  let pages = $state(1);
  let facets = $state<FacetItem[]>([]);
  let facetFilter = $state('');
  let selectedIds = $state<Set<number>>(new Set());
  let bulkTag = $state('');

  // Modals & forms
  let activeBook = $state<Book | null>(null);
  let returnSection = $state<Section>('books');
  let returnPage = $state(1);
  let returnFacet = $state<{ kind: string; id: string | number; label: string } | null>(null);
  let returnScrollY = $state(0);
  let readerReturnToBook = $state<Book | null>(null);
  let activeReader = $state<{ bookId: number; format: string; title: string } | null>(null);
  let showUpload = $state(false);
  let showShelfModal = $state(false);
  let newShelfName = $state('');
  let newShelfPublic = $state(false);
  let showProfile = $state(false);
  let profileForm = $state({ email: '', kindle_mail: '', locale: 'en', default_language: 'all', password: '' });
  let kosyncInfo = $state<{
    server_url: string;
    username: string;
    registered: boolean;
    progress: { document: string; progress: string; percentage: number; device: string; timestamp: number }[];
  } | null>(null);
  let kosyncPassword = $state('');
  let loginUser = $state('');
  let loginPass = $state('');
  type AdminTab = 'overview' | 'stats' | 'server' | 'ui' | 'features' | 'mail' | 'security' | 'access' | 'schedule' | 'db' | 'users' | 'libraries' | 'taxonomy' | 'duplicates' | 'metadata' | 'reader' | 'perf' | 'tasks' | 'logs';
  let ftsMode = $state(false);
  let ftsHits = $state<{ book_id: number; title: string; authors: string; snippet: string }[]>([]);
  let ftsLoading = $state(false);
  let adminTab = $state<AdminTab>('overview');
  let profileTab = $state<'account' | 'security' | 'library' | 'kosync' | 'devices' | 'reading'>('account');
  let libraries = $state<LibraryInfo[]>([]);
  let personalLibrariesEnabled = $state(false);
  let activeLibraryId = $state<string>('all');
  let libraryMenuOpen = $state(false);
  let libSwitcherEl = $state<HTMLDivElement | null>(null);
  let searchScope = $state<string>('all');
  let libraryOffers = $state(0);
  let childUploadsPending = $state(0);
  let showLibraryReview = $state(false);
  let ownLibPrivate = $derived(libraries.find((l) => l.kind === 'own')?.is_private ?? false);
  let hasOwnLib = $derived(libraries.some((l) => l.kind === 'own'));
  let remoteLoginInfo = $state<{ token: string; verify_url: string } | null>(null);
  let remoteLoginOpen = $state(false);
  let loginErr = $state('');
  let forceLocalLogin = $state(false);
  let oidcStatus = $state<{ enabled: boolean; provider_name: string; linked: boolean } | null>(null);
  let toasts = $state<Toast[]>([]);
  let searchTimer: ReturnType<typeof setTimeout> | null = null;
  let toastSeq = 0;

  const isLoggedIn = $derived(!!user && !hasRole(user, ROLE.ANONYMOUS));
  const isAdmin = $derived(hasRole(user, ROLE.ADMIN));
  const canUpload = $derived(!!info?.uploading && (hasRole(user, ROLE.UPLOAD) || isAdmin));
  const canView = $derived(hasRole(user, ROLE.VIEWER) || isAdmin);
  const canPasswd = $derived(hasRole(user, ROLE.PASSWD) || isAdmin);

  const READ_FMT_PRIORITY = [
    'epub', 'kepub', 'pdf', 'mobi', 'azw3', 'azw', 'kf8', 'fb2', 'fbz', 'cbz',
    'mp3', 'm4a', 'm4b', 'ogg', 'opus', 'wav', 'flac', 'txt',
  ];

  function preferredReadFormat(b: Book): string | null {
    if (!b.formats || b.formats.length === 0) return null;
    const avail = b.formats.map((f) => f.format.toLowerCase());
    for (const p of READ_FMT_PRIORITY) {
      if (avail.includes(p)) return p;
    }
    return avail[0] || null;
  }

  function quickReadBook(b: Book, e?: Event) {
    e?.stopPropagation();
    const fmt = preferredReadFormat(b);
    if (!fmt) return;
    readerReturnToBook = null;
    activeReader = { bookId: b.id, format: fmt, title: b.title };
    pushUrl(`/read/${b.id}/${fmt}`);
  }
  const canEditShelves = $derived(hasRole(user, ROLE.EDIT_SHELFS) || isAdmin);
  const needLogin = $derived(!loading && !user);
  const filteredFacets = $derived(
    facets.filter((f) => !facetFilter.trim() || f.name.toLowerCase().includes(facetFilter.trim().toLowerCase()))
  );

  function notify(kind: 'success' | 'error' | 'info', message: string) {
    const id = ++toastSeq;
    toasts = [...toasts, { id, kind, message }];
    setTimeout(() => {
      toasts = toasts.filter((t) => t.id !== id);
    }, 3500);
  }

  function systemPrefersDark(): boolean {
    if (typeof window === 'undefined' || !window.matchMedia) return false;
    return window.matchMedia('(prefers-color-scheme: dark)').matches;
  }

  function themeModeFromNumber(n: number): 'light' | 'dark' | 'system' {
    if (n === 1) return 'dark';
    if (n === 2) return 'system';
    return 'light';
  }

  function applyThemeMode(mode: 'light' | 'dark' | 'system', persist = false) {
    themeMode = mode;
    const isDark = mode === 'system' ? systemPrefersDark() : mode === 'dark';
    applyDark(isDark, false);
    if (persist) {
      try {
        localStorage.setItem('cw_dark', mode === 'dark' ? '1' : mode === 'light' ? '0' : 'system');
      } catch {}
    }
  }

  function cycleThemeMode() {
    const next: 'light' | 'dark' | 'system' =
      themeMode === 'light' ? 'dark' : themeMode === 'dark' ? 'system' : 'light';
    applyThemeMode(next, true);
  }

  function themeTooltip(): string {
    if (themeMode === 'system') return `${tr('Theme')}: System (${darkMode ? tr('Dark') : tr('Light')})`;
    if (themeMode === 'dark') return `${tr('Theme')}: ${tr('Dark')}`;
    return `${tr('Theme')}: ${tr('Light')}`;
  }

  function applyDark(val: boolean, persist = false) {
    if (val && einkMode) {
      einkMode = false;
      document.documentElement.classList.remove('eink');
      try { localStorage.setItem('shelfrs_eink', '0'); } catch {}
    }
    darkMode = val;
    document.documentElement.classList.toggle('dark', val);
    if (persist) {
      themeMode = val ? 'dark' : 'light';
      try { localStorage.setItem('cw_dark', val ? '1' : '0'); } catch {}
    }
  }

  function applyEink(val: boolean, persist = false) {
    einkMode = val;
    document.documentElement.classList.toggle('eink', val);
    if (val && darkMode) {
      darkMode = false;
      document.documentElement.classList.remove('dark');
    }
    if (persist) {
      try { localStorage.setItem('shelfrs_eink', val ? '1' : '0'); } catch {}
    }
  }

  const allScopeLabel = $derived(isAdmin ? tr('All Books') : tr('All Allowed'));
  const activeLibraryInfo = $derived(libraries.find((l) => String(l.id) === activeLibraryId) ?? null);
  const effectiveSearchLibraryId = $derived.by(() => {
    if (libraries.length === 0) return 'all';
    if (searchScope === 'all') return 'all';
    if (searchScope === 'current') return activeLibraryId;
    if (libraries.some((l) => String(l.id) === searchScope)) return searchScope;
    return 'all';
  });
  const showSearchScopeBar = $derived(isLoggedIn && search.trim().length > 0 && libraries.length > 0);

  function libraryIconName(lib: LibraryInfo | null): string {
    if (!lib) return 'globe';
    if (lib.kind === 'own') return 'home';
    if (lib.kind === 'shared') return 'layers';
    return 'user';
  }

  function librarySubtitle(lib: LibraryInfo | null): string {
    if (!lib) return isAdmin ? tr('Full catalog') : tr('All allowed books');
    if (lib.is_private) return tr('Private');
    if (lib.kind === 'own') return tr('Personal library');
    if (lib.kind === 'shared') return tr('Shared library');
    return tr('Member library');
  }

  function selectLibrary(nextId: string) {
    activeLibraryId = nextId;
    libraryMenuOpen = false;
    sidebarOpen = false;
    page = 1;
    if (section === 'admin' || section === 'profile' || section === 'book' || section === 'about') {
      void goSection('books');
    } else {
      void loadCatalog();
    }
  }

  function libraryLabel(lib: LibraryInfo): string {
    const icon = lib.icon || (lib.kind === 'own' ? '🏠' : lib.kind === 'shared' ? '📚' : '👤');
    const name = lib.kind === 'own' ? tr('My Library') : lib.name;
    return `${icon} ${name}${lib.is_private ? ' 🔒' : ''}`;
  }

  function setSearchScope(next: string) {
    searchScope = next;
    page = 1;
    if (ftsMode) void runFtsSearch();
    else void loadCatalog();
  }

  function handleAdminConfigChanged(newTheme?: number, newLocale?: string, newBooksPerPage?: number) {
    if (typeof newTheme === 'number') {
      try { localStorage.removeItem('cw_dark'); } catch {}
      applyThemeMode(themeModeFromNumber(newTheme), false);
      if (info) info = { ...info, theme: newTheme };
    }
    if (typeof newBooksPerPage === 'number' && newBooksPerPage >= 1) {
      perPageOverride = null;
      perPageMode = 'rows';
      if (info) info = { ...info, books_per_page: newBooksPerPage };
      page = 1;
      saveCatalogPrefs();
    }
    // Refresh metadata quietly without unmounting AdminPanel
    filterOptionsLoaded = false;
    const prevPersonal = personalLibrariesEnabled;
    api.bootstrap().then(async (b) => {
      info = b.info;
      user = b.user;
      shelves = b.shelves;
      stats = b.stats;
      const nextPersonal = !!b.personal_libraries_enabled;
      personalLibrariesEnabled = nextPersonal;
      libraries = b.libraries ?? [];
      libraryOffers = b.library_offers ?? 0;
      childUploadsPending = b.child_uploads_pending ?? 0;
      const activeStillValid = activeLibraryId === 'all' || libraries.some((l) => String(l.id) === activeLibraryId);
      if ((!prevPersonal && nextPersonal && b.default_library) || !activeStillValid) {
        activeLibraryId = b.default_library ? String(b.default_library) : 'all';
        searchScope = 'all';
        page = 1;
      }
      document.title = b.info.title || 'ShelfRS';
      const targetLocale = newLocale || b.user?.locale || b.info.default_locale;
      if (targetLocale && targetLocale !== i18nState.locale) {
        await loadLocale(targetLocale);
      }
    }).catch(() => {});
  }

  function adminTabPath(t: AdminTab): string {
    switch (t) {
      case 'logs': return '/admin/logfile';
      case 'server': return '/admin/config';
      case 'mail': return '/admin/mailsettings';
      case 'schedule': return '/admin/scheduledtasks';
      case 'db': return '/admin/dbconfig';
      case 'users': return '/admin/usertable';
      case 'libraries': return '/admin/libraries';
      case 'taxonomy': return '/admin/taxonomy';
      case 'duplicates': return '/admin/duplicates';
      case 'metadata': return '/admin/metadata';
      case 'reader': return '/admin/reader';
      case 'perf': return '/admin/perf';
      case 'stats': return '/admin/stats';
      case 'tasks': return '/tasks';
      default: return '/admin/view';
    }
  }

  function pushUrl(path: string) {
    if (window.location.pathname + window.location.search !== path) {
      window.history.pushState({}, '', path);
    }
  }

  function pageUrl(basePath: string, p: number): string {
    return p > 1 ? `${basePath}?page=${p}` : basePath;
  }

  async function goToPage(nextPage: number) {
    const clamped = Math.max(1, Math.min(pages, Math.floor(nextPage)));
    if (clamped === page) return;
    page = clamped;
    const base = sectionPath(section, section === 'facets' ? facetKind : undefined, section === 'shelf' ? activeShelf : null);
    pushUrl(pageUrl(base, clamped));
    await loadCatalog();
    scrollToTop();
  }

  function submitJumpPage(e: SubmitEvent) {
    e.preventDefault();
    const n = Number(jumpPageInput);
    if (!Number.isFinite(n) || n < 1) return;
    jumpPageInput = '';
    void goToPage(n);
  }

  async function applyRouteFromLocation() {
    const raw = window.location.pathname;
    const p = raw.length > 1 ? raw.replace(/\/+$/, '') : raw;
    const prevSection = section;
    const qpRaw = Number(new URLSearchParams(window.location.search).get('page'));
    const queryPage = Number.isFinite(qpRaw) && qpRaw >= 1 ? Math.floor(qpRaw) : 1;

    const finishCatalogRoute = async (nextSec: Section) => {
      section = nextSec;
      page = queryPage;
      if (prevSection === 'book' && returnFacet && nextSec === returnSection) {
        activeFacet = returnFacet;
      }
      await loadCatalog();
      if (prevSection === 'book' && nextSec === returnSection && page === returnPage) {
        const y = returnScrollY;
        void tick().then(() => {
          requestAnimationFrame(() => window.scrollTo({ top: y, behavior: 'auto' }));
        });
      } else {
        scrollToTop();
      }
    };

    if (p === '/remote/login') {
      if (!user) {
        await openRemoteLogin();
      }
      return;
    }
    if (!user) return;

    if (p === '/admin' || p === '/admin/view') {
      adminTab = 'overview';
      section = 'admin';
      return;
    }
    if (p === '/admin/logfile') { adminTab = 'logs'; section = 'admin'; return; }
    if (p === '/admin/config' || p === '/admin/viewconfig') { adminTab = 'server'; section = 'admin'; return; }
    if (p === '/admin/mailsettings') { adminTab = 'mail'; section = 'admin'; return; }
    if (p === '/admin/scheduledtasks') { adminTab = 'schedule'; section = 'admin'; return; }
    if (p === '/admin/dbconfig') { adminTab = 'db'; section = 'admin'; return; }
    if (p === '/admin/usertable' || p.startsWith('/admin/user/')) { adminTab = 'users'; section = 'admin'; return; }
    if (p === '/admin/libraries') { adminTab = 'libraries'; section = 'admin'; return; }
    if (p === '/admin/taxonomy') { adminTab = 'taxonomy'; section = 'admin'; return; }
    if (p === '/admin/duplicates') { adminTab = 'duplicates'; section = 'admin'; return; }
    if (p === '/admin/metadata') { adminTab = 'metadata'; section = 'admin'; return; }
    if (p === '/admin/reader') { adminTab = 'reader'; section = 'admin'; return; }
    if (p === '/admin/perf') { adminTab = 'perf'; section = 'admin'; return; }
    if (p === '/admin/stats') { adminTab = 'stats'; section = 'admin'; return; }
    if (p === '/tasks') { adminTab = 'tasks'; section = 'admin'; return; }
    if (p === '/me') { section = 'profile'; return; }
    if (p === '/stats') {
      if (isAdmin) { adminTab = 'stats'; section = 'admin'; }
      else { profileTab = 'reading'; section = 'profile'; }
      return;
    }
    if (p === '/hot') { await finishCatalogRoute('hot'); return; }
    if (p === '/rated') { await finishCatalogRoute('rated'); return; }
    if (p === '/discover') { await finishCatalogRoute('discover'); return; }
    if (p === '/readbooks') { await finishCatalogRoute('read'); return; }
    if (p === '/unreadbooks') { await finishCatalogRoute('unread'); return; }
    if (p === '/archived') { await finishCatalogRoute('archived'); return; }
    if (p === '/downloadlist') { await finishCatalogRoute('downloads'); return; }
    if (p === '/table') { viewMode = 'table'; await finishCatalogRoute('books'); return; }

    const facetRoutes: Record<string, string> = {
      '/author': 'authors',
      '/publisher': 'publishers',
      '/category': 'tags',
      '/series': 'series',
      '/ratings': 'ratings',
      '/formats': 'formats',
      '/language': 'languages',
    };
    if (facetRoutes[p]) {
      facetKind = facetRoutes[p];
      section = 'facets';
      facetFilter = '';
      try { facets = await api.facets(facetKind); } catch {}
      return;
    }

    const shelfMatch = p.match(/^\/(?:simple)?shelf\/(\d+)/);
    if (shelfMatch) {
      const sid = Number(shelfMatch[1]);
      const found = shelves.find((s) => s.id === sid);
      if (found) {
        activeShelf = found;
        await finishCatalogRoute('shelf');
        return;
      }
    }

    const readMatch = p.match(/^\/read\/(\d+)\/([a-zA-Z0-9_-]+)/);
    if (readMatch) {
      const bid = Number(readMatch[1]);
      const fmt = readMatch[2].toLowerCase();
      section = 'books';
      activeReader = { bookId: bid, format: fmt, title: '' };
      api.getBook(bid).then((bk) => {
        if (activeReader && activeReader.bookId === bid) {
          activeReader = { bookId: bid, format: fmt, title: bk.title };
        }
      }).catch(() => {});
      return;
    }
    activeReader = null;

    const bookMatch = p.match(/^\/(?:admin\/)?book\/(\d+)/);
    if (bookMatch) {
      const bid = Number(bookMatch[1]);
      try {
        activeBook = await api.getBook(bid);
        returnSection = prevSection !== 'book' && prevSection !== 'profile' && prevSection !== 'admin' ? prevSection : returnSection || 'books';
        section = 'book';
        scrollToTop();
      } catch {
        notify('error', 'Book not found');
        await finishCatalogRoute('books');
      }
      return;
    }

    await finishCatalogRoute('books');
  }

  async function openRemoteLogin() {
    remoteLoginOpen = true;
    remoteLoginInfo = null;
    try {
      remoteLoginInfo = await api.createRemoteLoginToken();
    } catch (e) {
      loginErr = e instanceof Error ? e.message : 'Remote login unavailable';
      remoteLoginOpen = false;
    }
  }

  async function switchUiLocale(code: string) {
    try { localStorage.setItem('shelfrs_locale', code); } catch {}
    await loadLocale(code);
    if (user && isLoggedIn && user.locale !== code) {
      try {
        const res = await api.updateProfile({
          email: user.email || '',
          kindle_mail: user.kindle_mail || '',
          locale: code,
          default_language: user.default_language || '',
        });
        user = res.user;
      } catch {
        // Keep instant client-side switch even if profile save fails
      }
    }
  }

  async function boot() {
    loading = true;
    try {
      const b = await api.bootstrap();
      info = b.info;
      user = b.user;
      shelves = b.shelves;
      stats = b.stats;
      readIds = new Set(b.read_ids);
      archivedIds = new Set(b.archived_ids);
      libraries = b.libraries ?? [];
      personalLibrariesEnabled = !!b.personal_libraries_enabled;
      libraryOffers = b.library_offers ?? 0;
      childUploadsPending = b.child_uploads_pending ?? 0;
      try { localStorage.removeItem('cw_library_id'); } catch {}
      // Always default to the user's own library when personal libraries are enabled
      activeLibraryId = b.default_library ? String(b.default_library) : 'all';
      searchScope = 'all';
      document.title = b.info.title || 'ShelfRS';
      const savedEink = (() => { try { return localStorage.getItem('shelfrs_eink') === '1'; } catch { return false; } })();
      const savedDark = (() => { try { return localStorage.getItem('cw_dark'); } catch { return null; } })();
      if (savedEink) {
        themeMode = savedDark === 'system' ? 'system' : savedDark === '1' ? 'dark' : savedDark === '0' ? 'light' : themeModeFromNumber(b.info.theme);
        applyEink(true, false);
      } else {
        const mode: 'light' | 'dark' | 'system' =
          savedDark === 'system'
            ? 'system'
            : savedDark === '1'
              ? 'dark'
              : savedDark === '0'
                ? 'light'
                : themeModeFromNumber(b.info.theme);
        applyThemeMode(mode, false);
      }
      const savedLocale = (() => { try { return localStorage.getItem('shelfrs_locale'); } catch { return null; } })();
      await loadLocale((b.user && !hasRole(b.user, ROLE.ANONYMOUS) ? b.user.locale : null) || savedLocale || b.info.default_locale);
      await applyRouteFromLocation();
    } catch (e) {
      notify('error', e instanceof Error ? e.message : 'Failed connecting to server');
    } finally {
      loading = false;
    }
  }

  onMount(() => {
    if ('scrollRestoration' in window.history) {
      window.history.scrollRestoration = 'manual';
    }
    loadCatalogPrefs();
    const sp = new URLSearchParams(window.location.search);
    if (sp.get('local') === '1') forceLocalLogin = true;
    const errParam = sp.get('error');
    if (errParam) {
      const errMap: Record<string, string> = {
        oauth: 'SSO / OAuth2 login failed. Please check provider configuration or try again.',
        oauth_state: 'SSO login session expired or invalid. Please try again.',
        oauth_disabled: 'Custom OAuth2 / OIDC login is not enabled.',
        oauth_config: 'Custom OAuth2 / OIDC provider is not fully configured.',
        oauth_group: 'Your SSO account does not belong to the required access group.',
        oauth_unlinked: 'No ShelfRS account matches this SSO identity and auto-create is disabled.',
      };
      loginErr = errMap[errParam] || `Login error: ${errParam}`;
      window.history.replaceState({}, '', window.location.pathname);
    }
    const oauthParam = sp.get('oauth');
    if (oauthParam === 'linked') {
      notify('success', 'SSO account linked successfully');
      window.history.replaceState({}, '', window.location.pathname);
    } else if (oauthParam === 'conflict') {
      notify('error', 'This SSO identity is already linked to a different user');
      window.history.replaceState({}, '', window.location.pathname);
    }
    void boot();
    const onPop = () => { void applyRouteFromLocation(); };
    const onGlobalKey = (e: KeyboardEvent) => {
      if (e.key !== '/' || e.ctrlKey || e.metaKey || e.altKey) return;
      const t = e.target as HTMLElement | null;
      if (t && (t.tagName === 'INPUT' || t.tagName === 'TEXTAREA' || t.tagName === 'SELECT' || t.isContentEditable)) return;
      if (activeReader || activeBook || showUpload || showShelfModal || showProfile) return;
      e.preventDefault();
      searchInputEl?.focus();
      searchInputEl?.select();
    };
    const mql = window.matchMedia?.('(prefers-color-scheme: dark)');
    const onSchemeChange = () => {
      if (themeMode === 'system' && !einkMode) {
        applyDark(systemPrefersDark(), false);
      }
    };
    const onDocClick = (e: MouseEvent) => {
      if (libraryMenuOpen && libSwitcherEl && !libSwitcherEl.contains(e.target as Node)) {
        libraryMenuOpen = false;
      }
    };
    const onEsc = (e: KeyboardEvent) => {
      if (e.key === 'Escape' && libraryMenuOpen) libraryMenuOpen = false;
    };
    mql?.addEventListener?.('change', onSchemeChange);
    window.addEventListener('popstate', onPop);
    window.addEventListener('keydown', onGlobalKey);
    window.addEventListener('keydown', onEsc);
    document.addEventListener('click', onDocClick);
    return () => {
      mql?.removeEventListener?.('change', onSchemeChange);
      window.removeEventListener('popstate', onPop);
      window.removeEventListener('keydown', onGlobalKey);
      window.removeEventListener('keydown', onEsc);
      document.removeEventListener('click', onDocClick);
    };
  });

  async function loadCatalog() {
    if (!user || section === 'facets' || section === 'admin' || section === 'profile' || section === 'book' || section === 'about') return;
    const qTrim = search.trim();
    const params: Record<string, string | number | undefined> = { page, per_page: perPage, sort, q: qTrim || undefined };
    const scopedLibId = qTrim && libraries.length > 0 ? effectiveSearchLibraryId : activeLibraryId;
    if (scopedLibId && scopedLibId !== 'all') params.library_id = scopedLibId;
    if (filters.authorIds.length > 0) params.author_ids = filters.authorIds.join(',');
    if (filters.tagIds.length > 0) params.tag_ids = filters.tagIds.join(',');
    if (filters.seriesIds.length > 0) params.series_ids = filters.seriesIds.join(',');
    if (filters.publisherIds.length > 0) params.publisher_ids = filters.publisherIds.join(',');
    if (filters.recentDays > 0) params.recent_days = filters.recentDays;
    if (filters.addedFrom) params.added_since = filters.addedFrom;
    if (filters.addedTo) params.added_until = filters.addedTo;
    if (filters.modifiedFrom) params.modified_since = filters.modifiedFrom;
    if (filters.modifiedTo) params.modified_until = filters.modifiedTo;
    if (filters.publishedFrom) params.pubdate_since = filters.publishedFrom;
    if (filters.publishedTo) params.pubdate_until = filters.publishedTo;
    if (filters.rating === 'unrated') params.unrated = 'true';
    else if (filters.rating) params.min_rating = Number(filters.rating);
    const triBool = (name: string, value: TriFilter) => {
      if (value === 'yes') params[name] = 'true';
      else if (value === 'no') params[name] = 'false';
    };
    triBool('has_cover', filters.cover);
    triBool('has_description', filters.description);
    triBool('has_isbn', filters.isbn);
    triBool('has_tags', filters.tags);
    triBool('has_series', filters.series);
    if (filters.languageIds.length > 0) {
      params.language_ids = filters.languageIds.join(',');
    } else {
      triBool('has_language', filters.languageState);
    }
    if (filters.format) params.format = filters.format;
    if (Number(filters.minSizeMb) > 0) params.min_size_mb = Number(filters.minSizeMb);
    if (Number(filters.maxSizeMb) > 0) params.max_size_mb = Number(filters.maxSizeMb);
    if (section === 'hot' || section === 'rated' || section === 'discover' || section === 'read' || section === 'unread' || section === 'archived' || section === 'downloads') {
      params.list = section;
    }
    if (section === 'shelf' && activeShelf) params.shelf_id = activeShelf.id;
    if (activeFacet) {
      const map: Record<string, string> = {
        authors: 'author_id',
        tags: 'tag_id',
        series: 'series_id',
        publishers: 'publisher_id',
        ratings: 'rating_id',
        languages: 'language_id',
        formats: 'format',
      };
      params[map[activeFacet.kind] || 'tag_id'] = activeFacet.id;
    }
    try {
      const res = await api.catalog(params);
      books = res.items;
      readingProgress = res.reading_progress ?? {};
      total = res.total;
      pages = Math.max(1, res.pages);
      selectedIds = new Set();
    } catch (e) {
      notify('error', e instanceof Error ? e.message : 'Failed loading books');
    }
  }

  async function goSection(next: Section, kind?: string, shelf?: Shelf) {
    section = next;
    sidebarOpen = false;
    activeFacet = null;
    activeShelf = shelf ?? null;
    page = 1;
    if (next === 'books') pushUrl('/');
    else if (next === 'hot') pushUrl('/hot');
    else if (next === 'rated') pushUrl('/rated');
    else if (next === 'discover') pushUrl('/discover');
    else if (next === 'read') pushUrl('/readbooks');
    else if (next === 'unread') pushUrl('/unreadbooks');
    else if (next === 'archived') pushUrl('/archived');
    else if (next === 'downloads') pushUrl('/downloadlist');
    else if (next === 'about') {
      if (isAdmin) {
        adminTab = 'stats';
        section = 'admin';
        pushUrl('/admin/stats');
      } else {
        profileTab = 'reading';
        section = 'profile';
        pushUrl('/stats');
      }
      scrollToTop();
      return;
    }
    else if (next === 'admin') pushUrl(adminTabPath(adminTab));
    else if (next === 'profile') pushUrl('/me');
    else if (next === 'shelf' && shelf) pushUrl(`/shelf/${shelf.id}`);
    else if (next === 'facets' && kind) {
      const urlMap: Record<string, string> = {
        authors: '/author', publishers: '/publisher', tags: '/category',
        series: '/series', ratings: '/ratings', formats: '/formats', languages: '/language',
      };
      if (urlMap[kind]) pushUrl(urlMap[kind]);
    }
    if (next === 'facets' && kind) {
      facetKind = kind;
      facetFilter = '';
      scrollToTop();
      try {
        facets = await api.facets(kind);
      } catch (e) {
        notify('error', e instanceof Error ? e.message : 'Failed loading list');
      }
      return;
    }
    if (next !== 'admin' && next !== 'profile' && next !== 'book' && next !== 'about') await loadCatalog();
    scrollToTop();
  }

  async function pickFacet(item: FacetItem) {
    activeFacet = { kind: facetKind, id: item.id, label: item.name };
    section = 'books';
    page = 1;
    await loadCatalog();
    scrollToTop();
  }

  async function runFtsSearch() {
    const q = search.trim();
    if (!q) {
      ftsHits = [];
      return;
    }
    ftsLoading = true;
    try {
      const res = await api.searchFts(q, 30, libraries.length > 0 ? effectiveSearchLibraryId : undefined);
      ftsHits = res.items;
    } catch (e) {
      notify('error', e instanceof Error ? e.message : String(e));
    } finally {
      ftsLoading = false;
    }
  }

  function onSearchInput() {
    if (searchTimer) clearTimeout(searchTimer);
    searchTimer = setTimeout(() => {
      if (section === 'facets' || section === 'admin' || section === 'profile' || section === 'book' || section === 'about') section = 'books';
      if (ftsMode) {
        void runFtsSearch();
      } else {
        page = 1;
        loadCatalog();
      }
    }, 220);
  }

  function sectionPath(next: Section, kind?: string, shelf?: Shelf | null): string {
    if (next === 'hot') return '/hot';
    if (next === 'rated') return '/rated';
    if (next === 'discover') return '/discover';
    if (next === 'read') return '/readbooks';
    if (next === 'unread') return '/unreadbooks';
    if (next === 'archived') return '/archived';
    if (next === 'downloads') return '/downloadlist';
    if (next === 'admin') return adminTabPath(adminTab);
    if (next === 'profile') return '/me';
    if (next === 'shelf' && shelf) return `/shelf/${shelf.id}`;
    if (next === 'facets' && kind) {
      const urlMap: Record<string, string> = {
        authors: '/author', publishers: '/publisher', tags: '/category',
        series: '/series', ratings: '/ratings', formats: '/formats', languages: '/language',
      };
      if (urlMap[kind]) return urlMap[kind];
    }
    return '/';
  }

  function scrollToTop() {
    if (typeof window === 'undefined') return;
    document.documentElement.scrollTop = 0;
    document.body.scrollTop = 0;
    window.scrollTo({ top: 0, behavior: 'auto' });
    void tick().then(() => {
      document.documentElement.scrollTop = 0;
      document.body.scrollTop = 0;
      window.scrollTo({ top: 0, behavior: 'auto' });
      requestAnimationFrame(() => {
        document.documentElement.scrollTop = 0;
        document.body.scrollTop = 0;
        window.scrollTo({ top: 0, behavior: 'auto' });
      });
    });
  }

  async function openBook(b: Book) {
    if (section !== 'book' && section !== 'profile' && section !== 'admin') {
      returnSection = section;
      returnPage = page;
      returnFacet = activeFacet;
      returnScrollY = typeof window !== 'undefined' ? window.scrollY : 0;
    }
    activeBook = b;
    section = 'book';
    pushUrl(`/book/${b.id}`);
    scrollToTop();
    try {
      const full = await api.getBook(b.id);
      if (activeBook?.id === b.id) activeBook = full;
    } catch {}
  }

  async function openBookById(bookId: number) {
    try {
      const full = await api.getBook(bookId);
      if (section !== 'book' && section !== 'profile' && section !== 'admin') {
        returnSection = section;
        returnPage = page;
        returnFacet = activeFacet;
        returnScrollY = typeof window !== 'undefined' ? window.scrollY : 0;
      } else if (section === 'profile' || section === 'admin') {
        returnSection = 'books';
        returnPage = 1;
        returnFacet = null;
        returnScrollY = 0;
      }
      activeBook = full;
      section = 'book';
      pushUrl(`/book/${full.id}`);
      scrollToTop();
    } catch (e) {
      notify('error', e instanceof Error ? e.message : String(e));
    }
  }

  async function applyQuickFacetFilter(patch: {
    authorIds?: string[];
    tagIds?: string[];
    seriesIds?: string[];
    publisherIds?: string[];
    languageCode?: string;
  }) {
    await loadFilterOptions();
    const nextFilters: CatalogFilters = { ...EMPTY_FILTERS };
    if (patch.authorIds?.length) nextFilters.authorIds = [...patch.authorIds];
    if (patch.tagIds?.length) nextFilters.tagIds = [...patch.tagIds];
    if (patch.seriesIds?.length) nextFilters.seriesIds = [...patch.seriesIds];
    if (patch.publisherIds?.length) nextFilters.publisherIds = [...patch.publisherIds];
    if (patch.languageCode) {
      const codeLower = patch.languageCode.trim().toLowerCase();
      let match = filterLanguages.find(
        (l) =>
          (l.code && l.code.trim().toLowerCase() === codeLower) ||
          l.name.trim().toLowerCase() === codeLower
      );
      if (!match) {
        try {
          filterLanguages = await api.facets('languages');
          match = filterLanguages.find(
            (l) =>
              (l.code && l.code.trim().toLowerCase() === codeLower) ||
              l.name.trim().toLowerCase() === codeLower
          );
        } catch {}
      }
      if (match) {
        nextFilters.languageIds = [String(match.id)];
      } else {
        notify('info', tr('Language filter not available for this code'));
        return;
      }
    }
    filters = nextFilters;
    activeFacet = null;
    activeBook = null;
    search = '';
    ftsHits = [];
    section = 'books';
    page = 1;
    showFilters = false;
    saveCatalogPrefs();
    pushUrl('/');
    window.scrollTo({ top: 0, behavior: 'smooth' });
    await loadCatalog();
  }

  function closeBookView() {
    activeBook = null;
    const target = returnSection === 'book' ? 'books' : returnSection;
    const savedScroll = returnScrollY;
    section = target;
    sidebarOpen = false;
    activeFacet = returnFacet;
    page = Math.max(1, returnPage);
    const base = sectionPath(target, target === 'facets' ? facetKind : undefined, target === 'shelf' ? activeShelf : null);
    pushUrl(pageUrl(base, page));
    if (target === 'facets' && facetKind && facets.length === 0) {
      api.facets(facetKind).then((f) => (facets = f)).catch(() => {});
    } else if (target !== 'facets' && target !== 'admin' && target !== 'profile') {
      void loadCatalog().then(() => {
        void tick().then(() => {
          requestAnimationFrame(() => window.scrollTo({ top: savedScroll, behavior: 'auto' }));
        });
      });
    }
  }

  async function refreshAfterChange() {
    const b = await api.bootstrap();
    shelves = b.shelves;
    stats = b.stats;
    libraries = b.libraries ?? [];
    personalLibrariesEnabled = !!b.personal_libraries_enabled;
    libraryOffers = b.library_offers ?? 0;
    childUploadsPending = b.child_uploads_pending ?? 0;
    if (activeLibraryId !== 'all' && !libraries.some((l) => String(l.id) === activeLibraryId)) {
      activeLibraryId = b.default_library ? String(b.default_library) : 'all';
      searchScope = 'all';
    }
    readIds = new Set(b.read_ids);
    archivedIds = new Set(b.archived_ids);
    if (activeBook) {
      try { activeBook = await api.getBook(activeBook.id); } catch { activeBook = null; }
    }
    await loadCatalog();
  }

  async function doLogin(e: SubmitEvent) {
    e.preventDefault();
    loginErr = '';
    try {
      await api.login(loginUser, loginPass);
      loginPass = '';
      await boot();
    } catch (err) {
      loginErr = err instanceof Error ? err.message : 'Invalid credentials';
    }
  }

  async function doLogout() {
    await api.logout();
    user = null;
    books = [];
    section = 'books';
    await boot();
  }

  async function submitShelf() {
    if (!newShelfName.trim()) return;
    try {
      const s = await api.createShelf(newShelfName.trim(), newShelfPublic);
      shelves = [...shelves, s];
      newShelfName = '';
      newShelfPublic = false;
      showShelfModal = false;
      notify('success', `Shelf "${s.name}" created`);
      goSection('shelf', undefined, s);
    } catch (e) {
      notify('error', e instanceof Error ? e.message : 'Failed creating shelf');
    }
  }

  async function removeShelf(s: Shelf) {
    if (!confirm(`Delete shelf "${s.name}"?`)) return;
    try {
      await api.deleteShelf(s.id);
      shelves = shelves.filter((x) => x.id !== s.id);
      notify('success', `Shelf "${s.name}" deleted`);
      goSection('books');
    } catch (e) {
      notify('error', e instanceof Error ? e.message : 'Delete failed');
    }
  }

  function openProfile() {
    if (!user) return;
    void goSection('profile');
  }

  async function saveKosync() {
    if (!kosyncPassword.trim()) return;
    try {
      await api.kosyncSetup(kosyncPassword.trim());
      kosyncPassword = '';
      kosyncInfo = await api.kosyncMe();
      notify('success', 'KOReader Sync enabled! Use the same password in KOReader.');
    } catch (e) {
      notify('error', e instanceof Error ? e.message : 'KOReader setup failed');
    }
  }

  async function removeKosync() {
    if (!confirm('Remove KOReader Sync account & progress?')) return;
    try {
      await api.kosyncDelete();
      kosyncInfo = await api.kosyncMe();
      notify('info', 'KOReader Sync account removed');
    } catch (e) {
      notify('error', e instanceof Error ? e.message : 'Failed');
    }
  }

  async function saveProfile() {
    try {
      const res = await api.updateProfile(profileForm);
      if (res.user) {
        user = res.user;
        await loadLocale(res.user.locale);
      }
      showProfile = false;
      notify('success', 'Profile updated');
    } catch (e) {
      notify('error', e instanceof Error ? e.message : 'Update failed');
    }
  }

  function toggleSelect(id: number) {
    const next = new Set(selectedIds);
    if (next.has(id)) next.delete(id);
    else next.add(id);
    selectedIds = next;
  }

  async function runBulk(action: string, extra?: { value?: string; shelf_id?: number }) {
    const ids = Array.from(selectedIds);
    if (!ids.length) return;
    if (action === 'delete' && !confirm(`Delete ${ids.length} selected book(s) permanently?`)) return;
    try {
      const res = await api.bulkBooks({ action, book_ids: ids, ...extra });
      notify('success', `Updated ${res.affected} book(s)`);
      bulkTag = '';
      await refreshAfterChange();
    } catch (e) {
      notify('error', e instanceof Error ? e.message : 'Bulk action failed');
    }
  }

  const headingTitle = $derived.by(() => {
    if (activeFacet) return `${tr(activeFacet.kind.charAt(0).toUpperCase() + activeFacet.kind.slice(1))}: ${activeFacet.label}`;
    if (section === 'shelf' && activeShelf) return activeShelf.name;
    const map: Record<string, string> = {
      books: 'Books',
      hot: 'Hot Books',
      rated: 'Best Rated',
      discover: 'Discover',
      read: 'Read Books',
      unread: 'Unread Books',
      archived: 'Archived Books',
      downloads: 'Downloaded Books',
      about: 'About & Stats',
    };
    return tr(map[section] || 'Books');
  });
</script>

{#snippet brandMark(sizeClass: string)}
  <svg viewBox="0 0 64 64" class={sizeClass} aria-hidden="true">
    <rect width="64" height="64" rx="14" fill="currentColor" class="text-[#7c2d12] dark:text-[#b45309]" />
    <rect x="4" y="4" width="56" height="56" rx="11" fill="none" stroke="#f5e6d3" stroke-opacity="0.32" stroke-width="1.5" />
    <rect x="13" y="16" width="8" height="29" rx="2" fill="#f7efe2" />
    <rect x="23" y="12" width="9" height="33" rx="2" fill="#e6c79c" />
    <rect x="34" y="19" width="7" height="26" rx="2" fill="#f7efe2" />
    <g transform="rotate(-11 47 31)">
      <rect x="43" y="17" width="8" height="28" rx="2" fill="#d97706" />
    </g>
    <rect x="10" y="46" width="44" height="4.5" rx="2.25" fill="#f7efe2" />
  </svg>
{/snippet}

{#if loading}
  <div class="min-h-screen flex flex-col items-center justify-center gap-3 sr-bg text-[#6c6255] dark:text-[#a69c8e]">
    {@render brandMark('w-11 h-11')}
    <div class="font-editorial text-lg tracking-wide">{tr('Loading ShelfRS…')}</div>
  </div>
{:else if needLogin}
  <div class="eink-login-bg min-h-screen flex items-center justify-center p-4 bg-gradient-to-br from-[#f3ebe0] via-[#faf7f2] to-[#efe3d1] dark:from-[#12100e] dark:via-[#161412] dark:to-[#211a14]">
    <div class="eink-login-card w-full max-w-md rounded-2xl sr-surface shadow-xl border p-6 sm:p-8 space-y-6">
      <div class="flex items-center justify-between gap-2">
        <div class="flex items-center gap-3">
          {@render brandMark('w-10 h-10 shrink-0 shadow-sm rounded-xl')}
          <div>
            <h1 class="font-editorial text-2xl font-bold leading-none tracking-tight">{info?.title || 'ShelfRS'}</h1>
            <div class="text-xs text-[#6c6255] dark:text-[#a69c8e] mt-1">ShelfRS · Rust Edition v{info?.version}</div>
          </div>
        </div>
        <div class="flex items-center gap-1">
          <LanguageMenu compact onSelect={switchUiLocale} />
          <button
            onclick={() => applyEink(!einkMode, true)}
            class="eink-btn-border px-2 py-1.5 rounded-lg text-[11px] font-semibold border border-[#e5dccd] dark:border-[#312b24] {einkMode ? 'sr-chip-active' : 'hover:bg-[#f4eee4] dark:hover:bg-[#2a241d]'}"
            title={tr('Toggle E-Ink Mode')}
            aria-pressed={einkMode}
          >{tr('E-Ink')}</button>
          <button onclick={cycleThemeMode} class="p-2 rounded-lg hover:bg-[#f4eee4] dark:hover:bg-[#2a241d]" title={themeTooltip()} aria-label={themeTooltip()}>
            <Icons name={themeMode === 'system' ? 'monitor' : darkMode ? 'moon' : 'sun'} class="w-4 h-4" />
          </button>
        </div>
      </div>

      {#if loginErr}
        <div class="rounded-lg bg-rose-50 dark:bg-rose-950/40 border border-rose-200 dark:border-rose-800 px-3 py-2 text-sm text-rose-700 dark:text-rose-300">
          {loginErr}
        </div>
      {/if}

      {#if info?.oidc?.enabled}
        <div class="space-y-3">
          <a
            href="/auth/oidc/login"
            class="sr-accent-btn w-full py-2.5 px-4 rounded-xl font-semibold shadow-sm transition flex items-center justify-center gap-2 text-sm"
          >
            <Icons name="shield" class="w-4 h-4" />
            <span>Sign in with {info.oidc.provider_name || 'OAuth2 / OIDC'}</span>
          </a>
          {#if !info.oidc.hide_password_login || forceLocalLogin}
            <div class="flex items-center gap-3 text-[11px] uppercase tracking-wider text-[#8c8070]">
              <div class="flex-1 h-px bg-[#e5dccd] dark:bg-[#312b24]"></div>
              <span>or</span>
              <div class="flex-1 h-px bg-[#e5dccd] dark:bg-[#312b24]"></div>
            </div>
          {:else}
            <div class="text-center text-xs">
              <button type="button" onclick={() => (forceLocalLogin = true)} class="text-[#6c6255] dark:text-[#a69c8e] hover:underline">
                Use local password
              </button>
            </div>
          {/if}
        </div>
      {/if}

      {#if !info?.oidc?.enabled || !info.oidc.hide_password_login || forceLocalLogin}
        <form onsubmit={doLogin} class="space-y-4">
          <div>
            <label for="lu" class="block text-xs font-medium mb-1 text-[#6c6255] dark:text-[#a69c8e]">{tr('Username')}</label>
            <input id="lu" bind:value={loginUser} required autocapitalize="off" class="w-full px-3.5 py-2.5 rounded-xl border border-[#d3c6b2] dark:border-[#463d33] bg-white/70 dark:bg-transparent focus:outline-none focus:ring-2 focus:ring-[#9a3412] dark:focus:ring-[#d97706]" />
          </div>
          <div>
            <label for="lp" class="block text-xs font-medium mb-1 text-[#6c6255] dark:text-[#a69c8e]">{tr('Password')}</label>
            <input id="lp" type="password" bind:value={loginPass} required class="w-full px-3.5 py-2.5 rounded-xl border border-[#d3c6b2] dark:border-[#463d33] bg-white/70 dark:bg-transparent focus:outline-none focus:ring-2 focus:ring-[#9a3412] dark:focus:ring-[#d97706]" />
          </div>
          <button type="submit" class="w-full py-2.5 rounded-xl font-semibold shadow-sm transition {info?.oidc?.enabled ? 'border border-[#d3c6b2] dark:border-[#463d33] hover:bg-[#f4eee4] dark:hover:bg-[#2a241d]' : 'sr-accent-btn'}">
            {tr('Sign In')}
          </button>
        </form>
      {/if}

      {#if info?.remote_login}
        <div class="text-center text-xs">
          <button type="button" onclick={openRemoteLogin} class="text-[#9a3412] dark:text-[#fbbf24] hover:underline">{tr('Log in with Magic Link')}</button>
        </div>
        {#if remoteLoginOpen && remoteLoginInfo}
          <div class="rounded-xl border border-[#d3c6b2] dark:border-[#463d33] bg-[#f5e6d8]/60 dark:bg-[#312316]/50 p-3 text-xs space-y-1.5">
            <div class="font-medium text-[#7c2d12] dark:text-[#fbbf24]">{tr('Open this link on a signed-in device:')}</div>
            <div class="font-mono break-all select-all">{remoteLoginInfo.verify_url}</div>
            <div class="text-[#6c6255] dark:text-[#a69c8e]">Token: <code class="font-mono">{remoteLoginInfo.token}</code></div>
          </div>
        {/if}
      {/if}
    </div>
  </div>
{:else}
  <div class="min-h-screen flex flex-col sr-bg">
    <!-- Top Navbar -->
    <header class="sticky top-0 z-30 h-14 border-b sr-chrome backdrop-blur-md">
      <div class="h-full safe-px sm:px-4 flex items-center gap-2 sm:gap-3">
        <button
          onclick={() => (sidebarOpen = !sidebarOpen)}
          class="lg:hidden p-2 rounded-lg hover:bg-[#e5dccd]/60 dark:hover:bg-[#312b24] shrink-0"
          aria-label="Menu"
        >
          <Icons name="menu" class="w-5 h-5" />
        </button>

        <button onclick={() => goSection('books')} class="flex items-center gap-2 shrink-0">
          {@render brandMark('w-8 h-8 rounded-lg shadow-xs shrink-0')}
          <span class="hidden sm:inline font-editorial font-bold text-lg tracking-tight truncate max-w-[180px]">{info?.title || 'ShelfRS'}</span>
        </button>

        <div class="flex-1 max-w-md mx-auto relative flex items-center gap-1 min-w-0">
          <div class="relative flex-1 min-w-0">
            <Icons name="search" class="w-4 h-4 text-[#6c6255] dark:text-[#a69c8e] absolute left-3 top-1/2 -translate-y-1/2 pointer-events-none" />
            <input
              bind:this={searchInputEl}
              type="search"
              bind:value={search}
              oninput={onSearchInput}
              onkeydown={(e) => { if (e.key === 'Escape') { (e.currentTarget as HTMLInputElement).blur(); } }}
              placeholder={ftsMode ? tr('Search inside book text (FTS5)…') : tr('Search books, authors, tags…')}
              class="w-full pl-9 pr-3 sm:pr-9 py-1.5 text-sm rounded-xl bg-white/80 dark:bg-[#1f1c19] border border-[#e5dccd] dark:border-[#312b24] focus:border-[#9a3412] dark:focus:border-[#d97706] focus:bg-white dark:focus:bg-[#1f1c19] focus:outline-none transition"
            />
            <kbd class="hidden sm:inline-flex items-center justify-center px-1.5 py-0.5 text-[10px] font-mono rounded bg-[#f4eee4] dark:bg-[#312b24] text-[#6c6255] dark:text-[#a69c8e] border border-[#d3c6b2] dark:border-[#463d33] absolute right-2 top-1/2 -translate-y-1/2 pointer-events-none">/</kbd>
          </div>
          <button
            type="button"
            onclick={() => {
              ftsMode = !ftsMode;
              if (ftsMode && search.trim()) void runFtsSearch();
              else if (!ftsMode) { ftsHits = []; void loadCatalog(); }
            }}
            class="px-2 py-1.5 text-[11px] font-semibold rounded-xl border shrink-0 transition {ftsMode ? 'sr-chip-active' : 'border-[#d3c6b2] dark:border-[#463d33] text-[#6c6255] dark:text-[#a69c8e] hover:border-[#9a3412] hover:text-[#9a3412] dark:hover:text-[#fbbf24]'}"
            title={tr('Toggle Full-Text Search inside book contents')}
          >FTS</button>
        </div>

        <div class="flex items-center gap-1 sm:gap-1.5 shrink-0">
          {#if isLoggedIn && (libraryOffers + childUploadsPending > 0 || user?.is_child)}
            <button
              onclick={() => (showLibraryReview = true)}
              class="inline-flex items-center gap-1 px-2.5 py-1.5 text-xs font-semibold rounded-xl {libraryOffers + childUploadsPending > 0 ? 'bg-amber-100 dark:bg-amber-900/40 text-amber-800 dark:text-amber-300 border border-amber-300 dark:border-amber-700' : 'border border-[#d3c6b2] dark:border-[#463d33] hover:bg-[#e5dccd]/50 dark:hover:bg-[#312b24]'}"
              title={user?.is_child ? tr('My Uploads') : tr('Library Review')}
            >
              <span>{user?.is_child ? tr('Uploads') : tr('Review')}</span>
              {#if libraryOffers + childUploadsPending > 0}
                <span class="px-1.5 rounded-full bg-amber-600 text-white text-[10px]">{libraryOffers + childUploadsPending}</span>
              {/if}
            </button>
          {/if}

          {#if canUpload}
            <button
              onclick={() => (showUpload = true)}
              class="sr-accent-btn inline-flex items-center gap-1.5 px-2.5 sm:px-3 py-1.5 text-sm font-medium rounded-xl"
              title={tr('Upload Books')}
            >
              <Icons name="upload" class="w-4 h-4" />
              <span class="hidden md:inline">{tr('Upload')}</span>
            </button>
          {/if}

          <LanguageMenu onSelect={switchUiLocale} />

          <button
            onclick={() => applyEink(!einkMode, true)}
            class="hidden sm:inline-flex items-center justify-center p-2 rounded-xl border transition {einkMode ? 'sr-chip-active border-transparent' : 'border-transparent text-[#554c41] dark:text-[#b9ae9e] hover:bg-[#e5dccd]/60 dark:hover:bg-[#312b24]'}"
            title={tr('Toggle E-Ink Mode')}
            aria-label={tr('Toggle E-Ink Mode')}
            aria-pressed={einkMode}
          >
            <Icons name="eink" class="w-4 h-4" />
          </button>

          <button onclick={cycleThemeMode} class="inline-flex items-center gap-1 px-2 py-1.5 rounded-xl hover:bg-[#e5dccd]/60 dark:hover:bg-[#312b24] text-xs" title={themeTooltip()} aria-label={themeTooltip()}>
            <Icons name={themeMode === 'system' ? 'monitor' : darkMode ? 'moon' : 'sun'} class="w-4 h-4" />
            <span class="hidden xl:inline sr-muted">{themeMode === 'system' ? 'Auto' : darkMode ? tr('Dark') : tr('Light')}</span>
          </button>

          {#if isAdmin}
            <button
              onclick={() => goSection('admin')}
              class="inline-flex items-center gap-1.5 px-2 sm:px-2.5 py-1.5 text-sm rounded-xl hover:bg-[#e5dccd]/60 dark:hover:bg-[#312b24] {section === 'admin' ? 'sr-nav-active' : ''}"
              title={tr('Administration')}
            >
              <Icons name="shield" class="w-4 h-4" />
              <span class="hidden md:inline">{tr('Admin')}</span>
            </button>
          {/if}

          {#if isLoggedIn}
            <button
              onclick={openProfile}
              class="inline-flex items-center gap-1.5 px-2 sm:px-2.5 py-1.5 text-sm rounded-xl hover:bg-[#e5dccd]/60 dark:hover:bg-[#312b24] {section === 'profile' ? 'sr-nav-active' : ''}"
              title="{tr('Profile')} ({user?.name})"
            >
              <Icons name="user" class="w-4 h-4" />
              <span class="hidden xl:inline">{user?.name?.toLowerCase() === 'admin' ? tr('Profile') : user?.name}</span>
            </button>
            <button onclick={doLogout} class="hidden sm:inline-flex p-2 rounded-xl hover:bg-rose-50 dark:hover:bg-rose-950/40 hover:text-rose-600" title={tr('Logout')}>
              <Icons name="logout" class="w-4 h-4" />
            </button>
          {:else}
            <button onclick={() => (user = null)} class="sr-accent-btn px-3 py-1.5 text-sm rounded-xl">{tr('Login')}</button>
          {/if}
        </div>
      </div>
    </header>

    <div class="flex-1 flex relative">
      <!-- Sidebar Overlay (mobile) -->
      {#if sidebarOpen}
        <button class="lg:hidden fixed inset-0 z-30 bg-black/40" onclick={() => (sidebarOpen = false)} aria-label="Close sidebar"></button>
      {/if}

      <!-- Sidebar -->
      <aside class="fixed lg:sticky top-14 z-40 h-[calc(100vh-3.5rem)] w-64 sm:w-60 shrink-0 overflow-y-auto border-e sr-sidebar p-3 space-y-5 transition-transform lg:translate-x-0 {sidebarOpen ? 'translate-x-0' : 'max-lg:ltr:-translate-x-full max-lg:rtl:translate-x-full'}">
        {#if libraries.length > 0 && isLoggedIn}
          <div bind:this={libSwitcherEl} class="relative pb-3.5 border-b border-[#e5dccd] dark:border-[#312b24]">
            <div class="px-1.5 pb-1.5 text-[10px] font-semibold uppercase tracking-wider text-[#6c6255] dark:text-[#a69c8e]">
              {tr('Switch Library')}
            </div>

            <button
              type="button"
              onclick={() => (libraryMenuOpen = !libraryMenuOpen)}
              aria-haspopup="listbox"
              aria-expanded={libraryMenuOpen}
              class="w-full flex items-center gap-2.5 px-2.5 py-2 rounded-xl border transition text-left shadow-2xs {libraryMenuOpen
                ? 'border-[#9a3412] dark:border-[#d97706] bg-[#fffdf9] dark:bg-[#24201c] ring-2 ring-[#9a3412]/15 dark:ring-[#d97706]/20'
                : 'border-[#d3c6b2] dark:border-[#463d33] bg-[#fffdf9] dark:bg-[#1f1c19] hover:border-[#9a3412]/70 dark:hover:border-[#d97706]/70'}"
            >
              <span class="w-8 h-8 rounded-lg shrink-0 flex items-center justify-center bg-[#f5e6d8] text-[#9a3412] dark:bg-[#3a2618] dark:text-[#fbbf24]">
                {#if activeLibraryInfo?.icon}
                  <span class="text-sm leading-none">{activeLibraryInfo.icon}</span>
                {:else}
                  <Icons name={libraryIconName(activeLibraryInfo)} class="w-4 h-4" />
                {/if}
              </span>
              <span class="min-w-0 flex-1">
                <span class="flex items-center gap-1 text-[13px] font-semibold text-[#1f1c18] dark:text-[#ede7dc] leading-tight">
                  <span class="truncate">{activeLibraryInfo ? (activeLibraryInfo.kind === 'own' ? tr('My Library') : activeLibraryInfo.name) : allScopeLabel}</span>
                  {#if activeLibraryInfo?.is_private}
                    <Icons name="lock" class="w-3 h-3 shrink-0 text-[#9a3412] dark:text-[#fbbf24]" />
                  {/if}
                </span>
                <span class="block text-[11px] text-[#6c6255] dark:text-[#a69c8e] truncate leading-tight mt-0.5">
                  {librarySubtitle(activeLibraryInfo)}
                </span>
              </span>
              <Icons
                name="chevron-down"
                class="w-4 h-4 shrink-0 text-[#6c6255] dark:text-[#a69c8e] transition-transform duration-150 {libraryMenuOpen ? 'rotate-180 text-[#9a3412] dark:text-[#fbbf24]' : ''}"
              />
            </button>

            {#if libraryMenuOpen}
              <div
                role="listbox"
                aria-label={tr('Switch Library')}
                class="absolute left-0 right-0 mt-1.5 z-50 rounded-xl border border-[#d3c6b2] dark:border-[#463d33] bg-[#fffdf9] dark:bg-[#1f1c19] shadow-xl p-1.5 space-y-0.5"
              >
                <button
                  type="button"
                  role="option"
                  aria-selected={activeLibraryId === 'all'}
                  onclick={() => selectLibrary('all')}
                  class="w-full flex items-center gap-2.5 px-2 py-2 rounded-lg text-left transition {activeLibraryId === 'all'
                    ? 'bg-[#f5e6d8] text-[#7c2d12] dark:bg-[#312316] dark:text-[#fbbf24]'
                    : 'hover:bg-[#f4eee4] dark:hover:bg-[#2a241d] text-[#2c261f] dark:text-[#ede7dc]'}"
                >
                  <span class="w-7 h-7 rounded-md shrink-0 flex items-center justify-center {activeLibraryId === 'all' ? 'bg-[#9a3412]/15 text-[#9a3412] dark:bg-[#d97706]/20 dark:text-[#fbbf24]' : 'bg-[#f4eee4] dark:bg-[#2a241d] text-[#6c6255] dark:text-[#a69c8e]'}">
                    <Icons name="globe" class="w-3.5 h-3.5" />
                  </span>
                  <span class="min-w-0 flex-1">
                    <span class="block text-xs font-semibold truncate">{allScopeLabel}</span>
                    <span class="block text-[10px] opacity-75 truncate">{librarySubtitle(null)}</span>
                  </span>
                  {#if activeLibraryId === 'all'}
                    <Icons name="check" class="w-3.5 h-3.5 shrink-0 text-[#9a3412] dark:text-[#fbbf24]" />
                  {/if}
                </button>

                <div class="my-1 px-2 pt-1.5 border-t border-[#e5dccd] dark:border-[#312b24] text-[10px] font-semibold uppercase tracking-wider text-[#6c6255] dark:text-[#a69c8e]">
                  {tr('Libraries')}
                </div>

                {#each libraries as lib (lib.id)}
                  {@const selected = activeLibraryId === String(lib.id)}
                  <button
                    type="button"
                    role="option"
                    aria-selected={selected}
                    onclick={() => selectLibrary(String(lib.id))}
                    class="w-full flex items-center gap-2.5 px-2 py-2 rounded-lg text-left transition {selected
                      ? 'bg-[#f5e6d8] text-[#7c2d12] dark:bg-[#312316] dark:text-[#fbbf24]'
                      : 'hover:bg-[#f4eee4] dark:hover:bg-[#2a241d] text-[#2c261f] dark:text-[#ede7dc]'}"
                  >
                    <span class="w-7 h-7 rounded-md shrink-0 flex items-center justify-center {selected ? 'bg-[#9a3412]/15 text-[#9a3412] dark:bg-[#d97706]/20 dark:text-[#fbbf24]' : 'bg-[#f4eee4] dark:bg-[#2a241d] text-[#6c6255] dark:text-[#a69c8e]'}">
                      {#if lib.icon}
                        <span class="text-xs leading-none">{lib.icon}</span>
                      {:else}
                        <Icons name={libraryIconName(lib)} class="w-3.5 h-3.5" />
                      {/if}
                    </span>
                    <span class="min-w-0 flex-1">
                      <span class="flex items-center gap-1 text-xs font-semibold">
                        <span class="truncate">{lib.kind === 'own' ? tr('My Library') : lib.name}</span>
                        {#if lib.is_private}
                          <Icons name="lock" class="w-3 h-3 shrink-0 opacity-75" />
                        {/if}
                      </span>
                      <span class="block text-[10px] opacity-75 truncate">{librarySubtitle(lib)}</span>
                    </span>
                    {#if selected}
                      <Icons name="check" class="w-3.5 h-3.5 shrink-0 text-[#9a3412] dark:text-[#fbbf24]" />
                    {/if}
                  </button>
                {/each}
              </div>
            {/if}
          </div>
        {/if}

        <div class="space-y-0.5">
          <div class="px-2.5 pb-1 text-[11px] font-semibold uppercase tracking-wider text-[#6c6255] dark:text-[#a69c8e]">{tr('Browse')}</div>
          {#each [
            { id: 'books', icon: 'book', label: 'Books' },
            { id: 'hot', icon: 'flame', label: 'Hot Books' },
            { id: 'rated', icon: 'star', label: 'Best Rated' },
            { id: 'discover', icon: 'shuffle', label: 'Discover' },
          ] as item}
            <button
              onclick={() => goSection(item.id as Section)}
              class="w-full flex items-center gap-2.5 px-2.5 py-2 sm:py-1.5 rounded-lg text-sm transition {section === item.id && !activeFacet
                ? 'sr-nav-active'
                : 'text-[#3a332a] dark:text-[#d8cfc2] hover:bg-[#e5dccd]/60 dark:hover:bg-[#312b24]'}"
            >
              <Icons name={item.icon} class="w-4 h-4 opacity-80" /> {tr(item.label)}
            </button>
          {/each}
        </div>

        {#if isLoggedIn}
          <div class="space-y-0.5">
            <div class="px-2.5 pb-1 text-[11px] font-semibold uppercase tracking-wider text-[#6c6255] dark:text-[#a69c8e]">{tr('My Library')}</div>
            {#each [
              { id: 'read', icon: 'check', label: 'Read Books' },
              { id: 'unread', icon: 'book', label: 'Unread Books' },
              { id: 'archived', icon: 'archive', label: 'Archived' },
              { id: 'downloads', icon: 'download', label: 'Downloaded' },
            ] as item}
              <button
                onclick={() => goSection(item.id as Section)}
                class="w-full flex items-center gap-2.5 px-2.5 py-2 sm:py-1.5 rounded-lg text-sm transition {section === item.id
                  ? 'sr-nav-active'
                  : 'text-[#3a332a] dark:text-[#d8cfc2] hover:bg-[#e5dccd]/60 dark:hover:bg-[#312b24]'}"
              >
                <Icons name={item.icon} class="w-4 h-4 opacity-80" /> {tr(item.label)}
              </button>
            {/each}
          </div>

          <div class="space-y-0.5">
            <div class="px-2.5 pb-1 flex items-center justify-between text-[11px] font-semibold uppercase tracking-wider text-[#6c6255] dark:text-[#a69c8e]">
              <span>{tr('Shelves')}</span>
              <button onclick={() => (showShelfModal = true)} class="text-[#9a3412] dark:text-[#fbbf24] hover:scale-110 transition" title={tr('Create Shelf')}>
                <Icons name="plus" class="w-3.5 h-3.5" />
              </button>
            </div>
            {#each shelves as s}
              <div class="group flex items-center">
                <button
                  onclick={() => goSection('shelf', undefined, s)}
                  class="flex-1 flex items-center gap-2 px-2.5 py-2 sm:py-1.5 rounded-lg text-sm truncate {section === 'shelf' && activeShelf?.id === s.id
                    ? 'sr-nav-active'
                    : 'text-[#3a332a] dark:text-[#d8cfc2] hover:bg-[#e5dccd]/60 dark:hover:bg-[#312b24]'}"
                >
                  <Icons name="bookmark" class="w-3.5 h-3.5 shrink-0 opacity-75" />
                  <span class="truncate">{s.name}</span>
                </button>
                <button
                  onclick={() => removeShelf(s)}
                  class="opacity-0 group-hover:opacity-100 p-1 text-[#6c6255] hover:text-rose-500 transition"
                  title="Delete shelf"
                >
                  <Icons name="trash" class="w-3.5 h-3.5" />
                </button>
              </div>
            {:else}
              <div class="px-2.5 py-1 text-xs text-[#6c6255] dark:text-[#a69c8e]">{tr('No shelves yet')}</div>
            {/each}
          </div>
        {/if}

        <div class="space-y-0.5 pt-2 border-t border-[#e5dccd] dark:border-[#312b24]">
          <a href="/opds/" class="w-full flex items-center gap-2.5 px-2.5 py-2 sm:py-1.5 rounded-lg text-sm text-[#554c41] dark:text-[#b9ae9e] hover:bg-[#e5dccd]/60 dark:hover:bg-[#312b24]">
            <Icons name="rss" class="w-4 h-4 opacity-80" /> {tr('OPDS Feed')}
          </a>
          <a href="/basic" class="w-full flex items-center gap-2.5 px-2.5 py-2 sm:py-1.5 rounded-lg text-sm text-[#554c41] dark:text-[#b9ae9e] hover:bg-[#e5dccd]/60 dark:hover:bg-[#312b24]">
            <Icons name="file" class="w-4 h-4 opacity-80" /> {tr('Simple Theme')}
          </a>
          {#if isLoggedIn}
            <button onclick={doLogout} class="sm:hidden w-full flex items-center gap-2.5 px-2.5 py-2 rounded-lg text-sm text-rose-700 dark:text-rose-400 hover:bg-rose-50 dark:hover:bg-rose-950/30">
              <Icons name="logout" class="w-4 h-4 opacity-80" /> {tr('Logout')}
            </button>
          {/if}
        </div>
      </aside>

      <!-- Main Content -->
      <main class="flex-1 min-w-0 p-4 sm:p-6" style="overflow-anchor: none;">
        {#if section === 'admin' && isAdmin}
          <AdminPanel
            initialTab={adminTab}
            onTabChange={(t) => { adminTab = t; pushUrl(adminTabPath(t)); }}
            onBack={() => goSection('books')}
            onConfigChanged={handleAdminConfigChanged}
            onQuickFilter={(f) => {
              filters = filtersForQuick(f);
              activeFacet = null;
              section = 'books';
              page = 1;
              saveCatalogPrefs();
              void loadCatalog();
            }}
            onOpenFacet={(kind, id, label) => {
              activeFacet = { kind, id, label };
              section = 'books';
              page = 1;
              void loadCatalog();
            }}
            onOpenBook={(bookId) => void openBookById(bookId)}
            {notify}
          />
        {:else if section === 'profile' && user}
          <ProfilePanel
            {user}
            {info}
            {shelves}
            readCount={readIds.size}
            archivedCount={archivedIds.size}
            {ownLibPrivate}
            {hasOwnLib}
            {libraryOffers}
            {childUploadsPending}
            {themeMode}
            {einkMode}
            {defaultPerPage}
            {perPageOverride}
            initialTab={profileTab}
            onBack={() => goSection('books')}
            onUserUpdated={async (u) => {
              user = u;
              await loadLocale(u.locale);
            }}
            onThemeModeChange={(m) => applyThemeMode(m, true)}
            onEinkChange={(val) => applyEink(val, true)}
            onPerPageChange={(val) => {
              if (val === null) {
                perPageMode = 'rows';
                perPageOverride = null;
              } else {
                perPageMode = 'fixed';
                perPageOverride = val;
              }
              page = 1;
              saveCatalogPrefs();
            }}
            onToggleOwnPrivate={async () => {
              try {
                const res = await api.toggleOwnLibraryPrivate(!ownLibPrivate);
                notify('success', res.is_private ? tr('Library set to private') : tr('Library set to shared'));
                await refreshAfterChange();
              } catch (e) {
                notify('error', e instanceof Error ? e.message : String(e));
              }
            }}
            onOpenReview={() => (showLibraryReview = true)}
            onCreateShelf={() => (showShelfModal = true)}
            onOpenShelf={(sh) => goSection('shelf', undefined, sh)}
            onGoSection={(sec) => goSection(sec)}
            onOpenBook={(bookId) => void openBookById(bookId)}
            {notify}
          />
        {:else if section === 'book' && activeBook}
          <BookModal
            book={activeBook}
            {user}
            {shelves}
            isRead={readIds.has(activeBook.id)}
            isArchived={archivedIds.has(activeBook.id)}
            progress={readingProgress[String(activeBook.id)] || 0}
            mailConfigured={!!info?.mail_configured}
            defaultConvertEngine={info?.default_convert_engine || 'auto'}
            {activeLibraryId}
            onClose={closeBookView}
            onChanged={refreshAfterChange}
            onRead={(bk, fmt) => {
              readerReturnToBook = bk;
              activeReader = { bookId: bk.id, format: fmt, title: bk.title };
              pushUrl(`/read/${bk.id}/${fmt}`);
            }}
            onApplyFilter={(patch) => void applyQuickFacetFilter(patch)}
            onOpenBook={(bk) => {
              void openBook(bk);
              window.scrollTo({ top: 0, behavior: 'smooth' });
            }}
            {notify}
          />
        {:else if section === 'facets'}
          <div class="space-y-4">
            <div class="flex flex-wrap items-center justify-between gap-3">
              <h1 class="font-editorial text-2xl font-bold capitalize">{facetKind} <span class="text-sm font-sans font-normal text-[#6c6255] dark:text-[#a69c8e]">({filteredFacets.length})</span></h1>
              <input bind:value={facetFilter} placeholder="Filter {facetKind}…" class="px-3 py-1.5 text-sm rounded-xl border border-[#d3c6b2] dark:border-[#463d33] bg-[#fffdf9] dark:bg-[#1f1c19]" />
            </div>
            <div class="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 xl:grid-cols-4 gap-2">
              {#each filteredFacets as item}
                <button
                  onclick={() => pickFacet(item)}
                  class="flex items-center justify-between px-3.5 py-2.5 rounded-xl sr-surface border hover:border-[#9a3412] dark:hover:border-[#d97706] text-left text-sm transition"
                >
                  <span class="truncate pr-2 font-medium">{item.name}</span>
                  <span class="px-2 py-0.5 text-xs rounded-full bg-[#f4eee4] dark:bg-[#312b24] text-[#6c6255] dark:text-[#a69c8e] shrink-0">{item.count}</span>
                </button>
              {:else}
                <div class="col-span-full py-12 text-center text-[#6c6255] dark:text-[#a69c8e]">{tr('No items found.')}</div>
              {/each}
            </div>
          </div>
        {:else}
          <!-- Book Catalog Toolbar -->
          {#if showSearchScopeBar}
            <div class="mb-4 px-3 py-2 rounded-xl sr-card-alt border border-[#e5dccd] dark:border-[#312b24] flex flex-wrap items-center gap-1.5 text-xs">
              <span class="sr-muted font-medium pr-1 inline-flex items-center gap-1">
                <Icons name="search" class="w-3.5 h-3.5" />
                {tr('Search in')}:
              </span>
              <button
                type="button"
                onclick={() => setSearchScope('all')}
                class="px-2.5 py-1 rounded-lg border font-medium transition {effectiveSearchLibraryId === 'all' ? 'sr-chip-active border-transparent' : 'border-[#d3c6b2] dark:border-[#463d33] bg-[#fffdf9] dark:bg-[#1f1c19] hover:border-[#9a3412] dark:hover:border-[#d97706]'}"
              >
                🌐 {allScopeLabel}
              </button>
              {#if libraries.length <= 5}
                {#each libraries as lib (lib.id)}
                  <button
                    type="button"
                    onclick={() => setSearchScope(String(lib.id))}
                    class="px-2.5 py-1 rounded-lg border font-medium transition {effectiveSearchLibraryId === String(lib.id) ? 'sr-chip-active border-transparent' : 'border-[#d3c6b2] dark:border-[#463d33] bg-[#fffdf9] dark:bg-[#1f1c19] hover:border-[#9a3412] dark:hover:border-[#d97706]'}"
                  >
                    {libraryLabel(lib)}
                  </button>
                {/each}
              {:else}
                {#if activeLibraryInfo}
                  <button
                    type="button"
                    onclick={() => setSearchScope(String(activeLibraryInfo.id))}
                    class="px-2.5 py-1 rounded-lg border font-medium transition {effectiveSearchLibraryId === String(activeLibraryInfo.id) ? 'sr-chip-active border-transparent' : 'border-[#d3c6b2] dark:border-[#463d33] bg-[#fffdf9] dark:bg-[#1f1c19] hover:border-[#9a3412] dark:hover:border-[#d97706]'}"
                  >
                    {libraryLabel(activeLibraryInfo)}
                  </button>
                {/if}
                <select
                  value={effectiveSearchLibraryId}
                  onchange={(e) => setSearchScope((e.currentTarget as HTMLSelectElement).value)}
                  class="px-2 py-1 rounded-lg border border-[#d3c6b2] dark:border-[#463d33] bg-[#fffdf9] dark:bg-[#1f1c19] font-medium cursor-pointer"
                  aria-label={tr('Search in')}
                >
                  <option value="all">🌐 {allScopeLabel}</option>
                  {#each libraries as lib (lib.id)}
                    <option value={String(lib.id)}>{libraryLabel(lib)}</option>
                  {/each}
                </select>
              {/if}
              {#if activeLibraryInfo && effectiveSearchLibraryId !== activeLibraryId}
                <span class="ml-auto hidden sm:inline text-[11px] sr-muted">
                  {tr('Browsing')}: {libraryLabel(activeLibraryInfo)}
                </span>
              {/if}
            </div>
          {/if}
          {#if ftsMode && search.trim()}
            <div class="mb-5 rounded-2xl sr-surface border overflow-hidden shadow-xs">
              <div class="px-4 py-2.5 border-b border-[#e5dccd] dark:border-[#312b24] flex items-center justify-between text-xs">
                <span class="font-semibold text-[#9a3412] dark:text-[#fbbf24]">
                  {ftsLoading ? tr('Searching inside books…') : `${ftsHits.length} ${tr('full-text matches for')} "${search.trim()}"`}
                </span>
                <button type="button" onclick={() => { ftsMode = false; ftsHits = []; }} class="text-[#6c6255] dark:text-[#a69c8e] hover:underline">{tr('Close')}</button>
              </div>
              <div class="divide-y divide-[#e5dccd] dark:divide-[#312b24] max-h-[60vh] overflow-y-auto">
                {#each ftsHits as hit}
                  <button
                    type="button"
                    onclick={() => void openBookById(hit.book_id)}
                    class="w-full text-left px-4 py-3 hover:bg-[#f5e6d8]/50 dark:hover:bg-[#312316]/40 flex items-start gap-3 transition"
                  >
                    <img src="/cover/{hit.book_id}" alt="" class="w-10 h-14 object-cover rounded shrink-0 bg-[#f4eee4] dark:bg-[#312b24]" loading="lazy" />
                    <div class="min-w-0 flex-1 space-y-1">
                      <div class="font-editorial text-sm font-semibold truncate">{hit.title} <span class="font-sans text-xs font-normal text-[#6c6255] dark:text-[#a69c8e]">{hit.authors}</span></div>
                      <div class="text-xs text-[#4a4238] dark:text-[#d1c7b8] leading-relaxed fts-snippet">{@html hit.snippet}</div>
                    </div>
                  </button>
                {:else}
                  {#if !ftsLoading}
                    <div class="p-6 text-center text-xs text-[#6c6255] dark:text-[#a69c8e]">
                      {tr('No matches found inside indexed books. Admins can index books in Admin → Performance & FTS.')}
                    </div>
                  {/if}
                {/each}
              </div>
            </div>
          {/if}
          <div class="flex flex-wrap items-center justify-between gap-3 mb-4">
            <div class="flex items-center gap-2.5 min-w-0">
              <h1 class="font-editorial text-2xl font-bold truncate tracking-tight">{headingTitle}</h1>
              <span class="px-2 py-0.5 text-xs font-medium rounded-full bg-[#e5dccd]/80 dark:bg-[#312b24] text-[#554c41] dark:text-[#d8cfc2]">{total}</span>
              {#if activeFacet}
                <button onclick={() => { activeFacet = null; loadCatalog(); }} class="text-xs text-[#9a3412] dark:text-[#fbbf24] hover:underline">{tr('Clear')}</button>
              {/if}
            </div>

            <div class="flex flex-wrap items-center gap-2">
              <!-- Sort Field + Direction Toggle -->
              <div class="inline-flex items-stretch rounded-xl border border-[#d3c6b2] dark:border-[#463d33] bg-[#fffdf9] dark:bg-[#1f1c19] overflow-hidden shadow-2xs">
                <label class="inline-flex items-center gap-1.5 pl-2.5 pr-1 text-[11px] font-medium text-[#6c6255] dark:text-[#a69c8e] select-none">
                  <span class="hidden sm:inline">{tr('Sort')}</span>
                  <select
                    value={sortField}
                    onchange={(e) => changeSortField((e.currentTarget as HTMLSelectElement).value as SortField)}
                    aria-label={tr('Sort books by')}
                    class="py-1.5 pr-1.5 text-xs font-medium text-[#1f1c18] dark:text-[#ede7dc] bg-transparent focus:outline-none cursor-pointer"
                  >
                    <option value="added" class="bg-[#fffdf9] dark:bg-[#1f1c19]">{tr('Date Added')}</option>
                    <option value="modified" class="bg-[#fffdf9] dark:bg-[#1f1c19]">{tr('Last Modified')}</option>
                    <option value="title" class="bg-[#fffdf9] dark:bg-[#1f1c19]">{tr('Title')}</option>
                    <option value="author" class="bg-[#fffdf9] dark:bg-[#1f1c19]">{tr('Author')}</option>
                    <option value="published" class="bg-[#fffdf9] dark:bg-[#1f1c19]">{tr('Publish Date')}</option>
                    <option value="series" class="bg-[#fffdf9] dark:bg-[#1f1c19]">{tr('Series')}</option>
                    <option value="rating" class="bg-[#fffdf9] dark:bg-[#1f1c19]">{tr('Rating')}</option>
                    <option value="size" class="bg-[#fffdf9] dark:bg-[#1f1c19]">{tr('File Size')}</option>
                    <option value="random" class="bg-[#fffdf9] dark:bg-[#1f1c19]">{tr('Random')}</option>
                  </select>
                </label>
                <button
                  type="button"
                  onclick={toggleSortDir}
                  title={sortDir === 'asc' ? tr(SORT_CONFIG[sortField].ascHint) : tr(SORT_CONFIG[sortField].descHint)}
                  aria-label={sortDir === 'asc' ? tr(SORT_CONFIG[sortField].ascHint) : tr(SORT_CONFIG[sortField].descHint)}
                  class="px-2.5 border-l border-[#e5dccd] dark:border-[#312b24] text-xs font-semibold text-[#9a3412] dark:text-[#fbbf24] hover:bg-[#f5e6d8] dark:hover:bg-[#312316] transition flex items-center gap-1"
                >
                  {#if sortField === 'random'}
                    <span>↻</span>
                  {:else}
                    <span>{sortDir === 'asc' ? '↑' : '↓'}</span>
                    <span class="hidden md:inline text-[10px] font-medium text-[#6c6255] dark:text-[#a69c8e]">
                      {sortDir === 'asc' ? tr(SORT_CONFIG[sortField].ascHint) : tr(SORT_CONFIG[sortField].descHint)}
                    </span>
                  {/if}
                </button>
              </div>

              <!-- Flexible Rows / Fixed Books per page -->
              <select
                value={perPageSelectValue}
                onchange={(e) => {
                  const val = (e.currentTarget as HTMLSelectElement).value;
                  if (val.startsWith('rows:')) {
                    perPageMode = 'rows';
                    rowsPerPage = Number(val.slice(5)) || 4;
                    perPageOverride = null;
                  } else if (val.startsWith('fixed:')) {
                    const n = Number(val.slice(6)) || defaultPerPage;
                    perPageMode = 'fixed';
                    perPageOverride = n;
                  }
                  page = 1;
                  saveCatalogPrefs();
                  void loadCatalog();
                }}
                aria-label={tr('Books per page')}
                title={perPageMode === 'rows'
                  ? `${tr('Flexible (Rows)')}: ${rowsPerPage} ${tr('rows')} × ${gridCols} = ${perPage} / ${tr('page')}`
                  : `${tr('Fixed (Books)')}: ${perPage} / ${tr('page')} (${tr('default')}: ${defaultPerPage})`}
                class="px-2 py-1.5 text-xs rounded-xl border border-[#d3c6b2] dark:border-[#463d33] bg-[#fffdf9] dark:bg-[#1f1c19] text-[#3a332a] dark:text-[#ede7dc] cursor-pointer"
              >
                <optgroup label={tr('Flexible (Rows)')}>
                  {#each rowOptions as r}
                    <option value={`rows:${r}`}>{r} {tr('rows')} ({calcFlexPerPage(gridCols, r)})</option>
                  {/each}
                </optgroup>
                <optgroup label={tr('Fixed (Books)')}>
                  {#each perPageOptions as n}
                    <option value={`fixed:${n}`}>{n} / {tr('page')}{n === defaultPerPage ? ` (${tr('default')})` : ''}</option>
                  {/each}
                </optgroup>
              </select>

              <div class="inline-flex rounded-xl border border-[#d3c6b2] dark:border-[#463d33] overflow-hidden bg-[#fffdf9] dark:bg-[#1f1c19]">
                <button onclick={() => { viewMode = 'grid'; saveCatalogPrefs(); }} class="p-1.5 {viewMode === 'grid' ? 'sr-chip-active' : 'hover:bg-[#f4eee4] dark:hover:bg-[#312b24]'}" title={tr('Grid View')}>
                  <Icons name="grid" class="w-4 h-4" />
                </button>
                <button onclick={() => { viewMode = 'table'; saveCatalogPrefs(); }} class="p-1.5 {viewMode === 'table' ? 'sr-chip-active' : 'hover:bg-[#f4eee4] dark:hover:bg-[#312b24]'}" title={tr('Table View')}>
                  <Icons name="list" class="w-4 h-4" />
                </button>
              </div>
            </div>
          </div>

          <FilterPanel
            {filters}
            {quickFilter}
            {activeFilterCount}
            {showFilters}
            {filterAuthors}
            {filterTags}
            {filterSeries}
            {filterPublishers}
            {filterFormats}
            {filterLanguages}
            {total}
            onTogglePanel={toggleFiltersPanel}
            onApplyQuick={applyQuickFilter}
            onUpdate={updateFilters}
            onReset={resetFilters}
          />

          {#if books.length === 0}
            <div class="rounded-2xl border border-dashed border-[#d3c6b2] dark:border-[#463d33] sr-surface py-16 text-center space-y-2">
              <Icons name="book" class="w-10 h-10 mx-auto text-[#a69c8e]" />
              <div class="font-editorial text-lg font-semibold">{tr('No books found')}</div>
              <div class="text-sm text-[#6c6255] dark:text-[#a69c8e]">{tr('Try another search or upload an ebook to get started.')}</div>
              <div class="flex flex-wrap items-center justify-center gap-2 pt-1">
                {#if search.trim() && libraries.length > 0 && effectiveSearchLibraryId !== 'all'}
                  <button
                    type="button"
                    onclick={() => setSearchScope('all')}
                    class="sr-btn-secondary inline-flex items-center gap-1.5 px-4 py-2 text-sm font-medium rounded-xl"
                  >
                    <Icons name="search" class="w-4 h-4" />
                    {isAdmin ? tr('Search in All Books') : tr('Search in all allowed')}
                  </button>
                {/if}
                {#if canUpload}
                  <button onclick={() => (showUpload = true)} class="sr-accent-btn inline-flex items-center gap-1.5 px-4 py-2 text-sm font-medium rounded-xl">
                    <Icons name="upload" class="w-4 h-4" /> {tr('Upload Book')}
                  </button>
                {/if}
              </div>
            </div>
          {:else if viewMode === 'grid'}
            <div
              use:observeGridCols
              class="grid grid-cols-1 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-5 xl:grid-cols-6 2xl:grid-cols-7 gap-3 sm:gap-4"
            >
              {#each books as b (b.id)}
                {@const readFmt = canView ? preferredReadFormat(b) : null}
                {@const prog = Math.min(100, Math.round(readingProgress[String(b.id)] || 0))}
                <div class="group relative rounded-xl book-card hover:-translate-y-0.5 overflow-hidden flex flex-row sm:flex-col">
                  {#if isLoggedIn}
                    <input
                      type="checkbox"
                      checked={selectedIds.has(b.id)}
                      onchange={() => toggleSelect(b.id)}
                      aria-label="Select {b.title}"
                      class="book-select-checkbox absolute top-2 left-2 z-10 w-4 h-4 accent-[#9a3412] rounded shadow-sm transition cursor-pointer {selectedIds.has(b.id) ? 'opacity-100' : 'opacity-0 group-hover:opacity-100'}"
                    />
                  {/if}
                  {#if readIds.has(b.id)}
                    <span class="eink-read-badge absolute top-2 right-2 z-10 px-1.5 py-0.5 text-[10px] font-semibold rounded-md bg-emerald-700 text-white shadow-xs">{tr('Read')}</span>
                  {/if}
                  <button
                    onclick={() => openBook(b)}
                    class="w-20 sm:w-full shrink-0 text-left block focus:outline-none"
                    aria-label={b.title}
                  >
                    <div class="book-cover-frame h-full sm:h-auto bg-[#efe7da] dark:bg-[#2a241d]">
                      <img
                        src="/cover/{b.id}"
                        alt={b.title}
                        loading="lazy"
                        decoding="async"
                        class="w-full h-full sm:h-auto cover-aspect object-cover"
                      />
                      {#if prog > 0 && !readIds.has(b.id)}
                        <div class="eink-progress-overlay hidden sm:block absolute bottom-0 inset-x-0 bg-black/60 backdrop-blur-[1px] px-1.5 pt-1 pb-1">
                          <div class="flex items-center justify-between text-[9px] font-semibold text-white mb-0.5 leading-none">
                            <span>{prog}%</span>
                          </div>
                          <div class="eink-progress-track h-1 rounded-full bg-white/30 overflow-hidden">
                            <div class="eink-progress-fill h-full rounded-full bg-amber-400" style="width: {prog}%"></div>
                          </div>
                        </div>
                      {/if}
                    </div>
                  </button>
                  <div class="flex-1 min-w-0 flex flex-col justify-between">
                    <button onclick={() => openBook(b)} class="w-full text-left p-3 sm:p-2.5 sm:pb-1.5 space-y-1 sm:space-y-0.5 flex-1">
                      <div class="font-editorial text-[14px] sm:text-sm font-semibold leading-snug line-clamp-2 {readIds.has(b.id) ? 'pr-12 sm:pr-0' : ''}" title={b.title}>{b.title}</div>
                      <div class="text-xs text-[#6c6255] dark:text-[#a69c8e] truncate">
                        {b.authors.map((a) => a.name).join(', ') || 'Unknown'}
                      </div>
                      {#if b.series || b.rating}
                        <div class="flex sm:hidden flex-wrap items-center gap-1.5 pt-0.5 text-[11px]">
                          {#if b.rating}
                            <span class="text-amber-700 dark:text-amber-400 font-semibold">{'★'.repeat(Math.round(b.rating / 2))}</span>
                          {/if}
                          {#if b.series}
                            <span class="px-1.5 py-0.5 rounded-full sr-badge-accent truncate max-w-[160px]">{b.series.name} #{b.series_index}</span>
                          {/if}
                        </div>
                      {/if}
                      {#if prog > 0 && !readIds.has(b.id)}
                        <div class="flex sm:hidden items-center gap-2 pt-1">
                          <div class="flex-1 h-1.5 rounded-full bg-[#e5dccd] dark:bg-[#312b24] overflow-hidden">
                            <div class="h-full rounded-full bg-amber-500" style="width: {prog}%"></div>
                          </div>
                          <span class="text-[10px] font-semibold sr-muted">{prog}%</span>
                        </div>
                      {/if}
                    </button>
                    {#if readFmt}
                      <div class="px-3 sm:px-2.5 pb-2.5 pt-1 flex items-center justify-between gap-1.5">
                        <span class="px-1.5 py-0.5 text-[10px] font-mono uppercase rounded bg-[#f4eee4] dark:bg-[#312b24] text-[#6c6255] dark:text-[#a69c8e] truncate">{readFmt}</span>
                        <button
                          type="button"
                          onclick={(e) => quickReadBook(b, e)}
                          class="sr-accent-btn inline-flex items-center gap-1 px-3 sm:px-2.5 py-1.5 sm:py-1 text-xs sm:text-[11px] font-semibold rounded-lg shrink-0"
                          title="{tr('Read in Browser')} ({readFmt.toUpperCase()})"
                        >
                          <Icons name="book" class="w-3.5 h-3.5 sm:w-3 sm:h-3" />
                          <span>{prog > 0 && !readIds.has(b.id) ? tr('Resume') : tr('Read Book')}</span>
                        </button>
                      </div>
                    {/if}
                  </div>
                </div>
              {/each}
            </div>
          {:else}
            <div class="rounded-2xl sr-surface border overflow-x-auto shadow-xs">
              <table class="w-full text-sm">
                <thead class="text-left text-xs uppercase text-[#6c6255] dark:text-[#a69c8e] border-b border-[#e5dccd] dark:border-[#312b24]">
                  <tr>
                    {#if isLoggedIn}<th class="px-3 py-3 w-8"></th>{/if}
                    <th class="px-3 py-3">
                      <button type="button" onclick={() => sortByColumn('title')} class="inline-flex items-center gap-1 uppercase hover:text-[#9a3412] dark:hover:text-[#fbbf24] {sortField === 'title' ? 'text-[#9a3412] dark:text-[#fbbf24] font-semibold' : ''}">
                        <span>{tr('Title')}</span>{#if sortField === 'title'}<span>{sortDir === 'asc' ? '↑' : '↓'}</span>{/if}
                      </button>
                    </th>
                    <th class="px-3 py-3">
                      <button type="button" onclick={() => sortByColumn('author')} class="inline-flex items-center gap-1 uppercase hover:text-[#9a3412] dark:hover:text-[#fbbf24] {sortField === 'author' ? 'text-[#9a3412] dark:text-[#fbbf24] font-semibold' : ''}">
                        <span>{tr('Authors')}</span>{#if sortField === 'author'}<span>{sortDir === 'asc' ? '↑' : '↓'}</span>{/if}
                      </button>
                    </th>
                    <th class="px-3 py-3 hidden md:table-cell">
                      <button type="button" onclick={() => sortByColumn('series')} class="inline-flex items-center gap-1 uppercase hover:text-[#9a3412] dark:hover:text-[#fbbf24] {sortField === 'series' ? 'text-[#9a3412] dark:text-[#fbbf24] font-semibold' : ''}">
                        <span>{tr('Series')}</span>{#if sortField === 'series'}<span>{sortDir === 'asc' ? '↑' : '↓'}</span>{/if}
                      </button>
                    </th>
                    <th class="px-3 py-3 hidden xl:table-cell">
                      <button type="button" onclick={() => sortByColumn('rating')} class="inline-flex items-center gap-1 uppercase hover:text-[#9a3412] dark:hover:text-[#fbbf24] {sortField === 'rating' ? 'text-[#9a3412] dark:text-[#fbbf24] font-semibold' : ''}">
                        <span>{tr('Rating')}</span>{#if sortField === 'rating'}<span>{sortDir === 'asc' ? '↑' : '↓'}</span>{/if}
                      </button>
                    </th>
                    <th class="px-3 py-3 hidden lg:table-cell">{tr('Tags')}</th>
                    <th class="px-3 py-3">{tr('File Formats')}</th>
                    <th class="px-3 py-3 hidden sm:table-cell">
                      <button type="button" onclick={() => sortByColumn('size')} class="inline-flex items-center gap-1 uppercase hover:text-[#9a3412] dark:hover:text-[#fbbf24] {sortField === 'size' ? 'text-[#9a3412] dark:text-[#fbbf24] font-semibold' : ''}">
                        <span>{tr('Size')}</span>{#if sortField === 'size'}<span>{sortDir === 'asc' ? '↑' : '↓'}</span>{/if}
                      </button>
                    </th>
                    {#if canView}<th class="px-3 py-3 text-right"></th>{/if}
                  </tr>
                </thead>
                <tbody class="divide-y divide-[#e5dccd] dark:divide-[#312b24]">
                  {#each books as b (b.id)}
                    <tr class="hover:bg-[#f4eee4]/60 dark:hover:bg-[#26211c] cursor-pointer" onclick={() => openBook(b)}>
                      {#if isLoggedIn}
                        <td class="px-3 py-2.5" onclick={(e) => e.stopPropagation()}>
                          <input type="checkbox" checked={selectedIds.has(b.id)} onchange={() => toggleSelect(b.id)} class="accent-[#9a3412]" />
                        </td>
                      {/if}
                      <td class="px-3 py-2.5 font-editorial font-medium">{b.title}</td>
                      <td class="px-3 py-2.5 text-[#6c6255] dark:text-[#a69c8e]">{b.authors.map((a) => a.name).join(', ')}</td>
                      <td class="px-3 py-2.5 hidden md:table-cell text-[#6c6255] dark:text-[#a69c8e]">{b.series ? `${b.series.name} #${b.series_index}` : ''}</td>
                      <td class="px-3 py-2.5 hidden xl:table-cell text-xs whitespace-nowrap">
                        {#if b.rating && b.rating > 0}
                          <span class="text-amber-600 dark:text-amber-400 font-semibold">★ {(b.rating / 2).toFixed(1)}</span>
                        {:else}
                          <span class="text-[#c5b9a6] dark:text-[#463d33]">—</span>
                        {/if}
                      </td>
                      <td class="px-3 py-2.5 hidden lg:table-cell">
                        <div class="flex flex-wrap gap-1">
                          {#each b.tags.slice(0, 3) as t}
                            <span class="px-1.5 py-0.5 text-[11px] rounded bg-[#f4eee4] dark:bg-[#312b24]">{t.name}</span>
                          {/each}
                        </div>
                      </td>
                      <td class="px-3 py-2.5">
                        <div class="flex flex-wrap gap-1">
                          {#each b.formats as f}
                            <span class="px-1.5 py-0.5 text-[11px] rounded bg-[#f5e6d8] text-[#7c2d12] dark:bg-[#312316] dark:text-[#fbbf24] font-medium">{f.format}</span>
                          {/each}
                        </div>
                      </td>
                      <td class="px-3 py-2.5 hidden sm:table-cell text-xs text-[#6c6255] dark:text-[#a69c8e]">{formatBytes(b.formats[0]?.uncompressed_size || 0)}</td>
                      {#if canView}
                        {@const rowFmt = preferredReadFormat(b)}
                        <td class="px-3 py-2.5 text-right whitespace-nowrap" onclick={(e) => e.stopPropagation()}>
                          {#if rowFmt}
                            <button
                              type="button"
                              onclick={(e) => quickReadBook(b, e)}
                              class="sr-accent-btn inline-flex items-center gap-1 px-2.5 py-1 text-xs font-semibold rounded-lg"
                              title="{tr('Read in Browser')} ({rowFmt.toUpperCase()})"
                            >
                              <Icons name="book" class="w-3.5 h-3.5" />
                              <span>{tr('Read Book')}</span>
                            </button>
                          {/if}
                        </td>
                      {/if}
                    </tr>
                  {/each}
                </tbody>
              </table>
            </div>
          {/if}

          <!-- Pagination -->
          {#if pages > 1}
            <div class="flex flex-wrap items-center justify-center gap-2 mt-6">
              <button
                type="button"
                disabled={page <= 1}
                onclick={() => goToPage(page - 1)}
                aria-label={tr('Previous page')}
                class="eink-page-btn w-10 h-9 inline-flex items-center justify-center text-sm rounded-xl border border-[#d3c6b2] dark:border-[#463d33] bg-[#fffdf9] dark:bg-[#1f1c19] disabled:opacity-40"
              >&laquo;</button>
              <span class="min-w-[8rem] text-center tabular-nums px-3 py-1.5 text-sm text-[#6c6255] dark:text-[#a69c8e] font-editorial">{tr('Page')} {page} / {pages}</span>
              <button
                type="button"
                disabled={page >= pages}
                onclick={() => goToPage(page + 1)}
                aria-label={tr('Next page')}
                class="eink-page-btn w-10 h-9 inline-flex items-center justify-center text-sm rounded-xl border border-[#d3c6b2] dark:border-[#463d33] bg-[#fffdf9] dark:bg-[#1f1c19] disabled:opacity-40"
              >&raquo;</button>
              <form onsubmit={submitJumpPage} class="inline-flex items-center gap-1.5 ms-1">
                <input
                  type="number"
                  min="1"
                  max={pages}
                  bind:value={jumpPageInput}
                  placeholder={tr('Go to page')}
                  aria-label={tr('Go to page')}
                  class="sr-input w-20 h-9 px-2.5 text-xs text-center tabular-nums"
                />
                <button
                  type="submit"
                  class="sr-btn-secondary h-9 px-3 text-xs font-semibold rounded-xl shrink-0"
                >{tr('Go')}</button>
              </form>
            </div>
          {/if}
        {/if}
      </main>
    </div>

    <!-- Floating Bulk Action Bar -->
    {#if selectedIds.size > 0}
      <div class="eink-bulk-bar fixed bottom-4 left-1/2 -translate-x-1/2 z-40 max-w-[calc(100vw-1.5rem)] flex flex-wrap items-center justify-center gap-2 px-4 py-2.5 rounded-2xl bg-[#1f1c18] text-[#faf7f2] shadow-2xl border border-[#463d33]">
        <span class="text-sm font-medium pr-1">{selectedIds.size} {tr('selected')}</span>
        <button onclick={() => runBulk('toggle_read')} class="px-2.5 py-1 text-xs rounded-lg bg-[#312b24] hover:bg-[#463d33]">{tr('Toggle Read')}</button>
        <button onclick={() => runBulk('toggle_archived')} class="px-2.5 py-1 text-xs rounded-lg bg-[#312b24] hover:bg-[#463d33]">{tr('Archive')}</button>
        {#if shelves.length > 0}
          <select onchange={(e) => { const id = Number((e.currentTarget as HTMLSelectElement).value); if (id) runBulk('add_to_shelf', { shelf_id: id }); (e.currentTarget as HTMLSelectElement).value = ''; }} class="px-2 py-1 text-xs rounded-lg bg-[#312b24] border border-[#463d33]">
            <option value="">+ {tr('Shelf')}…</option>
            {#each shelves as s}<option value={s.id}>{s.name}</option>{/each}
          </select>
        {/if}
        {#if hasRole(user, ROLE.EDIT) || isAdmin}
          <input bind:value={bulkTag} placeholder={tr('Tag…')} class="w-24 px-2 py-1 text-xs rounded-lg bg-[#312b24] border border-[#463d33]" />
          <button onclick={() => bulkTag.trim() && runBulk('add_tag', { value: bulkTag.trim() })} class="sr-accent-btn px-2.5 py-1 text-xs rounded-lg">{tr('Add Tag')}</button>
        {/if}
        {#if hasRole(user, ROLE.DELETE_BOOKS) || isAdmin}
          <button onclick={() => runBulk('delete')} class="px-2.5 py-1 text-xs rounded-lg bg-rose-700 hover:bg-rose-600 text-white">{tr('Delete')}</button>
        {/if}
        <button onclick={() => (selectedIds = new Set())} class="p-1 hover:text-[#d3c6b2]" aria-label={tr('Clear')}><Icons name="x" class="w-4 h-4" /></button>
      </div>
    {/if}
  </div>
{/if}

<!-- Modals -->
{#if activeReader}
  <FoliateReader
    bookId={activeReader.bookId}
    format={activeReader.format}
    title={activeReader.title}
    initialDark={darkMode}
    onClose={() => {
      const backBook = readerReturnToBook;
      activeReader = null;
      readerReturnToBook = null;
      if (backBook) {
        activeBook = backBook;
        section = 'book';
        pushUrl(`/book/${backBook.id}`);
        scrollToTop();
      } else if (section === 'books' || section === 'hot' || section === 'rated' || section === 'discover' || section === 'read' || section === 'unread' || section === 'archived' || section === 'downloads') {
        pushUrl(section === 'books' ? '/' : `/${section === 'read' ? 'readbooks' : section === 'unread' ? 'unreadbooks' : section === 'downloads' ? 'downloadlist' : section}`);
      } else if (section === 'shelf' && activeShelf) {
        pushUrl(`/shelf/${activeShelf.id}`);
      } else {
        pushUrl('/');
      }
      void loadCatalog();
    }}
  />
{/if}

{#if showUpload}
  <UploadModal
    allowedFormats={info?.upload_formats}
    onClose={() => (showUpload = false)}
    onUploaded={refreshAfterChange}
    {notify}
  />
{/if}

{#if showShelfModal}
  <div class="fixed inset-0 z-50 flex items-center justify-center bg-black/50 p-4">
    <form onsubmit={(e) => { e.preventDefault(); submitShelf(); }} class="eink-login-card w-full max-w-sm rounded-2xl sr-surface p-5 shadow-2xl border space-y-4">
      <h3 class="font-editorial font-bold text-lg">{tr('Create Shelf')}</h3>
      <input bind:value={newShelfName} placeholder={tr('Name')} required class="w-full px-3 py-2 rounded-xl border border-[#d3c6b2] dark:border-[#463d33] bg-transparent" />
      {#if canEditShelves}
        <label class="flex items-center gap-2 text-sm"><input type="checkbox" bind:checked={newShelfPublic} class="accent-[#9a3412]" /> {tr('Share publicly')}</label>
      {/if}
      <div class="flex justify-end gap-2">
        <button type="button" onclick={() => (showShelfModal = false)} class="eink-btn-border px-3 py-1.5 text-sm rounded-xl border border-[#d3c6b2] dark:border-[#463d33]">{tr('Cancel')}</button>
        <button type="submit" class="sr-accent-btn px-4 py-1.5 text-sm font-medium rounded-xl">{tr('Create')}</button>
      </div>
    </form>
  </div>
{/if}

{#if showLibraryReview && isLoggedIn}
  <LibrariesReviewModal
    isChild={!!user?.is_child}
    onClose={() => (showLibraryReview = false)}
    onChanged={async () => {
      await refreshAfterChange();
      await loadCatalog();
    }}
    {notify}
  />
{/if}

<!-- Toast Notifications -->
<div class="fixed top-16 right-4 z-[60] flex flex-col gap-2 max-w-sm">
  {#each toasts as t (t.id)}
    <div class="px-4 py-2.5 rounded-xl shadow-lg text-sm font-medium border {t.kind === 'success'
      ? 'bg-emerald-600 text-white border-emerald-500'
      : t.kind === 'error'
        ? 'bg-rose-600 text-white border-rose-500'
        : 'bg-slate-900 text-white border-slate-700'}">
      {t.message}
    </div>
  {/each}
</div>
