<script lang="ts">
  import { onMount } from 'svelte';
  import { api, formatBytes } from '../api';
  import { hasRole, ROLE, type Book, type LibraryInfo, type Shelf, type User } from '../types';
  import { i18nState, tr } from '../i18n.svelte';
  import Icons from './Icons.svelte';
  import RichEditor from './RichEditor.svelte';
  import LanguagePicker from './LanguagePicker.svelte';
  import TagPicker from './TagPicker.svelte';
  import MetadataModal from './MetadataModal.svelte';

  let {
    book,
    user,
    shelves,
    isRead,
    isArchived,
    progress = 0,
    mailConfigured,
    defaultConvertEngine = 'auto',
    activeLibraryId = 'all',
    onClose,
    onChanged,
    onRead,
    onApplyFilter,
    onOpenBook,
    notify,
  }: {
    book: Book;
    user: User | null;
    shelves: Shelf[];
    isRead: boolean;
    isArchived: boolean;
    progress?: number;
    mailConfigured: boolean;
    defaultConvertEngine?: 'auto' | 'calibre' | 'boko';
    activeLibraryId?: string;
    onClose: () => void;
    onChanged: () => void;
    onRead?: (book: Book, format: string) => void;
    onApplyFilter?: (patch: {
      authorIds?: string[];
      tagIds?: string[];
      seriesIds?: string[];
      publisherIds?: string[];
      languageCode?: string;
    }) => void;
    onOpenBook?: (book: Book) => void;
    notify: (kind: 'success' | 'error' | 'info', msg: string) => void;
  } = $props();

  let editing = $state(false);
  let saving = $state(false);
  let title = $state('');
  let authors = $state('');
  let tags = $state('');
  let series = $state('');
  let seriesIndex = $state(1);
  let publisher = $state('');
  let languages = $state('');
  let rating = $state(0);
  let comments = $state('');
  let suggestions = $state<{ kind: string; items: string[] }>({ kind: '', items: [] });
  let coverVer = $state(0);
  let coverInput = $state<HTMLInputElement | null>(null);
  let bookLibs = $state<LibraryInfo[]>([]);
  let libTargets = $state<LibraryInfo[]>([]);

  async function refreshBookLibraries() {
    if (!user) return;
    try {
      const res = await api.bookLibraries(book.id);
      bookLibs = res.in_libraries;
      libTargets = res.targets;
    } catch {
      bookLibs = [];
      libTargets = [];
    }
  }

  let syncedPct = $state<number | null>(null);
  let syncedDevice = $state('');
  let syncSeq = 0;

  async function refreshBookSyncProgress(cur: Book) {
    if (!user || !isLoggedIn || !cur.formats?.length) {
      syncedPct = null;
      syncedDevice = '';
      return;
    }
    const seq = ++syncSeq;
    const fmt = cur.formats[0].format.toLowerCase();
    try {
      const res = await api.getSyncProgress(cur.id, fmt);
      if (seq !== syncSeq) return;
      if (res.kosync && typeof res.kosync.percentage === 'number' && res.kosync.percentage > 0) {
        syncedPct = Math.min(100, Math.round(res.kosync.percentage * 100));
        syncedDevice = res.kosync.device || '';
      } else {
        syncedPct = null;
        syncedDevice = '';
      }
    } catch {
      if (seq === syncSeq) {
        syncedPct = null;
        syncedDevice = '';
      }
    }
  }

  const displayProgress = $derived.by(() => {
    if (isRead) return 100;
    if (syncedPct !== null) return Math.min(100, Math.max(0, Math.round(syncedPct)));
    return Math.min(100, Math.max(0, Math.round(progress || 0)));
  });

  $effect(() => {
    const _id = book.id;
    void _id;
    editing = false;
    coverVer = 0;
    syncedPct = null;
    syncedDevice = '';
    convertFrom = book.formats?.[0]?.format.toLowerCase() ?? '';
    convertTo = convertFrom === 'epub' ? 'kepub' : 'epub';
    void refreshBookLibraries();
    void refreshBookSyncProgress(book);
  });

  // Similar books loader (tags ranked by overlap, supplemented by author/series)
  let similarBooks = $state<Book[]>([]);
  let similarLoading = $state(false);
  let similarBasis = $state<'tags' | 'author' | 'series' | 'none'>('none');
  let similarSeq = 0;

  async function loadSimilarBooks(cur: Book, libId: string) {
    const seq = ++similarSeq;
    const tagIds = cur.tags.map((t) => t.id);
    const authorIds = cur.authors.map((a) => a.id);
    const seriesId = cur.series?.id;
    if (tagIds.length === 0 && authorIds.length === 0 && !seriesId) {
      similarBooks = [];
      similarBasis = 'none';
      similarLoading = false;
      return;
    }
    similarLoading = true;
    const baseParams: Record<string, string | number | undefined> = {
      per_page: 18,
      sort: 'new',
      library_id: libId && libId !== 'all' ? libId : undefined,
    };
    const seen = new Set<number>([cur.id]);
    const collected: Book[] = [];
    let basis: 'tags' | 'author' | 'series' | 'none' = 'none';

    const pushRanked = (items: Book[], tagSet?: Set<number>) => {
      const candidates = items.filter((b) => !seen.has(b.id));
      if (tagSet && tagSet.size > 0) {
        candidates.sort((a, b) => {
          const overlapA = a.tags.reduce((acc, t) => acc + (tagSet.has(t.id) ? 1 : 0), 0);
          const overlapB = b.tags.reduce((acc, t) => acc + (tagSet.has(t.id) ? 1 : 0), 0);
          if (overlapB !== overlapA) return overlapB - overlapA;
          return (b.rating ?? 0) - (a.rating ?? 0);
        });
      }
      for (const b of candidates) {
        if (collected.length >= 6) break;
        if (seen.has(b.id)) continue;
        seen.add(b.id);
        collected.push(b);
      }
    };

    try {
      if (tagIds.length > 0) {
        const res = await api.catalog({ ...baseParams, tag_ids: tagIds.join(',') });
        if (seq !== similarSeq) return;
        const before = collected.length;
        pushRanked(res.items, new Set(tagIds));
        if (collected.length > before) basis = 'tags';
      }
      if (collected.length < 6 && authorIds.length > 0) {
        const res = await api.catalog({ ...baseParams, author_ids: authorIds.join(',') });
        if (seq !== similarSeq) return;
        const before = collected.length;
        pushRanked(res.items);
        if (basis === 'none' && collected.length > before) basis = 'author';
      }
      if (collected.length < 6 && seriesId) {
        const res = await api.catalog({ ...baseParams, series_ids: String(seriesId) });
        if (seq !== similarSeq) return;
        const before = collected.length;
        pushRanked(res.items);
        if (basis === 'none' && collected.length > before) basis = 'series';
      }
      if (seq !== similarSeq) return;
      similarBooks = collected;
      similarBasis = basis;
    } catch {
      if (seq === similarSeq) {
        similarBooks = [];
        similarBasis = 'none';
      }
    } finally {
      if (seq === similarSeq) similarLoading = false;
    }
  }

  $effect(() => {
    const _key = `${book.id}:${book.tags.map((t) => t.id).join(',')}:${book.authors.map((a) => a.id).join(',')}:${book.series?.id ?? ''}:${activeLibraryId}`;
    void _key;
    void loadSimilarBooks(book, activeLibraryId);
  });

  const canFindSimilar = $derived(
    book.tags.length > 0 || book.authors.length > 0 || !!book.series
  );

  function filterAllSimilar() {
    if (!onApplyFilter) return;
    if (book.tags.length > 0) {
      onApplyFilter({ tagIds: book.tags.map((t) => String(t.id)) });
    } else if (book.authors.length > 0) {
      onApplyFilter({ authorIds: book.authors.map((a) => String(a.id)) });
    } else if (book.series) {
      onApplyFilter({ seriesIds: [String(book.series.id)] });
    }
  }

  async function doAddLibrary(libId: number) {
    try {
      const res = await api.librariesAdd([book.id], [libId]);
      if (res.offered.length > 0) notify('info', tr('Offered to owner for approval'));
      else notify('success', tr('Added to library'));
      await refreshBookLibraries();
    } catch (e) {
      notify('error', e instanceof Error ? e.message : String(e));
    }
  }

  async function doRemoveLibrary(libId: number) {
    try {
      await api.librariesRemove(libId, [book.id]);
      notify('success', tr('Removed from library'));
      await refreshBookLibraries();
    } catch (e) {
      notify('error', e instanceof Error ? e.message : String(e));
    }
  }
  let convertFrom = $state('');
  let convertTo = $state('epub');
  let convertEngine = $state<'auto' | 'boko' | 'calibre'>('auto');
  let engineInit = false;
  let customCols = $state<{ id: number; label: string; name: string; datatype: string; value: string }[]>([]);
  let showMetaModal = $state(false);

  $effect(() => {
    if (book?.formats?.length && !convertFrom) {
      convertFrom = book.formats[0].format.toLowerCase();
      convertTo = convertFrom === 'epub' ? 'kepub' : 'epub';
    }
    if (!engineInit) {
      convertEngine = defaultConvertEngine;
      engineInit = true;
    }
    api.getCustomColumns(book.id).then((cols) => (customCols = cols)).catch(() => (customCols = []));
  });

  const isAdmin = $derived(hasRole(user, ROLE.ADMIN));
  const ownLibTarget = $derived(libTargets.find((t) => t.kind === 'own') ?? null);
  const inOwnLib = $derived(ownLibTarget ? bookLibs.some((l) => l.id === ownLibTarget.id) : false);
  const sharedLibTargets = $derived(
    libTargets.filter((t) => t.kind === 'shared' && !bookLibs.some((l) => l.id === t.id))
  );
  const visibleBookLibs = $derived(
    bookLibs.filter((l) => l.kind === 'own' || (l.kind === 'shared' && (isAdmin || !l.is_private)))
  );

  const canEdit = $derived(hasRole(user, ROLE.EDIT) || isAdmin);
  const canUpload = $derived(hasRole(user, ROLE.UPLOAD) || isAdmin);
  const canDelete = $derived(hasRole(user, ROLE.DELETE_BOOKS) || isAdmin);
  const canView = $derived(hasRole(user, ROLE.VIEWER) || isAdmin);
  const canDownload = $derived(hasRole(user, ROLE.DOWNLOAD) || isAdmin);
  const isLoggedIn = $derived(!!user && !hasRole(user, ROLE.ANONYMOUS));

  let langNames = $state<Record<string, string>>({});

  onMount(async () => {
    try {
      const list = await api.isoLanguages();
      const map: Record<string, string> = {};
      for (const item of list) map[item.code.toLowerCase()] = item.name;
      langNames = map;
    } catch {
      langNames = {};
    }
  });

  const ID_LABELS: Record<string, string> = {
    amazon: 'Amazon',
    asin: 'Amazon',
    goodreads: 'Goodreads',
    google: 'Google Books',
    isbn: 'ISBN',
    isbn10: 'ISBN',
    isbn13: 'ISBN',
    doi: 'DOI',
    douban: 'Douban',
    babelio: 'Babelio',
    kobo: 'Kobo',
    barnesnoble: 'Barnes & Noble',
    litres: 'ЛитРес',
    issn: 'ISSN',
    isfdb: 'ISFDB',
    storygraph: 'StoryGraph',
    ebooks: 'eBooks.com',
    smashwords: 'Smashwords',
    lubimyczytac: 'Lubimyczytac',
    databazeknih: 'Databáze knih',
  };

  const AMAZON_DOMAINS: Record<string, string> = {
    jp: 'co.jp',
    uk: 'co.uk',
    us: 'com',
    au: 'com.au',
    be: 'com.be',
    br: 'com.br',
    tr: 'com.tr',
    mx: 'com.mx',
  };

  function identifierUrl(idType: string, val: string): string | null {
    const t = (idType || '').toLowerCase();
    const v = (val || '').trim();
    if (!v) return null;
    if (/^https?:\/\//i.test(v)) return v;
    const enc = encodeURIComponent(v);
    if (t === 'amazon' || t === 'asin') return `https://www.amazon.com/dp/${enc}`;
    if (t.startsWith('amazon_')) {
      const cc = t.slice(7);
      return `https://www.amazon.${AMAZON_DOMAINS[cc] ?? cc}/dp/${enc}`;
    }
    switch (t) {
      case 'goodreads':
        return `https://www.goodreads.com/book/show/${enc}`;
      case 'google':
        return `https://books.google.com/books?id=${enc}`;
      case 'isbn':
      case 'isbn10':
      case 'isbn13':
        return `https://www.worldcat.org/isbn/${enc}`;
      case 'doi':
        return `https://dx.doi.org/${enc}`;
      case 'douban':
        return `https://book.douban.com/subject/${enc}`;
      case 'babelio':
        return `https://www.babelio.com/livres/titre/${enc}`;
      case 'kobo':
        return `https://www.kobo.com/ebook/${enc}`;
      case 'barnesnoble':
        return `https://www.barnesandnoble.com/w/${enc}`;
      case 'lubimyczytac':
        return `https://lubimyczytac.pl/ksiazka/${enc}/ksiazka`;
      case 'litres':
        return `https://www.litres.ru/${enc}`;
      case 'issn':
        return `https://portal.issn.org/resource/ISSN/${enc}`;
      case 'isfdb':
        return `https://www.isfdb.org/cgi-bin/pl.cgi?${enc}`;
      case 'databazeknih':
        return `https://www.databazeknih.cz/knihy/${enc}`;
      case 'storygraph':
        return `https://app.thestorygraph.com/books/${enc}`;
      case 'ebooks':
        return `https://www.ebooks.com/en-us/book/${enc}`;
      case 'smashwords':
        return `https://www.smashwords.com/books/view/${enc}`;
      default:
        return null;
    }
  }

  const isbnValue = $derived(
    (book.isbn || '').trim() ||
      (book.identifiers || []).find((i) => ['isbn', 'isbn10', 'isbn13'].includes((i.id_type || '').toLowerCase()))?.val.trim() ||
      ''
  );

  const bookLinks = $derived.by(() => {
    const links: { label: string; url: string }[] = [];
    const seen = new Set<string>();
    const push = (label: string, url: string | null) => {
      if (!url || seen.has(url)) return;
      seen.add(url);
      links.push({ label, url });
    };

    const ids = book.identifiers ?? [];
    const byType = (...types: string[]) =>
      ids.find((i) => types.includes((i.id_type || '').toLowerCase()));
    const isbn = isbnValue;
    const isbnClean = isbn.replace(/[-\s]/g, '');
    const titleQuery = `${book.title} ${book.authors.map((a) => a.name).join(' ')}`.trim();

    const amazon = ids.find((i) => {
      const t = (i.id_type || '').toLowerCase();
      return t === 'amazon' || t === 'asin' || t.startsWith('amazon_');
    });
    if (amazon) {
      const t = (amazon.id_type || '').toLowerCase();
      const label = t.startsWith('amazon_') ? `Amazon.${AMAZON_DOMAINS[t.slice(7)] ?? t.slice(7)}` : 'Amazon';
      push(label, identifierUrl(amazon.id_type, amazon.val));
    } else if (isbn) {
      push('Amazon', `https://www.amazon.com/s?k=${encodeURIComponent(isbn)}`);
    } else if (titleQuery) {
      push('Amazon', `https://www.amazon.com/s?k=${encodeURIComponent(titleQuery)}`);
    }

    const goodreads = byType('goodreads');
    if (goodreads) {
      push('Goodreads', identifierUrl('goodreads', goodreads.val));
    } else if (isbn) {
      push('Goodreads', `https://www.goodreads.com/search?q=${encodeURIComponent(isbn)}`);
    } else if (book.title) {
      push('Goodreads', `https://www.goodreads.com/search?q=${encodeURIComponent(book.title)}`);
    }

    const google = byType('google');
    if (google) {
      push('Google Books', identifierUrl('google', google.val));
    } else if (isbnClean) {
      push('Google Books', `https://books.google.com/books?vid=ISBN${encodeURIComponent(isbnClean)}`);
    } else if (titleQuery) {
      push('Google Books', `https://www.google.com/search?tbm=bks&q=${encodeURIComponent(titleQuery)}`);
    }

    if (isbnClean) {
      push('ISBN', `https://www.worldcat.org/isbn/${encodeURIComponent(isbnClean)}`);
    }

    for (const id of ids) {
      const t = (id.id_type || '').toLowerCase();
      if (['amazon', 'asin', 'goodreads', 'google', 'isbn', 'isbn10', 'isbn13'].includes(t) || t.startsWith('amazon_')) continue;
      const url = identifierUrl(id.id_type, id.val);
      if (url) push(ID_LABELS[t] ?? id.id_type, url);
    }
    return links;
  });

  function formatPubDate(raw: string | null | undefined): string {
    const s = (raw || '').trim();
    if (!s) return '';
    const m = s.match(/^(\d{4})-(\d{2})-(\d{2})/);
    if (!m) return s;
    const year = Number(m[1]);
    if (year <= 101) return '';
    const date = new Date(Date.UTC(year, Number(m[2]) - 1, Number(m[3])));
    if (Number.isNaN(date.getTime())) return s;
    const locale = (i18nState.locale || 'en').replace(/_/g, '-');
    try {
      return new Intl.DateTimeFormat(locale, { day: 'numeric', month: 'short', year: 'numeric', timeZone: 'UTC' }).format(date);
    } catch {
      return `${m[3]}/${m[2]}/${m[1]}`;
    }
  }

  const pubDateText = $derived(formatPubDate(book.pubdate));

  function languageLabel(code: string): string {
    const raw = (code || '').trim();
    if (!raw) return raw;
    const locale = (i18nState.locale || 'en').replace(/_/g, '-');
    try {
      const display = new Intl.DisplayNames([locale], { type: 'language', fallback: 'none' });
      const name = display.of(raw);
      if (name && name.toLowerCase() !== raw.toLowerCase()) return name;
    } catch {
      // fall through to lookup table
    }
    const lower = raw.toLowerCase();
    if (langNames[lower]) return langNames[lower];
    const base = lower.split(/[-_]/)[0];
    return langNames[base] ?? raw;
  }

  const hasMetaCard = $derived(
    book.publishers.length > 0 ||
      !!pubDateText ||
      book.languages.length > 0 ||
      !!isbnValue ||
      book.tags.length > 0
  );

  function openEdit() {
    title = book.title;
    authors = book.authors.map((a) => a.name).join(', ');
    tags = book.tags.map((t) => t.name).join(', ');
    series = book.series?.name || '';
    seriesIndex = book.series_index || 1;
    publisher = book.publishers[0]?.name || '';
    languages = book.languages.join(', ');
    rating = book.rating ? Math.round(book.rating / 2) : 0;
    comments = book.comments || '';
    editing = true;
  }

  async function doUploadCover(e: Event) {
    const file = (e.currentTarget as HTMLInputElement).files?.[0];
    if (!file) return;
    try {
      await api.uploadCover(book.id, file);
      coverVer = Date.now();
      notify('success', 'Cover updated');
      onChanged();
    } catch (err) {
      notify('error', err instanceof Error ? err.message : 'Cover upload failed');
    }
  }

  async function doConvert() {
    if (!convertFrom || !convertTo || convertFrom === convertTo) return;
    try {
      await api.convertBook(book.id, convertFrom, convertTo, convertEngine);
      notify('info', `Conversion queued (${convertFrom.toUpperCase()} → ${convertTo.toUpperCase()} via ${convertEngine}). Check Admin → Tasks.`);
    } catch (err) {
      notify('error', err instanceof Error ? err.message : 'Convert failed');
    }
  }

  async function applyMetadataFields(fields: Partial<{
    title: string;
    authors: string;
    publisher: string;
    tags: string;
    languages: string;
    rating: number;
    comments: string;
    coverUrl: string;
  }>) {
    if (!editing) openEdit();
    if (fields.title !== undefined) title = fields.title;
    if (fields.authors !== undefined) authors = fields.authors;
    if (fields.publisher !== undefined) publisher = fields.publisher;
    if (fields.tags !== undefined) tags = fields.tags;
    if (fields.languages !== undefined) languages = fields.languages;
    if (fields.rating !== undefined) rating = fields.rating;
    if (fields.comments !== undefined) comments = fields.comments;
    if (fields.coverUrl) {
      try {
        await api.applyCoverUrl(book.id, fields.coverUrl);
        coverVer = Date.now();
        notify('success', 'Cover downloaded & updated');
        onChanged();
      } catch (err) {
        notify('error', err instanceof Error ? err.message : 'Cover download failed');
      }
    }
  }

  async function loadSuggest(kind: string, raw: string) {
    const last = raw.split(',').pop()?.trim() || '';
    if (last.length < 1) {
      suggestions = { kind: '', items: [] };
      return;
    }
    try {
      const items = await api.suggest(kind, last);
      suggestions = { kind, items };
    } catch {
      suggestions = { kind: '', items: [] };
    }
  }

  function applySuggest(kind: string, value: string) {
    const appendCsv = (cur: string) => {
      const parts = cur.split(',').map((s) => s.trim()).filter(Boolean);
      if (parts.length > 0) parts[parts.length - 1] = value;
      else parts.push(value);
      return parts.join(', ');
    };
    if (kind === 'authors') authors = appendCsv(authors);
    if (kind === 'tags') tags = appendCsv(tags);
    if (kind === 'series') series = value;
    if (kind === 'publishers') publisher = value;
    suggestions = { kind: '', items: [] };
  }

  async function saveEdit() {
    saving = true;
    try {
      await api.updateBook(book.id, {
        title,
        authors: authors.split(',').map((s) => s.trim()).filter(Boolean),
        tags: tags.split(',').map((s) => s.trim()).filter(Boolean),
        series: series.trim() || null,
        series_index: Number(seriesIndex) || 1,
        publisher: publisher.trim() || null,
        languages: languages.split(',').map((s) => s.trim()).filter(Boolean),
        rating: rating > 0 ? rating * 2 : null,
        comments: comments || null,
        pubdate: book.pubdate || null,
      });
      if (customCols.length > 0) {
        await api.saveCustomColumns(
          book.id,
          customCols.map((c) => ({ id: c.id, datatype: c.datatype, value: c.value }))
        );
      }
      notify('success', 'Metadata saved');
      editing = false;
      onChanged();
    } catch (e) {
      notify('error', e instanceof Error ? e.message : 'Save failed');
    } finally {
      saving = false;
    }
  }

  async function doToggleRead() {
    try {
      const res = await api.toggleRead(book.id);
      notify('info', res.read ? 'Marked as Read' : 'Marked as Unread');
      onChanged();
    } catch (e) {
      notify('error', e instanceof Error ? e.message : 'Failed');
    }
  }

  async function doToggleArchive() {
    try {
      const res = await api.toggleArchived(book.id);
      notify('info', res.archived ? 'Book archived' : 'Removed from archive');
      onChanged();
    } catch (e) {
      notify('error', e instanceof Error ? e.message : 'Failed');
    }
  }

  async function doAddShelf(shelfId: number) {
    try {
      await api.addBookToShelf(shelfId, book.id);
      const name = shelves.find((s) => s.id === shelfId)?.name || 'shelf';
      notify('success', `Added to "${name}"`);
    } catch (e) {
      notify('error', e instanceof Error ? e.message : 'Failed');
    }
  }

  async function doSendEmail() {
    const fmt = book.formats[0]?.format;
    if (!fmt) return;
    try {
      const res = await api.sendBookEmail(book.id, fmt);
      if (res.ok) notify('success', `Sending ${fmt} to eReader`);
      else notify('error', 'Failed to send email');
    } catch (e) {
      notify('error', e instanceof Error ? e.message : 'Failed');
    }
  }

  async function doDelete() {
    if (!confirm(`Delete "${book.title}" permanently?`)) return;
    try {
      await api.deleteBook(book.id);
      notify('success', 'Book deleted');
      onChanged();
      onClose();
    } catch (e) {
      notify('error', e instanceof Error ? e.message : 'Delete failed');
    }
  }
</script>

<div class="space-y-5">
  <!-- Top Page Header (matches Admin & Profile pages) -->
  <div class="flex flex-wrap items-center justify-between gap-3 pb-4 border-b sr-border">
    <div class="flex items-center gap-3 min-w-0">
      <button
        type="button"
        onclick={onClose}
        class="sr-btn-secondary inline-flex items-center gap-1.5 px-3.5 py-2 text-sm font-medium rounded-xl shrink-0"
      >
        ← {tr('Back to Library')}
      </button>
      <div class="min-w-0 hidden sm:block">
        <div class="font-editorial text-lg font-bold truncate">{editing ? 'Edit Metadata' : book.title}</div>
        {#if !editing}
          <div class="text-xs sr-muted truncate">{book.authors.map((a) => a.name).join(', ') || tr('Unknown Author')}</div>
        {/if}
      </div>
    </div>
    <div class="flex items-center gap-2 shrink-0">
      {#if canEdit}
        <button type="button" onclick={() => (showMetaModal = true)} class="sr-btn-secondary inline-flex items-center gap-1.5 px-3 py-2 text-xs font-semibold rounded-xl sr-accent-text">
          <Icons name="search" class="w-3.5 h-3.5" /> Fetch Metadata
        </button>
      {/if}
      {#if canEdit && !editing}
        <button type="button" onclick={openEdit} class="sr-btn-secondary inline-flex items-center gap-1.5 px-3 py-2 text-xs font-semibold rounded-xl">
          <Icons name="edit" class="w-3.5 h-3.5" /> Edit
        </button>
      {:else if editing}
        <button type="button" onclick={() => (editing = false)} class="sr-btn-secondary px-3 py-2 text-xs font-semibold rounded-xl">
          {tr('Cancel')}
        </button>
      {/if}
    </div>
  </div>

  <div class="sr-card p-5 sm:p-6 max-w-5xl">
      {#if !editing}
        <!-- Compact Editorial Hero: Fixed-size Cover + Details -->
        <div class="flex flex-col sm:flex-row gap-5 sm:gap-6 items-start">
          <div class="w-40 sm:w-44 md:w-48 mx-auto sm:mx-0 shrink-0 space-y-2">
            <img
              src="/cover/{book.id}{coverVer ? `?v=${coverVer}` : ''}"
              alt={book.title}
              class="w-full cover-aspect object-cover rounded-xl shadow-md border sr-border bg-[var(--sr-surface-alt)]"
            />
            {#if canEdit && canUpload}
              <input bind:this={coverInput} type="file" accept="image/*" class="hidden" onchange={doUploadCover} />
              <button
                type="button"
                onclick={() => coverInput?.click()}
                class="sr-btn-secondary w-full px-2.5 py-1.5 text-[11px] font-semibold rounded-xl"
              >
                {tr('Upload New Cover')}
              </button>
            {/if}
          </div>

          <div class="flex-1 min-w-0 w-full space-y-3.5">
            <!-- Title, Author & Status Badges -->
            <div class="space-y-1.5">
              <h2 class="font-editorial text-2xl sm:text-[28px] font-bold leading-tight">{book.title}</h2>
              <p class="sr-muted text-sm sm:text-base">
                {#if book.authors.length > 0}
                  {#each book.authors as a, idx}
                    {#if onApplyFilter}
                      <button
                        type="button"
                        onclick={() => onApplyFilter?.({ authorIds: [String(a.id)] })}
                        title={tr('Filter by this author')}
                        class="cursor-pointer hover:text-[var(--sr-accent-text)] hover:underline underline-offset-2 transition-colors"
                      >{a.name}</button>
                    {:else}
                      <span>{a.name}</span>
                    {/if}{#if idx < book.authors.length - 1}, {/if}
                  {/each}
                {:else}
                  {tr('Unknown Author')}
                {/if}
              </p>
              {#if book.rating || book.series || isRead || isArchived}
                <div class="flex flex-wrap gap-1.5 pt-1 text-[11px]">
                  {#if book.rating}
                    <span class="px-2 py-0.5 rounded-full bg-amber-100 text-amber-800 dark:bg-amber-900/40 dark:text-amber-300 font-semibold">
                      {'★'.repeat(Math.round(book.rating / 2))}
                    </span>
                  {/if}
                  {#if book.series}
                    {#if onApplyFilter}
                      <button
                        type="button"
                        onclick={() => onApplyFilter?.({ seriesIds: [String(book.series!.id)] })}
                        title={tr('Filter by this series')}
                        class="px-2 py-0.5 rounded-full sr-badge-accent font-medium cursor-pointer hover:brightness-95 hover:ring-1 hover:ring-[var(--sr-accent)] transition"
                      >
                        {book.series.name} #{book.series_index}
                      </button>
                    {:else}
                      <span class="px-2 py-0.5 rounded-full sr-badge-accent font-medium">
                        {book.series.name} #{book.series_index}
                      </span>
                    {/if}
                  {/if}
                  {#if isRead}
                    <span class="px-2 py-0.5 rounded-full bg-emerald-100 text-emerald-800 dark:bg-emerald-900/40 dark:text-emerald-300 font-semibold">{tr('Read')}</span>
                  {/if}
                  {#if isArchived}
                    <span class="px-2 py-0.5 rounded-full sr-card-alt border sr-border sr-muted font-medium">{tr('Archived')}</span>
                  {/if}
                </div>
              {/if}
            </div>

            <!-- Reading Progress Bar -->
            {#if displayProgress > 0}
              <div class="rounded-xl border sr-border bg-[var(--sr-surface-alt)]/55 px-3 py-2 space-y-1.5">
                <div class="flex items-center justify-between gap-2 text-xs">
                  <span class="font-medium sr-muted truncate">
                    {isRead ? tr('Finished') : tr('Reading progress')}{#if syncedDevice} · <span class="font-normal">{syncedDevice}</span>{/if}
                  </span>
                  <span class="font-semibold shrink-0 {isRead ? 'text-emerald-700 dark:text-emerald-400' : 'text-amber-700 dark:text-amber-400'}">
                    {displayProgress}%
                  </span>
                </div>
                <div class="h-1.5 rounded-full bg-[#e5dccd] dark:bg-[#312b24] overflow-hidden">
                  <div
                    class="h-full rounded-full transition-all duration-300 {isRead ? 'bg-emerald-500' : 'bg-amber-500'}"
                    style="width: {displayProgress}%"
                  ></div>
                </div>
              </div>
            {/if}

            <!-- Primary Read & Download Row -->
            {#if book.formats.length > 0 && (canView || canDownload)}
              <div class="flex flex-wrap items-center gap-2">
                {#each book.formats as f, idx}
                  {#if canView}
                    <button
                      type="button"
                      onclick={() => {
                        const fmt = f.format.toLowerCase();
                        if (onRead) onRead(book, fmt);
                        else window.location.href = `/read/${book.id}/${fmt}`;
                      }}
                      class="{idx === 0 ? 'sr-accent-btn' : 'sr-btn-secondary'} inline-flex items-center gap-1.5 px-3.5 py-2 text-xs font-semibold rounded-xl"
                    >
                      <Icons name="book" class="w-3.5 h-3.5" />
                      <span>{displayProgress > 0 && !isRead && idx === 0 ? tr('Resume') : tr('Read Book')} ({f.format})</span>
                    </button>
                  {/if}
                  {#if canDownload}
                    <a
                      href="/download/{book.id}/{f.format.toLowerCase()}"
                      class="sr-btn-secondary inline-flex items-center gap-1.5 px-3 py-2 text-xs font-medium rounded-xl"
                      title="{tr('Download')} {f.format}"
                    >
                      <Icons name="download" class="w-3.5 h-3.5" />
                      <span>{f.format} · {formatBytes(f.uncompressed_size)}</span>
                    </a>
                  {/if}
                {/each}
              </div>
            {/if}

            <!-- Quick Personal & Library Actions -->
            {#if isLoggedIn}
              <div class="flex flex-wrap items-center gap-1.5 pt-2.5 border-t sr-border">
                <button
                  type="button"
                  onclick={doToggleRead}
                  class="inline-flex items-center gap-1.5 px-2.5 py-1.5 text-xs font-medium rounded-xl border transition {isRead ? 'sr-chip-active border-transparent' : 'sr-btn-secondary'}"
                >
                  <Icons name="check" class="w-3.5 h-3.5" /> {isRead ? tr('Mark Unread') : tr('Mark Read')}
                </button>
                <button
                  type="button"
                  onclick={doToggleArchive}
                  class="inline-flex items-center gap-1.5 px-2.5 py-1.5 text-xs font-medium rounded-xl border transition {isArchived ? 'sr-chip-active border-transparent' : 'sr-btn-secondary'}"
                >
                  <Icons name="archive" class="w-3.5 h-3.5" /> {isArchived ? tr('Unarchive') : tr('Archive')}
                </button>

                {#if ownLibTarget}
                  <button
                    type="button"
                    onclick={() => (inOwnLib ? doRemoveLibrary(ownLibTarget.id) : doAddLibrary(ownLibTarget.id))}
                    class="inline-flex items-center gap-1.5 px-2.5 py-1.5 text-xs font-medium rounded-xl border transition {inOwnLib ? 'sr-badge-accent border-[var(--sr-accent)]' : 'sr-btn-secondary'}"
                    title={inOwnLib ? tr('Remove from My Library') : tr('Add to My Library')}
                  >
                    <Icons name={inOwnLib ? 'check' : 'home'} class="w-3.5 h-3.5" />
                    <span>{inOwnLib ? tr('In My Library') : `+ ${tr('My Library')}`}</span>
                  </button>
                {/if}

                {#if isAdmin && sharedLibTargets.length > 0}
                  <select
                    onchange={(e) => {
                      const val = Number((e.currentTarget as HTMLSelectElement).value);
                      if (val > 0) doAddLibrary(val);
                      (e.currentTarget as HTMLSelectElement).value = '';
                    }}
                    class="sr-input px-2.5 py-1.5 text-xs cursor-pointer"
                    aria-label={tr('Add to Shared Library')}
                  >
                    <option value="">+ {tr('Shared Library')}…</option>
                    {#each sharedLibTargets as t (t.id)}
                      <option value={t.id}>{t.icon ? `${t.icon} ` : ''}{t.name}</option>
                    {/each}
                  </select>
                {/if}

                {#if shelves.length > 0}
                  <select
                    onchange={(e) => {
                      const val = Number((e.currentTarget as HTMLSelectElement).value);
                      if (val > 0) doAddShelf(val);
                      (e.currentTarget as HTMLSelectElement).value = '';
                    }}
                    class="sr-input px-2.5 py-1.5 text-xs cursor-pointer"
                    aria-label={tr('Add to Shelf')}
                  >
                    <option value="">+ {tr('Shelf')}…</option>
                    {#each shelves as s}
                      <option value={s.id}>{s.name}</option>
                    {/each}
                  </select>
                {/if}

                {#if mailConfigured && book.formats.length > 0}
                  <button
                    type="button"
                    onclick={doSendEmail}
                    class="sr-btn-secondary inline-flex items-center gap-1.5 px-2.5 py-1.5 text-xs font-medium rounded-xl sr-accent-text"
                  >
                    <Icons name="mail" class="w-3.5 h-3.5" /> {tr('Send to eReader')}
                  </button>
                {/if}
              </div>

              {#if visibleBookLibs.length > 0}
                <div class="flex flex-wrap items-center gap-1.5">
                  <span class="text-[11px] sr-muted">{tr('Libraries')}:</span>
                  {#each visibleBookLibs as lib (lib.id)}
                    <span class="inline-flex items-center gap-1 px-2 py-0.5 text-[11px] rounded-full sr-badge-accent font-medium">
                      <Icons name={lib.kind === 'own' ? 'home' : 'layers'} class="w-3 h-3 opacity-80" />
                      <span>{lib.kind === 'own' ? tr('My Library') : lib.name}</span>
                      {#if lib.can_change && (lib.kind === 'own' || isAdmin)}
                        <button
                          type="button"
                          onclick={() => doRemoveLibrary(lib.id)}
                          class="opacity-65 hover:opacity-100 hover:text-rose-600 font-bold"
                          title={tr('Remove from library')}
                          aria-label={tr('Remove from library')}
                        >×</button>
                      {/if}
                    </span>
                  {/each}
                </div>
              {/if}
            {/if}

            <!-- Compact Metadata Grid -->
            {#if hasMetaCard}
              <div class="rounded-xl border sr-border bg-[var(--sr-surface-alt)]/45 divide-y sr-border text-xs overflow-hidden">
                {#if book.publishers.length > 0 || pubDateText}
                  <div class="grid grid-cols-1 sm:grid-cols-2 divide-y sm:divide-y-0 sm:divide-x sr-border">
                    {#if book.publishers.length > 0}
                      <div class="flex items-center gap-2 px-3 py-2 min-w-0">
                        <span class="inline-flex items-center gap-1 sr-muted font-medium shrink-0">
                          <Icons name="building" class="w-3.5 h-3.5" /> {tr('Publisher')}:
                        </span>
                        <span class="truncate font-medium">
                          {#each book.publishers as p, idx}
                            {#if onApplyFilter}
                              <button
                                type="button"
                                onclick={() => onApplyFilter?.({ publisherIds: [String(p.id)] })}
                                title={tr('Filter by this publisher')}
                                class="cursor-pointer hover:text-[var(--sr-accent-text)] hover:underline underline-offset-2 transition-colors"
                              >{p.name}</button>
                            {:else}
                              <span>{p.name}</span>
                            {/if}{#if idx < book.publishers.length - 1}, {/if}
                          {/each}
                        </span>
                      </div>
                    {/if}
                    {#if pubDateText}
                      <div class="flex items-center gap-2 px-3 py-2 min-w-0">
                        <span class="inline-flex items-center gap-1 sr-muted font-medium shrink-0">
                          <Icons name="clock" class="w-3.5 h-3.5" /> {tr('Published')}:
                        </span>
                        <span class="truncate font-medium">{pubDateText}</span>
                      </div>
                    {/if}
                  </div>
                {/if}
                {#if book.languages.length > 0 || isbnValue}
                  <div class="grid grid-cols-1 sm:grid-cols-2 divide-y sm:divide-y-0 sm:divide-x sr-border">
                    {#if book.languages.length > 0}
                      <div class="flex items-center gap-2 px-3 py-2 min-w-0">
                        <span class="inline-flex items-center gap-1 sr-muted font-medium shrink-0">
                          <Icons name="globe" class="w-3.5 h-3.5" /> {tr('Language')}:
                        </span>
                        <span class="truncate font-medium">
                          {#each book.languages as lang, idx}
                            {#if onApplyFilter}
                              <button
                                type="button"
                                onclick={() => onApplyFilter?.({ languageCode: lang })}
                                title={tr('Filter by this language')}
                                class="cursor-pointer hover:text-[var(--sr-accent-text)] hover:underline underline-offset-2 transition-colors"
                              >{languageLabel(lang)}</button>
                            {:else}
                              <span>{languageLabel(lang)}</span>
                            {/if}{#if idx < book.languages.length - 1}, {/if}
                          {/each}
                        </span>
                      </div>
                    {/if}
                    {#if isbnValue}
                      <div class="flex items-center gap-2 px-3 py-2 min-w-0">
                        <span class="inline-flex items-center gap-1 sr-muted font-medium shrink-0">
                          <Icons name="hash" class="w-3.5 h-3.5" /> ISBN:
                        </span>
                        <span class="font-mono text-[11px] truncate">{isbnValue}</span>
                      </div>
                    {/if}
                  </div>
                {/if}
                {#if book.tags.length > 0}
                  <div class="flex items-start gap-2 px-3 py-2">
                    <span class="inline-flex items-center gap-1 sr-muted font-medium shrink-0 pt-0.5">
                      <Icons name="tag" class="w-3.5 h-3.5" /> {tr('Tags')}:
                    </span>
                    <div class="flex-1 min-w-0 flex flex-wrap gap-1.5">
                      {#each book.tags as t}
                        {#if onApplyFilter}
                          <button
                            type="button"
                            onclick={() => onApplyFilter?.({ tagIds: [String(t.id)] })}
                            title={tr('Filter by this tag')}
                            class="px-2 py-0.5 text-[11px] rounded-md bg-[var(--sr-surface)] border sr-border cursor-pointer hover:border-[var(--sr-accent)] hover:text-[var(--sr-accent-text)] hover:bg-[var(--sr-accent-soft)] transition-colors"
                          >
                            {t.name}
                          </button>
                        {:else}
                          <span class="px-2 py-0.5 text-[11px] rounded-md bg-[var(--sr-surface)] border sr-border">
                            {t.name}
                          </span>
                        {/if}
                      {/each}
                    </div>
                  </div>
                {/if}
              </div>
            {/if}

            {#if customCols.some((c) => c.value)}
              <div class="flex flex-wrap gap-x-4 gap-y-1 text-xs">
                {#each customCols.filter((c) => c.value) as c}
                  <div><span class="sr-muted">{c.name}:</span> <span class="font-medium">{c.value}</span></div>
                {/each}
              </div>
            {/if}
          </div>
        </div>

        <!-- Description (full width below hero for balanced reading) -->
        {#if book.comments}
          <div class="mt-5 pt-4 border-t sr-border space-y-1.5">
            <div class="text-[11px] font-semibold uppercase tracking-wide sr-muted">{tr('Description')}</div>
            <div class="prose prose-sm dark:prose-invert max-w-none leading-relaxed whitespace-pre-line">
              {@html book.comments}
            </div>
          </div>
        {/if}

        <!-- External Links & Convert (compact footer row) -->
        {#if bookLinks.length > 0 || (canEdit && book.formats.length > 0)}
          <div class="mt-5 pt-4 border-t sr-border space-y-3">
            {#if bookLinks.length > 0}
              <div class="flex flex-wrap items-center gap-1.5">
                <span class="inline-flex items-center gap-1 text-[11px] sr-muted font-medium mr-1">
                  <Icons name="external" class="w-3.5 h-3.5" /> {tr('Links')}:
                </span>
                {#each bookLinks as link}
                  <a
                    href={link.url}
                    target="_blank"
                    rel="noopener noreferrer"
                    title={`${tr('Open in')} ${link.label}`}
                    class="sr-btn-secondary inline-flex items-center gap-1 px-2.5 py-1 text-[11px] font-medium rounded-lg"
                  >
                    {link.label}
                    <Icons name="external" class="w-3 h-3 opacity-60" />
                  </a>
                {/each}
              </div>
            {/if}

            {#if canEdit && book.formats.length > 0}
              <details class="text-xs">
                <summary class="cursor-pointer select-none inline-flex items-center gap-1.5 text-[11px] font-semibold uppercase tracking-wide sr-muted hover:text-[var(--sr-ink)]">
                  <span>{tr('Convert Format')}</span>
                </summary>
                <div class="mt-2 flex flex-wrap items-center gap-2">
                  <select bind:value={convertFrom} class="sr-input px-2.5 py-1.5 text-xs">
                    {#each book.formats as f}<option value={f.format.toLowerCase()}>{f.format}</option>{/each}
                  </select>
                  <span class="sr-muted">→</span>
                  <select bind:value={convertTo} class="sr-input px-2.5 py-1.5 text-xs">
                    {#each ['epub', 'kfx', 'kepub', 'azw3', 'mobi', 'pdf', 'fb2', 'md', 'txt'] as fmt}
                      <option value={fmt}>{fmt.toUpperCase()}</option>
                    {/each}
                  </select>
                  <select bind:value={convertEngine} class="sr-input px-2.5 py-1.5 text-xs" title={tr('Conversion engine')}>
                    <option value="auto">{tr('Auto')}</option>
                    <option value="boko">{tr('boko (Built-in)')}</option>
                    <option value="calibre">Calibre</option>
                  </select>
                  <button type="button" onclick={doConvert} class="sr-accent-btn px-3.5 py-1.5 text-xs font-semibold rounded-xl">{tr('Convert')}</button>
                </div>
              </details>
            {/if}
          </div>
        {/if}

        <!-- Similar Books -->
        {#if canFindSimilar && (similarLoading || similarBooks.length > 0)}
          <div class="mt-5 pt-4 border-t sr-border space-y-3">
            <div class="flex flex-wrap items-center justify-between gap-2">
              <div class="min-w-0">
                <div class="text-[11px] font-semibold uppercase tracking-wide sr-muted flex items-center gap-1.5">
                  <Icons name="layers" class="w-3.5 h-3.5" />
                  <span>{tr('Similar Books')}</span>
                </div>
                {#if similarBasis === 'tags'}
                  <p class="text-[11px] sr-muted mt-0.5">{tr('Based on shared tags')}</p>
                {:else if similarBasis === 'author'}
                  <p class="text-[11px] sr-muted mt-0.5">{tr('By the same author')}</p>
                {:else if similarBasis === 'series'}
                  <p class="text-[11px] sr-muted mt-0.5">{tr('From the same series')}</p>
                {/if}
              </div>
              {#if onApplyFilter}
                <button
                  type="button"
                  onclick={filterAllSimilar}
                  class="sr-btn-secondary inline-flex items-center gap-1.5 px-3 py-1.5 text-[11px] font-semibold rounded-xl cursor-pointer shrink-0"
                >
                  <Icons name="search" class="w-3.5 h-3.5" />
                  <span>{tr('View all similar')}</span>
                </button>
              {/if}
            </div>

            {#if similarLoading}
              <div class="grid grid-cols-2 sm:grid-cols-3 lg:grid-cols-6 gap-2.5">
                {#each Array(6) as _}
                  <div class="rounded-xl border sr-border bg-[var(--sr-surface-alt)]/40 overflow-hidden animate-pulse">
                    <div class="aspect-[2/3] bg-[var(--sr-surface-alt)]"></div>
                    <div class="p-2 space-y-1.5">
                      <div class="h-2.5 rounded bg-[var(--sr-surface-alt)] w-4/5"></div>
                      <div class="h-2 rounded bg-[var(--sr-surface-alt)] w-1/2"></div>
                    </div>
                  </div>
                {/each}
              </div>
            {:else}
              <div class="grid grid-cols-2 sm:grid-cols-3 lg:grid-cols-6 gap-2.5">
                {#each similarBooks as sb (sb.id)}
                  <button
                    type="button"
                    onclick={() => {
                      if (onOpenBook) onOpenBook(sb);
                    }}
                    class="group text-left rounded-xl border sr-border bg-[var(--sr-surface)] hover:border-[var(--sr-accent)] hover:shadow-sm transition overflow-hidden flex flex-col cursor-pointer"
                  >
                    <div class="aspect-[2/3] w-full bg-[var(--sr-surface-alt)] overflow-hidden relative">
                      {#if sb.has_cover}
                        <img
                          src={`/cover/${sb.id}`}
                          alt={sb.title}
                          loading="lazy"
                          class="w-full h-full object-cover group-hover:scale-[1.03] transition-transform duration-200"
                        />
                      {:else}
                        <div class="w-full h-full flex items-center justify-center p-2 text-center font-editorial text-xs sr-muted">
                          {sb.title}
                        </div>
                      {/if}
                    </div>
                    <div class="p-2 min-w-0 flex-1 flex flex-col justify-between gap-0.5">
                      <div class="text-xs font-semibold leading-snug line-clamp-2 group-hover:text-[var(--sr-accent-text)] transition-colors">
                        {sb.title}
                      </div>
                      <div class="text-[10px] sr-muted truncate">
                        {sb.authors.map((a) => a.name).join(', ') || tr('Unknown Author')}
                      </div>
                    </div>
                  </button>
                {/each}
              </div>
            {/if}
          </div>
        {/if}
      {:else}
        <form class="space-y-4" onsubmit={(e) => { e.preventDefault(); saveEdit(); }}>
          <div class="grid grid-cols-1 sm:grid-cols-2 gap-4">
            <div class="sm:col-span-2">
              <label for="bm-title" class="block text-xs font-medium mb-1">{tr('Title')}</label>
              <input id="bm-title" bind:value={title} required class="w-full px-3 py-2 text-sm rounded-lg border border-stone-300 dark:border-stone-700 bg-white dark:bg-stone-800" />
            </div>
            <div class="relative">
              <label for="bm-auth" class="block text-xs font-medium mb-1">{tr('Authors (comma-separated)')}</label>
              <input id="bm-auth" bind:value={authors} oninput={() => loadSuggest('authors', authors)} class="w-full px-3 py-2 text-sm rounded-lg border border-stone-300 dark:border-stone-700 bg-white dark:bg-stone-800" />
              {#if suggestions.kind === 'authors' && suggestions.items.length > 0}
                <div class="absolute z-10 w-full mt-1 rounded-lg bg-white dark:bg-stone-800 border border-stone-200 dark:border-stone-700 shadow-lg max-h-40 overflow-y-auto">
                  {#each suggestions.items as s}
                    <button type="button" onclick={() => applySuggest('authors', s)} class="w-full text-left px-3 py-1.5 text-sm hover:bg-orange-50 dark:hover:bg-stone-700">{s}</button>
                  {/each}
                </div>
              {/if}
            </div>
            <div>
              <label for="bm-tags" class="block text-xs font-medium mb-1">{tr('Tags')}</label>
              <TagPicker id="bm-tags" bind:value={tags} suggestKind="tags" placeholder={tr('Type to search or add tag…')} />
            </div>
            <div class="relative">
              <label for="bm-series" class="block text-xs font-medium mb-1">{tr('Series')}</label>
              <input id="bm-series" bind:value={series} oninput={() => loadSuggest('series', series)} class="w-full px-3 py-2 text-sm rounded-lg border border-stone-300 dark:border-stone-700 bg-white dark:bg-stone-800" />
              {#if suggestions.kind === 'series' && suggestions.items.length > 0}
                <div class="absolute z-10 w-full mt-1 rounded-lg bg-white dark:bg-stone-800 border border-stone-200 dark:border-stone-700 shadow-lg max-h-40 overflow-y-auto">
                  {#each suggestions.items as s}
                    <button type="button" onclick={() => applySuggest('series', s)} class="w-full text-left px-3 py-1.5 text-sm hover:bg-orange-50 dark:hover:bg-stone-700">{s}</button>
                  {/each}
                </div>
              {/if}
            </div>
            <div>
              <label for="bm-sidx" class="block text-xs font-medium mb-1">{tr('Series Index')}</label>
              <input id="bm-sidx" type="number" step="0.1" bind:value={seriesIndex} class="w-full px-3 py-2 text-sm rounded-lg border border-stone-300 dark:border-stone-700 bg-white dark:bg-stone-800" />
            </div>
            <div class="relative">
              <label for="bm-pub" class="block text-xs font-medium mb-1">{tr('Publisher')}</label>
              <input id="bm-pub" bind:value={publisher} oninput={() => loadSuggest('publishers', publisher)} class="w-full px-3 py-2 text-sm rounded-lg border border-stone-300 dark:border-stone-700 bg-white dark:bg-stone-800" />
              {#if suggestions.kind === 'publishers' && suggestions.items.length > 0}
                <div class="absolute z-10 w-full mt-1 rounded-lg bg-white dark:bg-stone-800 border border-stone-200 dark:border-stone-700 shadow-lg max-h-40 overflow-y-auto">
                  {#each suggestions.items as s}
                    <button type="button" onclick={() => applySuggest('publishers', s)} class="w-full text-left px-3 py-1.5 text-sm hover:bg-orange-50 dark:hover:bg-stone-700">{s}</button>
                  {/each}
                </div>
              {/if}
            </div>
            <div>
              <label for="bm-lang" class="block text-xs font-medium mb-1">{tr('Languages')}</label>
              <LanguagePicker id="bm-lang" bind:value={languages} multiple />
            </div>
            <div>
              <label for="bm-rate" class="block text-xs font-medium mb-1">{tr('Rating (0–5 stars)')}</label>
              <select id="bm-rate" bind:value={rating} class="w-full px-3 py-2 text-sm rounded-lg border border-stone-300 dark:border-stone-700 bg-white dark:bg-stone-800">
                <option value={0}>{tr('No Rating')}</option>
                <option value={1}>★ (1)</option>
                <option value={2}>★★ (2)</option>
                <option value={3}>★★★ (3)</option>
                <option value={4}>★★★★ (4)</option>
                <option value={5}>★★★★★ (5)</option>
              </select>
            </div>
            <div class="sm:col-span-2">
              <label for="bm-cmt" class="block text-xs font-medium mb-1">{tr('Description')}</label>
              <RichEditor id="bm-cmt" bind:value={comments} />
            </div>
            {#each customCols as cc}
              <div>
                <label for="cc-{cc.id}" class="block text-xs font-medium mb-1">{cc.name} <span class="text-stone-400">({cc.datatype})</span></label>
                <input id="cc-{cc.id}" bind:value={cc.value} class="w-full px-3 py-2 text-sm rounded-lg border border-stone-300 dark:border-stone-700 bg-white dark:bg-stone-800" />
              </div>
            {/each}
          </div>
          <div class="flex items-center justify-between gap-2 pt-3 border-t sr-border">
            <div>
              {#if canDelete}
                <button type="button" onclick={doDelete} class="inline-flex items-center gap-1.5 px-3.5 py-2 text-sm font-medium rounded-xl border border-rose-300 text-rose-600 dark:border-rose-800 dark:text-rose-400 hover:bg-rose-50 dark:hover:bg-rose-950/40">
                  <Icons name="trash" class="w-4 h-4" /> {tr('Delete')}
                </button>
              {/if}
            </div>
            <div class="flex items-center gap-2">
              <button type="button" onclick={() => (editing = false)} class="sr-btn-secondary px-4 py-2 text-sm font-medium rounded-xl">{tr('Cancel')}</button>
              <button type="submit" disabled={saving} class="sr-accent-btn px-5 py-2 text-sm font-medium rounded-xl disabled:opacity-50">
                {saving ? tr('Saving…') : tr('Save Changes')}
              </button>
            </div>
          </div>
        </form>
      {/if}
  </div>
</div>

{#if showMetaModal}
  <MetadataModal
    {book}
    canUploadCover={canEdit && canUpload}
    onClose={() => (showMetaModal = false)}
    onApply={applyMetadataFields}
    {notify}
  />
{/if}
