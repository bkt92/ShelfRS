<script lang="ts">
  import { onDestroy, onMount } from 'svelte';
  import { api, formatBytes } from '../api';
  import { ROLE, type AdminOverview, type OidcConfig, type SafeConfig, type TaskInfo, type User } from '../types';
  import { SUPPORTED_LOCALES, tr } from '../i18n.svelte';
  import Icons from './Icons.svelte';
  import PathPicker from './PathPicker.svelte';
  import LanguagePicker from './LanguagePicker.svelte';
  import AdminLibraries from './AdminLibraries.svelte';
  import AdminReaderAssets from './AdminReaderAssets.svelte';
  import AdminPerfFts from './AdminPerfFts.svelte';
  import AdminMetadata from './AdminMetadata.svelte';
  import AdminTaxonomy from './AdminTaxonomy.svelte';
  import AdminDuplicates from './AdminDuplicates.svelte';
  import AdminIpBan from './AdminIpBan.svelte';
  import StatsView from './StatsView.svelte';

  type Tab =
    | 'overview'
    | 'stats'
    | 'server'
    | 'ui'
    | 'features'
    | 'mail'
    | 'security'
    | 'access'
    | 'schedule'
    | 'db'
    | 'users'
    | 'libraries'
    | 'taxonomy'
    | 'duplicates'
    | 'metadata'
    | 'reader'
    | 'perf'
    | 'tasks'
    | 'logs';

  type SecuritySub = 'mode' | 'ldap' | 'oidc' | 'proxy' | 'ipban';

  let {
    initialTab = 'overview',
    onTabChange,
    onBack,
    onConfigChanged,
    onQuickFilter,
    onOpenFacet,
    onOpenBook,
    notify,
  }: {
    initialTab?: Tab;
    onTabChange?: (tab: Tab) => void;
    onBack: () => void;
    onConfigChanged: (newTheme?: number, newLocale?: string, newBooksPerPage?: number) => void;
    onQuickFilter?: (f: string) => void;
    onOpenFacet?: (kind: string, id: string | number, label: string) => void;
    onOpenBook?: (bookId: number) => void;
    notify: (kind: 'success' | 'error' | 'info', msg: string) => void;
  } = $props();

  let tab = $state<Tab>('overview');
  let securitySub = $state<SecuritySub>('mode');
  let settingsQuery = $state('');
  let overview = $state<AdminOverview | null>(null);
  let cfg = $state<SafeConfig | null>(null);
  let users = $state<User[]>([]);
  let tasks = $state<TaskInfo[]>([]);
  let mailPassword = $state('');
  let ldapPassword = $state('');
  let showLdapPw = $state(false);
  let showOidcSecret = $state(false);
  let ldapTesting = $state(false);
  let ldapTestResult = $state<{ ok: boolean; message: string } | null>(null);
  let testMailTo = $state('');
  let testingMail = $state(false);
  let gmailClientId = $state('');
  let gmailClientSecret = $state('');
  let connectingGmail = $state(false);
  let saving = $state(false);
  let oidcCfg = $state<OidcConfig | null>(null);
  let oidcClientSecret = $state('');
  let oidcDiscovering = $state(false);
  let oidcSaving = $state(false);

  const policySummary = $derived.by(() => {
    if (!cfg) return '';
    const reqs: string[] = [];
    if (cfg.config_password_number) reqs.push('digit');
    if (cfg.config_password_lower) reqs.push('lowercase');
    if (cfg.config_password_upper) reqs.push('uppercase');
    if (cfg.config_password_special) reqs.push('special char');
    return `At least ${cfg.config_password_min_length} characters${reqs.length ? ` + ${reqs.join(', ')}` : ''}.`;
  });

  const autheliaSnippet = $derived.by(() => {
    const cid = oidcCfg?.client_id || 'shelfrs';
    const base =
      (cfg?.public_url || '').replace(/\/+$/, '') ||
      (typeof window !== 'undefined' ? window.location.origin : 'https://books.example.com');
    const cb =
      oidcCfg?.redirect_uri_override ||
      oidcCfg?.callback_url ||
      `${base}/auth/oidc/callback`;
    const method = oidcCfg?.token_auth_method || 'client_secret_basic';
    return `- client_id: '${cid}'
  client_name: 'ShelfRS'
  client_secret: '<pbkdf2-sha512-hash>'
  public: false
  authorization_policy: 'two_factor'
  require_pkce: ${oidcCfg?.use_pkce ?? true}
  pkce_challenge_method: 'S256'
  redirect_uris:
    - '${cb}'
  scopes:
    - 'openid'
    - 'profile'
    - 'email'
    - 'groups'
  response_types:
    - 'code'
  grant_types:
    - 'authorization_code'
  token_endpoint_auth_method: '${method}'`;
  });

  const gmailStatus = $derived.by(() => {
    try {
      const obj = JSON.parse(cfg?.mail_gmail_token || '{}');
      return {
        connected: Boolean(obj?.refresh_token),
        email: typeof obj?.email === 'string' ? obj.email : '',
        clientId: typeof obj?.client_id === 'string' ? obj.client_id : '',
      };
    } catch {
      return { connected: false, email: '', clientId: '' };
    }
  });

  const gmailRedirectUri = $derived.by(() => {
    const pub = (cfg?.public_url || '').trim().replace(/\/+$/, '');
    if (pub) return `${pub}/api/v1/admin/mail/gmail/callback`;
    return typeof window !== 'undefined'
      ? `${window.location.origin}/api/v1/admin/mail/gmail/callback`
      : '/api/v1/admin/mail/gmail/callback';
  });

  let newUser = $state({
    name: '',
    email: '',
    password: '',
    role: ROLE.DOWNLOAD | ROLE.VIEWER | ROLE.PASSWD | ROLE.EDIT_SHELFS,
    locale: 'en',
  });
  let editingUser = $state<User | null>(null);
  let editPw = $state('');
  let domains = $state<{ allowed: { id: number; domain: string }[]; denied: { id: number; domain: string }[] }>({
    allowed: [],
    denied: [],
  });
  let newDomain = $state('');
  let newDomainAllow = $state(1);
  let applyLocaleToSelf = $state(true);
  let restrictions = $state({
    allowed_tags: '',
    denied_tags: '',
    allowed_column_value: '',
    denied_column_value: '',
  });
  let logType = $state<0 | 1>(0);
  let logData = $state<{ log: string; path: string; exists: boolean; size: number; truncated: boolean } | null>(null);
  let logFilter = $state('');
  let logLoading = $state(false);
  let logAutoRefresh = $state(false);
  let logTimer: ReturnType<typeof setInterval> | null = null;

  const filteredLogText = $derived.by(() => {
    const raw = logData?.log ?? '';
    if (!logFilter.trim()) return raw;
    const needle = logFilter.trim().toLowerCase();
    return raw
      .split('\n')
      .filter((line) => line.toLowerCase().includes(needle))
      .join('\n');
  });

  const roleFlags = [
    { key: ROLE.ADMIN, label: 'Admin' },
    { key: ROLE.DOWNLOAD, label: 'Download' },
    { key: ROLE.UPLOAD, label: 'Upload' },
    { key: ROLE.EDIT, label: 'Edit' },
    { key: ROLE.DELETE_BOOKS, label: 'Delete' },
    { key: ROLE.VIEWER, label: 'Viewer' },
    { key: ROLE.PASSWD, label: 'Password' },
    { key: ROLE.EDIT_SHELFS, label: 'Shelves' },
  ];

  interface NavItem {
    id: Tab;
    label: string;
    icon: string;
    keywords: string;
    sub?: SecuritySub;
  }

  interface NavGroup {
    label: string;
    items: NavItem[];
  }

  const navGroups: NavGroup[] = [
    {
      label: 'General',
      items: [
        { id: 'overview', label: 'Overview', icon: 'grid', keywords: 'dashboard status stats memory version quick actions maintenance' },
        { id: 'stats', label: 'About & Stats', icon: 'clock', keywords: 'about stats statistics library health duplicates storage formats ratings timeline' },
        { id: 'ui', label: 'Display', icon: 'sun', keywords: 'theme dark light locale language books per page regex column sort' },
        { id: 'features', label: 'Features & Kobo', icon: 'layers', keywords: 'upload kobo koreader kosync registration anon browse role api key' },
        { id: 'db', label: 'Database', icon: 'book', keywords: 'calibre metadata.db library path split folder reconnect' },
      ],
    },
    {
      label: 'Security & Access',
      items: [
        { id: 'security', label: 'Security & Auth', icon: 'shield', keywords: 'security login password policy ldap ad openldap lldap oauth oidc authelia sso authentik keycloak reverse proxy remote-user header ipban ban brute force cloudflare' },
        { id: 'users', label: 'Users', icon: 'user', keywords: 'account user create edit delete role password permissions' },
        { id: 'access', label: 'Access & Rules', icon: 'tag', keywords: 'tags restrictions allow deny email domains registration' },
        { id: 'libraries', label: 'Libraries', icon: 'building', keywords: 'personal shared library kids child approvers' },
      ],
    },
    {
      label: 'Content & Email',
      items: [
        { id: 'taxonomy', label: 'Catalog & Tags', icon: 'tag', keywords: 'author tag category series publisher language rating rename merge delete assign books taxonomy' },
        { id: 'duplicates', label: 'Duplicates', icon: 'layers', keywords: 'duplicate copies isbn title author clean merge delete scan' },
        { id: 'metadata', label: 'Metadata & Plugins', icon: 'search', keywords: 'metadata provider plugin google books openlibrary comicvine amazon douban api key default fallback order' },
        { id: 'reader', label: 'Reader Assets', icon: 'edit', keywords: 'fonts backgrounds dictionary mdx bgl json reader' },
        { id: 'mail', label: 'Email / Gmail', icon: 'mail', keywords: 'smtp gmail oauth2 mail kindle send port app password' },
        { id: 'perf', label: 'Performance & FTS', icon: 'flame', keywords: 'smb nfs cache cover fts5 full text search index speed' },
      ],
    },
    {
      label: 'System',
      items: [
        { id: 'server', label: 'Server & Binaries', icon: 'settings', keywords: 'port ssl tls cert key trusted hosts rate limiter boko calibre ebook-convert kepubify unrar' },
        { id: 'schedule', label: 'Schedule', icon: 'clock', keywords: 'cron task backup opf covers thumbnails reconnect' },
        { id: 'tasks', label: 'Tasks', icon: 'refresh', keywords: 'background jobs queue progress status' },
        { id: 'logs', label: 'Logs', icon: 'file', keywords: 'logfile access application errors debug download' },
      ],
    },
  ];

  const allNavItems = navGroups.flatMap((g) => g.items);

  const filteredNavGroups = $derived.by(() => {
    const q = settingsQuery.trim().toLowerCase();
    if (!q) return navGroups;
    return navGroups
      .map((g) => ({
        ...g,
        items: g.items.filter(
          (i) =>
            i.label.toLowerCase().includes(q) ||
            tr(i.label).toLowerCase().includes(q) ||
            i.keywords.includes(q)
        ),
      }))
      .filter((g) => g.items.length > 0);
  });

  const activeNavLabel = $derived(
    tr(allNavItems.find((i) => i.id === tab)?.label || 'Overview')
  );

  function statusDotFor(id: Tab): 'ok' | 'off' | null {
    if (!cfg) return null;
    if (id === 'db') return cfg.db_configured ? 'ok' : 'off';
    if (id === 'mail') return cfg.mail_configured ? 'ok' : 'off';
    if (id === 'security') {
      return cfg.config_login_type === 1 || oidcCfg?.enabled || cfg.config_allow_reverse_proxy_header_login
        ? 'ok'
        : null;
    }
    return null;
  }

  $effect(() => {
    if (initialTab && initialTab !== tab) {
      tab = initialTab;
      if (initialTab === 'logs') void loadLogs();
    }
  });

  function switchTab(next: Tab, sub?: SecuritySub) {
    tab = next;
    if (sub) securitySub = sub;
    onTabChange?.(next);
    if (next === 'logs') void loadLogs();
    if (next === 'tasks') void api.tasks().then((t) => (tasks = t)).catch(() => {});
  }

  function handleSearchEnter(e: KeyboardEvent) {
    if (e.key !== 'Enter') return;
    const q = settingsQuery.trim().toLowerCase();
    if (!q) return;
    if (q.includes('ldap') || q.includes('lldap') || q.includes('active directory')) {
      switchTab('security', 'ldap');
      return;
    }
    if (q.includes('oidc') || q.includes('oauth') || q.includes('authelia') || q.includes('sso')) {
      switchTab('security', 'oidc');
      return;
    }
    if (q.includes('ipban') || q.includes('ip ban') || q.includes('ban') || q.includes('cloudflare') || q.includes('brute')) {
      switchTab('security', 'ipban');
      return;
    }
    if (q.includes('proxy') || q.includes('forwardauth') || q.includes('remote-user')) {
      switchTab('security', 'proxy');
      return;
    }
    const first = filteredNavGroups[0]?.items[0];
    if (first) switchTab(first.id);
  }

  async function loadLogs() {
    logLoading = true;
    try {
      logData = await api.adminLogs(logType);
    } catch (e) {
      notify('error', e instanceof Error ? e.message : 'Failed loading logs');
    } finally {
      logLoading = false;
    }
  }

  $effect(() => {
    if (logTimer) {
      clearInterval(logTimer);
      logTimer = null;
    }
    if (tab === 'logs' && logAutoRefresh) {
      logTimer = setInterval(() => {
        void loadLogs();
      }, 5000);
    }
  });

  onDestroy(() => {
    if (logTimer) clearInterval(logTimer);
  });

  async function copyLogs() {
    try {
      await navigator.clipboard.writeText(filteredLogText);
      notify('success', 'Logs copied to clipboard');
    } catch {
      notify('error', 'Clipboard copy failed');
    }
  }

  async function loadAll() {
    try {
      const ov = await api.adminOverview();
      overview = ov;
      cfg = { ...ov.config };
      users = ov.users;
      tasks = await api.tasks();
      domains = await api.adminDomains().catch(() => ({ allowed: [], denied: [] }));
      restrictions = await api.adminRestrictions().catch(() => ({
        allowed_tags: '',
        denied_tags: '',
        allowed_column_value: '',
        denied_column_value: '',
      }));
      oidcCfg = await api.adminGetOidc().catch(() => null);
      try {
        const g = JSON.parse(ov.config.mail_gmail_token || '{}');
        if (typeof g?.client_id === 'string' && !gmailClientId) gmailClientId = g.client_id;
      } catch {}
    } catch (e) {
      notify('error', e instanceof Error ? e.message : 'Failed loading admin data');
    }
  }

  async function sendTestMail() {
    if (!testMailTo.trim()) {
      notify('error', 'Enter a recipient email address first');
      return;
    }
    testingMail = true;
    try {
      const res = await api.adminTestMail(testMailTo.trim());
      notify('success', res.message || 'Test email sent');
    } catch (e) {
      notify('error', e instanceof Error ? e.message : 'Test email failed');
    } finally {
      testingMail = false;
    }
  }

  async function connectGmail() {
    connectingGmail = true;
    try {
      const res = await api.adminGmailAuthUrl(gmailClientId.trim(), gmailClientSecret.trim());
      window.location.href = res.url;
    } catch (e) {
      notify('error', e instanceof Error ? e.message : 'Failed starting Gmail OAuth2');
      connectingGmail = false;
    }
  }

  async function disconnectGmail() {
    if (!confirm('Disconnect Gmail OAuth2 account and clear stored token?')) return;
    try {
      await api.adminGmailDisconnect();
      gmailClientSecret = '';
      await loadAll();
      notify('success', 'Gmail OAuth2 disconnected');
    } catch (e) {
      notify('error', e instanceof Error ? e.message : 'Disconnect failed');
    }
  }

  async function copyRedirectUri() {
    await copyText(gmailRedirectUri, 'Redirect URI');
  }

  async function discoverOidc() {
    if (!oidcCfg?.issuer_url.trim()) {
      notify('error', 'Enter an Issuer URL first (e.g. https://auth.example.com)');
      return;
    }
    oidcDiscovering = true;
    try {
      const d = await api.adminDiscoverOidc(oidcCfg.issuer_url.trim());
      oidcCfg = {
        ...oidcCfg,
        issuer_url: d.issuer || oidcCfg.issuer_url,
        authorization_url: d.authorization_endpoint || oidcCfg.authorization_url,
        token_url: d.token_endpoint || oidcCfg.token_url,
        userinfo_url: d.userinfo_endpoint || oidcCfg.userinfo_url,
      };
      notify('success', 'OIDC endpoints discovered');
    } catch (e) {
      notify('error', e instanceof Error ? e.message : 'OIDC discovery failed');
    } finally {
      oidcDiscovering = false;
    }
  }

  async function saveOidcConfig() {
    if (!oidcCfg) return;
    oidcSaving = true;
    try {
      const payload: Partial<OidcConfig> & { client_secret?: string } = { ...oidcCfg };
      if (oidcClientSecret.trim()) payload.client_secret = oidcClientSecret.trim();
      const res = await api.adminSaveOidc(payload);
      oidcCfg = res.config;
      oidcClientSecret = '';
      onConfigChanged();
      notify('success', 'Custom OAuth2 / OIDC settings saved');
    } catch (e) {
      notify('error', e instanceof Error ? e.message : 'Failed saving OIDC settings');
    } finally {
      oidcSaving = false;
    }
  }

  async function copyText(text: string, label: string) {
    try {
      await navigator.clipboard.writeText(text);
      notify('success', `${label} copied`);
    } catch {
      notify('error', 'Copy failed');
    }
  }

  function applyLdapPreset(preset: 'openldap' | 'lldap' | 'ad') {
    if (!cfg) return;
    ldapTestResult = null;
    if (preset === 'openldap') {
      cfg.config_ldap_port = cfg.config_ldap_encryption === 1 ? 636 : 389;
      cfg.config_ldap_user_object = 'uid=%s';
      cfg.config_ldap_group_members_field = 'memberUid';
      cfg.config_ldap_openldap = true;
      notify('info', 'Applied OpenLDAP defaults');
    } else if (preset === 'lldap') {
      cfg.config_ldap_port = cfg.config_ldap_encryption === 1 ? 6360 : 3890;
      cfg.config_ldap_user_object = 'uid=%s';
      cfg.config_ldap_group_members_field = 'member';
      cfg.config_ldap_openldap = true;
      notify('info', 'Applied LLDAP defaults');
    } else {
      cfg.config_ldap_port = cfg.config_ldap_encryption === 1 ? 636 : 389;
      cfg.config_ldap_user_object = 'sAMAccountName=%s';
      cfg.config_ldap_group_members_field = 'member';
      cfg.config_ldap_openldap = false;
      notify('info', 'Applied Active Directory defaults');
    }
  }

  function handleLdapEncryptionChange(enc: number) {
    if (!cfg) return;
    cfg.config_ldap_encryption = enc;
    if (enc === 1 && cfg.config_ldap_port === 389) cfg.config_ldap_port = 636;
    if (enc === 0 && cfg.config_ldap_port === 636) cfg.config_ldap_port = 389;
    if (enc === 1 && cfg.config_ldap_port === 3890) cfg.config_ldap_port = 6360;
    if (enc === 0 && cfg.config_ldap_port === 6360) cfg.config_ldap_port = 3890;
  }

  async function saveAndTestLdap() {
    if (!cfg) return;
    ldapTesting = true;
    ldapTestResult = null;
    try {
      const payload: Record<string, unknown> = { ...cfg };
      if (ldapPassword) payload.config_ldap_serv_password = ldapPassword;
      const saved = await api.adminSaveConfig(payload);
      cfg = { ...saved.config };
      ldapPassword = '';
      if (cfg.config_login_type !== 1) {
        ldapTestResult = {
          ok: false,
          message: 'Settings saved, but LDAP login mode is not active yet. Click "Activate LDAP Login" above, then test again.',
        };
        return;
      }
      const res = await api.adminAction('/import_ldap_users', 'POST');
      const ok = Boolean(res?.ok);
      const msg =
        typeof res?.message === 'string' && res.message
          ? res.message
          : ok
            ? `Connected to ${cfg.config_ldap_provider_url}:${cfg.config_ldap_port}`
            : 'LDAP bind failed';
      ldapTestResult = { ok, message: msg };
      notify(ok ? 'success' : 'error', ok ? 'LDAP bind succeeded' : msg);
    } catch (e) {
      const msg = e instanceof Error ? e.message : 'LDAP test failed';
      ldapTestResult = { ok: false, message: msg };
      notify('error', msg);
    } finally {
      ldapTesting = false;
    }
  }

  onMount(() => {
    tab = initialTab;
    const sp = new URLSearchParams(window.location.search);
    const gmailParam = sp.get('gmail');
    if (gmailParam === 'connected') {
      tab = 'mail';
      notify('success', 'Gmail OAuth2 connected successfully');
      window.history.replaceState({}, '', window.location.pathname);
    } else if (gmailParam === 'error') {
      tab = 'mail';
      notify('error', sp.get('msg') || 'Gmail OAuth2 authorization failed');
      window.history.replaceState({}, '', window.location.pathname);
    }
    void loadAll();
    if (tab === 'logs') void loadLogs();
  });

  async function saveConfig() {
    if (!cfg) return;
    saving = true;
    try {
      const payload: Record<string, unknown> = { ...cfg };
      if (mailPassword) payload.mail_password = mailPassword;
      if (ldapPassword) payload.config_ldap_serv_password = ldapPassword;
      const res = await api.adminSaveConfig(payload);
      cfg = { ...res.config };
      mailPassword = '';
      ldapPassword = '';
      if (tab === 'server') {
        oidcCfg = await api.adminGetOidc().catch(() => oidcCfg);
      }
      if (applyLocaleToSelf && tab === 'ui' && res.config.config_default_locale) {
        await api.updateProfile({ locale: res.config.config_default_locale }).catch(() => {});
      }
      notify('success', 'Settings saved');
      onConfigChanged(
        res.config.config_theme,
        tab === 'ui' ? res.config.config_default_locale : undefined,
        tab === 'ui' ? res.config.config_books_per_page : undefined
      );
    } catch (e) {
      notify('error', e instanceof Error ? e.message : 'Failed saving settings');
    } finally {
      saving = false;
    }
  }

  async function saveDb() {
    if (!cfg) return;
    saving = true;
    try {
      const res = await api.adminSaveDbConfig({
        config_calibre_dir: cfg.config_calibre_dir,
        config_calibre_split: cfg.config_calibre_split,
        config_calibre_split_dir: cfg.config_calibre_split_dir,
      });
      notify('success', `Database connected (${res.book_count} books)`);
      onConfigChanged();
      loadAll();
    } catch (e) {
      notify('error', e instanceof Error ? e.message : 'Database connection failed');
    } finally {
      saving = false;
    }
  }

  async function runTool(url: string, label: string, method = 'POST') {
    try {
      const res = await api.adminAction(url, method);
      if (res.error) notify('error', `${label}: ${res.error}`);
      else if (res.update_available === true) notify('info', `Update available: v${res.latest_version}`);
      else if (res.update_available === false && url.includes('update')) notify('success', `Up to date (v${res.current_version})`);
      else notify('success', `${label} succeeded`);
      tasks = await api.tasks();
      domains = await api.adminDomains().catch(() => ({ allowed: [], denied: [] }));
      restrictions = await api.adminRestrictions().catch(() => ({
        allowed_tags: '',
        denied_tags: '',
        allowed_column_value: '',
        denied_column_value: '',
      }));
      oidcCfg = await api.adminGetOidc().catch(() => null);
    } catch (e) {
      notify('error', e instanceof Error ? e.message : `${label} failed`);
    }
  }

  async function createUser() {
    try {
      await api.adminCreateUser(newUser);
      notify('success', `Created user "${newUser.name}"`);
      newUser = {
        name: '',
        email: '',
        password: '',
        role: ROLE.DOWNLOAD | ROLE.VIEWER | ROLE.PASSWD | ROLE.EDIT_SHELFS,
        locale: 'en',
      };
      users = await api.adminUsers();
    } catch (e) {
      notify('error', e instanceof Error ? e.message : 'Create user failed');
    }
  }

  async function saveUserEdit() {
    if (!editingUser) return;
    try {
      const payload: Record<string, unknown> = {
        email: editingUser.email,
        kindle_mail: editingUser.kindle_mail,
        locale: editingUser.locale,
        default_language: editingUser.default_language,
        role: editingUser.role,
        allowed_tags: editingUser.allowed_tags,
        denied_tags: editingUser.denied_tags,
      };
      if (editPw) payload.password = editPw;
      await api.adminUpdateUser(editingUser.id, payload);
      notify('success', `Updated "${editingUser.name}"`);
      editingUser = null;
      editPw = '';
      users = await api.adminUsers();
    } catch (e) {
      notify('error', e instanceof Error ? e.message : 'Update failed');
    }
  }

  async function removeUser(u: User) {
    if (!confirm(`Delete user "${u.name}"?`)) return;
    try {
      await api.adminDeleteUser(u.id);
      notify('success', `Deleted "${u.name}"`);
      users = await api.adminUsers();
    } catch (e) {
      notify('error', e instanceof Error ? e.message : 'Delete failed');
    }
  }

  async function addDomain() {
    if (!newDomain.trim()) return;
    try {
      await api.adminAddDomain(newDomain.trim(), newDomainAllow);
      newDomain = '';
      domains = await api.adminDomains();
      notify('success', 'Domain rule added');
    } catch (e) {
      notify('error', e instanceof Error ? e.message : 'Failed adding domain');
    }
  }

  async function deleteDomain(id: number) {
    try {
      await api.adminDeleteDomain(id);
      domains = await api.adminDomains();
      notify('info', 'Domain rule removed');
    } catch (e) {
      notify('error', e instanceof Error ? e.message : 'Failed');
    }
  }

  async function saveRestrictions() {
    try {
      await api.adminSaveRestrictions(restrictions);
      notify('success', 'Global restrictions saved');
    } catch (e) {
      notify('error', e instanceof Error ? e.message : 'Failed');
    }
  }
