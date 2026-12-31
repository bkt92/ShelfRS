import type {
  AdminOverview,
  Book,
  BootstrapData,
  CatalogResponse,
  FacetItem,
  OidcConfig,
  SafeConfig,
  Shelf,
  TaskInfo,
  User,
} from './types';

export interface UploadProgress {
  loaded: number;
  total: number;
  percent: number;
}

function postFormWithProgress<T>(
  url: string,
  fd: FormData,
  opts: { onProgress?: (p: UploadProgress) => void; signal?: AbortSignal; timeoutMs?: number } = {}
): Promise<T> {
  return new Promise<T>((resolve, reject) => {
    const xhr = new XMLHttpRequest();
    xhr.open('POST', url, true);
    xhr.withCredentials = true;
    xhr.timeout = opts.timeoutMs ?? 120_000;

    const onAbort = () => xhr.abort();
    opts.signal?.addEventListener('abort', onAbort, { once: true });

    const cleanup = () => {
      opts.signal?.removeEventListener('abort', onAbort);
    };

    xhr.upload.onprogress = (ev) => {
      if (ev.lengthComputable && opts.onProgress) {
        opts.onProgress({
          loaded: ev.loaded,
          total: ev.total,
          percent: Math.min(100, Math.round((ev.loaded / ev.total) * 100)),
        });
      }
    };
    xhr.onload = () => {
      cleanup();
      const ct = xhr.getResponseHeader('content-type') || '';
      let data: unknown = xhr.responseText;
      if (ct.includes('application/json')) {
        try { data = JSON.parse(xhr.responseText); } catch {}
      }
      if (xhr.status >= 200 && xhr.status < 300) {
        resolve(data as T);
      } else {
        const msg =
          typeof data === 'object' && data && 'error' in data
            ? String((data as { error: unknown }).error)
            : `HTTP ${xhr.status}`;
        reject(new Error(msg));
      }
    };
    xhr.onerror = () => { cleanup(); reject(new Error('Network error while uploading (server may have restarted)')); };
    xhr.ontimeout = () => { cleanup(); reject(new Error('Upload timed out')); };
    xhr.onabort = () => { cleanup(); reject(new Error('Upload cancelled')); };
    xhr.send(fd);
  });
}

async function req<T>(url: string, opts: RequestInit = {}): Promise<T> {
  const headers = new Headers(opts.headers);
  if (opts.body && !(opts.body instanceof FormData) && !headers.has('Content-Type')) {
    headers.set('Content-Type', 'application/json');
  }
  const res = await fetch(url, { ...opts, headers, credentials: 'same-origin' });
  const ct = res.headers.get('content-type') || '';
  const data = ct.includes('application/json') ? await res.json() : await res.text();
  if (!res.ok) {
    const msg = typeof data === 'object' && data && 'error' in data ? String(data.error) : `HTTP ${res.status}`;
    throw new Error(msg);
  }
  return data as T;
}

