<script lang="ts">
  import { onMount } from 'svelte';
  import { api } from '../api';
  import { ROLE, hasRole, type AppInfo, type Shelf, type User } from '../types';
  import { SUPPORTED_LOCALES, tr } from '../i18n.svelte';
  import Icons from './Icons.svelte';
  import LanguagePicker from './LanguagePicker.svelte';
  import KosyncProfileSection from './KosyncProfileSection.svelte';

  type Tab = 'account' | 'security' | 'library' | 'kosync' | 'devices' | 'reading';
  type ThemeMode = 'light' | 'dark' | 'system';

  let {
    user,
    info,
    shelves,
    readCount,
    archivedCount,
    ownLibPrivate,
    hasOwnLib,
    libraryOffers,
    childUploadsPending,
    themeMode,
    einkMode,
    defaultPerPage,
    perPageOverride,
    onBack,
    onUserUpdated,
    onThemeModeChange,
    onEinkChange,
    onPerPageChange,
    onToggleOwnPrivate,
    onOpenReview,
    onCreateShelf,
    onOpenShelf,
    onGoSection,
    onOpenBook,
    notify,
  }: {
    user: User;
    info: AppInfo | null;
    shelves: Shelf[];
    readCount: number;
    archivedCount: number;
    ownLibPrivate: boolean;
    hasOwnLib: boolean;
    libraryOffers: number;
    childUploadsPending: number;
    themeMode: ThemeMode;
    einkMode: boolean;
    defaultPerPage: number;
    perPageOverride: number | null;
    onBack: () => void;
    onUserUpdated: (updated: User) => Promise<void> | void;
    onThemeModeChange: (mode: ThemeMode) => void;
    onEinkChange: (val: boolean) => void;
    onPerPageChange: (val: number | null) => void;
    onToggleOwnPrivate: () => Promise<void> | void;
    onOpenReview: () => void;
    onCreateShelf: () => void;
    onOpenShelf: (s: Shelf) => void;
    onGoSection: (section: 'books' | 'read' | 'unread' | 'archived' | 'downloads' | 'about') => void;
    onOpenBook: (bookId: number) => void;
    notify: (kind: 'success' | 'error' | 'info', msg: string) => void;
  } = $props();

  let tab = $state<Tab>('account');
  let saving = $state(false);
  let form = $state({
    email: '',
    kindle_mail: '',
    locale: 'en',
    default_language: 'all',
  });
  let newPassword = $state('');
  let confirmPassword = $state('');
  let showPw = $state(false);
  let savingPw = $state(false);

  let oidcStatus = $state<{ enabled: boolean; provider_name: string; linked: boolean } | null>(null);
  let koboInfo = $state<{ token: string; api_endpoint: string } | null>(null);
  let koboBusy = $state(false);

  const canPasswd = $derived(hasRole(user, ROLE.PASSWD) || hasRole(user, ROLE.ADMIN));
  const myShelves = $derived(shelves.filter((s) => s.user_id === user.id));
  const pendingReviewCount = $derived(libraryOffers + childUploadsPending);
  const opdsUrl = $derived(typeof window !== 'undefined' ? `${window.location.origin}/opds` : '/opds');
  const koboFullUrl = $derived(
    koboInfo && typeof window !== 'undefined' ? `${window.location.origin}${koboInfo.api_endpoint}` : ''
  );

  const roleLabels = $derived.by(() => {
    const items = [
      { flag: ROLE.ADMIN, label: 'Admin' },
      { flag: ROLE.DOWNLOAD, label: 'Download' },
      { flag: ROLE.UPLOAD, label: 'Upload' },
      { flag: ROLE.EDIT, label: 'Edit' },
      { flag: ROLE.DELETE_BOOKS, label: 'Delete' },
      { flag: ROLE.VIEWER, label: 'Viewer' },
      { flag: ROLE.PASSWD, label: 'Password' },
      { flag: ROLE.EDIT_SHELFS, label: 'Shelves' },
    ];
    return items.filter((i) => hasRole(user, i.flag)).map((i) => i.label);
  });

  const perPageOptions = $derived.by(() => {
    const s = new Set([12, 24, 48, 96, defaultPerPage]);
    return [...s].sort((a, b) => a - b);
  });

  interface NavItem {
    id: Tab;
    label: string;
    icon: string;
    badge?: number;
  }

  const navGroups = $derived<{ label: string; items: NavItem[] }[]>([
    {
      label: 'Account',
      items: [
        { id: 'account', label: 'Account & Preferences', icon: 'user' },
        { id: 'security', label: 'Security & SSO', icon: 'shield' },
      ],
    },
    {
      label: 'Library & Devices',
      items: [
        {
          id: 'library',
          label: 'Library & Shelves',
          icon: 'book',
          badge: pendingReviewCount > 0 ? pendingReviewCount : undefined,
        },
        { id: 'kosync', label: 'KOReader Sync', icon: 'refresh' },
        { id: 'devices', label: 'Kobo & OPDS', icon: 'rss' },
        { id: 'reading', label: 'Reading Activity', icon: 'star' },
      ],
    },
  ]);

  const allNavItems = $derived(navGroups.flatMap((g) => g.items));
  const activeNavLabel = $derived(allNavItems.find((i) => i.id === tab)?.label || 'Account & Preferences');

  function syncFormFromUser() {
    form = {
      email: user.email || '',
      kindle_mail: user.kindle_mail || '',
      locale: user.locale || 'en',
      default_language: user.default_language || 'all',
    };
  }

  onMount(() => {
    syncFormFromUser();
    api.oidcStatus().then((s) => (oidcStatus = s)).catch(() => (oidcStatus = null));
  });

  async function saveAccount(e: SubmitEvent) {
    e.preventDefault();
    saving = true;
    try {
      const res = await api.updateProfile({
        email: form.email,
        kindle_mail: form.kindle_mail,
        locale: form.locale,
        default_language: form.default_language,
      });
      if (res.user) await onUserUpdated(res.user);
      notify('success', 'Profile updated');
    } catch (err) {
      notify('error', err instanceof Error ? err.message : 'Update failed');
    } finally {
      saving = false;
    }
  }

  async function savePassword(e: SubmitEvent) {
    e.preventDefault();
    if (!newPassword.trim()) return;
    if (confirmPassword && newPassword !== confirmPassword) {
      notify('error', 'Passwords do not match');
      return;
    }
    savingPw = true;
    try {
      const res = await api.updateProfile({
        email: user.email,
        kindle_mail: user.kindle_mail,
        locale: user.locale,
        default_language: user.default_language,
        password: newPassword,
      });
      newPassword = '';
      confirmPassword = '';
      if (res.user) await onUserUpdated(res.user);
      notify('success', 'Password updated');
    } catch (err) {
      notify('error', err instanceof Error ? err.message : 'Password update failed');
    } finally {
      savingPw = false;
    }
  }

  async function unlinkSso() {
    if (!confirm('Unlink your SSO account from this ShelfRS profile?')) return;
    try {
      await api.oidcUnlink();
      oidcStatus = oidcStatus ? { ...oidcStatus, linked: false } : null;
      notify('success', 'SSO account unlinked');
    } catch (err) {
      notify('error', err instanceof Error ? err.message : String(err));
    }
  }

  async function fetchKoboToken() {
    koboBusy = true;
    try {
      koboInfo = await api.generateKoboToken(user.id);
      notify('success', 'Kobo sync endpoint ready');
    } catch (err) {
      notify('error', err instanceof Error ? err.message : 'Failed generating Kobo token');
    } finally {
      koboBusy = false;
    }
  }

  async function revokeKoboToken() {
    if (!confirm('Delete your Kobo sync token? Your Kobo device will need the new URL.')) return;
    koboBusy = true;
    try {
      await api.deleteKoboToken(user.id);
      koboInfo = null;
      notify('info', 'Kobo token removed');
    } catch (err) {
      notify('error', err instanceof Error ? err.message : 'Failed deleting Kobo token');
    } finally {
      koboBusy = false;
    }
  }

  async function copyText(text: string, label: string) {
    try {
      await navigator.clipboard.writeText(text);
      notify('success', `${label} copied`);
    } catch {
      notify('info', text);
    }
  }