</script>

<div class="space-y-5">
  <!-- Top Header -->
  <div class="flex flex-wrap items-center justify-between gap-3 pb-4 border-b sr-border">
    <div class="flex items-center gap-3">
      <div class="w-10 h-10 rounded-xl sr-badge-accent flex items-center justify-center shrink-0">
        <Icons name="shield" class="w-5 h-5" />
      </div>
      <div>
        <h1 class="font-editorial text-xl sm:text-2xl font-bold leading-tight tracking-tight">{tr('Administration & Settings')}</h1>
        <p class="text-xs sr-muted mt-0.5">{activeNavLabel}{#if overview} · ShelfRS v{overview.version}{/if}</p>
      </div>
    </div>
    <button onclick={onBack} class="sr-btn-secondary px-3.5 py-2 text-sm font-medium rounded-xl">
      ← {tr('Back to Library')}
    </button>
  </div>

  <!-- Mobile Horizontal Nav -->
  <div class="lg:hidden flex gap-1.5 overflow-x-auto pb-1 -mx-1 px-1">
    {#each allNavItems as item}
      <button
        type="button"
        onclick={() => switchTab(item.id)}
        class="inline-flex items-center gap-1.5 px-3 py-1.5 text-xs font-medium rounded-xl whitespace-nowrap shrink-0 transition {tab === item.id ? 'sr-nav-active' : 'sr-btn-secondary'}"
      >
        <Icons name={item.icon} class="w-3.5 h-3.5" />
        <span>{tr(item.label)}</span>
      </button>
    {/each}
  </div>

  <!-- Desktop Two-Column Settings Workspace -->
  <div class="grid grid-cols-1 lg:grid-cols-[232px_minmax(0,1fr)] gap-5 items-start">
    <!-- Left Settings Sidebar -->
    <nav class="hidden lg:block sticky top-18 sr-card p-3 space-y-4">
      <div class="relative">
        <Icons name="search" class="w-3.5 h-3.5 sr-muted absolute left-2.5 top-1/2 -translate-y-1/2 pointer-events-none" />
        <input
          bind:value={settingsQuery}
          onkeydown={handleSearchEnter}
          placeholder={tr('Jump to setting…')}
          class="sr-input w-full pl-8 pr-2.5 py-1.5 text-xs"
        />
      </div>

      <div class="space-y-4">
        {#each filteredNavGroups as group}
          <div class="space-y-1">
            <div class="px-2.5 text-[10px] font-semibold uppercase tracking-wider sr-muted">{tr(group.label)}</div>
            {#each group.items as item}
              {@const dot = statusDotFor(item.id)}
              <button
                type="button"
                onclick={() => switchTab(item.id, item.sub)}
                class="w-full flex items-center justify-between gap-2 px-2.5 py-2 text-xs rounded-xl text-left transition {tab === item.id ? 'sr-nav-active' : 'sr-muted hover:bg-[var(--sr-surface-alt)] hover:text-[var(--sr-ink)]'}"
              >
                <span class="flex items-center gap-2 min-w-0">
                  <Icons name={item.icon} class="w-3.5 h-3.5 shrink-0" />
                  <span class="truncate">{tr(item.label)}</span>
                </span>
                {#if dot === 'ok'}
                  <span class="w-2 h-2 rounded-full bg-emerald-500 shrink-0" title={tr('Configured')}></span>
                {:else if dot === 'off'}
                  <span class="w-2 h-2 rounded-full bg-amber-500/70 shrink-0" title={tr('Not Configured')}></span>
                {/if}
              </button>
            {/each}
          </div>
        {:else}
          <div class="px-2.5 py-4 text-xs sr-muted text-center">{tr('No matching settings.')}</div>
        {/each}
      </div>
    </nav>

    <!-- Main Content Column -->
    <div class="min-w-0 space-y-5">
      {#if !cfg || !overview}
        <div class="sr-card py-14 text-center text-sm sr-muted">{tr('Loading settings…')}</div>
      {:else if tab === 'overview'}
        {#if overview.default_admin_password}
          <div class="rounded-2xl border border-rose-300 dark:border-rose-800 bg-rose-50 dark:bg-rose-950/40 px-4 py-3.5 flex flex-wrap items-center justify-between gap-3 text-sm text-rose-900 dark:text-rose-200">
            <div class="flex items-start gap-2.5 min-w-0">
              <Icons name="shield" class="w-4 h-4 mt-0.5 shrink-0 text-rose-600 dark:text-rose-400" />
              <div class="text-xs sm:text-sm">
                <strong class="font-semibold">{tr('Security Warning:')}</strong>
                {tr('The admin account is still using the default password (admin123). Please change it before exposing ShelfRS to the internet.')}
              </div>
            </div>
            <button type="button" onclick={() => switchTab('users')} class="px-3 py-1.5 text-xs font-semibold rounded-xl bg-rose-600 hover:bg-rose-700 text-white shrink-0">
              {tr('Change in Users')} →
            </button>
          </div>
        {/if}

        <!-- KPI Cards -->
        <div class="grid grid-cols-2 md:grid-cols-4 gap-3">
          <div class="sr-card p-4">
            <div class="text-xs sr-muted">{tr('Books')}</div>
            <div class="font-editorial text-2xl font-bold mt-1">{overview.stats?.books ?? 0}</div>
          </div>
          <div class="sr-card p-4">
            <div class="text-xs sr-muted">{tr('Users')}</div>
            <div class="font-editorial text-2xl font-bold mt-1">{overview.users_count}</div>
          </div>
          <div class="sr-card p-4">
            <div class="text-xs sr-muted">{tr('System Memory Used')}</div>
            <div class="font-editorial text-2xl font-bold mt-1">{overview.memory_mb} MB</div>
          </div>
          <div class="sr-card p-4">
            <div class="text-xs sr-muted">{tr('Engine')}</div>
            <div class="font-editorial text-2xl font-bold mt-1">Rust v{overview.version}</div>
          </div>
        </div>

        <!-- System Health Summary -->
        <div class="sr-card p-5 space-y-3">
          <div class="flex items-center justify-between gap-2">
            <h2 class="font-editorial font-bold text-base">{tr('System Health')}</h2>
            <span class="text-[11px] sr-muted">{tr('Click any item to configure')}</span>
          </div>
          <div class="grid grid-cols-1 sm:grid-cols-2 xl:grid-cols-4 gap-2.5 text-xs">
            <button type="button" onclick={() => switchTab('db')} class="sr-action-tile group p-3 text-left flex items-center justify-between gap-2">
              <div class="min-w-0">
                <div class="sr-muted flex items-center gap-1.5">
                  <span class="w-2 h-2 rounded-full {cfg.db_configured ? 'bg-emerald-500' : 'bg-rose-500'}"></span>
                  <span>Calibre DB</span>
                </div>
                <div class="font-semibold mt-1 truncate">{cfg.db_configured ? tr('Connected') : tr('Not set')}</div>
              </div>
              <span class="sr-muted group-hover:text-[var(--sr-accent)] group-hover:translate-x-0.5 transition text-sm">→</span>
            </button>
            <button type="button" onclick={() => switchTab('security', 'ldap')} class="sr-action-tile group p-3 text-left flex items-center justify-between gap-2">
              <div class="min-w-0">
                <div class="sr-muted flex items-center gap-1.5">
                  <span class="w-2 h-2 rounded-full bg-emerald-500"></span>
                  <span>{tr('Login Mode')}</span>
                </div>
                <div class="font-semibold mt-1 truncate">{cfg.config_login_type === 1 ? 'LDAP / AD' : cfg.config_login_type === 2 ? 'Legacy OAuth' : tr('Local DB')}</div>
              </div>
              <span class="sr-muted group-hover:text-[var(--sr-accent)] group-hover:translate-x-0.5 transition text-sm">→</span>
            </button>
            <button type="button" onclick={() => switchTab('security', 'oidc')} class="sr-action-tile group p-3 text-left flex items-center justify-between gap-2">
              <div class="min-w-0">
                <div class="sr-muted flex items-center gap-1.5">
                  <span class="w-2 h-2 rounded-full {oidcCfg?.enabled ? 'bg-emerald-500' : 'bg-stone-400/60'}"></span>
                  <span>SSO (OIDC)</span>
                </div>
                <div class="font-semibold mt-1 truncate">{oidcCfg?.enabled ? oidcCfg.provider_name || tr('Enabled') : tr('Disabled')}</div>
              </div>
              <span class="sr-muted group-hover:text-[var(--sr-accent)] group-hover:translate-x-0.5 transition text-sm">→</span>
            </button>
            <button type="button" onclick={() => switchTab('mail')} class="sr-action-tile group p-3 text-left flex items-center justify-between gap-2">
              <div class="min-w-0">
                <div class="sr-muted flex items-center gap-1.5">
                  <span class="w-2 h-2 rounded-full {cfg.mail_configured ? 'bg-emerald-500' : 'bg-amber-500'}"></span>
                  <span>{tr('Email / Kindle')}</span>
                </div>
                <div class="font-semibold mt-1 truncate">{cfg.mail_configured ? tr('Configured') : tr('Not set')}</div>
              </div>
              <span class="sr-muted group-hover:text-[var(--sr-accent)] group-hover:translate-x-0.5 transition text-sm">→</span>
            </button>
          </div>
        </div>

        <!-- Maintenance Actions Grid -->
        <div class="sr-card p-5 space-y-3">
          <h2 class="font-editorial font-bold text-base">{tr('Maintenance & Quick Actions')}</h2>
          <div class="grid grid-cols-1 md:grid-cols-2 gap-3">
            <div class="sr-card-alt p-3.5 flex flex-wrap sm:flex-nowrap items-center justify-between gap-3">
              <div class="min-w-0">
                <div class="text-sm font-semibold">{tr('Reconnect DB')}</div>
                <div class="text-xs sr-muted mt-0.5">{tr('Reload metadata.db without restarting the server.')}</div>
              </div>
              <button type="button" onclick={() => runTool('/admin/reconnect', 'Reconnect DB')} class="sr-accent-btn inline-flex items-center gap-1.5 px-3.5 py-2 text-xs font-semibold rounded-xl shrink-0">
                <Icons name="refresh" class="w-3.5 h-3.5" />
                <span>{tr('Reconnect DB')}</span>
              </button>
            </div>

            <div class="sr-card-alt p-3.5 flex flex-wrap sm:flex-nowrap items-center justify-between gap-3">
              <div class="min-w-0">
                <div class="text-sm font-semibold">{tr('Backup Metadata OPF')}</div>
                <div class="text-xs sr-muted mt-0.5">{tr('Write metadata.opf sidecar files in the background.')}</div>
              </div>
              <button type="button" onclick={() => runTool('/metadata_backup', 'OPF Backup')} class="sr-btn-secondary inline-flex items-center gap-1.5 px-3.5 py-2 text-xs font-semibold rounded-xl shrink-0">
                <Icons name="archive" class="w-3.5 h-3.5" />
                <span>{tr('Run Backup')}</span>
              </button>
            </div>

            <div class="sr-card-alt p-3.5 flex flex-wrap sm:flex-nowrap items-center justify-between gap-3">
              <div class="min-w-0">
                <div class="text-sm font-semibold">{tr('Refresh Thumbnails')}</div>
                <div class="text-xs sr-muted mt-0.5">{tr('Regenerate cached book cover thumbnails.')}</div>
              </div>
              <button type="button" onclick={() => runTool('/ajax/updateThumbnails', 'Thumbnail Refresh')} class="sr-btn-secondary inline-flex items-center gap-1.5 px-3.5 py-2 text-xs font-semibold rounded-xl shrink-0">
                <Icons name="refresh" class="w-3.5 h-3.5" />
                <span>{tr('Refresh')}</span>
              </button>
            </div>

            <div class="sr-card-alt p-3.5 flex flex-wrap sm:flex-nowrap items-center justify-between gap-3">
              <div class="min-w-0">
                <div class="text-sm font-semibold">{tr('Kobo Full Sync (All Users)')}</div>
                <div class="text-xs sr-muted mt-0.5">{tr('Queue a complete library resync for Kobo devices.')}</div>
              </div>
              <button type="button" onclick={() => runTool('/ajax/fullsync', 'Kobo Full Sync')} class="sr-btn-secondary inline-flex items-center gap-1.5 px-3.5 py-2 text-xs font-semibold rounded-xl shrink-0">
                <Icons name="globe" class="w-3.5 h-3.5" />
                <span>{tr('Sync Now')}</span>
              </button>
            </div>

            <div class="sr-card-alt p-3.5 flex flex-wrap sm:flex-nowrap items-center justify-between gap-3">
              <div class="min-w-0">
                <div class="text-sm font-semibold">{tr('Check Updates')}</div>
                <div class="text-xs sr-muted mt-0.5">{tr('Check GitHub for newer releases.')}</div>
              </div>
              <button type="button" onclick={() => runTool('/get_update_status', 'Update Check', 'GET')} class="sr-btn-secondary inline-flex items-center gap-1.5 px-3.5 py-2 text-xs font-semibold rounded-xl shrink-0">
                <Icons name="download" class="w-3.5 h-3.5" />
                <span>{tr('Check')}</span>
              </button>
            </div>

            <div class="sr-card-alt p-3.5 flex flex-wrap sm:flex-nowrap items-center justify-between gap-3">
              <div class="min-w-0">
                <div class="text-sm font-semibold">{tr('View Logs')}</div>
                <div class="text-xs sr-muted mt-0.5">{tr('Inspect application and access logs live.')}</div>
              </div>
              <button type="button" onclick={() => switchTab('logs')} class="sr-btn-secondary inline-flex items-center gap-1.5 px-3.5 py-2 text-xs font-semibold rounded-xl shrink-0">
                <Icons name="file" class="w-3.5 h-3.5" />
                <span>{tr('View Logs')}</span>
              </button>
            </div>
          </div>
        </div>
      {:else if tab === 'server'}
        <div class="sr-card p-5 space-y-6">
          <div>
            <h2 class="font-editorial font-bold text-lg">{tr('Server & Binaries')}</h2>
            <p class="text-xs sr-muted mt-0.5">{tr('Configure network identity, TLS certificates, and format conversion tools.')}</p>
          </div>

          <section class="space-y-3">
            <h3 class="text-xs font-semibold uppercase tracking-wide sr-muted">{tr('Identity & Network')}</h3>
            <div class="grid grid-cols-1 md:grid-cols-2 gap-4 text-sm">
              <label class="block"><span class="text-xs font-medium sr-muted">{tr('Library Title')}</span><input bind:value={cfg.config_calibre_web_title} class="mt-1 sr-input w-full px-3 py-2" /></label>
              <label class="block"><span class="text-xs font-medium sr-muted">{tr('Trusted Hosts')}</span><input bind:value={cfg.config_trustedhosts} placeholder="Optional comma-separated hostnames" class="mt-1 sr-input w-full px-3 py-2" /></label>
              <label class="block md:col-span-2">
                <span class="text-xs font-medium sr-muted">{tr('Public URL')}</span>
                <input
                  type="url"
                  bind:value={cfg.public_url}
                  placeholder="https://books.example.com"
                  class="mt-1 sr-input w-full px-3 py-2 font-mono text-xs"
                />
                <span class="block text-[11px] sr-muted mt-1">{tr('Used for OPDS, Kobo Sync, KOReader/Readest Sync, and OAuth/Gmail callback URLs. Leave empty to auto-detect from request headers.')}</span>
              </label>
              <label class="block"><span class="text-xs font-medium sr-muted">{tr('Server Port')}</span><input type="number" bind:value={cfg.config_port} class="mt-1 sr-input w-full px-3 py-2 font-mono text-xs" /></label>
              <label class="block"><span class="text-xs font-medium sr-muted">{tr('External Port')}</span><input type="number" bind:value={cfg.config_external_port} class="mt-1 sr-input w-full px-3 py-2 font-mono text-xs" /></label>
            </div>
            <label class="inline-flex items-center gap-2 text-sm cursor-pointer">
              <input type="checkbox" bind:checked={cfg.config_ratelimiter} class="sr-accent-check w-4 h-4 rounded" />
              <span>Enable login &amp; API rate limiter</span>
            </label>
          </section>

          <section class="pt-4 border-t sr-border space-y-3">
            <h3 class="text-xs font-semibold uppercase tracking-wide sr-muted">SSL / TLS (Optional)</h3>
            <div class="grid grid-cols-1 md:grid-cols-2 gap-4">
              <PathPicker label="SSL Certfile (PEM)" bind:value={cfg.config_certfile} placeholder="/path/to/cert.pem" />
              <PathPicker label="SSL Keyfile (PEM)" bind:value={cfg.config_keyfile} placeholder="/path/to/key.pem" />
            </div>
          </section>

          <section class="pt-4 border-t sr-border space-y-3">
            <h3 class="text-xs font-semibold uppercase tracking-wide sr-muted">Converters &amp; External Binaries</h3>
            <label class="block text-sm">
              <span class="text-xs font-medium sr-muted">{tr('Default Convert Engine')}</span>
              <select bind:value={cfg.default_convert_engine} class="mt-1 sr-input w-full px-3 py-2 text-sm">
                <option value="auto">Auto (Built-in boko for EPUB/KFX/AZW3/MOBI, Calibre fallback)</option>
                <option value="calibre">Calibre (ebook-convert default, kepubify for KEPUB)</option>
                <option value="boko">boko (Built-in Rust engine default)</option>
              </select>
            </label>
            <div class="rounded-xl bg-emerald-50/70 dark:bg-emerald-950/30 border border-emerald-200 dark:border-emerald-800 px-3.5 py-2.5 text-xs text-emerald-800 dark:text-emerald-300">
              <strong>Built-in Converter (boko v0.6.0):</strong> Always available in-process — converts <code class="font-mono">EPUB / KFX / AZW3 / MOBI</code> → <code class="font-mono">KFX / AZW3 / EPUB / MD</code> with no external binary.
            </div>
            <div class="grid grid-cols-1 md:grid-cols-2 gap-4">
              <PathPicker label="Calibre Binaries Dir" bind:value={cfg.config_binariesdir} folderOnly placeholder="/usr/bin" />
              <PathPicker label="ebook-convert Path" bind:value={cfg.config_converterpath} placeholder="/usr/bin/ebook-convert" />
              <PathPicker label="Kepubify Path" bind:value={cfg.config_kepubifypath} placeholder="/usr/local/bin/kepubify" />
              <PathPicker label="UnRAR Path" bind:value={cfg.config_rarfile_location} placeholder="/usr/bin/unrar" />
            </div>
          </section>

          <div class="pt-4 border-t sr-border flex justify-end">
            <button onclick={saveConfig} disabled={saving} class="sr-accent-btn px-5 py-2 text-sm font-medium rounded-xl disabled:opacity-50">
              {saving ? 'Saving…' : tr('Save Server Settings')}
            </button>
          </div>
        </div>
      {:else if tab === 'ui'}
        <div class="sr-card p-5 space-y-6">
          <div>
            <h2 class="font-editorial font-bold text-lg">{tr('Display')}</h2>
            <p class="text-xs sr-muted mt-0.5">Default theme, language, pagination, and Calibre sorting preferences.</p>
          </div>

          <section class="space-y-3">
            <h3 class="text-xs font-semibold uppercase tracking-wide sr-muted">{tr('Default Theme')}</h3>
            <div class="grid grid-cols-1 sm:grid-cols-3 gap-3 max-w-2xl">
              <button
                type="button"
                onclick={() => { if (cfg) cfg.config_theme = 0; }}
                class="p-3.5 rounded-xl border text-left transition flex items-center gap-3 {cfg.config_theme === 0 ? 'sr-option-active' : 'sr-btn-secondary'}"
              >
                <span class="w-9 h-9 rounded-lg bg-[#faf7f2] border border-[#e5dccd] flex items-center justify-center text-[#9a3412] shrink-0"><Icons name="sun" class="w-4 h-4" /></span>
                <div class="min-w-0">
                  <div class="text-sm font-semibold">{tr('Light')}</div>
                  <div class="text-[11px] sr-muted truncate">Warm parchment</div>
                </div>
              </button>
              <button
                type="button"
                onclick={() => { if (cfg) cfg.config_theme = 1; }}
                class="p-3.5 rounded-xl border text-left transition flex items-center gap-3 {cfg.config_theme === 1 ? 'sr-option-active' : 'sr-btn-secondary'}"
              >
                <span class="w-9 h-9 rounded-lg bg-[#1f1c19] border border-[#463d33] flex items-center justify-center text-[#fbbf24] shrink-0"><Icons name="moon" class="w-4 h-4" /></span>
                <div class="min-w-0">
                  <div class="text-sm font-semibold">{tr('Dark')}</div>
                  <div class="text-[11px] sr-muted truncate">Warm espresso</div>
                </div>
              </button>
              <button
                type="button"
                onclick={() => { if (cfg) cfg.config_theme = 2; }}
                class="p-3.5 rounded-xl border text-left transition flex items-center gap-3 {cfg.config_theme === 2 ? 'sr-option-active' : 'sr-btn-secondary'}"
              >
                <span class="w-9 h-9 rounded-lg border border-[var(--sr-border-strong)] bg-gradient-to-br from-[#faf7f2] from-50% to-[#1f1c19] to-50% flex items-center justify-center text-[#9a3412] shrink-0"><Icons name="monitor" class="w-4 h-4 drop-shadow-xs" /></span>
                <div class="min-w-0">
                  <div class="text-sm font-semibold">System</div>
                  <div class="text-[11px] sr-muted truncate">Follow OS theme</div>
                </div>
              </button>
            </div>
          </section>

          <section class="pt-4 border-t sr-border grid grid-cols-1 md:grid-cols-3 gap-4 text-sm">
            <label class="block">
              <span class="text-xs font-medium sr-muted">{tr('Default Locale')}</span>
              <select bind:value={cfg.config_default_locale} class="mt-1 sr-input w-full px-3 py-2 text-sm">
                {#each SUPPORTED_LOCALES as loc}
                  <option value={loc.code}>{loc.label}</option>
                {/each}
              </select>
            </label>
            <label class="block">
              <span class="text-xs font-medium sr-muted">{tr('Books Per Page')}</span>
              <input type="number" min="1" max="200" bind:value={cfg.config_books_per_page} class="mt-1 sr-input w-full px-3 py-2" />
              <span class="block mt-1 text-[11px] sr-muted">System default (synced with the library page-size selector).</span>
            </label>
            <div class="block">
              <label for="adm-def-lang" class="text-xs font-medium sr-muted block mb-1">{tr('Default Language')}</label>
              <LanguagePicker id="adm-def-lang" bind:value={cfg.config_default_language} multiple={false} includeAll placeholder="All Languages" />
            </div>
            <label class="block">
              <span class="text-xs font-medium sr-muted">Read Column ID</span>
              <input type="number" min="0" bind:value={cfg.config_read_column} class="mt-1 sr-input w-full px-3 py-2" />
            </label>
            <label class="block">
              <span class="text-xs font-medium sr-muted">Restricted Column ID</span>
              <input type="number" min="0" bind:value={cfg.config_restricted_column} class="mt-1 sr-input w-full px-3 py-2" />
            </label>
            <label class="block md:col-span-3">
              <span class="text-xs font-medium sr-muted">Title Sort Regex</span>
              <input bind:value={cfg.config_title_regex} class="mt-1 sr-input w-full px-3 py-2 font-mono text-xs" />
            </label>
          </section>

          <label class="flex items-center gap-2 text-xs sr-muted cursor-pointer">
            <input type="checkbox" bind:checked={applyLocaleToSelf} class="sr-accent-check rounded" />
            <span>{tr('Apply to my profile too')} — {tr('Note: Your personal profile locale overrides the system default.')}</span>
          </label>

          <div class="pt-4 border-t sr-border flex justify-end">
            <button onclick={saveConfig} disabled={saving} class="sr-accent-btn px-5 py-2 text-sm font-medium rounded-xl disabled:opacity-50">
              {saving ? 'Saving…' : tr('Save Display Settings')}
            </button>
          </div>
        </div>
      {:else if tab === 'features'}
        <div class="sr-card p-5 space-y-6">
          <div>
            <h2 class="font-editorial font-bold text-lg">{tr('Features & Kobo')}</h2>
            <p class="text-xs sr-muted mt-0.5">Enable uploads, public access, device syncing, and default user permissions.</p>
          </div>

          <section class="space-y-3">
            <h3 class="text-xs font-semibold uppercase tracking-wide sr-muted">Access &amp; Onboarding</h3>
            <div class="grid grid-cols-1 md:grid-cols-2 gap-2.5 text-sm">
              <label class="sr-card-alt p-3 flex items-start gap-2.5 cursor-pointer">
                <input type="checkbox" bind:checked={cfg.config_anonbrowse} class="sr-accent-check mt-0.5 rounded" />
                <div><div class="font-medium text-xs sm:text-sm">Anonymous Browsing</div><div class="text-[11px] sr-muted">Let guests browse without signing in.</div></div>
              </label>
              <label class="sr-card-alt p-3 flex items-start gap-2.5 cursor-pointer">
                <input type="checkbox" bind:checked={cfg.config_public_reg} class="sr-accent-check mt-0.5 rounded" />
                <div><div class="font-medium text-xs sm:text-sm">Public Registration</div><div class="text-[11px] sr-muted">Allow visitors to create accounts.</div></div>
              </label>
              <label class="sr-card-alt p-3 flex items-start gap-2.5 cursor-pointer">
                <input type="checkbox" bind:checked={cfg.config_remote_login} class="sr-accent-check mt-0.5 rounded" />
                <div><div class="font-medium text-xs sm:text-sm">Magic Link Login</div><div class="text-[11px] sr-muted">Approve e-reader sign-ins from a signed-in device.</div></div>
              </label>
              <label class="sr-card-alt p-3 flex items-start gap-2.5 cursor-pointer">
                <input type="checkbox" bind:checked={cfg.config_uploading} class="sr-accent-check mt-0.5 rounded" />
                <div><div class="font-medium text-xs sm:text-sm">Enable Uploading</div><div class="text-[11px] sr-muted">Users with the Upload role can add books.</div></div>
              </label>
            </div>
          </section>

          <section class="pt-4 border-t sr-border space-y-3">
            <h3 class="text-xs font-semibold uppercase tracking-wide sr-muted">E-Reader Sync</h3>
            <div class="grid grid-cols-1 md:grid-cols-3 gap-2.5 text-sm">
              <label class="sr-card-alt p-3 flex items-start gap-2.5 cursor-pointer">
                <input type="checkbox" bind:checked={cfg.config_kobo_sync} class="sr-accent-check mt-0.5 rounded" />
                <div><div class="font-medium text-xs sm:text-sm">Kobo Sync</div><div class="text-[11px] sr-muted">Sync shelves &amp; progress to Kobo.</div></div>
              </label>
              <label class="sr-card-alt p-3 flex items-start gap-2.5 cursor-pointer">
                <input type="checkbox" bind:checked={cfg.config_kobo_proxy} class="sr-accent-check mt-0.5 rounded" />
                <div><div class="font-medium text-xs sm:text-sm">Kobo Store Proxy</div><div class="text-[11px] sr-muted">Forward store requests to Kobo API.</div></div>
              </label>
              <label class="sr-card-alt p-3 flex items-start gap-2.5 cursor-pointer">
                <input type="checkbox" bind:checked={cfg.kosync_enabled} class="sr-accent-check mt-0.5 rounded" />
                <div><div class="font-medium text-xs sm:text-sm">KOReader Sync</div><div class="text-[11px] sr-muted">Built-in KOSync endpoint.</div></div>
              </label>
            </div>
          </section>

          <section class="pt-4 border-t sr-border space-y-3">
            <h3 class="text-xs font-semibold uppercase tracking-wide sr-muted">File Handling &amp; Metadata</h3>
            <div class="grid grid-cols-1 md:grid-cols-3 gap-2.5 text-sm">
              <label class="sr-card-alt p-3 flex items-start gap-2.5 cursor-pointer">
                <input type="checkbox" bind:checked={cfg.config_embed_metadata} class="sr-accent-check mt-0.5 rounded" />
                <div><div class="font-medium text-xs sm:text-sm">Embed Metadata</div><div class="text-[11px] sr-muted">Write tags into downloaded files.</div></div>
              </label>
              <label class="sr-card-alt p-3 flex items-start gap-2.5 cursor-pointer">
                <input type="checkbox" bind:checked={cfg.config_unicode_filename} class="sr-accent-check mt-0.5 rounded" />
                <div><div class="font-medium text-xs sm:text-sm">Unicode Filenames</div><div class="text-[11px] sr-muted">Keep non-ASCII characters in paths.</div></div>
              </label>
              <label class="sr-card-alt p-3 flex items-start gap-2.5 cursor-pointer">
                <input type="checkbox" bind:checked={cfg.config_check_extensions} class="sr-accent-check mt-0.5 rounded" />
                <div><div class="font-medium text-xs sm:text-sm">Check Extensions</div><div class="text-[11px] sr-muted">Restrict uploads to listed formats.</div></div>
              </label>
            </div>
            <div class="grid grid-cols-1 md:grid-cols-3 gap-4 text-sm">
              <label class="block md:col-span-2"><span class="text-xs font-medium sr-muted">Upload Formats</span><input bind:value={cfg.config_upload_formats} class="mt-1 sr-input w-full px-3 py-2 font-mono text-xs" /></label>
              <label class="block"><span class="text-xs font-medium sr-muted">Kobo Sync Limit</span><input type="number" min="1" bind:value={cfg.config_kobo_sync_limit} class="mt-1 sr-input w-full px-3 py-2" /></label>
              <div class="md:col-span-3 sr-card-alt px-3.5 py-2.5 flex flex-wrap items-center justify-between gap-2 text-xs">
                <div>
                  <span class="font-semibold">Metadata Providers, API Keys &amp; Fallback</span>
                  <span class="sr-muted ml-1.5">Configure Google Books, ComicVine, Open Library &amp; custom plugins in one place.</span>
                </div>
                <button type="button" onclick={() => switchTab('metadata')} class="sr-btn-secondary px-3 py-1 rounded-lg font-semibold shrink-0">
                  Manage Metadata →
                </button>
              </div>
            </div>
          </section>

          <section class="pt-4 border-t sr-border space-y-2">
            <h3 class="text-xs font-semibold uppercase tracking-wide sr-muted">Default Role for New Users</h3>
            <div class="flex flex-wrap gap-2 text-xs">
              {#each roleFlags as rf}
                <label class="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg border cursor-pointer transition {(cfg.config_default_role & rf.key) === rf.key ? 'sr-option-active font-medium' : 'sr-btn-secondary'}">
                  <input
                    type="checkbox"
                    checked={(cfg.config_default_role & rf.key) === rf.key}
                    onchange={() => { if (cfg) cfg.config_default_role = cfg.config_default_role ^ rf.key; }}
                    class="sr-accent-check rounded"
                  />
                  {rf.label}
                </label>
              {/each}
            </div>
          </section>

          <div class="pt-4 border-t sr-border flex justify-end">
            <button onclick={saveConfig} disabled={saving} class="sr-accent-btn px-5 py-2 text-sm font-medium rounded-xl disabled:opacity-50">
              {saving ? 'Saving…' : tr('Save Feature Settings')}
            </button>
          </div>
        </div>
      {:else if tab === 'mail'}
        <div class="sr-card p-5 space-y-5">
          <div>
            <h2 class="font-editorial font-bold text-lg">{tr('Email / Gmail')}</h2>
            <p class="text-xs sr-muted mt-0.5">{tr('Send ebooks directly to Kindle or e-reader email addresses.')}</p>
          </div>

          <div class="grid grid-cols-1 sm:grid-cols-2 gap-3">
            <button
              type="button"
              onclick={() => { if (cfg) cfg.mail_server_type = 0; }}
              class="p-3.5 rounded-xl border text-left transition {cfg.mail_server_type === 0 ? 'sr-option-active' : 'sr-btn-secondary'}"
            >
              <div class="font-semibold text-sm">{tr('SMTP Server')}</div>
              <div class="text-xs sr-muted mt-0.5">{tr('Gmail App Password, Fastmail, Self-hosted SMTP…')}</div>
            </button>
            <button
              type="button"
              onclick={() => { if (cfg) cfg.mail_server_type = 1; }}
              class="p-3.5 rounded-xl border text-left transition {cfg.mail_server_type === 1 ? 'sr-option-active' : 'sr-btn-secondary'}"
            >
              <div class="font-semibold text-sm">{tr('Gmail API (OAuth2)')}</div>
              <div class="text-xs sr-muted mt-0.5">{tr('Connect via Google Cloud OAuth credentials.')}</div>
            </button>
          </div>

          <label class="block text-sm">
            <span class="text-xs font-medium sr-muted">{tr('From Address')}</span>
            <input bind:value={cfg.mail_from} placeholder="you@gmail.com" class="mt-1 sr-input w-full px-3 py-2" />
          </label>

          {#if cfg.mail_server_type === 0}
            <div class="grid grid-cols-1 md:grid-cols-2 gap-4 text-sm">
              <label class="block"><span class="text-xs font-medium sr-muted">{tr('SMTP Host')}</span><input bind:value={cfg.mail_server} placeholder="smtp.gmail.com" class="mt-1 sr-input w-full px-3 py-2 font-mono text-xs" /></label>
              <label class="block"><span class="text-xs font-medium sr-muted">{tr('SMTP Port')}</span><input type="number" bind:value={cfg.mail_port} class="mt-1 sr-input w-full px-3 py-2 font-mono text-xs" /></label>
              <label class="block">
                <span class="text-xs font-medium sr-muted">{tr('Encryption')}</span>
                <select bind:value={cfg.mail_use_ssl} class="mt-1 sr-input w-full px-3 py-2 text-sm">
                  <option value={0}>{tr('Plain')}</option>
                  <option value={1}>STARTTLS (587)</option>
                  <option value={2}>SSL/TLS (465)</option>
                </select>
              </label>
              <label class="block"><span class="text-xs font-medium sr-muted">{tr('Login / Username')}</span><input bind:value={cfg.mail_login} class="mt-1 sr-input w-full px-3 py-2" /></label>
              <label class="block md:col-span-2"><span class="text-xs font-medium sr-muted">{tr('Password (leave blank to keep)')}</span><input type="password" bind:value={mailPassword} class="mt-1 sr-input w-full px-3 py-2" /></label>
            </div>
            <div class="sr-card-alt px-3.5 py-2.5 text-xs sr-muted">
              {tr('Tip for Gmail SMTP: use')} <code class="font-mono">smtp.gmail.com</code>, {tr('port')} <code class="font-mono">587</code>, <code class="font-mono">STARTTLS</code>, {tr('and a 16-character Google App Password.')}
            </div>
          {:else}
            <div class="space-y-4">
              <div class="flex flex-wrap items-center justify-between gap-2 rounded-xl border px-3.5 py-2.5 text-sm {gmailStatus.connected ? 'border-emerald-300 dark:border-emerald-800 bg-emerald-50/70 dark:bg-emerald-950/30 text-emerald-800 dark:text-emerald-300' : 'border-amber-300 dark:border-amber-800 bg-amber-50/70 dark:bg-amber-950/30 text-amber-800 dark:text-amber-300'}">
                <div>
                  {#if gmailStatus.connected}
                    <strong>{tr('Connected')}</strong>{#if gmailStatus.email} — {gmailStatus.email}{/if}
                  {:else}
                    <strong>{tr('Not connected')}</strong> — {tr('enter Google OAuth2 Client ID & Secret, then click Connect Gmail.')}
                  {/if}
                </div>
                {#if gmailStatus.connected}
                  <button onclick={disconnectGmail} class="px-2.5 py-1 text-xs rounded-lg border border-rose-300 dark:border-rose-700 text-rose-700 dark:text-rose-300 hover:bg-rose-50 dark:hover:bg-rose-950/40">{tr('Disconnect')}</button>
                {/if}
              </div>

              <div class="grid grid-cols-1 md:grid-cols-2 gap-4 text-sm">
                <label class="block"><span class="text-xs font-medium sr-muted">Google OAuth Client ID</span><input bind:value={gmailClientId} placeholder="xxx.apps.googleusercontent.com" class="mt-1 sr-input w-full px-3 py-2 font-mono text-xs" /></label>
                <label class="block"><span class="text-xs font-medium sr-muted">Google OAuth Client Secret</span><input type="password" bind:value={gmailClientSecret} placeholder={gmailStatus.clientId ? tr('Leave blank to keep saved secret') : 'GOCSPX-...'} class="mt-1 sr-input w-full px-3 py-2 font-mono text-xs" /></label>
              </div>

              <div class="sr-card-alt px-3.5 py-2.5 text-xs space-y-1.5">
                <div class="sr-muted">{tr('Authorized Redirect URI to add in Google Cloud Console:')}</div>
                <div class="flex flex-wrap items-center gap-2">
                  <code class="font-mono break-all select-all">{gmailRedirectUri}</code>
                  <button type="button" onclick={copyRedirectUri} class="sr-btn-secondary px-2 py-0.5 rounded-lg">{tr('Copy')}</button>
                </div>
              </div>

              <button onclick={connectGmail} disabled={connectingGmail} class="px-4 py-2 text-sm font-medium rounded-xl bg-emerald-600 text-white hover:bg-emerald-700 disabled:opacity-50">
                {connectingGmail ? tr('Redirecting…') : gmailStatus.connected ? tr('Reconnect Gmail (OAuth2)') : tr('Connect Gmail (OAuth2)')}
              </button>

              <details class="sr-card-alt px-3.5 py-2.5 text-sm">
                <summary class="cursor-pointer text-xs font-medium sr-muted">{tr('Advanced: Import / Edit Raw Token JSON')}</summary>
                <textarea rows="4" bind:value={cfg.mail_gmail_token} class="mt-2 sr-input w-full px-3 py-2 font-mono text-xs"></textarea>
              </details>
            </div>
          {/if}

          <div class="pt-4 border-t sr-border flex flex-wrap items-center justify-between gap-3">
            <div class="flex flex-wrap items-center gap-2">
              <input
                type="email"
                bind:value={testMailTo}
                placeholder="test@example.com"
                class="sr-input px-3 py-1.5 text-sm w-56"
              />
              <button onclick={sendTestMail} disabled={testingMail} class="sr-btn-secondary px-3 py-1.5 text-sm rounded-xl disabled:opacity-50">
                {testingMail ? 'Sending…' : tr('Send Test Email')}
              </button>
            </div>
            <button onclick={saveConfig} disabled={saving} class="sr-accent-btn px-5 py-2 text-sm font-medium rounded-xl disabled:opacity-50">{tr('Save Mail Settings')}</button>
          </div>
        </div>
      {:else if tab === 'security'}
        <div class="space-y-4">
          <!-- Sub-tabs inside Security & Auth -->
          <div class="flex flex-wrap gap-2">
            <button
              type="button"
              onclick={() => (securitySub = 'mode')}
              class="inline-flex items-center gap-2 px-3.5 py-2 text-xs sm:text-sm font-medium rounded-xl border transition {securitySub === 'mode' ? 'sr-chip-active' : 'sr-btn-secondary'}"
            >
              <Icons name="shield" class="w-4 h-4" />
              <span>{tr('Login & Policy')}</span>
            </button>
            <button
              type="button"
              onclick={() => (securitySub = 'ldap')}
              class="inline-flex items-center gap-2 px-3.5 py-2 text-xs sm:text-sm font-medium rounded-xl border transition {securitySub === 'ldap' ? 'sr-chip-active' : 'sr-btn-secondary'}"
            >
              <span class="w-2 h-2 rounded-full {cfg.config_login_type === 1 ? 'bg-emerald-400' : 'bg-stone-400/60'}"></span>
              <span>LDAP / AD</span>
            </button>
            <button
              type="button"
              onclick={() => (securitySub = 'oidc')}
              class="inline-flex items-center gap-2 px-3.5 py-2 text-xs sm:text-sm font-medium rounded-xl border transition {securitySub === 'oidc' ? 'sr-chip-active' : 'sr-btn-secondary'}"
            >
              <span class="w-2 h-2 rounded-full {oidcCfg?.enabled ? 'bg-emerald-400' : 'bg-stone-400/60'}"></span>
              <span>OAuth2 / OIDC</span>
            </button>
            <button
              type="button"
              onclick={() => (securitySub = 'proxy')}
              class="inline-flex items-center gap-2 px-3.5 py-2 text-xs sm:text-sm font-medium rounded-xl border transition {securitySub === 'proxy' ? 'sr-chip-active' : 'sr-btn-secondary'}"
            >
              <span class="w-2 h-2 rounded-full {cfg.config_allow_reverse_proxy_header_login ? 'bg-emerald-400' : 'bg-stone-400/60'}"></span>
              <span>Reverse Proxy</span>
            </button>
            <button
              type="button"
              onclick={() => (securitySub = 'ipban')}
              class="inline-flex items-center gap-2 px-3.5 py-2 text-xs sm:text-sm font-medium rounded-xl border transition {securitySub === 'ipban' ? 'sr-chip-active' : 'sr-btn-secondary'}"
            >
              <Icons name="shield" class="w-4 h-4" />
              <span>{tr('IP Ban')}</span>
            </button>
          </div>

          {#if securitySub === 'mode'}
            <div class="sr-card p-5 space-y-5">
              <div>
                <h2 class="font-editorial font-bold text-lg">{tr('Primary Login Method')}</h2>
                <p class="text-xs sr-muted mt-0.5">
                  {tr('Choose how users authenticate with username & password.')}
                  <button type="button" onclick={() => (securitySub = 'oidc')} class="sr-accent-text hover:underline font-medium">OAuth2 / OIDC (Authelia)</button>
                  {tr('and')}
                  <button type="button" onclick={() => (securitySub = 'proxy')} class="sr-accent-text hover:underline font-medium">Reverse Proxy Auth</button>
                  {tr('can run alongside any mode.')}
                </p>
              </div>

              <div class="grid grid-cols-1 md:grid-cols-3 gap-3">
                {#each ([
                  { id: 0, title: tr('Standard (Local DB)'), desc: tr('Authenticate using accounts stored directly in ShelfRS.') },
                  { id: 1, title: 'LDAP / Active Directory', desc: tr('Verify passwords against OpenLDAP, LLDAP, or AD. Auto-provisions users.') },
                  { id: 2, title: tr('Legacy OAuth2'), desc: tr('Calibre-Web legacy GitHub / Google provider linking.') },
                ] as const) as m}
                  <button
                    type="button"
                    onclick={() => { if (cfg) cfg.config_login_type = m.id; }}
                    class="text-left p-4 rounded-xl border transition space-y-1.5 {cfg.config_login_type === m.id ? 'sr-option-active' : 'sr-btn-secondary'}"
                  >
                    <div class="flex items-center justify-between gap-2">
                      <span class="font-semibold text-sm">{m.title}</span>
                      {#if cfg.config_login_type === m.id}
                        <span class="px-2 py-0.5 rounded-full text-[10px] font-semibold sr-accent-btn">{tr('Active')}</span>
                      {/if}
                    </div>
                    <p class="text-xs sr-muted leading-relaxed">{m.desc}</p>
                  </button>
                {/each}
              </div>

              <div class="pt-4 border-t sr-border space-y-4">
                <div class="flex flex-wrap items-center justify-between gap-3">
                  <div>
                    <h3 class="font-semibold text-sm">Password Policy</h3>
                    <p class="text-xs sr-muted mt-0.5">
                      {cfg.config_password_policy ? policySummary : 'Enforcement is off — any non-empty password is accepted.'}
                    </p>
                  </div>
                  <label class="inline-flex items-center gap-2 text-sm font-medium cursor-pointer select-none">
                    <input type="checkbox" bind:checked={cfg.config_password_policy} class="sr-accent-check w-4 h-4 rounded" />
                    <span>Enforce policy</span>
                  </label>
                </div>

                <div class="grid grid-cols-1 md:grid-cols-12 gap-4 items-end transition {cfg.config_password_policy ? '' : 'opacity-50 pointer-events-none'}">
                  <label class="md:col-span-3 block text-sm">
                    <span class="text-xs font-medium sr-muted">Min Length</span>
                    <input type="number" min="4" max="128" bind:value={cfg.config_password_min_length} class="mt-1 sr-input w-full px-3 py-2" />
                  </label>
                  <div class="md:col-span-9 grid grid-cols-2 sm:grid-cols-4 gap-2 text-xs">
                    <label class="flex items-center gap-2 px-3 py-2.5 rounded-lg border cursor-pointer transition {cfg.config_password_number ? 'sr-option-active font-medium' : 'sr-btn-secondary'}">
                      <input type="checkbox" bind:checked={cfg.config_password_number} class="sr-accent-check rounded" /> Digit (0–9)
                    </label>
                    <label class="flex items-center gap-2 px-3 py-2.5 rounded-lg border cursor-pointer transition {cfg.config_password_lower ? 'sr-option-active font-medium' : 'sr-btn-secondary'}">
                      <input type="checkbox" bind:checked={cfg.config_password_lower} class="sr-accent-check rounded" /> Lowercase (a–z)
                    </label>
                    <label class="flex items-center gap-2 px-3 py-2.5 rounded-lg border cursor-pointer transition {cfg.config_password_upper ? 'sr-option-active font-medium' : 'sr-btn-secondary'}">
                      <input type="checkbox" bind:checked={cfg.config_password_upper} class="sr-accent-check rounded" /> Uppercase (A–Z)
                    </label>
                    <label class="flex items-center gap-2 px-3 py-2.5 rounded-lg border cursor-pointer transition {cfg.config_password_special ? 'sr-option-active font-medium' : 'sr-btn-secondary'}">
                      <input type="checkbox" bind:checked={cfg.config_password_special} class="sr-accent-check rounded" /> Special (!@#…)
                    </label>
                  </div>
                </div>
              </div>

              <div class="pt-4 border-t sr-border flex justify-end">
                <button onclick={saveConfig} disabled={saving} class="sr-accent-btn px-5 py-2 text-sm font-medium rounded-xl disabled:opacity-50">
                  {saving ? 'Saving…' : 'Save Login & Policy'}
                </button>
              </div>
            </div>
          {:else if securitySub === 'ldap'}
            <div class="sr-card p-5 space-y-5">
              <div class="flex flex-wrap items-start justify-between gap-3">
                <div>
                  <div class="flex items-center gap-2">
                    <h2 class="font-editorial font-bold text-lg">LDAP / Active Directory</h2>
                    <span class="px-2 py-0.5 rounded-full text-[11px] font-semibold {cfg.config_login_type === 1 ? 'bg-emerald-100 text-emerald-800 dark:bg-emerald-900/40 dark:text-emerald-300' : 'sr-card-alt sr-muted'}">
                      {cfg.config_login_type === 1 ? 'Active' : 'Inactive'}
                    </span>
                  </div>
                  <p class="text-xs sr-muted mt-0.5">Users are verified against your directory and auto-created in ShelfRS on first sign-in.</p>
                </div>
                {#if cfg.config_login_type !== 1}
                  <button
                    type="button"
                    onclick={() => { if (cfg) cfg.config_login_type = 1; notify('info', 'LDAP mode selected — remember to Save'); }}
                    class="px-3 py-1.5 text-xs font-medium rounded-xl bg-emerald-600 text-white hover:bg-emerald-700"
                  >Activate LDAP Login</button>
                {:else}
                  <button
                    type="button"
                    onclick={() => { if (cfg) cfg.config_login_type = 0; notify('info', 'Switched back to Standard DB — remember to Save'); }}
                    class="sr-btn-secondary px-3 py-1.5 text-xs font-medium rounded-xl"
                  >Switch to Local DB</button>
                {/if}
              </div>

              <div class="sr-card-alt flex flex-wrap items-center gap-2 px-3.5 py-2.5 text-xs">
                <span class="font-medium sr-muted mr-1">Quick preset:</span>
                <button type="button" onclick={() => applyLdapPreset('openldap')} class="sr-btn-secondary px-2.5 py-1 rounded-lg bg-[var(--sr-surface)]">OpenLDAP</button>
                <button type="button" onclick={() => applyLdapPreset('lldap')} class="sr-btn-secondary px-2.5 py-1 rounded-lg bg-[var(--sr-surface)]">LLDAP</button>
                <button type="button" onclick={() => applyLdapPreset('ad')} class="sr-btn-secondary px-2.5 py-1 rounded-lg bg-[var(--sr-surface)]">Active Directory</button>
              </div>

              <div class="space-y-3">
                <h3 class="text-xs font-semibold uppercase tracking-wide sr-muted">1. Server Connection</h3>
                <div class="grid grid-cols-1 md:grid-cols-12 gap-4 text-sm">
                  <label class="md:col-span-6 block">
                    <span class="text-xs font-medium sr-muted">Server Host</span>
                    <input bind:value={cfg.config_ldap_provider_url} placeholder="ldap.example.com" class="mt-1 sr-input w-full px-3 py-2 font-mono text-xs" />
                    <span class="block mt-1 text-[11px] sr-muted">Hostname or IP without <code>ldap://</code> prefix.</span>
                  </label>
                  <label class="md:col-span-4 block">
                    <span class="text-xs font-medium sr-muted">Encryption</span>
                    <select
                      value={cfg.config_ldap_encryption}
                      onchange={(e) => handleLdapEncryptionChange(Number((e.currentTarget as HTMLSelectElement).value))}
                      class="mt-1 sr-input w-full px-3 py-2 text-xs"
                    >
                      <option value={0}>None / Plain LDAP (port 389)</option>
                      <option value={1}>LDAPS / SSL/TLS (port 636)</option>
                    </select>
                    <span class="block mt-1 text-[11px] sr-muted">Auto-adjusts default port 389 ↔ 636.</span>
                  </label>
                  <label class="md:col-span-2 block">
                    <span class="text-xs font-medium sr-muted">Port</span>
                    <input type="number" min="1" max="65535" bind:value={cfg.config_ldap_port} placeholder="389" class="mt-1 sr-input w-full px-3 py-2 font-mono text-xs" />
                  </label>
                </div>
              </div>

              <div class="pt-4 border-t sr-border space-y-3">
                <h3 class="text-xs font-semibold uppercase tracking-wide sr-muted">2. Directory &amp; User Lookup</h3>
                <div class="grid grid-cols-1 md:grid-cols-2 gap-4 text-sm">
                  <label class="block">
                    <span class="text-xs font-medium sr-muted">Base DN</span>
                    <input bind:value={cfg.config_ldap_dn} placeholder="ou=users,dc=example,dc=com" class="mt-1 sr-input w-full px-3 py-2 font-mono text-xs" />
                    <span class="block mt-1 text-[11px] sr-muted">Root DN used to build user bind DN.</span>
                  </label>
                  <label class="block">
                    <span class="text-xs font-medium sr-muted">User Object Filter</span>
                    <input bind:value={cfg.config_ldap_user_object} placeholder="uid=%s" class="mt-1 sr-input w-full px-3 py-2 font-mono text-xs" />
                    <span class="block mt-1 text-[11px] sr-muted"><code>%s</code> is replaced by the login username (e.g. <code>uid=%s</code> or <code>sAMAccountName=%s</code>).</span>
                  </label>
                </div>
                <label class="inline-flex items-center gap-2 text-xs cursor-pointer">
                  <input type="checkbox" bind:checked={cfg.config_ldap_openldap} class="sr-accent-check rounded" />
                  <span>OpenLDAP schema (uncheck for Microsoft Active Directory)</span>
                </label>
              </div>

              <div class="pt-4 border-t sr-border space-y-3">
                <h3 class="text-xs font-semibold uppercase tracking-wide sr-muted">3. Service Bind Account <span class="font-normal normal-case opacity-75">(used by Test LDAP Bind)</span></h3>
                <div class="grid grid-cols-1 md:grid-cols-2 gap-4 text-sm">
                  <label class="block">
                    <span class="text-xs font-medium sr-muted">Service Bind DN</span>
                    <input bind:value={cfg.config_ldap_serv_username} placeholder="cn=readonly,dc=example,dc=com" class="mt-1 sr-input w-full px-3 py-2 font-mono text-xs" />
                  </label>
                  <label class="block">
                    <span class="text-xs font-medium sr-muted">Service Bind Password</span>
                    <div class="mt-1 relative">
                      <input
                        type={showLdapPw ? 'text' : 'password'}
                        bind:value={ldapPassword}
                        placeholder="Leave blank to keep saved password"
                        class="sr-input w-full px-3 py-2 pr-9 font-mono text-xs"
                      />
                      <button
                        type="button"
                        onclick={() => (showLdapPw = !showLdapPw)}
                        class="absolute right-2 top-1/2 -translate-y-1/2 p-1 sr-muted hover:text-[var(--sr-ink)]"
                        aria-label={showLdapPw ? 'Hide password' : 'Show password'}
                      >
                        <Icons name={showLdapPw ? 'eye-off' : 'eye'} class="w-4 h-4" />
                      </button>
                    </div>
                  </label>
                </div>
              </div>

              <details class="sr-card-alt px-4 py-3 text-sm" open={Boolean(cfg.config_ldap_group_name)}>
                <summary class="cursor-pointer text-xs font-semibold uppercase tracking-wide sr-muted flex items-center justify-between">
                  <span>4. Group Settings <span class="font-normal normal-case opacity-75">(optional)</span></span>
                  {#if cfg.config_ldap_group_name}
                    <span class="font-mono normal-case text-[11px] sr-accent-text truncate max-w-52">{cfg.config_ldap_group_name}</span>
                  {/if}
                </summary>
                <div class="mt-3 grid grid-cols-1 md:grid-cols-2 gap-4">
                  <label class="block">
                    <span class="text-xs font-medium sr-muted">Group Name / DN</span>
                    <input bind:value={cfg.config_ldap_group_name} placeholder="cn=readers,ou=groups,dc=example,dc=com" class="mt-1 sr-input w-full px-3 py-2 font-mono text-xs" />
                  </label>
                  <label class="block">
                    <span class="text-xs font-medium sr-muted">Group Members Field</span>
                    <input bind:value={cfg.config_ldap_group_members_field} placeholder="member" class="mt-1 sr-input w-full px-3 py-2 font-mono text-xs" />
                  </label>
                </div>
              </details>

              {#if ldapTestResult}
                <div class="rounded-xl border px-3.5 py-2.5 text-xs flex items-start gap-2 {ldapTestResult.ok ? 'bg-emerald-50 dark:bg-emerald-950/30 border-emerald-200 dark:border-emerald-800 text-emerald-800 dark:text-emerald-200' : 'bg-rose-50 dark:bg-rose-950/30 border-rose-200 dark:border-rose-800 text-rose-800 dark:text-rose-200'}">
                  <span class="font-bold">{ldapTestResult.ok ? '✓' : '✕'}</span>
                  <span class="break-words">{ldapTestResult.message}</span>
                </div>
              {/if}

              <div class="pt-4 border-t sr-border flex flex-wrap items-center justify-end gap-2">
                <button type="button" onclick={saveAndTestLdap} disabled={ldapTesting || saving} class="sr-btn-secondary px-4 py-2 text-sm rounded-xl disabled:opacity-50">
                  {ldapTesting ? 'Testing Bind…' : 'Save & Test Bind'}
                </button>
                <button onclick={saveConfig} disabled={saving || ldapTesting} class="sr-accent-btn px-5 py-2 text-sm font-medium rounded-xl disabled:opacity-50">
                  {saving ? 'Saving…' : 'Save LDAP Settings'}
                </button>
              </div>
            </div>
          {:else if securitySub === 'oidc'}
            {#if oidcCfg}
              <div class="sr-card p-5 space-y-5">
                <div class="flex flex-wrap items-start justify-between gap-3">
                  <div>
                    <div class="flex items-center gap-2">
                      <h2 class="font-editorial font-bold text-lg">Custom OAuth2 / OIDC</h2>
                      <span class="px-2 py-0.5 rounded-full text-[11px] font-semibold {oidcCfg.enabled ? 'bg-emerald-100 text-emerald-800 dark:bg-emerald-900/40 dark:text-emerald-300' : 'sr-card-alt sr-muted'}">
                        {oidcCfg.enabled ? 'Enabled' : 'Disabled'}
                      </span>
                    </div>
                    <p class="text-xs sr-muted mt-0.5">Authelia, Authentik, Keycloak, Pocket ID… Admins can always fall back with <code>/login?local=1</code>.</p>
                  </div>
                  <label class="sr-card-alt inline-flex items-center gap-2 text-sm font-medium cursor-pointer select-none px-3 py-1.5">
                    <input type="checkbox" bind:checked={oidcCfg.enabled} class="sr-accent-check w-4 h-4 rounded" />
                    Enable SSO
                  </label>
                </div>

                <div class="space-y-2">
                  <h3 class="text-xs font-semibold uppercase tracking-wide sr-muted">1. Callback / Redirect URI</h3>
                  <div class="sr-card-alt px-3.5 py-2.5 flex flex-wrap items-center justify-between gap-2 text-xs">
                    <code class="font-mono break-all select-all">{oidcCfg.redirect_uri_override || oidcCfg.callback_url}</code>
                    <button
                      type="button"
                      onclick={() => oidcCfg && copyText(oidcCfg.redirect_uri_override || oidcCfg.callback_url, 'Callback URL')}
                      class="sr-btn-secondary px-2.5 py-1 rounded-lg bg-[var(--sr-surface)] shrink-0"
                    >Copy</button>
                  </div>
                </div>

                <div class="pt-4 border-t sr-border space-y-3">
                  <h3 class="text-xs font-semibold uppercase tracking-wide sr-muted">2. Provider Endpoints</h3>
                  <div class="flex flex-wrap items-end gap-2 text-sm">
                    <label class="flex-1 min-w-[240px] block">
                      <span class="text-xs font-medium sr-muted">Issuer URL (Auto-Discovery)</span>
                      <input bind:value={oidcCfg.issuer_url} placeholder="https://auth.example.com" class="mt-1 sr-input w-full px-3 py-2 font-mono text-xs" />
                    </label>
                    <button type="button" onclick={discoverOidc} disabled={oidcDiscovering} class="sr-btn-secondary px-3.5 py-2 text-xs font-medium rounded-xl disabled:opacity-50">
                      {oidcDiscovering ? 'Discovering…' : 'Auto-discover'}
                    </button>
                  </div>
                  <div class="grid grid-cols-1 md:grid-cols-2 gap-4 text-sm">
                    <label class="block"><span class="text-xs font-medium sr-muted">Authorization URL</span><input bind:value={oidcCfg.authorization_url} placeholder="https://auth.example.com/api/oidc/authorization" class="mt-1 sr-input w-full px-3 py-2 font-mono text-xs" /></label>
                    <label class="block"><span class="text-xs font-medium sr-muted">Token URL</span><input bind:value={oidcCfg.token_url} placeholder="https://auth.example.com/api/oidc/token" class="mt-1 sr-input w-full px-3 py-2 font-mono text-xs" /></label>
                    <label class="block"><span class="text-xs font-medium sr-muted">UserInfo URL</span><input bind:value={oidcCfg.userinfo_url} placeholder="https://auth.example.com/api/oidc/userinfo" class="mt-1 sr-input w-full px-3 py-2 font-mono text-xs" /></label>
                    <label class="block"><span class="text-xs font-medium sr-muted">Scopes</span><input bind:value={oidcCfg.scopes} placeholder="openid profile email groups" class="mt-1 sr-input w-full px-3 py-2 font-mono text-xs" /></label>
                  </div>
                </div>

                <div class="pt-4 border-t sr-border space-y-3">
                  <h3 class="text-xs font-semibold uppercase tracking-wide sr-muted">3. Client Credentials</h3>
                  <div class="grid grid-cols-1 md:grid-cols-2 gap-4 text-sm">
                    <label class="block"><span class="text-xs font-medium sr-muted">Display Name</span><input bind:value={oidcCfg.provider_name} placeholder="Authelia" class="mt-1 sr-input w-full px-3 py-2" /></label>
                    <label class="block"><span class="text-xs font-medium sr-muted">Client ID</span><input bind:value={oidcCfg.client_id} placeholder="shelfrs" class="mt-1 sr-input w-full px-3 py-2 font-mono text-xs" /></label>
                    <label class="block">
                      <span class="text-xs font-medium sr-muted">Client Secret</span>
                      <div class="mt-1 relative">
                        <input
                          type={showOidcSecret ? 'text' : 'password'}
                          bind:value={oidcClientSecret}
                          placeholder={oidcCfg.has_client_secret ? 'Leave blank to keep saved secret' : 'Enter client secret'}
                          class="sr-input w-full px-3 py-2 pr-9 font-mono text-xs"
                        />
                        <button
                          type="button"
                          onclick={() => (showOidcSecret = !showOidcSecret)}
                          class="absolute right-2 top-1/2 -translate-y-1/2 p-1 sr-muted hover:text-[var(--sr-ink)]"
                          aria-label={showOidcSecret ? 'Hide secret' : 'Show secret'}
                        >
                          <Icons name={showOidcSecret ? 'eye-off' : 'eye'} class="w-4 h-4" />
                        </button>
                      </div>
                    </label>
                    <label class="block">
                      <span class="text-xs font-medium sr-muted">Token Auth Method</span>
                      <select bind:value={oidcCfg.token_auth_method} class="mt-1 sr-input w-full px-3 py-2 text-xs">
                        <option value="client_secret_basic">client_secret_basic (Authelia default)</option>
                        <option value="client_secret_post">client_secret_post</option>
                      </select>
                    </label>
                  </div>
                  <label class="block text-sm">
                    <span class="text-xs font-medium sr-muted">Redirect URI Override <span class="opacity-75 font-normal">(optional)</span></span>
                    <input bind:value={oidcCfg.redirect_uri_override} placeholder="Leave blank to auto-detect from Host / X-Forwarded-* headers" class="mt-1 sr-input w-full px-3 py-2 font-mono text-xs" />
                  </label>
                  <div class="flex flex-wrap gap-4 text-xs">
                    <label class="flex items-center gap-2 cursor-pointer"><input type="checkbox" bind:checked={oidcCfg.use_pkce} class="sr-accent-check rounded" /> Use PKCE (S256)</label>
                    <label class="flex items-center gap-2 cursor-pointer"><input type="checkbox" bind:checked={oidcCfg.auto_create_user} class="sr-accent-check rounded" /> Auto-create local users</label>
                    <label class="flex items-center gap-2 cursor-pointer"><input type="checkbox" bind:checked={oidcCfg.hide_password_login} class="sr-accent-check rounded" /> Hide password login form</label>
                  </div>
                </div>

                <div class="pt-4 border-t sr-border space-y-3">
                  <h3 class="text-xs font-semibold uppercase tracking-wide sr-muted">4. Claims &amp; Group Access</h3>
                  <div class="grid grid-cols-1 md:grid-cols-3 gap-4 text-sm">
                    <label class="block"><span class="text-xs font-medium sr-muted">Username Claim</span><input bind:value={oidcCfg.username_claim} placeholder="preferred_username" class="mt-1 sr-input w-full px-3 py-2 font-mono text-xs" /></label>
                    <label class="block"><span class="text-xs font-medium sr-muted">Email Claim</span><input bind:value={oidcCfg.email_claim} placeholder="email" class="mt-1 sr-input w-full px-3 py-2 font-mono text-xs" /></label>
                    <label class="block"><span class="text-xs font-medium sr-muted">Groups Claim</span><input bind:value={oidcCfg.groups_claim} placeholder="groups" class="mt-1 sr-input w-full px-3 py-2 font-mono text-xs" /></label>
                  </div>
                  <div class="grid grid-cols-1 md:grid-cols-2 gap-4 text-sm">
                    <label class="block"><span class="text-xs font-medium sr-muted">Allowed Group <span class="opacity-75 font-normal">(optional)</span></span><input bind:value={oidcCfg.allowed_group} placeholder="e.g. readers (blank = allow all)" class="mt-1 sr-input w-full px-3 py-2 font-mono text-xs" /></label>
                    <label class="block"><span class="text-xs font-medium sr-muted">Admin Group <span class="opacity-75 font-normal">(optional)</span></span><input bind:value={oidcCfg.admin_group} placeholder="e.g. admins (auto-grants Admin role)" class="mt-1 sr-input w-full px-3 py-2 font-mono text-xs" /></label>
                  </div>
                </div>

                <details class="sr-card-alt p-3 text-xs">
                  <summary class="cursor-pointer font-semibold sr-muted">Authelia <code>configuration.yml</code> example snippet</summary>
                  <div class="mt-2 relative">
                    <pre class="p-3 rounded-lg bg-[#161412] text-[#ede7dc] border border-[#312b24] overflow-x-auto font-mono text-[11px] leading-relaxed">{autheliaSnippet}</pre>
                    <button
                      type="button"
                      onclick={() => copyText(autheliaSnippet, 'Authelia YAML')}
                      class="absolute top-2 right-2 px-2 py-1 rounded-lg bg-[#312b24] text-[#ede7dc] hover:bg-[#463d33]"
                    >Copy</button>
                  </div>
                </details>

                <div class="pt-4 border-t sr-border flex justify-end">
                  <button onclick={saveOidcConfig} disabled={oidcSaving} class="sr-accent-btn px-5 py-2 text-sm font-medium rounded-xl disabled:opacity-50">
                    {oidcSaving ? 'Saving…' : 'Save OAuth2 / OIDC'}
                  </button>
                </div>
              </div>
            {:else}
              <div class="sr-card p-6 text-sm sr-muted">Loading OAuth2 / OIDC settings…</div>
            {/if}
          {:else if securitySub === 'proxy'}
            <div class="sr-card p-5 space-y-5">
              <div class="flex flex-wrap items-start justify-between gap-3">
                <div>
                  <div class="flex items-center gap-2">
                    <h2 class="font-editorial font-bold text-lg">Reverse Proxy Header Login</h2>
                    <span class="px-2 py-0.5 rounded-full text-[11px] font-semibold {cfg.config_allow_reverse_proxy_header_login ? 'bg-emerald-100 text-emerald-800 dark:bg-emerald-900/40 dark:text-emerald-300' : 'sr-card-alt sr-muted'}">
                      {cfg.config_allow_reverse_proxy_header_login ? 'Enabled' : 'Disabled'}
                    </span>
                  </div>
                  <p class="text-xs sr-muted mt-0.5">Trust an identity header injected by Authelia ForwardAuth, Traefik, Caddy, or Nginx.</p>
                </div>
                <label class="sr-card-alt inline-flex items-center gap-2 text-sm font-medium cursor-pointer select-none px-3 py-1.5">
                  <input type="checkbox" bind:checked={cfg.config_allow_reverse_proxy_header_login} class="sr-accent-check w-4 h-4 rounded" />
                  Enable Header Auth
                </label>
              </div>

              <div class="space-y-4 transition {cfg.config_allow_reverse_proxy_header_login ? '' : 'opacity-60'}">
                <div class="space-y-2">
                  <label class="block text-sm">
                    <span class="text-xs font-medium sr-muted">Username Header Name</span>
                    <input bind:value={cfg.config_reverse_proxy_login_header_name} placeholder="Remote-User" class="mt-1 sr-input w-full px-3 py-2 font-mono text-xs" />
                  </label>
                  <div class="flex flex-wrap items-center gap-1.5 text-[11px]">
                    <span class="sr-muted">Presets:</span>
                    {#each ['Remote-User', 'X-Forwarded-User', 'X-authentik-username'] as hdr}
                      <button
                        type="button"
                        onclick={() => { if (cfg) cfg.config_reverse_proxy_login_header_name = hdr; }}
                        class="sr-btn-secondary px-2 py-0.5 rounded-md font-mono"
                      >{hdr}</button>
                    {/each}
                  </div>
                </div>

                <label class="block text-sm">
                  <span class="text-xs font-medium sr-muted">Trusted Proxy IPs / CIDRs</span>
                  <input bind:value={cfg.config_reverse_proxy_trusted_ips} placeholder="127.0.0.1,::1,172.16.0.0/12" class="mt-1 sr-input w-full px-3 py-2 font-mono text-xs" />
                  <span class="block mt-1 text-[11px] sr-muted">Comma-separated IPv4/IPv6 addresses or CIDR blocks allowed to send the header.</span>
                </label>

                <div class="rounded-xl bg-amber-50 dark:bg-amber-950/30 border border-amber-200 dark:border-amber-800/70 px-3.5 py-2.5 text-xs text-amber-800 dark:text-amber-200">
                  Only enable this when ShelfRS is strictly behind a reverse proxy that strips client-supplied identity headers. Matching ShelfRS users must already exist.
                </div>
              </div>

              <div class="pt-4 border-t sr-border flex justify-end">
                <button onclick={saveConfig} disabled={saving} class="sr-accent-btn px-5 py-2 text-sm font-medium rounded-xl disabled:opacity-50">
                  {saving ? 'Saving…' : 'Save Reverse Proxy'}
                </button>
              </div>
            </div>
          {:else if securitySub === 'ipban'}
            <AdminIpBan
              onTrustedIpsChanged={(ips) => { if (cfg) cfg.config_reverse_proxy_trusted_ips = ips; }}
              {notify}
            />
          {/if}
        </div>
      {:else if tab === 'access'}
        <div class="space-y-4">
          <div class="sr-card p-5 space-y-4">
            <div>
              <h2 class="font-editorial font-bold text-lg">Global Tag &amp; Custom Column Restrictions</h2>
              <p class="text-xs sr-muted mt-0.5">Filter visible books across all non-admin users.</p>
            </div>
            <div class="grid grid-cols-1 md:grid-cols-2 gap-4 text-sm">
              <label class="block"><span class="text-xs font-medium sr-muted">Allowed Tags (comma-separated)</span><input bind:value={restrictions.allowed_tags} class="mt-1 sr-input w-full px-3 py-2" /></label>
              <label class="block"><span class="text-xs font-medium sr-muted">Denied Tags (comma-separated)</span><input bind:value={restrictions.denied_tags} class="mt-1 sr-input w-full px-3 py-2" /></label>
              <label class="block"><span class="text-xs font-medium sr-muted">Allowed Restricted Column Values</span><input bind:value={restrictions.allowed_column_value} class="mt-1 sr-input w-full px-3 py-2" /></label>
              <label class="block"><span class="text-xs font-medium sr-muted">Denied Restricted Column Values</span><input bind:value={restrictions.denied_column_value} class="mt-1 sr-input w-full px-3 py-2" /></label>
            </div>
            <div class="flex justify-end"><button onclick={saveRestrictions} class="sr-accent-btn px-5 py-2 text-sm font-medium rounded-xl">Save Restrictions</button></div>
          </div>

          <div class="sr-card p-5 space-y-4">
            <div>
              <h2 class="font-editorial font-bold text-lg">Registration Email Domains</h2>
              <p class="text-xs sr-muted mt-0.5">Control which email domains may register publicly (SQL LIKE wildcards such as <code>%@company.com</code>).</p>
            </div>
            <div class="flex flex-wrap gap-2 text-sm">
              <input bind:value={newDomain} placeholder="e.g. %@company.com or %.%" class="sr-input flex-1 min-w-[200px] px-3 py-2 font-mono text-xs" />
              <select bind:value={newDomainAllow} class="sr-input px-3 py-2 text-sm">
                <option value={1}>Allow</option>
                <option value={0}>Deny</option>
              </select>
              <button onclick={addDomain} class="sr-accent-btn px-4 py-2 text-sm font-medium rounded-xl">Add Rule</button>
            </div>
            <div class="grid grid-cols-1 md:grid-cols-2 gap-4 text-sm">
              <div class="space-y-1.5">
                <div class="text-xs font-semibold uppercase text-emerald-700 dark:text-emerald-400">Allowed</div>
                {#each domains.allowed as d}
                  <div class="flex items-center justify-between px-3 py-1.5 rounded-lg bg-emerald-50 dark:bg-emerald-950/30 border border-emerald-200 dark:border-emerald-900">
                    <span class="font-mono text-xs">{d.domain}</span>
                    <button onclick={() => deleteDomain(d.id)} class="text-xs text-rose-600 dark:text-rose-400 hover:underline">Remove</button>
                  </div>
                {:else}<div class="text-xs sr-muted">None</div>{/each}
              </div>
              <div class="space-y-1.5">
                <div class="text-xs font-semibold uppercase text-rose-700 dark:text-rose-400">Denied</div>
                {#each domains.denied as d}
                  <div class="flex items-center justify-between px-3 py-1.5 rounded-lg bg-rose-50 dark:bg-rose-950/30 border border-rose-200 dark:border-rose-900">
                    <span class="font-mono text-xs">{d.domain}</span>
                    <button onclick={() => deleteDomain(d.id)} class="text-xs text-rose-600 dark:text-rose-400 hover:underline">Remove</button>
                  </div>
                {:else}<div class="text-xs sr-muted">None</div>{/each}
              </div>
            </div>
          </div>
        </div>
      {:else if tab === 'schedule'}
        <div class="sr-card p-5 space-y-5">
          <div>
            <h2 class="font-editorial font-bold text-lg">{tr('Schedule')}</h2>
            <p class="text-xs sr-muted mt-0.5">Daily automated maintenance window and background jobs.</p>
          </div>
          <div class="grid grid-cols-1 md:grid-cols-2 gap-4 text-sm">
            <label class="block"><span class="text-xs font-medium sr-muted">Start Hour (0–23)</span><input type="number" min="0" max="23" bind:value={cfg.schedule_start_time} class="mt-1 sr-input w-full px-3 py-2" /></label>
            <label class="block"><span class="text-xs font-medium sr-muted">Duration (hours)</span><input type="number" min="1" max="24" bind:value={cfg.schedule_duration} class="mt-1 sr-input w-full px-3 py-2" /></label>
          </div>
          <div class="grid grid-cols-1 sm:grid-cols-2 gap-2.5 text-sm">
            <label class="sr-card-alt p-3 flex items-center gap-2.5 cursor-pointer"><input type="checkbox" bind:checked={cfg.schedule_reconnect} class="sr-accent-check rounded" /> Reconnect Calibre Database</label>
            <label class="sr-card-alt p-3 flex items-center gap-2.5 cursor-pointer"><input type="checkbox" bind:checked={cfg.schedule_metadata_backup} class="sr-accent-check rounded" /> Backup Metadata (metadata.opf)</label>
            <label class="sr-card-alt p-3 flex items-center gap-2.5 cursor-pointer"><input type="checkbox" bind:checked={cfg.schedule_generate_book_covers} class="sr-accent-check rounded" /> Generate Book Cover Thumbnails</label>
            <label class="sr-card-alt p-3 flex items-center gap-2.5 cursor-pointer"><input type="checkbox" bind:checked={cfg.schedule_generate_series_covers} class="sr-accent-check rounded" /> Generate Series Covers</label>
          </div>
          <div class="pt-4 border-t sr-border flex justify-end">
            <button onclick={saveConfig} disabled={saving} class="sr-accent-btn px-5 py-2 text-sm font-medium rounded-xl disabled:opacity-50">Save Schedule</button>
          </div>
        </div>
      {:else if tab === 'db'}
        <div class="sr-card p-5 space-y-5">
          <div class="flex flex-wrap items-center justify-between gap-2">
            <div>
              <h2 class="font-editorial font-bold text-lg">{tr('Database')}</h2>
              <p class="text-xs sr-muted mt-0.5">Point ShelfRS at your Calibre library folder containing <code>metadata.db</code>.</p>
            </div>
            <span class="px-2.5 py-1 rounded-full text-xs font-semibold {cfg.db_configured ? 'bg-emerald-100 text-emerald-800 dark:bg-emerald-900/40 dark:text-emerald-300' : 'bg-rose-100 text-rose-700 dark:bg-rose-900/40 dark:text-rose-300'}">
              {cfg.db_configured ? `Connected (${overview.stats?.books ?? 0} books)` : 'Not Connected'}
            </span>
          </div>
          <PathPicker label="Calibre Database Directory (contains metadata.db)" bind:value={cfg.config_calibre_dir} folderOnly showMetadataHint placeholder="/path/to/library" />
          <label class="inline-flex items-center gap-2 text-sm cursor-pointer">
            <input type="checkbox" bind:checked={cfg.config_calibre_split} class="sr-accent-check rounded" />
            <span>Split Library (books stored in a separate directory)</span>
          </label>
          {#if cfg.config_calibre_split}
            <PathPicker label="Split Books Directory" bind:value={cfg.config_calibre_split_dir} folderOnly placeholder="/path/to/books" />
          {/if}
          <div class="pt-4 border-t sr-border flex justify-end">
            <button onclick={saveDb} disabled={saving} class="sr-accent-btn px-5 py-2 text-sm font-medium rounded-xl disabled:opacity-50">Save &amp; Reconnect</button>
          </div>
        </div>
      {:else if tab === 'users'}
        <div class="space-y-4">
          <div class="sr-card overflow-x-auto">
            <table class="w-full text-sm">
              <thead class="text-left text-xs uppercase sr-muted border-b sr-border bg-[var(--sr-surface-alt)]/60">
                <tr>
                  <th class="px-4 py-3">Name</th>
                  <th class="px-4 py-3">Email</th>
                  <th class="px-4 py-3">Locale</th>
                  <th class="px-4 py-3">Permissions</th>
                  <th class="px-4 py-3"></th>
                </tr>
              </thead>
              <tbody class="divide-y sr-border">
                {#each users as u}
                  <tr class="hover:bg-[var(--sr-surface-alt)]/40 transition">
                    <td class="px-4 py-3 font-medium">{u.name}</td>
                    <td class="px-4 py-3 sr-muted">{u.email}</td>
                    <td class="px-4 py-3 font-mono text-xs">{u.locale}</td>
                    <td class="px-4 py-3">
                      <div class="flex flex-wrap gap-1">
                        {#each roleFlags.filter((r) => (u.role & r.key) === r.key) as rf}
                          <span class="px-2 py-0.5 text-[11px] rounded-full sr-badge-accent font-medium">{rf.label}</span>
                        {/each}
                      </div>
                    </td>
                    <td class="px-4 py-3 text-right space-x-2 whitespace-nowrap">
                      <button onclick={() => { editingUser = { ...u }; editPw = ''; }} class="sr-accent-text hover:underline text-xs font-medium">Edit</button>
                      {#if (u.role & ROLE.ANONYMOUS) === 0}
                        <button onclick={() => removeUser(u)} class="text-rose-600 dark:text-rose-400 hover:underline text-xs font-medium">Delete</button>
                      {/if}
                    </td>
                  </tr>
                {/each}
              </tbody>
            </table>
          </div>

          {#if editingUser}
            <div class="sr-card p-5 space-y-4 ring-1 ring-[var(--sr-accent)]/40">
              <h3 class="font-editorial font-bold text-base">Edit User: {editingUser.name}</h3>
              <div class="grid grid-cols-1 md:grid-cols-3 gap-3 text-sm">
                <input bind:value={editingUser.email} placeholder="Email" class="sr-input px-3 py-2" />
                <input bind:value={editingUser.kindle_mail} placeholder="Kindle Mail" class="sr-input px-3 py-2" />
                <input type="password" bind:value={editPw} placeholder="New Password (optional)" class="sr-input px-3 py-2" />
                <input bind:value={editingUser.allowed_tags} placeholder="Allowed Tags" class="sr-input px-3 py-2" />
                <input bind:value={editingUser.denied_tags} placeholder="Denied Tags" class="sr-input px-3 py-2" />
                <select bind:value={editingUser.locale} class="sr-input px-3 py-2">
                  {#each SUPPORTED_LOCALES as loc}
                    <option value={loc.code}>{loc.label}</option>
                  {/each}
                </select>
              </div>
              <div class="flex flex-wrap gap-2 text-xs">
                {#each roleFlags as rf}
                  <label class="inline-flex items-center gap-1.5 px-2.5 py-1 rounded-lg border cursor-pointer {(editingUser.role & rf.key) === rf.key ? 'sr-option-active font-medium' : 'sr-btn-secondary'}">
                    <input
                      type="checkbox"
                      checked={(editingUser.role & rf.key) === rf.key}
                      onchange={() => { if (editingUser) editingUser.role = editingUser.role ^ rf.key; }}
                      class="sr-accent-check rounded"
                    />
                    {rf.label}
                  </label>
                {/each}
              </div>
              <div class="flex justify-end gap-2">
                <button onclick={() => (editingUser = null)} class="sr-btn-secondary px-3.5 py-1.5 text-sm rounded-xl">{tr('Cancel')}</button>
                <button onclick={saveUserEdit} class="sr-accent-btn px-4 py-1.5 text-sm font-medium rounded-xl">Save User</button>
              </div>
            </div>
          {/if}

          <div class="sr-card p-5 space-y-4">
            <h3 class="font-editorial font-bold text-base">{tr('Add New User')}</h3>
            <div class="grid grid-cols-1 md:grid-cols-4 gap-3 text-sm">
              <input bind:value={newUser.name} placeholder="Username" class="sr-input px-3 py-2" />
              <input bind:value={newUser.email} placeholder="Email" class="sr-input px-3 py-2" />
              <input type="password" bind:value={newUser.password} placeholder="Password" class="sr-input px-3 py-2" />
              <select bind:value={newUser.locale} class="sr-input px-3 py-2">
                {#each SUPPORTED_LOCALES as loc}
                  <option value={loc.code}>{loc.label}</option>
                {/each}
              </select>
            </div>
            <div class="flex flex-wrap gap-2 text-xs">
              {#each roleFlags as rf}
                <label class="inline-flex items-center gap-1.5 px-2.5 py-1 rounded-lg border cursor-pointer {(newUser.role & rf.key) === rf.key ? 'sr-option-active font-medium' : 'sr-btn-secondary'}">
                  <input type="checkbox" checked={(newUser.role & rf.key) === rf.key} onchange={() => (newUser.role = newUser.role ^ rf.key)} class="sr-accent-check rounded" />
                  {rf.label}
                </label>
              {/each}
            </div>
            <div class="flex justify-end">
              <button onclick={createUser} class="sr-accent-btn px-4 py-1.5 text-sm font-medium rounded-xl">{tr('Create User')}</button>
            </div>
          </div>
        </div>
      {:else if tab === 'stats'}
        <StatsView
          isAdmin={true}
          libraryOnly={true}
          onQuickFilter={(f) => onQuickFilter?.(f)}
          onOpenFacet={(kind, id, label) => onOpenFacet?.(kind, id, label)}
          onOpenAdminDuplicates={() => switchTab('duplicates')}
          onOpenBook={(bookId) => onOpenBook?.(bookId)}
          {notify}
        />
      {:else if tab === 'libraries'}
        <AdminLibraries {notify} onChanged={() => onConfigChanged?.()} />
      {:else if tab === 'taxonomy'}
        <AdminTaxonomy {notify} onChanged={() => onConfigChanged?.()} />
      {:else if tab === 'duplicates'}
        <AdminDuplicates {notify} onOpenBook={(bookId) => onOpenBook?.(bookId)} onChanged={() => onConfigChanged?.()} />
      {:else if tab === 'metadata'}
        <AdminMetadata {notify} />
      {:else if tab === 'reader'}
        <AdminReaderAssets {notify} />
      {:else if tab === 'perf'}
        <AdminPerfFts {notify} />
      {:else if tab === 'tasks'}
        <div class="sr-card overflow-x-auto">
          <div class="flex justify-between items-center px-4 py-3 border-b sr-border">
            <span class="font-editorial font-bold text-base">{tr('Background Tasks')}</span>
            <button onclick={async () => (tasks = await api.tasks())} class="sr-btn-secondary inline-flex items-center gap-1.5 px-3 py-1 text-xs rounded-xl">
              <Icons name="refresh" class="w-3.5 h-3.5" /> {tr('Refresh')}
            </button>
          </div>
          <table class="w-full text-sm">
            <thead class="text-left text-xs uppercase sr-muted border-b sr-border bg-[var(--sr-surface-alt)]/50">
              <tr><th class="px-4 py-2.5">Task</th><th class="px-4 py-2.5">User</th><th class="px-4 py-2.5">Status</th><th class="px-4 py-2.5">Progress</th><th class="px-4 py-2.5">Message</th></tr>
            </thead>
            <tbody class="divide-y sr-border">
              {#each tasks as tk}
                <tr>
                  <td class="px-4 py-2.5 font-medium">{tk.name}</td>
                  <td class="px-4 py-2.5 sr-muted">{tk.user}</td>
                  <td class="px-4 py-2.5">{tk.status}</td>
                  <td class="px-4 py-2.5 w-32"><div class="h-2 rounded-full bg-[var(--sr-surface-alt)] border sr-border overflow-hidden"><div class="h-full sr-accent-bg" style="width:{tk.progress}%"></div></div></td>
                  <td class="px-4 py-2.5 text-xs sr-muted">{tk.message}</td>
                </tr>
              {:else}
                <tr><td colspan="5" class="px-4 py-8 text-center sr-muted">{tr('No background tasks yet.')}</td></tr>
              {/each}
            </tbody>
          </table>
        </div>
      {:else if tab === 'logs'}
        <div class="sr-card overflow-hidden">
          <div class="flex flex-wrap items-center justify-between gap-2 px-4 py-3 border-b sr-border">
            <div class="flex flex-wrap items-center gap-2">
              <div class="inline-flex rounded-xl border sr-border overflow-hidden text-xs">
                <button
                  onclick={() => { logType = 0; void loadLogs(); }}
                  class="px-3 py-1.5 font-medium transition {logType === 0 ? 'sr-chip-active' : 'hover:bg-[var(--sr-surface-alt)]'}"
                >{tr('Application Log')}</button>
                <button
                  onclick={() => { logType = 1; void loadLogs(); }}
                  class="px-3 py-1.5 font-medium transition {logType === 1 ? 'sr-chip-active' : 'hover:bg-[var(--sr-surface-alt)]'}"
                >{tr('Access Log')}</button>
              </div>
              {#if logData}
                <span class="text-xs sr-muted">
                  {#if logData.exists}
                    {formatBytes(logData.size)}{#if logData.truncated} (showing last 512 KB){/if}
                  {:else}
                    Stdout / no file
                  {/if}
                </span>
              {/if}
            </div>

            <div class="flex flex-wrap items-center gap-2">
              <input bind:value={logFilter} placeholder={tr('Filter lines…')} class="sr-input px-2.5 py-1 text-xs w-44" />
              <label class="flex items-center gap-1.5 text-xs sr-muted cursor-pointer">
                <input type="checkbox" bind:checked={logAutoRefresh} class="sr-accent-check rounded" /> Auto (5s)
              </label>
              <button onclick={loadLogs} disabled={logLoading} class="sr-btn-secondary inline-flex items-center gap-1 px-2.5 py-1 text-xs rounded-xl disabled:opacity-50">
                <Icons name="refresh" class="w-3.5 h-3.5" /> {tr('Refresh')}
              </button>
              <button onclick={copyLogs} class="sr-btn-secondary px-2.5 py-1 text-xs rounded-xl">{tr('Copy')}</button>
              <a href="/admin/logdownload/{logType}" class="sr-accent-btn px-3 py-1 text-xs font-medium rounded-xl">{tr('Download')}</a>
            </div>
          </div>

          {#if logData?.path}
            <div class="px-4 py-1.5 text-[11px] font-mono sr-muted border-b sr-border bg-[var(--sr-surface-alt)]/50 truncate">
              {logData.path}
            </div>
          {/if}

          <div class="p-4">
            {#if logLoading && !logData}
              <div class="py-10 text-center text-sm sr-muted">Loading log file…</div>
            {:else if !logData?.exists}
              <div class="py-10 text-center space-y-1 text-sm sr-muted">
                <div class="font-medium text-[var(--sr-ink)]">Log file not found</div>
                <div class="text-xs">Server is currently logging to stdout/stderr or the configured path does not exist yet.</div>
              </div>
            {:else if !filteredLogText.trim()}
              <div class="py-10 text-center text-sm sr-muted">
                {logFilter.trim() ? 'No log lines match the filter.' : 'Log file is empty.'}
              </div>
            {:else}
              <pre class="bg-[#161412] text-[#ede7dc] border border-[#312b24] text-xs leading-relaxed font-mono p-4 rounded-xl max-h-[65vh] overflow-auto whitespace-pre-wrap break-words">{filteredLogText}</pre>
            {/if}
          </div>
        </div>
      {/if}
    </div>
  </div>
</div>