export const api = {
  bootstrap: () => req<BootstrapData>('/api/v1/bootstrap'),
  login: (username: string, password: string) =>
    req<{ user: User }>('/api/v1/login', {
      method: 'POST',
      body: JSON.stringify({ username, password }),
    }),
  logout: () => req<{ ok: boolean }>('/api/v1/logout', { method: 'POST' }),
  catalog: (params: Record<string, string | number | undefined>) => {
    const sp = new URLSearchParams();
    for (const [k, v] of Object.entries(params)) {
      if (v !== undefined && v !== '' && v !== null) sp.set(k, String(v));
    }
    return req<CatalogResponse>(`/api/v1/catalog?${sp.toString()}`);
  },
  facets: (kind: string) => req<FacetItem[]>(`/api/v1/facets/${kind}`),
  suggest: (kind: string, q: string) =>
    req<string[]>(`/api/v1/suggest/${kind}?q=${encodeURIComponent(q)}`),
  getBook: (id: number) => req<Book>(`/api/v1/books/${id}`),
  updateBook: (id: number, payload: Record<string, unknown>) =>
    req<Book>(`/api/v1/books/${id}`, { method: 'PUT', body: JSON.stringify(payload) }),
  deleteBook: (id: number) => req<{ ok: boolean }>(`/api/v1/books/${id}`, { method: 'DELETE' }),
  toggleRead: (id: number) => req<{ read: boolean }>(`/api/v1/books/${id}/toggle-read`, { method: 'POST' }),
  toggleArchived: (id: number) =>
    req<{ archived: boolean }>(`/api/v1/books/${id}/toggle-archived`, { method: 'POST' }),
  bulkBooks: (payload: { action: string; book_ids: number[]; value?: string; shelf_id?: number }) =>
    req<{ ok: boolean; affected: number }>('/api/v1/books/bulk', {
      method: 'POST',
      body: JSON.stringify(payload),
    }),
  createShelf: (name: string, is_public: boolean) =>
    req<Shelf>('/api/v1/shelves', { method: 'POST', body: JSON.stringify({ name, is_public }) }),
  updateShelf: (id: number, payload: { name: string; is_public: boolean; kobo_sync: boolean }) =>
    req<{ ok: boolean }>(`/api/v1/shelves/${id}`, { method: 'PUT', body: JSON.stringify(payload) }),
  deleteShelf: (id: number) => req<{ ok: boolean }>(`/api/v1/shelves/${id}`, { method: 'DELETE' }),
  addBookToShelf: (shelfId: number, bookId: number) =>
    req<{ ok: boolean }>(`/api/v1/shelves/${shelfId}/books/${bookId}`, { method: 'POST' }),
  removeBookFromShelf: (shelfId: number, bookId: number) =>
    req<{ ok: boolean }>(`/api/v1/shelves/${shelfId}/books/${bookId}`, { method: 'DELETE' }),
  updateProfile: (payload: Record<string, string>) =>
    req<{ ok: boolean; user: User }>('/api/v1/profile', { method: 'PUT', body: JSON.stringify(payload) }),
  tasks: () => req<TaskInfo[]>('/api/v1/tasks'),
  cancelTask: (id: string) => req<{ ok: boolean }>(`/api/v1/tasks/${id}/cancel`, { method: 'POST' }),
  adminOverview: () => req<AdminOverview>('/api/v1/admin/overview'),
  adminDuplicates: () => req<DuplicatesResponse>('/api/v1/admin/duplicates'),
  adminGetConfig: () => req<SafeConfig>('/api/v1/admin/config'),
  adminSaveConfig: (payload: Record<string, unknown>) =>
    req<{ ok: boolean; config: SafeConfig }>('/api/v1/admin/config', {
      method: 'PUT',
      body: JSON.stringify(payload),
    }),
  adminSaveDbConfig: (payload: {
    config_calibre_dir: string;
    config_calibre_split: boolean;
    config_calibre_split_dir: string;
  }) =>
    req<{ ok: boolean; book_count: number }>('/api/v1/admin/dbconfig', {
      method: 'POST',
      body: JSON.stringify(payload),
    }),
  adminUsers: () => req<User[]>('/api/v1/admin/users'),
  adminCreateUser: (payload: {
    name: string;
    email: string;
    password: string;
    role: number;
    locale: string;
  }) =>
    req<{ ok: boolean; id: number }>('/api/v1/admin/users', {
      method: 'POST',
      body: JSON.stringify(payload),
    }),
  adminUpdateUser: (id: number, payload: Record<string, unknown>) =>
    req<{ ok: boolean }>(`/api/v1/admin/users/${id}`, {
      method: 'PUT',
      body: JSON.stringify(payload),
    }),
  adminDeleteUser: (id: number) => req<{ ok: boolean }>(`/api/v1/admin/users/${id}`, { method: 'DELETE' }),
  adminAction: (url: string, method = 'POST') =>
    req<Record<string, unknown>>(url, { method }),
  browsePath: (path: string, folderOnly = false) =>
    req<{
      cwd: string;
      parent: string;
      has_metadata_db: boolean;
      entries: { name: string; path: string; is_dir: boolean }[];
    }>(`/ajax/pathchooser/?path=${encodeURIComponent(path)}&folderonly=${folderOnly ? 'true' : 'false'}`),
  sendBookEmail: (bookId: number, fmt: string) =>
    fetch(`/send/${bookId}/${fmt.toLowerCase()}/0`, { method: 'POST', credentials: 'same-origin' }),
  kosyncMe: () => req<KosyncMeResponse>('/api/v1/kosync/me'),
  kosyncSetup: (password: string) =>
    req<{ ok: boolean; username: string }>('/api/v1/kosync/setup', {
      method: 'POST',
      body: JSON.stringify({ password }),
    }),
  kosyncDelete: () => req<{ ok: boolean }>('/api/v1/kosync/me', { method: 'DELETE' }),
  kosyncAddDevice: (name: string) =>
    req<{ ok: boolean; id: number; name: string; password: string; created_at: number }>(
      '/api/v1/kosync/devices',
      { method: 'POST', body: JSON.stringify({ name }) }
    ),
  kosyncRenameDevice: (id: number, name: string) =>
    req<{ ok: boolean }>(`/api/v1/kosync/devices/${id}`, {
      method: 'PATCH',
      body: JSON.stringify({ name }),
    }),
  kosyncRevokeDevice: (id: number) =>
    req<{ ok: boolean }>(`/api/v1/kosync/devices/${id}`, { method: 'DELETE' }),
  kosyncCreateSendShelf: () =>
    req<{ ok: boolean; shelf: { id: number; name: string; books: number } }>(
      '/api/v1/kosync/send-to-device',
      { method: 'POST' }
    ),
  kosyncLinkDocument: (document: string, book_id: number, format?: string) =>
    req<{ ok: boolean; document: string; book_id: number; title: string; format: string }>(
      '/api/v1/kosync/link',
      { method: 'POST', body: JSON.stringify({ document, book_id, format }) }
    ),
  kosyncUnlinkDocument: (document: string) =>
    req<{ ok: boolean }>(`/api/v1/kosync/link/${encodeURIComponent(document)}`, {
      method: 'DELETE',
    }),
  kosyncDeleteProgress: (document: string) =>
    req<{ ok: boolean }>(`/api/v1/kosync/progress/${encodeURIComponent(document)}`, {
      method: 'DELETE',
    }),
  kosyncClearUnlinkedProgress: () =>
    req<{ ok: boolean; deleted: number }>('/api/v1/kosync/progress/unlinked', {
      method: 'DELETE',
    }),
  i18n: (locale: string) => req<Record<string, string>>(`/api/v1/i18n/${encodeURIComponent(locale)}`),
  adminDomains: () =>
    req<{
      allowed: { id: number; domain: string; allow: number }[];
      denied: { id: number; domain: string; allow: number }[];
    }>('/api/v1/admin/domains'),
  adminAddDomain: (domain: string, allow: number) =>
    req<{ ok: boolean; id: number }>('/api/v1/admin/domains', {
      method: 'POST',
      body: JSON.stringify({ domain, allow }),
    }),
  adminDeleteDomain: (id: number) =>
    req<{ ok: boolean }>(`/api/v1/admin/domains/${id}`, { method: 'DELETE' }),
  adminRestrictions: () =>
    req<{
      allowed_tags: string;
      denied_tags: string;
      restricted_column: number;
      allowed_column_value: string;
      denied_column_value: string;
    }>('/api/v1/admin/restrictions'),
  adminSaveRestrictions: (payload: {
    allowed_tags: string;
    denied_tags: string;
    allowed_column_value?: string;
    denied_column_value?: string;
  }) =>
    req<{ ok: boolean }>('/api/v1/admin/restrictions', {
      method: 'PUT',
      body: JSON.stringify(payload),
    }),
  uploadCover: async (bookId: number, file: File) => {
    const fd = new FormData();
    fd.append('btn-upload-cover', file, file.name);
    return req<{ ok: boolean }>(`/api/v1/books/${bookId}/cover`, { method: 'POST', body: fd });
  },
  applyCoverUrl: (bookId: number, url: string) =>
    req<{ ok: boolean }>(`/api/v1/books/${bookId}/cover-url`, {
      method: 'POST',
      body: JSON.stringify({ url }),
    }),
  convertBook: (bookId: number, from_format: string, to_format: string, engine: string = 'auto') =>
    req<{ ok: boolean; task_id: string }>(`/api/v1/books/${bookId}/convert`, {
      method: 'POST',
      body: JSON.stringify({ from_format, to_format, engine }),
    }),
  metadataProviders: () =>
    req<{
      plugins_dir: string;
      default_provider: string;
      fallback_order: string[];
      items: {
        id: string;
        name: string;
        version: string;
        description: string;
        manifest_enabled?: boolean;
        enabled: boolean;
        include_in_all: boolean;
        requires_api_key: boolean;
        has_api_key?: boolean;
        capabilities: string[];
        touched_fields: string[];
        kind: 'json' | 'atom' | 'plugin' | 'builtin';
      }[];
    }>('/api/v1/metadata/providers'),
  adminGetMetadataSettings: () =>
    req<{
      plugins_dir: string;
      default_provider: string;
      fallback_order: string[];
      disabled_providers: string[];
      providers: {
        id: string;
        name: string;
        version: string;
        description: string;
        manifest_enabled: boolean;
        enabled: boolean;
        include_in_all: boolean;
        requires_api_key: boolean;
        has_api_key: boolean;
        capabilities: string[];
        touched_fields: string[];
        kind: 'json' | 'atom' | 'plugin' | 'builtin';
      }[];
    }>('/api/v1/admin/metadata/settings'),
  adminSaveMetadataSettings: (payload: {
    default_provider?: string;
    fallback_order?: string[];
    disabled_providers?: string[];
    api_keys?: Record<string, string>;
    clear_api_keys?: string[];
  }) =>
    req<{
      ok: boolean;
      plugins_dir: string;
      default_provider: string;
      fallback_order: string[];
      disabled_providers: string[];
      providers: {
        id: string;
        name: string;
        version: string;
        description: string;
        manifest_enabled: boolean;
        enabled: boolean;
        include_in_all: boolean;
        requires_api_key: boolean;
        has_api_key: boolean;
        capabilities: string[];
        touched_fields: string[];
        kind: 'json' | 'atom' | 'plugin' | 'builtin';
      }[];
    }>('/api/v1/admin/metadata/settings', {
      method: 'PUT',
      body: JSON.stringify(payload),
    }),
  adminListTaxonomy: (kind: string) =>
    req<{ kind: string; items: { id: number; name: string; raw: string; count: number }[] }>(
      `/api/v1/admin/taxonomy/${encodeURIComponent(kind)}`
    ),
  adminCreateTaxonomy: (kind: string, value: string) =>
    req<{ ok: boolean; id: number; created: boolean }>(
      `/api/v1/admin/taxonomy/${encodeURIComponent(kind)}`,
      { method: 'POST', body: JSON.stringify({ value }) }
    ),
  adminRenameTaxonomy: (kind: string, id: number, value: string) =>
    req<{ ok: boolean; id: number; merged: boolean; affected_books: number }>(
      `/api/v1/admin/taxonomy/${encodeURIComponent(kind)}/${id}`,
      { method: 'PUT', body: JSON.stringify({ value }) }
    ),
  adminDeleteTaxonomy: (kind: string, id: number) =>
    req<{ ok: boolean; affected_books: number }>(
      `/api/v1/admin/taxonomy/${encodeURIComponent(kind)}/${id}`,
      { method: 'DELETE' }
    ),
  adminListTaxonomyBooks: (kind: string, id: number) =>
    req<{ items: { id: number; title: string; has_cover: boolean; authors: string }[] }>(
      `/api/v1/admin/taxonomy/${encodeURIComponent(kind)}/${id}/books`
    ),
  adminAssignTaxonomyBooks: (kind: string, id: number, book_ids: number[]) =>
    req<{ ok: boolean; affected: number }>(
      `/api/v1/admin/taxonomy/${encodeURIComponent(kind)}/${id}/books`,
      { method: 'POST', body: JSON.stringify({ book_ids }) }
    ),
  adminUnassignTaxonomyBook: (kind: string, id: number, bookId: number) =>
    req<{ ok: boolean; removed: boolean }>(
      `/api/v1/admin/taxonomy/${encodeURIComponent(kind)}/${id}/books/${bookId}`,
      { method: 'DELETE' }
    ),
  metadataSearch: (provider: string, query: string, allow_fallback = true) =>
    req<{
      items: {
        id: string;
        title: string;
        authors: string[];
        url?: string;
        publisher: string;
        published_date?: string;
        description: string;
        tags: string[];
        languages?: string[];
        rating: number;
        source: string;
        cover: string;
      }[];
      used_provider?: string;
      fallback_used?: boolean;
      attempted?: string[];
    }>('/api/v1/metadata/search', {
      method: 'POST',
      body: JSON.stringify({ provider, query, allow_fallback }),
    }),
  getCustomColumns: (bookId: number) =>
    req<{ id: number; label: string; name: string; datatype: string; value: string }[]>(
      `/api/v1/books/${bookId}/custom-columns`
    ),
  saveCustomColumns: (bookId: number, items: { id: number; datatype: string; value: string }[]) =>
    req<{ ok: boolean }>(`/api/v1/books/${bookId}/custom-columns`, {
      method: 'PUT',
      body: JSON.stringify(items),
    }),
  adminLogs: (type: 0 | 1) =>
    req<{
      log: string;
      log_type: number;
      path: string;
      exists: boolean;
      size: number;
      truncated: boolean;
    }>(`/api/v1/admin/logs?type=${type}`),
  createRemoteLoginToken: () =>
    req<{ token: string; verify_url: string }>('/api/v1/remote-login', { method: 'POST' }),
  adminTestMail: (to: string) =>
    req<{ ok: boolean; message: string }>('/api/v1/admin/mail/test', {
      method: 'POST',
      body: JSON.stringify({ to }),
    }),
  adminGmailAuthUrl: (client_id: string, client_secret: string) =>
    req<{ url: string; redirect_uri: string }>('/api/v1/admin/mail/gmail/auth-url', {
      method: 'POST',
      body: JSON.stringify({ client_id, client_secret }),
    }),
  oidcStatus: () =>
    req<{ enabled: boolean; provider_name: string; linked: boolean }>('/api/v1/auth/oidc/status'),
  oidcUnlink: () =>
    req<{ ok: boolean }>('/api/v1/auth/oidc/link', { method: 'DELETE' }),
  generateKoboToken: (userId: number) =>
    req<{ token: string; api_endpoint: string }>(`/generate_auth_token/${userId}`),
  deleteKoboToken: (userId: number) =>
    req<{ ok: boolean }>(`/deleteauthtoken/${userId}`, { method: 'POST' }),
  adminGetOidc: () => req<OidcConfig>('/api/v1/admin/oidc'),
  adminSaveOidc: (payload: Partial<OidcConfig> & { client_secret?: string; clear_client_secret?: boolean }) =>
    req<{ ok: boolean; config: OidcConfig }>('/api/v1/admin/oidc', {
      method: 'PUT',
      body: JSON.stringify(payload),
    }),
  adminDiscoverOidc: (issuer_url: string) =>
    req<{
      issuer: string;
      authorization_endpoint: string;
      token_endpoint: string;
      userinfo_endpoint: string;
      scopes_supported: string[];
    }>('/api/v1/admin/oidc/discover', {
      method: 'POST',
      body: JSON.stringify({ issuer_url }),
    }),
  adminGmailDisconnect: () =>
    req<{ ok: boolean }>('/api/v1/admin/mail/gmail/disconnect', { method: 'POST' }),
  adminGetIpBan: () => req<IpBanStatusResponse>('/api/v1/admin/ipban'),
  adminSaveIpBanConfig: (payload: IpBanConfig & { trusted_proxy_ips?: string }) =>
    req<{ ok: boolean; config: IpBanConfig; trusted_proxy_ips: string; your_ip: string }>(
      '/api/v1/admin/ipban/config',
      { method: 'PUT', body: JSON.stringify(payload) }
    ),
  adminManualIpBan: (ip: string, duration_hours?: number, reason?: string) =>
    req<{ ok: boolean }>('/api/v1/admin/ipban/ban', {
      method: 'POST',
      body: JSON.stringify({ ip, duration_hours, reason }),
    }),
  adminUnbanIp: (ip: string) =>
    req<{ ok: boolean }>('/api/v1/admin/ipban/unban', {
      method: 'POST',
      body: JSON.stringify({ ip }),
    }),
  adminClearIpBan: () =>
    req<{ ok: boolean; cleared: number }>('/api/v1/admin/ipban', { method: 'DELETE' }),
  revokeOtherSessions: () =>
    req<{ ok: boolean; revoked: number }>('/api/v1/me/sessions/revoke-others', { method: 'POST' }),
  getBookmark: (bookId: number, format: string) =>
    req<{ bookmark: string }>(`/api/v1/books/${bookId}/bookmark/${format.toLowerCase()}`),
  saveBookmark: (bookId: number, format: string, bookmark: string) =>
    req<{ ok: boolean }>(`/api/v1/books/${bookId}/bookmark/${format.toLowerCase()}`, {
      method: 'POST',
      body: JSON.stringify({ bookmark }),
    }),
  getSyncProgress: (bookId: number, format: string) =>
    req<{
      bookmark: string;
      partial_md5: string | null;
      kosync_enabled: boolean;
      kosync: {
        progress: string;
        percentage: number;
        device: string;
        device_id: string | null;
        timestamp: number;
      } | null;
    }>(`/api/v1/books/${bookId}/sync-progress/${format.toLowerCase()}`),
  saveSyncProgress: (bookId: number, format: string, bookmark: string, percentage: number) =>
    req<{ ok: boolean; synced_kosync: boolean }>(
      `/api/v1/books/${bookId}/sync-progress/${format.toLowerCase()}`,
      { method: 'POST', body: JSON.stringify({ bookmark, percentage }) }
    ),
  listAnnotations: (bookId: number, format: string) =>
    req<
      {
        id: number;
        book_id: number;
        format: string;
        cfi: string;
        text: string;
        note: string;
        color: 'yellow' | 'green' | 'blue' | 'pink';
        style: 'highlight' | 'underline';
        created_at: number;
      }[]
    >(`/api/v1/books/${bookId}/annotations?format=${encodeURIComponent(format.toLowerCase())}`),
  createAnnotation: (
    bookId: number,
    payload: { format: string; cfi: string; text: string; note?: string; color: string; style: string }
  ) =>
    req<{
      id: number;
      book_id: number;
      format: string;
      cfi: string;
      text: string;
      note: string;
      color: 'yellow' | 'green' | 'blue' | 'pink';
      style: 'highlight' | 'underline';
    }>(`/api/v1/books/${bookId}/annotations`, { method: 'POST', body: JSON.stringify(payload) }),
  updateAnnotation: (bookId: number, annId: number, payload: { note: string; color: string; style: string }) =>
    req<{ ok: boolean }>(`/api/v1/books/${bookId}/annotations/${annId}`, {
      method: 'PUT',
      body: JSON.stringify(payload),
    }),
  deleteAnnotation: (bookId: number, annId: number) =>
    req<{ ok: boolean }>(`/api/v1/books/${bookId}/annotations/${annId}`, { method: 'DELETE' }),
  isoLanguages: () => req<{ code: string; name: string }[]>('/api/v1/languages'),
  stats: () => req<StatsResponse>('/api/v1/stats'),
  setReadingGoal: (target: number | null) =>
    req<{ ok: boolean; year: number; target: number | null }>('/api/v1/stats/goal', {
      method: 'PUT',
      body: JSON.stringify({ target }),
    }),
  bookLibraries: (bookId: number) =>
    req<{ in_libraries: import('./types').LibraryInfo[]; targets: import('./types').LibraryInfo[] }>(
      `/api/v1/books/${bookId}/libraries`
    ),
  librariesAdd: (book_ids: number[], library_ids: number[]) =>
    req<{ ok: boolean; added: number[]; offered: number[] }>('/api/v1/libraries/add', {
      method: 'POST',
      body: JSON.stringify({ book_ids, library_ids }),
    }),
  librariesRemove: (libraryId: number, book_ids: number[]) =>
    req<{ ok: boolean }>(`/api/v1/libraries/${libraryId}/remove`, {
      method: 'POST',
      body: JSON.stringify({ book_ids }),
    }),
  toggleOwnLibraryPrivate: (is_private: boolean) =>
    req<{ ok: boolean; is_private: boolean }>('/api/v1/libraries/own', {
      method: 'PATCH',
      body: JSON.stringify({ is_private }),
    }),
  libraryOffers: () =>
    req<{
      items: { book_id: number; title: string; authors: string[]; has_cover: boolean; from_id: number | null; from_name: string; at: string }[];
      trusted: { id: number; name: string }[];
    }>('/api/v1/libraries/offers'),
  answerLibraryOffers: (book_ids: number[], accept: boolean) =>
    req<{ ok: boolean; answered: number }>('/api/v1/libraries/offers', {
      method: 'POST',
      body: JSON.stringify({ book_ids, accept }),
    }),
  trustLibraryUser: (userId: number, on: boolean) =>
    req<{ ok: boolean }>(`/api/v1/libraries/trust/${userId}`, { method: on ? 'PUT' : 'DELETE' }),
  childUploads: () =>
    req<{
      items: { book_id: number; title: string; authors: string[]; has_cover: boolean; child_id: number; child_name: string; at: string }[];
    }>('/api/v1/libraries/child-uploads'),
  answerChildUploads: (child_id: number, book_ids: number[], accept: boolean) =>
    req<{ ok: boolean; answered: number }>('/api/v1/libraries/child-uploads', {
      method: 'POST',
      body: JSON.stringify({ child_id, book_ids, accept }),
    }),
  myChildUploads: () =>
    req<{
      items: { book_id: number; title: string; state: string; reviewed_by: string; at: string }[];
    }>('/api/v1/libraries/my-uploads'),
  adminLibraries: () =>
    req<{
      personal_enabled: boolean;
      default_view: 'own' | 'all';
      shared: { id: number; name: string; icon: string; count: number }[];
      people: {
        id: number;
        name: string;
        is_admin: boolean;
        is_child: boolean;
        check_uploads: boolean;
        is_private: boolean;
        has_own_library: boolean;
        own_count: number | null;
        library_access: number[];
        approvers: number[];
      }[];
    }>('/api/v1/admin/libraries'),
  adminSaveLibrarySettings: (payload: { personal_enabled?: boolean; default_view?: 'own' | 'all' }) =>
    req<{ ok: boolean; personal_enabled: boolean; default_view: 'own' | 'all' }>('/api/v1/admin/libraries/settings', {
      method: 'PUT',
      body: JSON.stringify(payload),
    }),
  adminCreateLibrary: (name: string, icon: string) =>
    req<{ ok: boolean; library: { id: number; name: string; icon: string } }>('/api/v1/admin/libraries', {
      method: 'POST',
      body: JSON.stringify({ name, icon }),
    }),
  adminDeleteLibrary: (id: number) =>
    req<{ ok: boolean }>(`/api/v1/admin/libraries/${id}`, { method: 'DELETE' }),
  listFonts: () => req<{ items: CustomFontItem[] }>('/api/v1/fonts'),
  uploadFont: async (
    file: File,
    name: string,
    opts?: { onProgress?: (p: UploadProgress) => void; signal?: AbortSignal }
  ) => {
    const fd = new FormData();
    if (name.trim()) fd.append('name', name.trim());
    fd.append('file', file, file.name);
    return postFormWithProgress<{ ok: boolean; id: number; name: string; family: string; url: string; format: string }>(
      '/api/v1/admin/fonts',
      fd,
      { ...opts, timeoutMs: 120_000 }
    );
  },
  deleteFont: (id: number) => req<{ ok: boolean }>(`/api/v1/admin/fonts/${id}`, { method: 'DELETE' }),
  deleteFontFamily: (family: string) =>
    req<{ ok: boolean; deleted: number }>(`/api/v1/admin/fonts/family/${encodeURIComponent(family)}`, {
      method: 'DELETE',
    }),
  listReaderBgs: () => req<{ items: ReaderBgItem[] }>('/api/v1/reader-backgrounds'),
  uploadReaderBg: async (file: File, name: string) => {
    const fd = new FormData();
    if (name.trim()) fd.append('name', name.trim());
    fd.append('file', file, file.name);
    return req<{ ok: boolean; id: number; name: string; url: string }>(
      '/api/v1/admin/reader-backgrounds',
      { method: 'POST', body: fd }
    );
  },
  deleteReaderBg: (id: number) =>
    req<{ ok: boolean }>(`/api/v1/admin/reader-backgrounds/${id}`, { method: 'DELETE' }),
  listDicts: () =>
    req<{ items: { id: number; name: string; format: string; entries_count: number }[] }>(
      '/api/v1/dict/list'
    ),
  lookupDict: (q: string, dictId?: number) =>
    req<{
      word: string;
      results: {
        dict_id: number;
        dict_name: string;
        format: string;
        entries: { headword: string; html: string }[];
      }[];
    }>(`/api/v1/dict/lookup?q=${encodeURIComponent(q)}${dictId ? `&dict_id=${dictId}` : ''}`),
  adminListDicts: () => req<{ items: DictionaryItem[] }>('/api/v1/admin/dictionaries'),
  adminUploadDict: async (file: File, name: string) => {
    const fd = new FormData();
    if (name.trim()) fd.append('name', name.trim());
    fd.append('file', file, file.name);
    return req<{ ok: boolean; id: number; name: string; format: string; entries_count: number }>(
      '/api/v1/admin/dictionaries',
      { method: 'POST', body: fd }
    );
  },
  adminUpdateDict: (id: number, payload: { name?: string; enabled?: boolean; priority?: number }) =>
    req<{ ok: boolean }>(`/api/v1/admin/dictionaries/${id}`, {
      method: 'PATCH',
      body: JSON.stringify(payload),
    }),
  adminDeleteDict: (id: number) =>
    req<{ ok: boolean }>(`/api/v1/admin/dictionaries/${id}`, { method: 'DELETE' }),
  searchFts: (q: string, limit = 30, libraryId?: string) => {
    const sp = new URLSearchParams({ q, limit: String(limit) });
    if (libraryId && libraryId !== 'all') sp.set('library_id', libraryId);
    return req<{
      query: string;
      items: { book_id: number; title: string; authors: string; snippet: string; score: number }[];
    }>(`/api/v1/search/fts?${sp.toString()}`);
  },
  adminGetPerf: () => req<PerfStatusResponse>('/api/v1/admin/perf'),
  adminSavePerf: (payload: {
    network_share_mode?: boolean;
    local_cover_cache?: boolean;
    async_book_relocate?: boolean;
  }) =>
    req<{
      ok: boolean;
      network_share_mode: boolean;
      local_cover_cache: boolean;
      async_book_relocate: boolean;
    }>('/api/v1/admin/perf', { method: 'PUT', body: JSON.stringify(payload) }),
  adminWarmCovers: () =>
    req<{ ok: boolean; task_id: string }>('/api/v1/admin/perf/warm-covers', { method: 'POST' }),
  adminClearCovers: () =>
    req<{ ok: boolean; removed: number }>('/api/v1/admin/perf/clear-covers', { method: 'POST' }),
  adminReindexFts: (force = false) =>
    req<{ ok: boolean; task_id: string }>('/api/v1/admin/fts/reindex', {
      method: 'POST',
      body: JSON.stringify({ force }),
    }),
  adminClearFts: () => req<{ ok: boolean }>('/api/v1/admin/fts/clear', { method: 'POST' }),
};

