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
  let confirmPassword = $state(''); // only used on Uninitialized screen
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
  let showSettings = $state(false);
  let oldPw = $state('');
  let newPw = $state('');
  let newPw2 = $state('');
  let pwError = $state('');
  let pwSaving = $state(false);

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
    if (masterPassword.length < 8) {
      error = '主密码至少 8 位';
      return;
    }
    const complexity = checkPasswordStrength(masterPassword);
    if (!complexity.ok) {
      error = complexity.hint;
      return;
    }
    if (masterPassword !== confirmPassword) {
      error = '两次输入的密码不一致';
      return;
    }
    try {
      await api.createVault(masterPassword);
      masterPassword = '';
      confirmPassword = '';
      await refreshStatus();
      await loadEntries();
    } catch (e) {
      error = String(e);
    }
  }

  /** Returns ok=true when the password meets minimum complexity. */
  function checkPasswordStrength(pw: string): { ok: boolean; hint: string; label: string; color: string } {
    const hasUpper  = /[A-Z]/.test(pw);
    const hasLower  = /[a-z]/.test(pw);
    const hasDigit  = /[0-9]/.test(pw);
    const hasSymbol = /[^A-Za-z0-9]/.test(pw);
    const variety   = [hasUpper, hasLower, hasDigit, hasSymbol].filter(Boolean).length;
    if (pw.length < 8 || variety < 2) {
      return { ok: false, hint: '主密码至少 8 位，且需包含大小写、数字或符号中的至少 2 种', label: '弱', color: '#dc2626' };
    }
    if (pw.length < 12 || variety < 3) {
      return { ok: true, hint: '', label: '中', color: '#d97706' };
    }
    return { ok: true, hint: '', label: '强', color: '#16a34a' };
  }

  let createStrength = $derived(masterPassword ? checkPasswordStrength(masterPassword) : null);

  async function unlock() {
    error = '';
    if (cooldown > 0) return;
    if (!masterPassword.trim()) {
      error = '请输入主密码';
      return;
    }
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

  function openSettings() {
    oldPw = ''; newPw = ''; newPw2 = ''; pwError = '';
    showSettings = true;
  }

  async function submitChangePassword(e: SubmitEvent) {
    e.preventDefault();
    pwError = '';
    if (!newPw) { pwError = '新密码不能为空'; return; }
    if (newPw.length < 8) { pwError = '新密码至少 8 位'; return; }
    const complexity = checkPasswordStrength(newPw);
    if (!complexity.ok) { pwError = complexity.hint; return; }
    if (newPw !== newPw2) { pwError = '两次输入的新密码不一致'; return; }
    pwSaving = true;
    try {
      await api.changeMasterPassword(oldPw, newPw);
      showSettings = false;
      oldPw = newPw = newPw2 = '';
    } catch (err) {
      pwError = String(err);
    } finally {
      pwSaving = false;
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
          placeholder="设置主密码（至少 8 位）" />
        {#if createStrength}
          <div class="strength-bar">
            <span class="strength-label" style:color={createStrength.color}>{createStrength.label}</span>
            <div class="strength-track">
              <div class="strength-fill" style:background={createStrength.color}
                style:width={createStrength.label === '弱' ? '33%' : createStrength.label === '中' ? '66%' : '100%'}></div>
            </div>
          </div>
        {/if}
        <input type="password" bind:value={confirmPassword}
          placeholder="再次输入主密码" />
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
      <div class="topbar-actions">
        <button class="btn-lock" onclick={openSettings}>设置</button>
        <button class="btn-lock" onclick={lock}>锁定</button>
      </div>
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

{#if showSettings}
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <div class="modal-overlay" onclick={() => (showSettings = false)}
    role="dialog" aria-modal="true" tabindex="-1">
    <div class="modal-card" onclick={e => e.stopPropagation()}>
      <h2>修改主密码</h2>
      <form onsubmit={submitChangePassword}>
        <label>
          <span>当前密码</span>
          <input type="password" bind:value={oldPw} placeholder="当前主密码" />
        </label>
        <label>
          <span>新密码</span>
          <input type="password" bind:value={newPw} placeholder="新主密码" />
        </label>
        <label>
          <span>确认新密码</span>
          <input type="password" bind:value={newPw2} placeholder="再次输入新密码" />
        </label>
        {#if pwError}<p class="error">{pwError}</p>{/if}
        <div class="modal-actions">
          <button type="submit" class="btn-primary" disabled={pwSaving}>
            {pwSaving ? '保存中…' : '保存'}
          </button>
          <button type="button" class="btn-secondary" onclick={() => (showSettings = false)}>取消</button>
        </div>
      </form>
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

  /* Password strength bar */
  .strength-bar {
    display: flex; align-items: center; gap: .5rem;
  }
  .strength-label { font-size: .78rem; font-weight: 600; white-space: nowrap; width: 1.5rem; }
  .strength-track {
    flex: 1; height: 4px; background: #e2e8f0; border-radius: 2px; overflow: hidden;
  }
  .strength-fill { height: 100%; border-radius: 2px; transition: width .25s, background .25s; }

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
  .topbar-actions { display: flex; gap: .5rem; }

  /* Settings modal */
  .modal-overlay {
    position: fixed; inset: 0;
    background: rgba(15, 23, 42, .45);
    display: flex; align-items: center; justify-content: center;
    z-index: 100;
  }
  .modal-card {
    background: #fff; border-radius: 10px;
    padding: 1.75rem 1.9rem; width: 22rem;
    display: flex; flex-direction: column; gap: .9rem;
    box-shadow: 0 8px 30px rgba(0,0,0,.2);
  }
  .modal-card h2 { margin: 0; font-size: 1.1rem; }
  .modal-card form { display: flex; flex-direction: column; gap: .8rem; }
  .modal-card label { display: flex; flex-direction: column; gap: .25rem; font-size: .85rem; }
  .modal-card label > span { color: #374151; font-weight: 600; }
  .modal-card input {
    padding: .45rem .6rem; border: 1px solid #cbd5e1;
    border-radius: 5px; font-size: .9rem; outline: none;
  }
  .modal-card input:focus { border-color: #2563eb; }
  .modal-actions { display: flex; gap: .6rem; }
  .btn-primary {
    background: #2563eb; color: #fff; border: none;
    padding: .45rem 1.1rem; border-radius: 5px; cursor: pointer; font-size: .9rem;
  }
  .btn-primary:hover { background: #1d4ed8; }
  .btn-primary:disabled { background: #93c5fd; cursor: not-allowed; }
  .btn-secondary {
    background: #fff; border: 1px solid #cbd5e1; color: #374151;
    padding: .45rem 1.1rem; border-radius: 5px; cursor: pointer; font-size: .9rem;
  }
  .btn-secondary:hover { background: #f1f5f9; }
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
