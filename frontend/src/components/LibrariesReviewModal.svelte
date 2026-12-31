<script lang="ts">
  import { onMount } from 'svelte';
  import { api } from '../api';
  import { tr } from '../i18n.svelte';

  let {
    isChild = false,
    onClose,
    onChanged,
    notify,
  }: {
    isChild?: boolean;
    onClose: () => void;
    onChanged: () => void;
    notify: (kind: 'success' | 'error' | 'info', msg: string) => void;
  } = $props();

  let tab = $state<'offers' | 'kids' | 'mine'>('offers');
  let offers = $state<{ book_id: number; title: string; authors: string[]; has_cover: boolean; from_id: number | null; from_name: string; at: string }[]>([]);
  let trusted = $state<{ id: number; name: string }[]>([]);
  let kidUploads = $state<{ book_id: number; title: string; authors: string[]; has_cover: boolean; child_id: number; child_name: string; at: string }[]>([]);
  let myUploads = $state<{ book_id: number; title: string; state: string; reviewed_by: string; at: string }[]>([]);
  let loading = $state(true);

  async function loadAll() {
    loading = true;
    try {
      if (isChild) {
        const res = await api.myChildUploads();
        myUploads = res.items;
      } else {
        const [offRes, kidRes] = await Promise.all([api.libraryOffers(), api.childUploads()]);
        offers = offRes.items;
        trusted = offRes.trusted;
        kidUploads = kidRes.items;
        if (offers.length === 0 && kidUploads.length > 0) tab = 'kids';
      }
    } catch (e) {
      notify('error', e instanceof Error ? e.message : String(e));
    } finally {
      loading = false;
    }
  }

  onMount(() => {
    void loadAll();
  });

  async function answerOffer(bookId: number, accept: boolean) {
    try {
      await api.answerLibraryOffers([bookId], accept);
      notify('success', accept ? tr('Accepted into your library') : tr('Declined'));
      await loadAll();
      onChanged();
    } catch (e) {
      notify('error', e instanceof Error ? e.message : String(e));
    }
  }

  async function toggleTrust(userId: number, on: boolean) {
    try {
      await api.trustLibraryUser(userId, on);
      notify('success', on ? tr('Always trusting this person') : tr('Removed trust'));
      await loadAll();
      onChanged();
    } catch (e) {
      notify('error', e instanceof Error ? e.message : String(e));
    }
  }

  async function answerKid(childId: number, bookId: number, accept: boolean) {
    try {
      await api.answerChildUploads(childId, [bookId], accept);
      notify('success', accept ? tr('Approved for child library') : tr('Declined'));
      await loadAll();
      onChanged();
    } catch (e) {
      notify('error', e instanceof Error ? e.message : String(e));
    }
  }
</script>