export interface PerfStatusResponse {
  network_share_mode: boolean;
  local_cover_cache: boolean;
  async_book_relocate: boolean;
  cover_cache: { files: number; bytes: number };
  fts: { indexed_books: number; total_books: number; db_bytes: number };
}

export interface CustomFontItem {
  id: number;
  name: string;
  family: string;
  filename: string;
  url: string;
  format: string;
  size_bytes: number;
  created_at: number;
  weight?: number;
  style?: 'normal' | 'italic';
}

export interface ReaderBgItem {
  id: number;
  name: string;
  filename: string;
  url: string;
  size_bytes: number;
  created_at: number;
}

export interface DictionaryItem {
  id: number;
  name: string;
  format: string;
  filename: string;
  entries_count: number;
  size_bytes: number;
  enabled: boolean;
  priority: number;
  created_at: number;
}

export interface KosyncMeResponse {
  enabled: boolean;
  server_url: string;
  sync_url: string;
  opds_send_url: string;
  send_shelf: { id: number; name: string; books: number } | null;
  username: string;
  registered: boolean;
  legacy_registered: boolean;
  passwords: {
    id: number;
    name: string;
    created_at: number;
    last_used_at: number | null;
    last_device: string;
  }[];
  devices: {
    device: string;
    device_id: string | null;
    last_sync: number;
    books: number;
  }[];
  progress: {
    document: string;
    book_id: number | null;
    title: string | null;
    progress: string;
    percentage: number;
    device: string;
    device_id: string | null;
    timestamp: number;
  }[];
}

