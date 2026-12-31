<script lang="ts">
  import { onMount } from 'svelte';
  import { api } from '../api';
  import { tr } from '../i18n.svelte';

  let {
    notify,
    onChanged,
  }: {
    notify: (kind: 'success' | 'error' | 'info', msg: string) => void;
    onChanged?: () => void;
  } = $props();

  let loading = $state(true);
  let personalEnabled = $state(false);
  let defaultView = $state<'own' | 'all'>('own');
  let shared = $state<{ id: number; name: string; icon: string; count: number }[]>([]);
  let people = $state<
    {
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
    }[]
  >([]);

  let newName = $state('');
  let newIcon = $state('📚');

  const adults = $derived(people.filter((p) => !p.is_child));

  async function load() {
    loading = true;
    try {
      const res = await api.adminLibraries();
      personalEnabled = res.personal_enabled;
      defaultView = res.default_view === 'all' ? 'all' : 'own';
      shared = res.shared;
      people = res.people;
    } catch (e) {
      notify('error', e instanceof Error ? e.message : String(e));
    } finally {
      loading = false;
    }
  }

  onMount(() => {
    void load();
  });

  async function togglePersonal() {
    try {
      const next = !personalEnabled;
      await api.adminSaveLibrarySettings({ personal_enabled: next });
      personalEnabled = next;
      notify('success', next ? tr('Personal libraries enabled') : tr('Personal libraries disabled'));
      await load();
      onChanged?.();
    } catch (e) {
      notify('error', e instanceof Error ? e.message : String(e));
    }
  }

  async function setDefaultView(next: 'own' | 'all') {
    if (defaultView === next) return;
    try {
      const res = await api.adminSaveLibrarySettings({ default_view: next });
      defaultView = res.default_view === 'all' ? 'all' : 'own';
      notify(
        'success',
        defaultView === 'all'
          ? tr('Default library view set to All Books')
          : tr('Default library view set to My Library')
      );
      onChanged?.();
    } catch (e) {
      notify('error', e instanceof Error ? e.message : String(e));
    }
  }

  async function addShared() {
    const name = newName.trim();
    if (!name) return;
    try {
      await api.adminCreateLibrary(name, newIcon.trim() || '📚');
      newName = '';
      notify('success', `${tr('Shared library created')}: ${name}`);
      await load();
      onChanged?.();
    } catch (e) {
      notify('error', e instanceof Error ? e.message : String(e));
    }
  }

  async function removeShared(id: number, name: string) {
    if (!confirm(`Delete shared library "${name}"? Its books stay in Calibre.`)) return;
    try {
      await api.adminDeleteLibrary(id);
      notify('success', `${tr('Deleted')}: ${name}`);
      await load();
      onChanged?.();
    } catch (e) {
      notify('error', e instanceof Error ? e.message : String(e));
    }
  }

  async function updatePerson(
    p: (typeof people)[number],
    patch: { is_child?: boolean; check_uploads?: boolean; library_access?: number[]; approvers?: number[] }
  ) {
    try {
      await api.adminUpdateUser(p.id, patch);
      await load();
      onChanged?.();
    } catch (e) {
      notify('error', e instanceof Error ? e.message : String(e));
    }
  }

  function toggleId(list: number[], id: number): number[] {
    return list.includes(id) ? list.filter((x) => x !== id) : [...list, id];
  }
</script>

