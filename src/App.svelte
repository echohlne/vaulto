<script lang="ts">
  import { listen } from '@tauri-apps/api/event';
  import { api, type EntryMeta } from './lib/api';
  import EntryList from './lib/EntryList.svelte';
  import EntryDetail from './lib/EntryDetail.svelte';
  import EntryEditor from './lib/EntryEditor.svelte';

  type VaultStatus = 'Loading' | 'Uninitialized' | 'Locked' | 'Unlocked';
  type View = 'detail' | 'editor';

  let status = $state<VaultStatus>('Loading');
  let masterPassword = $state('');
  let error = $state('');
  let cooldown = $state(0); // seconds remaining in unlock throttle
  let cooldownTimer: ReturnType<typeof setInterval> | null = null;
  let pwInput = $state<HTMLInputElement | null>(null);

  $effect(() => {
    if ((status === 'Uninitialized' || status === 'Locked') && pwInput && cooldown === 0) {
      pwInput.focus();
    }
  });

  function startCooldownPoll() {
    if (cooldownTimer) return;
    cooldownTimer = setInterval(async () => {
      cooldown = await api.unlockCooldown();
      if (cooldown === 0 && cooldownTimer) {
        clearInterval(cooldownTimer);
        cooldownTimer = null;
      }
    }, 1000);
  }

  let entries = $state<EntryMeta[]>([]);
  let selectedId = $state<string | null>(null);
  let view = $state<View | null>(null);
  let editingEntry = $state<EntryMeta | null>(null); // null = new entry

  let selectedEntry = $derived(entries.find(e => e.id === selectedId) ?? null);

  async function refreshStatus() {
    status = await api.vaultStatus();
  }

  async function loadEntries() {
    try {
      entries = await api.listEntries();
    } catch {
      entries = [];
    }
  }

  async function createVault() {
    error = '';
    try {
      await api.createVault(masterPassword);
      masterPassword = '';
      await refreshStatus();
      await loadEntries();
    } catch (e) {
      error = String(e);
    }
  }

  async function unlock() {
    error = '';
    if (cooldown > 0) return;
    try {
      await api.unlock(masterPassword);
      masterPassword = '';
      await refreshStatus();
      await loadEntries();
    } catch (e) {
      error = String(e);
      startCooldownPoll();
    }
  }

  async function lock() {
    await api.lock();
    entries = [];
    selectedId = null;
    view = null;
    await refreshStatus();
  }

  function selectEntry(id: string) {
    selectedId = id;
    view = 'detail';
  }

  function openNew() {
    editingEntry = null;
    view = 'editor';
    selectedId = null;
  }

  function openEdit() {
    editingEntry = selectedEntry;
    view = 'editor';
  }

  async function afterSave() {
    await loadEntries();
    // After edit: re-select the same entry; after add: select the newest
    if (editingEntry) {
      view = 'detail';
    } else {
      selectedId = entries[entries.length - 1]?.id ?? null;
      view = selectedId ? 'detail' : null;
    }
  }

  async function deleteEntry() {
    if (!selectedEntry) return;
    try {
      await api.deleteEntry(selectedEntry.id);
      await loadEntries();
      selectedId = null;
      view = null;
    } catch (e) {
      alert(String(e));
    }
  }

  $effect(() => {
    refreshStatus();
  });

  $effect(() => {
    if (status === 'Locked') {
      api.unlockCooldown().then(c => {
        cooldown = c;
        if (c > 0) startCooldownPoll();
      });
    }
  });

  $effect(() => {
    return () => {
      if (cooldownTimer) clearInterval(cooldownTimer);
    };
  });

  $effect(() => {
    if (status === 'Unlocked') loadEntries();
  });

  $effect(() => {
    let unlisten: (() => void) | null = null;
    listen('vault-auto-locked', () => {
      entries = [];
      selectedId = null;
      view = null;
      status = 'Locked';
    }).then(fn => { unlisten = fn; });
    return () => { unlisten?.(); };
  });
</script>