export interface StatsResponse {
  library: {
    overview: {
      books: number;
      authors: number;
      tags: number;
      series: number;
      publishers: number;
      total_files: number;
      total_bytes: number;
    };
    formats: { format: string; count: number; bytes: number }[];
    languages: { code: string; name: string; count: number }[];
    ratings: { stars: number; count: number }[];
    unrated: number;
    health: {
      with_cover: number;
      missing_cover: number;
      with_description: number;
      missing_description: number;
      with_isbn: number;
      missing_isbn: number;
      with_tags: number;
      missing_tags: number;
    };
    top_authors: { id: number; name: string; count: number }[];
    top_tags: { id: number; name: string; count: number }[];
    top_series: { id: number; name: string; count: number }[];
    added_by_month: { month: string; count: number }[];
    decades: { decade: number; count: number }[];
    duplicates: { groups: number; duplicates: number };
  };
  reading: {
    finished: number;
    in_progress: number;
    archived: number;
    bookmarks: number;
    highlights: number;
    notes: number;
    downloads: number;
    shelves: number;
    kosync_docs: number;
    active_days_year: number;
    streak: { current: number; longest: number; today: boolean };
    goal: { year: number; target: number | null; finished: number };
    finished_by_month: { month: string; count: number }[];
    activity_days: Record<string, number>;
    recent: {
      book_id: number;
      status: string;
      timestamp: string;
      title?: string;
      authors?: string[];
      has_cover?: boolean;
    }[];
  } | null;
  app: { title: string; version: string };
}