<div class="space-y-6">
  <!-- Personal Libraries toggle -->
  <section class="sr-card p-5 space-y-4">
    <div class="flex flex-wrap items-center justify-between gap-3">
      <div>
        <h2 class="text-base font-semibold">{tr('A library per person')}</h2>
        <p class="text-xs sr-muted mt-0.5">
          {tr('Each adult gets their own virtual library starting with all current books (single copy on disk). Adults can mark their library private or offer books to each other.')}
        </p>
      </div>
      <button
        type="button"
        onclick={togglePersonal}
        class="px-3.5 py-1.5 text-xs font-semibold rounded-xl transition {personalEnabled
          ? 'bg-emerald-600 text-white hover:bg-emerald-700'
          : 'bg-stone-200 dark:bg-stone-800 text-stone-700 dark:text-stone-200 hover:bg-orange-800 dark:bg-amber-600 hover:text-white'}"
      >
        {personalEnabled ? tr('Enabled') : tr('Enable')}
      </button>
    </div>

    <div class="pt-3 border-t sr-border flex flex-wrap items-center justify-between gap-3">
      <div class="min-w-0">
        <div class="text-sm font-semibold">{tr('Default Library View')}</div>
        <p class="text-xs sr-muted mt-0.5">
          {personalEnabled
            ? tr('Choose which view adults open by default on login. Child accounts always open their own library.')
            : tr('Enable personal libraries above to default adults to My Library.')}
        </p>
      </div>
      <div class="inline-flex rounded-xl border sr-border bg-[var(--sr-surface-alt)] p-0.5 shrink-0">
        <button
          type="button"
          onclick={() => void setDefaultView('own')}
          class="px-3 py-1.5 text-xs font-semibold rounded-lg transition cursor-pointer {defaultView === 'own'
            ? 'sr-chip-active shadow-2xs'
            : 'sr-muted hover:text-[var(--sr-ink)]'}"
        >
          {tr('My Library')}
        </button>
        <button
          type="button"
          onclick={() => void setDefaultView('all')}
          class="px-3 py-1.5 text-xs font-semibold rounded-lg transition cursor-pointer {defaultView === 'all'
            ? 'sr-chip-active shadow-2xs'
            : 'sr-muted hover:text-[var(--sr-ink)]'}"
        >
          {tr('All Books')}
        </button>
      </div>
    </div>
  </section>

  <!-- Shared Libraries -->
  <section class="sr-card p-5 space-y-4">
    <div>
      <h2 class="text-base font-semibold">{tr('Shared libraries')}</h2>
      <p class="text-xs sr-muted mt-0.5">
        {tr('Create shared collections like Kids, Comics, or Work. Any adult can add or remove books; children see only the shared libraries you tick below.')}
      </p>
    </div>

    <div class="flex flex-wrap items-center gap-2">
      <input
        bind:value={newIcon}
        maxlength="4"
        class="w-14 px-2.5 py-1.5 text-center text-sm rounded-xl border border-[var(--sr-border-strong)] bg-transparent focus:outline-none focus:border-[var(--sr-accent)]"
        title="Icon emoji"
      />
      <input
        bind:value={newName}
        placeholder="e.g. Kids, Comics, Work…"
        class="flex-1 min-w-44 px-3 py-1.5 text-sm rounded-xl border border-[var(--sr-border-strong)] bg-transparent focus:outline-none focus:border-[var(--sr-accent)]"
        onkeydown={(e) => { if (e.key === 'Enter') addShared(); }}
      />
      <button
        type="button"
        onclick={addShared}
        class="px-3.5 py-1.5 text-xs font-semibold rounded-xl sr-accent-btn"
      >
        + {tr('Add library')}
      </button>
    </div>

    <div class="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-2.5">
      {#each shared as lib}
        <div class="flex items-center justify-between px-3.5 py-2.5 rounded-xl border sr-border bg-[var(--sr-surface-alt)]/60">
          <div class="flex items-center gap-2 min-w-0">
            <span class="text-lg shrink-0">{lib.icon || '📚'}</span>
            <div class="min-w-0">
              <div class="text-sm font-medium truncate">{lib.name}</div>
              <div class="text-[11px] sr-muted">{lib.count} {tr('books')}</div>
            </div>
          </div>
          <button
            type="button"
            onclick={() => removeShared(lib.id, lib.name)}
            class="text-xs text-rose-600 dark:text-rose-400 hover:underline shrink-0 ml-2"
          >{tr('Delete')}</button>
        </div>
      {:else}
        <p class="text-xs sr-muted col-span-full">{tr('No shared libraries yet.')}</p>
      {/each}
    </div>
  </section>

  <!-- People & Children's Accounts -->
  <section class="sr-card p-5 space-y-4">
    <div>
      <h2 class="text-base font-semibold">{tr("People & Children's accounts")}</h2>
      <p class="text-xs sr-muted mt-0.5">
        {tr('A child account starts with an empty library, sees only its own library plus the shared libraries ticked below, and its uploads wait for an approver (or admin).')}
      </p>
    </div>

    {#if loading && people.length === 0}
      <div class="text-xs sr-muted">{tr('Loading…')}</div>
    {:else}
      <div class="space-y-3">
        {#each people as p}
          <div class="rounded-xl border border-stone-200 dark:border-stone-800 p-3.5 space-y-3">
            <div class="flex flex-wrap items-center justify-between gap-2">
              <div class="flex items-center gap-2">
                <span class="font-semibold text-sm">{p.name}</span>
                {#if p.is_admin}
                  <span class="px-2 py-0.5 text-[10px] rounded-full bg-orange-100 dark:bg-amber-950/40 text-orange-900 dark:text-amber-300 font-medium">Admin</span>
                {:else if p.is_child}
                  <span class="px-2 py-0.5 text-[10px] rounded-full bg-amber-100 dark:bg-amber-900/40 text-amber-700 dark:text-amber-300 font-medium">Child</span>
                {:else}
                  <span class="px-2 py-0.5 text-[10px] rounded-full bg-stone-100 dark:bg-stone-800 text-stone-600 dark:text-stone-300">Adult</span>
                {/if}
                {#if p.has_own_library}
                  <span class="text-[11px] sr-muted">
                    {p.own_count ?? 0} {tr('books')}
                    {#if p.is_private}· 🔒 {tr('Private')}{/if}
                  </span>
                {/if}
              </div>

              {#if !p.is_admin}
                <div class="flex flex-wrap items-center gap-4 text-xs">
                  <label class="inline-flex items-center gap-1.5 cursor-pointer">
                    <input
                      type="checkbox"
                      checked={p.is_child}
                      onchange={() => updatePerson(p, { is_child: !p.is_child })}
                      class="rounded border-stone-300 text-orange-800"
                    />
                    <span>{tr('Child account')}</span>
                  </label>
                  {#if p.is_child}
                    <label class="inline-flex items-center gap-1.5 cursor-pointer">
                      <input
                        type="checkbox"
                        checked={p.check_uploads}
                        onchange={() => updatePerson(p, { check_uploads: !p.check_uploads })}
                        class="rounded border-stone-300 text-orange-800"
                      />
                      <span>{tr('Approve uploads')}</span>
                    </label>
                  {/if}
                </div>
              {/if}
            </div>

            {#if p.is_child}
              <div class="grid grid-cols-1 md:grid-cols-2 gap-3 pt-2 border-t border-stone-100 dark:border-stone-800 text-xs">
                <div>
                  <div class="font-medium sr-muted mb-1.5">{tr('Allowed shared libraries')}</div>
                  <div class="flex flex-wrap gap-2">
                    {#each shared as lib}
                      <label class="inline-flex items-center gap-1.5 px-2 py-1 rounded-lg border border-stone-200 dark:border-stone-700 cursor-pointer hover:border-amber-600">
                        <input
                          type="checkbox"
                          checked={p.library_access.includes(lib.id)}
                          onchange={() => updatePerson(p, { library_access: toggleId(p.library_access, lib.id) })}
                        />
                        <span>{lib.icon || '📚'} {lib.name}</span>
                      </label>
                    {:else}
                      <span class="sr-muted">{tr('Create a shared library first.')}</span>
                    {/each}
                  </div>
                </div>

                <div>
                  <div class="font-medium sr-muted mb-1.5">{tr('Upload approvers (adults)')}</div>
                  <div class="flex flex-wrap gap-2">
                    {#each adults as a}
                      <label class="inline-flex items-center gap-1.5 px-2 py-1 rounded-lg border border-stone-200 dark:border-stone-700 cursor-pointer hover:border-amber-600">
                        <input
                          type="checkbox"
                          checked={p.approvers.includes(a.id)}
                          onchange={() => updatePerson(p, { approvers: toggleId(p.approvers, a.id) })}
                        />
                        <span>{a.name}{a.is_admin ? ' ★' : ''}</span>
                      </label>
                    {/each}
                  </div>
                </div>
              </div>
            {/if}
          </div>
        {/each}
      </div>
    {/if}
  </section>
</div>