{#if status === 'Loading'}
  <div class="center-screen"><p>加载中…</p></div>

{:else if status === 'Uninitialized'}
  <div class="center-screen">
    <div class="auth-card">
      <h1>Vaulto</h1>
      <p class="subtitle">创建你的密码库</p>
      <form onsubmit={e => { e.preventDefault(); createVault(); }}>
        <input type="password" bind:value={masterPassword} bind:this={pwInput}
          placeholder="设置主密码" />
        <button type="submit">创建密码库</button>
      </form>
      {#if error}<p class="error">{error}</p>{/if}
    </div>
  </div>

{:else if status === 'Locked'}
  <div class="center-screen">
    <div class="auth-card">
      <h1>Vaulto</h1>
      <p class="subtitle">输入主密码解锁</p>
      <form onsubmit={e => { e.preventDefault(); unlock(); }}>
        <input type="password" bind:value={masterPassword} bind:this={pwInput}
          placeholder="主密码" disabled={cooldown > 0} />
        <button type="submit" disabled={cooldown > 0}>
          {cooldown > 0 ? `请等待 ${cooldown} 秒…` : '解锁'}
        </button>
      </form>
      {#if error}<p class="error">{error}</p>{/if}
    </div>
  </div>

{:else}
  <div class="app-layout">
    <header class="topbar">
      <span class="logo">🔐 Vaulto</span>
      <button class="btn-lock" onclick={lock}>锁定</button>
    </header>

    <div class="workspace">
      <EntryList
        {entries}
        {selectedId}
        onSelect={selectEntry}
        onAdd={openNew}
      />

      <main class="right-panel">
        {#if view === 'detail' && selectedEntry}
          <EntryDetail
            entry={selectedEntry}
            onEdit={openEdit}
            onDelete={deleteEntry}
            onClose={() => { view = null; selectedId = null; }}
          />
        {:else if view === 'editor'}
          <EntryEditor
            entry={editingEntry}
            onSave={afterSave}
            onCancel={() => { view = selectedEntry ? 'detail' : null; }}
          />
        {:else}
          <div class="empty-state">
            <p>从左侧选择条目，或点击「＋ 新增条目」</p>
          </div>
        {/if}
      </main>
    </div>
  </div>
{/if}

<style>
  :global(*, *::before, *::after) { box-sizing: border-box; }
  :global(body) {
    margin: 0;
    font-family: system-ui, -apple-system, sans-serif;
    background: #f8f9fa;
    color: #1a1a2e;
  }

  /* Auth screens */
  .center-screen {
    display: flex; align-items: center; justify-content: center;
    min-height: 100vh;
  }
  .auth-card {
    background: #fff; border: 1px solid #e0e0e0;
    border-radius: 10px; padding: 2.5rem 2rem;
    width: 22rem; display: flex; flex-direction: column; gap: .8rem;
    box-shadow: 0 2px 12px rgba(0,0,0,.07);
  }
  .auth-card h1 { margin: 0; font-size: 1.6rem; }
  .subtitle { margin: 0; color: #6b7280; font-size: .9rem; }
  .auth-card form { display: flex; flex-direction: column; gap: .6rem; }
  .auth-card input {
    padding: .55rem .7rem; border: 1px solid #cbd5e1;
    border-radius: 6px; font-size: .95rem; outline: none;
  }
  .auth-card input:focus { border-color: #2563eb; }
  .auth-card button {
    padding: .55rem; background: #2563eb; color: #fff;
    border: none; border-radius: 6px; cursor: pointer; font-size: .95rem;
  }
  .auth-card button:hover { background: #1d4ed8; }
  .error { color: #dc2626; font-size: .85rem; margin: 0; }

  /* Main layout */
  .app-layout {
    display: flex; flex-direction: column;
    height: 100vh; overflow: hidden;
  }
  .topbar {
    display: flex; align-items: center; justify-content: space-between;
    padding: 0 1rem; height: 46px;
    background: #1e293b; color: #f1f5f9;
    flex-shrink: 0;
  }
  .logo { font-weight: 600; font-size: .95rem; letter-spacing: .02em; }
  .btn-lock {
    background: rgba(255,255,255,.1); color: #f1f5f9; border: none;
    padding: .3rem .75rem; border-radius: 5px; cursor: pointer; font-size: .82rem;
  }
  .btn-lock:hover { background: rgba(255,255,255,.18); }
  .workspace {
    display: flex; flex: 1; overflow: hidden;
  }
  .right-panel {
    flex: 1; display: flex; overflow: hidden;
    background: #fff;
  }
  .empty-state {
    flex: 1; display: flex; align-items: center; justify-content: center;
    color: #9ca3af; font-size: .9rem;
  }
</style>