export function uploadWithProgress(
  files: File[],
  onProgress: (pct: number) => void
): Promise<{ ok: boolean; book_ids: number[]; books: Book[]; errors: string[] }> {
  return new Promise((resolve, reject) => {
    const fd = new FormData();
    for (const f of files) fd.append('btn-upload', f, f.name);
    const xhr = new XMLHttpRequest();
    xhr.open('POST', '/api/v1/upload', true);
    xhr.withCredentials = true;
    xhr.upload.onprogress = (e) => {
      if (e.lengthComputable) onProgress(Math.round((e.loaded / e.total) * 100));
    };
    xhr.onload = () => {
      try {
        const json = JSON.parse(xhr.responseText);
        if (xhr.status >= 200 && xhr.status < 300) resolve(json);
        else reject(new Error(json.error || `HTTP ${xhr.status}`));
      } catch {
        reject(new Error(`Upload failed (HTTP ${xhr.status})`));
      }
    };
    xhr.onerror = () => reject(new Error('Network error during upload'));
    xhr.send(fd);
  });
}

export interface DuplicateBookItem {
  id: number;
  title: string;
  author: string;
  isbn: string;
  has_cover: boolean;
  formats: string[];
  max_size: number;
}

export interface DuplicateGroup {
  reason: 'isbn' | 'title_author' | string;
  key: string;
  books: DuplicateBookItem[];
}

export interface DuplicatesResponse {
  total_groups: number;
  total_duplicates: number;
  groups: DuplicateGroup[];
}

export interface IpBanConfig {
  enabled: boolean;
  max_attempts: number;
  duration_hours: number;
  window_minutes: number;
  trust_cloudflare: boolean;
  whitelist: string;
}

export interface IpBanEntry {
  ip: string;
  failed_attempts: number;
  first_failed_at: number;
  last_failed_at: number;
  last_username: string;
  banned_until: number;
  reason: string;
  is_banned: boolean;
}

export interface IpBanStatusResponse {
  config: IpBanConfig;
  trusted_proxy_ips: string;
  your_ip: string;
  peer_ip: string;
  now_ts: number;
  entries: IpBanEntry[];
}

export function formatBytes(bytes: number): string {
  if (!bytes) return '0 B';
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
}