</script>

<div class="space-y-5">
  <!-- Header -->
  <div class="flex flex-wrap items-center justify-between gap-3 pb-4 border-b sr-border">
    <div class="flex items-center gap-3 min-w-0">
      <div class="w-11 h-11 rounded-2xl sr-badge-accent flex items-center justify-center shrink-0 font-editorial font-bold text-lg uppercase">
        {(user.name || '?').slice(0, 1)}
      </div>
      <div class="min-w-0">
        <div class="flex flex-wrap items-center gap-2">
          <h1 class="font-editorial text-xl sm:text-2xl font-bold leading-tight tracking-tight truncate">
            {tr('Profile')}: {user.name}
          </h1>
          {#if user.is_child}
            <span class="px-2 py-0.5 text-[10px] font-semibold rounded-full bg-amber-100 text-amber-800 dark:bg-amber-900/40 dark:text-amber-300">{tr('Child')}</span>
          {/if}
        </div>
        <p class="text-xs sr-muted mt-0.5 truncate">{activeNavLabel}{user.email ? ` · ${user.email}` : ''}</p>
      </div>
    </div>
    <button type="button" onclick={onBack} class="sr-btn-secondary px-3.5 py-2 text-sm font-medium rounded-xl shrink-0">
      ← {tr('Back to Library')}
    </button>
  </div>

  <!-- Mobile Horizontal Nav -->
  <div class="lg:hidden flex gap-1.5 overflow-x-auto pb-1 -mx-1 px-1">
    {#each allNavItems as item}
      <button
        type="button"
        onclick={() => (tab = item.id)}
        class="inline-flex items-center gap-1.5 px-3 py-1.5 text-xs font-medium rounded-xl whitespace-nowrap shrink-0 transition {tab === item.id ? 'sr-nav-active' : 'sr-btn-secondary'}"
      >
        <Icons name={item.icon} class="w-3.5 h-3.5" />
        <span>{tr(item.label)}</span>
        {#if item.badge}
          <span class="px-1.5 py-0.5 text-[10px] rounded-full bg-amber-600 text-white font-semibold">{item.badge}</span>
        {/if}
      </button>
    {/each}
  </div>

  <!-- Desktop Two-Column Profile Workspace -->
  <div class="grid grid-cols-1 lg:grid-cols-[232px_minmax(0,1fr)] gap-5 items-start">
    <!-- Left Sidebar -->
    <nav class="hidden lg:block sticky top-18 sr-card p-3 space-y-4">
      {#each navGroups as group}
        <div class="space-y-1">
          <div class="px-2.5 text-[10px] font-semibold uppercase tracking-wider sr-muted">{tr(group.label)}</div>
          {#each group.items as item}
            <button
              type="button"
              onclick={() => (tab = item.id)}
              class="w-full flex items-center justify-between gap-2 px-2.5 py-2 text-xs rounded-xl text-left transition {tab === item.id ? 'sr-nav-active' : 'sr-muted hover:bg-[var(--sr-surface-alt)] hover:text-[var(--sr-ink)]'}"
            >
              <span class="flex items-center gap-2 min-w-0">
                <Icons name={item.icon} class="w-3.5 h-3.5 shrink-0" />
                <span class="truncate">{tr(item.label)}</span>
              </span>
              {#if item.badge}
                <span class="px-1.5 py-0.5 text-[10px] rounded-full bg-amber-600 text-white font-semibold shrink-0">{item.badge}</span>
              {:else if item.id === 'security' && oidcStatus?.linked}
                <span class="w-2 h-2 rounded-full bg-emerald-500 shrink-0" title="SSO linked"></span>
              {/if}
            </button>
          {/each}
        </div>
      {/each}

      {#if roleLabels.length > 0}
        <div class="pt-3 border-t sr-border space-y-2 px-1">
          <div class="text-[10px] font-semibold uppercase tracking-wider sr-muted px-1">{tr('Permissions')}</div>
          <div class="flex flex-wrap gap-1 px-1">
            {#each roleLabels as lbl}
              <span class="px-2 py-0.5 text-[10px] rounded-full sr-badge-accent font-medium">{tr(lbl)}</span>
            {/each}
          </div>
        </div>
      {/if}
    </nav>

    <!-- Main Content Column -->
    <div class="min-w-0 space-y-5">
      {#if tab === 'account'}
        <form onsubmit={saveAccount} class="sr-card p-5 space-y-6">
          <div>
            <h2 class="font-editorial font-bold text-lg">{tr('Account Information')}</h2>
            <p class="text-xs sr-muted mt-0.5">{tr('Manage your contact details and default reading language.')}</p>
          </div>

          <div class="grid grid-cols-1 md:grid-cols-2 gap-4 text-sm">
            <label class="block">
              <span class="text-xs font-medium sr-muted">{tr('Email')}</span>
              <input type="email" bind:value={form.email} placeholder="you@example.com" class="mt-1 sr-input w-full px-3 py-2" />
            </label>
            <label class="block">
              <span class="text-xs font-medium sr-muted">{tr('Kindle / eReader Mail')}</span>
              <input type="email" bind:value={form.kindle_mail} placeholder="name@kindle.com" class="mt-1 sr-input w-full px-3 py-2" />
            </label>
            <label class="block">
              <span class="text-xs font-medium sr-muted">{tr('Locale')}</span>
              <select bind:value={form.locale} class="mt-1 sr-input w-full px-3 py-2">
                {#each SUPPORTED_LOCALES as loc}
                  <option value={loc.code}>{loc.label}</option>
                {/each}
              </select>
            </label>
            <div class="block">
              <label for="prof-def-lang" class="text-xs font-medium sr-muted block mb-1">{tr('Default Book Language')}</label>
              <LanguagePicker id="prof-def-lang" bind:value={form.default_language} multiple={false} includeAll placeholder={tr('All Languages')} />
            </div>
          </div>

          <div class="pt-4 border-t sr-border flex justify-end">
            <button type="submit" disabled={saving} class="sr-accent-btn px-5 py-2 text-sm font-medium rounded-xl disabled:opacity-50">
              {saving ? tr('Saving…') : tr('Save Profile')}
            </button>
          </div>
        </form>

        <!-- Display Preferences (local to this browser) -->
        <div class="sr-card p-5 space-y-5">
          <div>
            <h2 class="font-editorial font-bold text-lg">{tr('Appearance & Browsing')}</h2>
            <p class="text-xs sr-muted mt-0.5">{tr('Personal display preferences stored on this device.')}</p>
          </div>

          <div class="space-y-2">
            <div class="text-xs font-medium sr-muted">{tr('Theme')}</div>
            <div class="grid grid-cols-1 sm:grid-cols-3 gap-2.5">
              <button
                type="button"
                onclick={() => onThemeModeChange('light')}
                class="p-3 rounded-xl border text-left flex items-center gap-2.5 {themeMode === 'light' && !einkMode ? 'sr-option-active' : 'sr-btn-secondary'}"
              >
                <span class="w-8 h-8 rounded-lg bg-[#faf7f2] border border-[#e5dccd] flex items-center justify-center text-[#9a3412] shrink-0"><Icons name="sun" class="w-4 h-4" /></span>
                <div class="min-w-0">
                  <div class="text-sm font-semibold">{tr('Light')}</div>
                  <div class="text-[11px] sr-muted truncate">{tr('Warm parchment')}</div>
                </div>
              </button>
              <button
                type="button"
                onclick={() => onThemeModeChange('dark')}
                class="p-3 rounded-xl border text-left flex items-center gap-2.5 {themeMode === 'dark' && !einkMode ? 'sr-option-active' : 'sr-btn-secondary'}"
              >
                <span class="w-8 h-8 rounded-lg bg-[#1f1c19] border border-[#463d33] flex items-center justify-center text-[#fbbf24] shrink-0"><Icons name="moon" class="w-4 h-4" /></span>
                <div class="min-w-0">
                  <div class="text-sm font-semibold">{tr('Dark')}</div>
                  <div class="text-[11px] sr-muted truncate">{tr('Warm espresso')}</div>
                </div>
              </button>
              <button
                type="button"
                onclick={() => onThemeModeChange('system')}
                class="p-3 rounded-xl border text-left flex items-center gap-2.5 {themeMode === 'system' && !einkMode ? 'sr-option-active' : 'sr-btn-secondary'}"
              >
                <span class="w-8 h-8 rounded-lg border border-[var(--sr-border-strong)] bg-gradient-to-br from-[#faf7f2] from-50% to-[#1f1c19] to-50% flex items-center justify-center text-[#9a3412] shrink-0"><Icons name="monitor" class="w-4 h-4" /></span>
                <div class="min-w-0">
                  <div class="text-sm font-semibold">{tr('System')}</div>
                  <div class="text-[11px] sr-muted truncate">{tr('Follow OS theme')}</div>
                </div>
              </button>
            </div>
          </div>

          <div class="grid grid-cols-1 md:grid-cols-2 gap-4 pt-3 border-t sr-border items-center">
            <label class="flex items-center justify-between gap-3 sr-card-alt p-3 cursor-pointer">
              <div>
                <div class="text-sm font-medium">{tr('E-Ink High-Contrast Mode')}</div>
                <div class="text-[11px] sr-muted">{tr('Pure black & white, zero animations for e-readers.')}</div>
              </div>
              <input
                type="checkbox"
                checked={einkMode}
                onchange={(e) => onEinkChange((e.currentTarget as HTMLInputElement).checked)}
                class="sr-accent-check w-4 h-4 rounded shrink-0"
              />
            </label>

            <label class="block text-sm">
              <span class="text-xs font-medium sr-muted">{tr('Books Per Page')}</span>
              <select
                value={perPageOverride === null ? 'default' : String(perPageOverride)}
                onchange={(e) => {
                  const v = (e.currentTarget as HTMLSelectElement).value;
                  onPerPageChange(v === 'default' ? null : Number(v));
                }}
                class="mt-1 sr-input w-full px-3 py-2 text-sm"
              >
                <option value="default">{tr('System default')} ({defaultPerPage} / {tr('page')})</option>
                {#each perPageOptions as n}
                  <option value={String(n)}>{n} / {tr('page')}</option>
                {/each}
              </select>
            </label>
          </div>
        </div>
      {:else if tab === 'security'}
        {#if canPasswd}
          <form onsubmit={savePassword} class="sr-card p-5 space-y-4">
            <div>
              <h2 class="font-editorial font-bold text-lg">{tr('Change Password')}</h2>
              <p class="text-xs sr-muted mt-0.5">{tr('Choose a strong password to keep your library account secure.')}</p>
            </div>
            <div class="grid grid-cols-1 md:grid-cols-2 gap-4 text-sm">
              <label class="block">
                <span class="text-xs font-medium sr-muted">{tr('New Password (optional)')}</span>
                <div class="mt-1 relative">
                  <input
                    type={showPw ? 'text' : 'password'}
                    bind:value={newPassword}
                    required
                    placeholder={tr('Enter new password')}
                    class="sr-input w-full px-3 py-2 pr-9"
                  />
                  <button
                    type="button"
                    onclick={() => (showPw = !showPw)}
                    class="absolute right-2 top-1/2 -translate-y-1/2 p-1 sr-muted hover:text-[var(--sr-ink)]"
                    aria-label={showPw ? tr('Hide password') : tr('Show password')}
                  >
                    <Icons name={showPw ? 'eye-off' : 'eye'} class="w-4 h-4" />
                  </button>
                </div>
              </label>
              <label class="block">
                <span class="text-xs font-medium sr-muted">{tr('Confirm New Password')}</span>
                <input
                  type={showPw ? 'text' : 'password'}
                  bind:value={confirmPassword}
                  placeholder={tr('Re-enter new password')}
                  class="mt-1 sr-input w-full px-3 py-2"
                />
              </label>
            </div>
            <div class="pt-3 border-t sr-border flex justify-end">
              <button type="submit" disabled={savingPw || !newPassword.trim()} class="sr-accent-btn px-5 py-2 text-sm font-medium rounded-xl disabled:opacity-50">
                {savingPw ? tr('Updating…') : tr('Update Password')}
              </button>
            </div>
          </form>
        {/if}

        <div class="sr-card p-5 space-y-4">
          <div class="flex flex-wrap items-start justify-between gap-3">
            <div>
              <h2 class="font-editorial font-bold text-lg">{tr('Single Sign-On (OAuth2 / OIDC)')}</h2>
              <p class="text-xs sr-muted mt-0.5">
                {#if oidcStatus?.enabled}
                  {tr('Connect your ShelfRS account with')} <strong>{oidcStatus.provider_name || 'OAuth2 / OIDC'}</strong>.
                {:else}
                  {tr('SSO login is not currently enabled by your administrator.')}
                {/if}
              </p>
            </div>
            {#if oidcStatus?.enabled}
              <span class="px-2.5 py-0.5 rounded-full text-[11px] font-semibold {oidcStatus.linked ? 'bg-emerald-100 text-emerald-800 dark:bg-emerald-900/40 dark:text-emerald-300' : 'sr-card-alt sr-muted'}">
                {oidcStatus.linked ? tr('Linked') : tr('Not linked')}
              </span>
            {/if}
          </div>

          {#if oidcStatus?.enabled}
            <div class="sr-card-alt p-4 flex flex-wrap items-center justify-between gap-3">
              <div class="text-xs sr-muted">
                {oidcStatus.linked
                  ? `${tr('You can sign in directly with')} ${oidcStatus.provider_name || 'SSO'}.`
                  : tr('Link your profile to sign in without entering your local password.')}
              </div>
              {#if oidcStatus.linked}
                <button
                  type="button"
                  onclick={unlinkSso}
                  class="px-3.5 py-2 text-xs font-semibold rounded-xl border border-rose-300 dark:border-rose-800 text-rose-600 dark:text-rose-400 hover:bg-rose-50 dark:hover:bg-rose-950/30"
                >{tr('Unlink Account')}</button>
              {:else}
                <a href="/link/custom" class="sr-accent-btn inline-flex items-center gap-1.5 px-4 py-2 text-xs font-semibold rounded-xl">
                  <Icons name="shield" class="w-3.5 h-3.5" />
                  <span>{tr('Link')} {oidcStatus.provider_name || 'SSO'}</span>
                </a>
              {/if}
            </div>
          {/if}
        </div>
      {:else if tab === 'library'}
        {#if hasOwnLib && !user.is_child}
          <div class="sr-card p-5 flex flex-wrap items-center justify-between gap-3">
            <div>
              <h2 class="font-editorial font-bold text-lg">{tr('Private personal library')}</h2>
              <p class="text-xs sr-muted mt-0.5">{tr('Hide books that exist only in your library from other non-admin adults.')}</p>
            </div>
            <button
              type="button"
              onclick={onToggleOwnPrivate}
              class="px-4 py-2 text-xs font-semibold rounded-xl shrink-0 {ownLibPrivate ? 'sr-chip-active' : 'sr-btn-secondary'}"
            >
              {ownLibPrivate ? '🔒 Private' : tr('Visible')}
            </button>
          </div>
        {/if}

        {#if pendingReviewCount > 0}
          <div class="sr-card p-5 flex flex-wrap items-center justify-between gap-3 border-amber-400/60">
            <div>
              <h2 class="font-editorial font-bold text-base">Pending Reviews ({pendingReviewCount})</h2>
              <p class="text-xs sr-muted mt-0.5">
                {#if libraryOffers > 0}{libraryOffers} book offer(s){/if}{#if libraryOffers > 0 && childUploadsPending > 0} · {/if}{#if childUploadsPending > 0}{childUploadsPending} child upload(s) awaiting approval{/if}
              </p>
            </div>
            <button type="button" onclick={onOpenReview} class="sr-accent-btn px-4 py-2 text-xs font-semibold rounded-xl">
              Review Now →
            </button>
          </div>
        {/if}

        <div class="sr-card p-5 space-y-4">
          <div class="flex flex-wrap items-center justify-between gap-2">
            <div>
              <h2 class="font-editorial font-bold text-lg">{tr('My Shelves')} ({myShelves.length})</h2>
              <p class="text-xs sr-muted mt-0.5">{tr('Organize your books into personal or shared collections.')}</p>
            </div>
            <button type="button" onclick={onCreateShelf} class="sr-accent-btn px-3.5 py-1.5 text-xs font-semibold rounded-xl">
              + {tr('Create Shelf')}
            </button>
          </div>
          {#if myShelves.length > 0}
            <div class="grid grid-cols-1 sm:grid-cols-2 gap-2.5">
              {#each myShelves as sh}
                <button
                  type="button"
                  onclick={() => onOpenShelf(sh)}
                  class="sr-action-tile p-3 flex items-center justify-between gap-2 text-left"
                >
                  <div class="min-w-0">
                    <div class="text-sm font-semibold truncate">{sh.name}</div>
                    <div class="text-[11px] sr-muted">{sh.is_public ? tr('Public') : tr('Private')}{sh.kobo_sync ? ' · Kobo Sync' : ''}</div>
                  </div>
                  <span class="sr-muted text-sm">→</span>
                </button>
              {/each}
            </div>
          {:else}
            <div class="text-xs sr-muted py-4 text-center sr-card-alt">{tr('No shelves yet')}</div>
          {/if}
        </div>

        {#if user.allowed_tags || user.denied_tags}
          <div class="sr-card p-5 space-y-2 text-xs">
            <h3 class="font-semibold text-sm">{tr('Account Content Filters')}</h3>
            {#if user.allowed_tags}
              <div><span class="sr-muted">{tr('Allowed tags:')}</span> <span class="font-mono">{user.allowed_tags}</span></div>
            {/if}
            {#if user.denied_tags}
              <div><span class="sr-muted">{tr('Denied tags:')}</span> <span class="font-mono">{user.denied_tags}</span></div>
            {/if}
          </div>
        {/if}
      {:else if tab === 'kosync'}
        <div class="sr-card p-5">
          <KosyncProfileSection {notify} embedded {onOpenBook} />
        </div>
      {:else if tab === 'devices'}
        <!-- Kobo Sync -->
        <div class="sr-card p-5 space-y-4">
          <div class="flex flex-wrap items-start justify-between gap-2">
            <div>
              <h2 class="font-editorial font-bold text-lg">{tr('Kobo Device Sync')}</h2>
              <p class="text-xs sr-muted mt-0.5">{tr('Generate your personal Kobo API endpoint for')} <code>.kobo/Kobo/Kobo eReader.conf</code>.</p>
            </div>
            <span class="px-2.5 py-0.5 rounded-full text-[11px] font-semibold {info?.kobo_sync ? 'bg-emerald-100 text-emerald-800 dark:bg-emerald-900/40 dark:text-emerald-300' : 'sr-card-alt sr-muted'}">
              {info?.kobo_sync ? tr('Enabled') : tr('Disabled by Admin')}
            </span>
          </div>

          {#if koboInfo}
            <div class="sr-card-alt p-3.5 space-y-2 text-xs">
              <div class="sr-muted">{tr('Your Kobo API endpoint:')}</div>
              <div class="flex flex-wrap items-center justify-between gap-2 font-mono">
                <code class="break-all select-all">{koboFullUrl}</code>
                <button type="button" onclick={() => copyText(koboFullUrl, 'Kobo URL')} class="sr-btn-secondary px-2.5 py-1 rounded-lg shrink-0 font-sans">{tr('Copy')}</button>
              </div>
              <div class="text-[11px] sr-muted pt-1">
                {tr('Set')} <code>api_endpoint={koboFullUrl}</code>
              </div>
            </div>
          {/if}

          <div class="flex flex-wrap gap-2">
            <button
              type="button"
              disabled={koboBusy || !info?.kobo_sync}
              onclick={fetchKoboToken}
              class="sr-accent-btn px-4 py-2 text-xs font-semibold rounded-xl disabled:opacity-50"
            >
              {koboInfo ? tr('Show / Refresh Endpoint') : tr('Generate Kobo Sync URL')}
            </button>
            {#if koboInfo}
              <button
                type="button"
                disabled={koboBusy}
                onclick={revokeKoboToken}
                class="px-3.5 py-2 text-xs font-semibold rounded-xl border border-rose-300 dark:border-rose-800 text-rose-600 dark:text-rose-400 hover:bg-rose-50 dark:hover:bg-rose-950/30 disabled:opacity-50"
              >{tr('Delete Token')}</button>
            {/if}
          </div>
        </div>

        <!-- OPDS Catalog -->
        <div class="sr-card p-5 space-y-3">
          <div>
            <h2 class="font-editorial font-bold text-lg">{tr('OPDS Feed')}</h2>
            <p class="text-xs sr-muted mt-0.5">{tr('Browse and download your library from KOReader, Moon+ Reader, Marvin, or Chunky.')}</p>
          </div>
          <div class="sr-card-alt px-3.5 py-2.5 flex flex-wrap items-center justify-between gap-2 text-xs">
            <code class="font-mono break-all select-all">{opdsUrl}</code>
            <div class="flex items-center gap-2 shrink-0">
              <button type="button" onclick={() => copyText(opdsUrl, 'OPDS URL')} class="sr-btn-secondary px-2.5 py-1 rounded-lg">{tr('Copy')}</button>
              <a href="/opds" target="_blank" rel="noreferrer" class="sr-accent-btn px-2.5 py-1 rounded-lg font-medium">{tr('Open')} ↗</a>
            </div>
          </div>
        </div>
      {:else if tab === 'reading'}
        <div class="grid grid-cols-3 gap-3">
          <button type="button" onclick={() => onGoSection('read')} class="sr-action-tile p-4 text-left">
            <div class="text-xs sr-muted">{tr('Read Books')}</div>
            <div class="font-editorial text-2xl font-bold mt-1">{readCount}</div>
          </button>
          <button type="button" onclick={() => onGoSection('archived')} class="sr-action-tile p-4 text-left">
            <div class="text-xs sr-muted">{tr('Archived Books')}</div>
            <div class="font-editorial text-2xl font-bold mt-1">{archivedCount}</div>
          </button>
          <button type="button" onclick={() => (tab = 'library')} class="sr-action-tile p-4 text-left">
            <div class="text-xs sr-muted">{tr('My Shelves')}</div>
            <div class="font-editorial text-2xl font-bold mt-1">{myShelves.length}</div>
          </button>
        </div>

        <div class="sr-card p-5 space-y-3">
          <h2 class="font-editorial font-bold text-lg">{tr('Quick Shortcuts')}</h2>
          <div class="grid grid-cols-1 sm:grid-cols-2 gap-2.5">
            <button type="button" onclick={() => onGoSection('about')} class="sr-action-tile p-3.5 flex items-center justify-between text-left">
              <div>
                <div class="text-sm font-semibold">{tr('Reading Stats & Yearly Goal')}</div>
                <div class="text-xs sr-muted">{tr('Heatmap, metadata health, reading progress.')}</div>
              </div>
              <span class="sr-muted text-sm">→</span>
            </button>
            <button type="button" onclick={() => onGoSection('unread')} class="sr-action-tile p-3.5 flex items-center justify-between text-left">
              <div>
                <div class="text-sm font-semibold">{tr('Unread Books')}</div>
                <div class="text-xs sr-muted">{tr('Pick your next book to read.')}</div>
              </div>
              <span class="sr-muted text-sm">→</span>
            </button>
            <button type="button" onclick={() => onGoSection('downloads')} class="sr-action-tile p-3.5 flex items-center justify-between text-left">
              <div>
                <div class="text-sm font-semibold">{tr('Downloaded Books')}</div>
                <div class="text-xs sr-muted">{tr('Recently downloaded titles.')}</div>
              </div>
              <span class="sr-muted text-sm">→</span>
            </button>
            <button type="button" onclick={() => onGoSection('books')} class="sr-action-tile p-3.5 flex items-center justify-between text-left">
              <div>
                <div class="text-sm font-semibold">{tr('All Books')}</div>
                <div class="text-xs sr-muted">{tr('Return to the full library catalog.')}</div>
              </div>
              <span class="sr-muted text-sm">→</span>
            </button>
          </div>
        </div>
      {/if}
    </div>
  </div>
</div>