<div class="fixed inset-0 z-50 bg-stone-950/60 backdrop-blur-xs flex items-center justify-center p-4" role="dialog" aria-modal="true">
  <div class="w-full max-w-2xl max-h-[85vh] flex flex-col rounded-2xl bg-white dark:bg-stone-900 border border-stone-200 dark:border-stone-800 shadow-2xl overflow-hidden">
    <div class="flex items-center justify-between px-5 py-4 border-b border-stone-200 dark:border-stone-800">
      <h2 class="text-base font-bold">{isChild ? tr('My Uploads') : tr('Library Review')}</h2>
      <button type="button" onclick={onClose} class="px-2 py-1 text-xs rounded-lg hover:bg-stone-100 dark:hover:bg-stone-800">✕</button>
    </div>

    {#if !isChild}
      <div class="flex gap-2 px-5 pt-3 border-b border-stone-200 dark:border-stone-800 text-xs">
        <button
          type="button"
          onclick={() => (tab = 'offers')}
          class="pb-2 px-1 border-b-2 font-medium {tab === 'offers' ? 'border-orange-800 dark:border-amber-600 text-orange-800 dark:text-amber-400' : 'border-transparent text-stone-500'}"
        >{tr('Offers to my library')} ({offers.length})</button>
        <button
          type="button"
          onclick={() => (tab = 'kids')}
          class="pb-2 px-1 border-b-2 font-medium {tab === 'kids' ? 'border-orange-800 dark:border-amber-600 text-orange-800 dark:text-amber-400' : 'border-transparent text-stone-500'}"
        >{tr("Children's uploads")} ({kidUploads.length})</button>
      </div>
    {/if}

    <div class="flex-1 overflow-y-auto p-5 space-y-3">
      {#if loading}
        <p class="text-sm text-stone-400">{tr('Loading…')}</p>
      {:else if isChild}
        {#each myUploads as item}
          <div class="flex items-center justify-between p-3 rounded-xl border border-stone-200 dark:border-stone-800 text-sm">
            <div class="min-w-0">
              <div class="font-medium truncate">{item.title}</div>
              <div class="text-xs text-stone-500">{item.at.slice(0, 16)}{item.reviewed_by ? ` · ${tr('by')} ${item.reviewed_by}` : ''}</div>
            </div>
            <span class="px-2 py-0.5 text-xs rounded-full {item.state === 'offered' ? 'bg-amber-100 dark:bg-amber-900/40 text-amber-700 dark:text-amber-300' : 'bg-rose-100 dark:bg-rose-900/40 text-rose-700 dark:text-rose-300'}">
              {item.state === 'offered' ? tr('Waiting') : tr('Declined')}
            </span>
          </div>
        {:else}
          <p class="text-sm text-stone-400">{tr('No pending or declined uploads.')}</p>
        {/each}
      {:else if tab === 'offers'}
        {#each offers as item}
          <div class="flex items-center gap-3 p-3 rounded-xl border border-stone-200 dark:border-stone-800">
            {#if item.has_cover}
              <img src="/cover/{item.book_id}/og" alt="" class="w-10 h-14 object-cover rounded-md shrink-0" />
            {/if}
            <div class="flex-1 min-w-0">
              <div class="text-sm font-medium truncate">{item.title}</div>
              <div class="text-xs text-stone-500 truncate">{item.authors.join(', ')}</div>
              <div class="text-[11px] text-stone-400 mt-0.5">
                {tr('From')} <strong>{item.from_name || '—'}</strong> · {item.at.slice(0, 16)}
                {#if item.from_id}
                  <button onclick={() => toggleTrust(item.from_id!, true)} class="ml-2 text-orange-800 dark:text-amber-400 hover:underline">{tr('Always trust')}</button>
                {/if}
              </div>
            </div>
            <div class="flex gap-1.5 shrink-0">
              <button onclick={() => answerOffer(item.book_id, true)} class="px-2.5 py-1 text-xs font-medium rounded-lg bg-emerald-600 text-white hover:bg-emerald-700">{tr('Accept')}</button>
              <button onclick={() => answerOffer(item.book_id, false)} class="px-2.5 py-1 text-xs font-medium rounded-lg border border-stone-300 dark:border-stone-700 hover:bg-stone-100 dark:hover:bg-stone-800">{tr('Decline')}</button>
            </div>
          </div>
        {:else}
          <p class="text-sm text-stone-400">{tr('No pending offers.')}</p>
        {/each}

        {#if trusted.length > 0}
          <div class="pt-3 border-t border-stone-100 dark:border-stone-800">
            <div class="text-xs font-semibold text-stone-500 mb-2">{tr('Always accepted from')}</div>
            <div class="flex flex-wrap gap-2">
              {#each trusted as u}
                <span class="inline-flex items-center gap-1.5 px-2.5 py-1 text-xs rounded-full bg-stone-100 dark:bg-stone-800">
                  {u.name}
                  <button onclick={() => toggleTrust(u.id, false)} class="text-stone-400 hover:text-rose-600">✕</button>
                </span>
              {/each}
            </div>
          </div>
        {/if}
      {:else}
        {#each kidUploads as item}
          <div class="flex items-center gap-3 p-3 rounded-xl border border-stone-200 dark:border-stone-800">
            {#if item.has_cover}
              <img src="/cover/{item.book_id}/og" alt="" class="w-10 h-14 object-cover rounded-md shrink-0" />
            {/if}
            <div class="flex-1 min-w-0">
              <div class="text-sm font-medium truncate">{item.title}</div>
              <div class="text-xs text-stone-500 truncate">{item.authors.join(', ')}</div>
              <div class="text-[11px] text-stone-400 mt-0.5">
                {tr('Uploaded by')} <strong>{item.child_name}</strong> · {item.at.slice(0, 16)}
              </div>
            </div>
            <div class="flex gap-1.5 shrink-0">
              <button onclick={() => answerKid(item.child_id, item.book_id, true)} class="px-2.5 py-1 text-xs font-medium rounded-lg bg-emerald-600 text-white hover:bg-emerald-700">{tr('Approve')}</button>
              <button onclick={() => answerKid(item.child_id, item.book_id, false)} class="px-2.5 py-1 text-xs font-medium rounded-lg border border-stone-300 dark:border-stone-700 hover:bg-stone-100 dark:hover:bg-stone-800">{tr('Decline')}</button>
            </div>
          </div>
        {:else}
          <p class="text-sm text-stone-400">{tr('No children uploads waiting for review.')}</p>
        {/each}
      {/if}
    </div>
  </div>
</div>
