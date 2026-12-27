<script lang="ts">
  import { listen } from '@tauri-apps/api/event';
  import { getCurrentWindow } from '@tauri-apps/api/window';
  import { api, type EntryMeta, type ImportResult, errMsg, errCode } from './lib/api';
  import { checkPasswordStrength } from './lib/strength';
  import { VAULT_AUTO_LOCKED } from './lib/events';
  import EntryList from './lib/EntryList.svelte';
  import EntryDetail from './lib/EntryDetail.svelte';
  import EntryEditor from './lib/EntryEditor.svelte';
  import AuditLogViewer from './lib/AuditLogViewer.svelte';
  import Logo from './lib/Logo.svelte';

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
      cooldown = await api.unlockCooldown().catch(() => 0);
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
  let showAuditLog = $state(false);
  let focusSearchTrigger = $state(0);
  let oldPw = $state('');
  let newPw = $state('');
  let newPw2 = $state('');
  let pwError = $state('');
  let pwSaving = $state(false);

  // ---- Vault directory (custom storage location) -------------------------
  let vaultDir = $state('');
  let vaultDirCustom = $state(false);
  let newVaultDir = $state('');
  let dirError = $state('');
  let dirSaving = $state(false);

  async function loadVaultDir() {
    try {
      const [dir, isCustom] = await api.getVaultLocation();
      vaultDir = dir;
      vaultDirCustom = isCustom;
    } catch { /* non-fatal */ }
  }

  async function applyVaultDir() {
    dirError = '';
    if (!newVaultDir.trim()) { dirError = '请输入目录路径'; return; }
    dirSaving = true;
    try {
      await api.setVaultLocation(newVaultDir.trim(), false);
      newVaultDir = '';
      await loadVaultDir();
    } catch (e) {
      dirError = errMsg(e);
    } finally {
      dirSaving = false;
    }
  }

  async function restoreDefaultDir() {
    dirError = '';
    dirSaving = true;
    try {
      await api.resetVaultLocation(false);
      await loadVaultDir();
    } catch (e) {
      dirError = errMsg(e);
    } finally {
      dirSaving = false;
    }
  }

  // ---- Tag management ------------------------------------------------------
  let tagRenameOld = $state('');
  let tagRenameNew = $state('');
  let tagDeleteName = $state('');
  let tagError = $state('');
  let tagSaving = $state(false);

  let allTags = $derived(Array.from(new Set(entries.flatMap(e => e.tags ?? []))).sort());

  async function applyTagRename() {
    tagError = '';
    if (!tagRenameOld.trim() || !tagRenameNew.trim()) { tagError = '请填写原标签和新标签'; return; }
    tagSaving = true;
    try {
      await api.renameTag(tagRenameOld.trim(), tagRenameNew.trim());
      tagRenameOld = ''; tagRenameNew = '';
      await loadEntries();
    } catch (e) {
      tagError = errMsg(e);
    } finally {
      tagSaving = false;
    }
  }

  async function applyTagDelete() {
    tagError = '';
    if (!tagDeleteName.trim()) { tagError = '请填写要删除的标签'; return; }
    if (!confirm(`确认删除标签「${tagDeleteName}」？它将从所有条目移除。`)) return;
    tagSaving = true;
    try {
      await api.deleteTag(tagDeleteName.trim());
      tagDeleteName = '';
      await loadEntries();
    } catch (e) {
      tagError = errMsg(e);
    } finally {
      tagSaving = false;
    }
  }

  // ---- Import / Export -------------------------------------------------------
  let ieFormat = $state('bitwarden');
  let exportPath = $state('');
  let importPath = $state('');
  let ieSaving = $state(false);
  let ieOp = $state<'export' | 'import' | ''>('');
  let exportResult = $state<number | null>(null);
  let importResult = $state<ImportResult | null>(null);
  let ieError = $state('');

  async function refreshExportPath() {
    // Only auto-fill if the path is empty or still matches a previous auto-fill
    // (don't overwrite a path the user has manually edited).
    const isAutoFill = !exportPath ||
      /vaulto_(bitwarden|1password)_\d+\.csv$/.test(exportPath);
    if (!isAutoFill) return;
    try {
      exportPath = await api.defaultExportPath(ieFormat);
    } catch { /* non-fatal */ }
  }

  async function doExport() {
    ieError = ''; exportResult = null;
    if (!exportPath.trim()) { ieError = '请填写导出文件路径'; return; }
    if (!confirm('导出的 CSV 为明文密码文件，请妥善保管并在使用后删除。确认导出？')) return;
    ieSaving = true; ieOp = 'export';
    try {
      exportResult = await api.exportVault(ieFormat, exportPath.trim(), false);
    } catch (e) {
      // Backend refuses silent overwrite; ask once and retry explicitly (N1:
      // branch on the structured error code, not a magic message string).
      if (errCode(e) === 'file_exists') {
        if (confirm('目标文件已存在。确认覆盖？')) {
          try {
            exportResult = await api.exportVault(ieFormat, exportPath.trim(), true);
          } catch (e2) {
            ieError = errMsg(e2);
          }
        }
      } else {
        ieError = errMsg(e);
      }
    } finally {
      ieSaving = false; ieOp = '';
    }
  }

  async function doImport() {
    ieError = ''; importResult = null;
    if (!importPath.trim()) { ieError = '请填写导入文件路径'; return; }
    if (!confirm('导入的条目将追加到当前密码库，不会删除已有数据。确认导入？')) return;
    ieSaving = true; ieOp = 'import';
    try {
      importResult = await api.importVault(ieFormat, importPath.trim());
      await loadEntries();
    } catch (e) {
      ieError = errMsg(e);
    } finally {
      ieSaving = false; ieOp = '';
    }
  }

  let selectedEntry = $derived(entries.find(e => e.id === selectedId) ?? null);

  async function refreshStatus() {
    status = await api.vaultStatus();
  }

  async function loadEntries() {
    try {
      entries = await api.listEntries();
    } catch {
      // Only clear entries if the vault is actually locked; otherwise keep
      // the stale list visible rather than showing a false "empty" state.
      if (status !== 'Unlocked') entries = [];
    }
  }

  let deleting = $state(false);
  let actionError = $state(''); // inline banner for entry-level failures

  /** Normalize invoke errors: extract message from structured {code,message} payloads (N1). */
  // errMsg and errCode are imported from api.ts

  async function createVault() {
    error = '';
    if (creating) return;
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
    creating = true;
    try {
      await api.createVault(masterPassword);
      masterPassword = '';
      confirmPassword = '';
      await refreshStatus();
      await loadEntries();
    } catch (e) {
      error = errMsg(e);
    } finally {
      creating = false;
    }
  }

  /** Returns ok=true when the password meets minimum complexity. */
  // Note: implementation lives in src/lib/strength.ts (imported above)

  let createStrength = $derived(masterPassword ? checkPasswordStrength(masterPassword) : null);

  let creating = $state(false);
  let unlocking = $state(false);

  async function unlock() {
    error = '';
    if (cooldown > 0 || unlocking) return;
    if (!masterPassword.trim()) {
      error = '请输入主密码';
      return;
    }
    unlocking = true;
    try {
      await api.unlock(masterPassword);
      masterPassword = '';
      await refreshStatus();
      await loadEntries();
    } catch (e) {
      error = errMsg(e);
      startCooldownPoll();
    } finally {
      unlocking = false;
    }
  }

  async function lock() {
    try {
      await api.lock();
    } catch { /* best effort */ }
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

  async function afterSave(newEntryId?: string) {
    await loadEntries();
    // After edit: re-select the same entry; after add: use returned id directly
    if (editingEntry) {
      view = 'detail';
    } else {
      selectedId = newEntryId ?? entries[entries.length - 1]?.id ?? null;
      view = selectedId ? 'detail' : null;
    }
  }

  async function deleteEntry() {
    if (!selectedEntry || deleting) return;
    // Confirmation is already shown in EntryDetail.svelte — don't double-prompt.
    deleting = true;
    actionError = '';
    try {
      await api.deleteEntry(selectedEntry.id);
      await loadEntries();
      selectedId = null;
      view = null;
    } catch (e) {
      actionError = errMsg(e);
    } finally {
      deleting = false;
    }
  }

  let settingsLockedOnly = $state(false); // true = only the storage section is usable

  function openSettings() {
    settingsLockedOnly = false;
    oldPw = ''; newPw = ''; newPw2 = ''; pwError = '';
    dirError = ''; tagError = '';
    ieError = ''; exportResult = null; importResult = null;
    loadVaultDir();
    refreshExportPath();
    showSettings = true;
  }

  /** Open the storage-directory-only settings sheet (lock screen entry). */
  function openStorageSettings() {
    settingsLockedOnly = true;
    dirError = '';
    loadVaultDir();
    showSettings = true;
  }

  async function submitChangePassword(e: SubmitEvent) {
    e.preventDefault();
    pwError = '';
    if (!oldPw.trim()) { pwError = '请输入当前密码'; return; }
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
      pwError = errMsg(err);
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

  // Keyboard shortcuts. ESC closes modals in every app state (locked included);
  // the remaining shortcuts are active only while the vault is unlocked.
  $effect(() => {
    function handleKeydown(e: KeyboardEvent) {
      if (e.key === 'Escape') {
        if (showSettings) {
          e.preventDefault();
          showSettings = false;
          return;
        }
        if (showAuditLog) {
          e.preventDefault();
          showAuditLog = false;
          return;
        }
      }
      if (status !== 'Unlocked') return;
      const target = e.target as HTMLElement;
      const inEditable = target.tagName === 'INPUT' || target.tagName === 'TEXTAREA' || (target as HTMLElement).isContentEditable;
      if (e.ctrlKey && (e.key === 'f' || e.key === 'F' || e.key === 'k' || e.key === 'K')) {
        e.preventDefault();
        focusSearchTrigger += 1;
      } else if (e.ctrlKey && (e.key === 'n' || e.key === 'N')) {
        if (inEditable) return;
        e.preventDefault();
        openNew();
      } else if (e.key === 'Escape') {
        if (view === 'editor') {
          e.preventDefault();
          view = selectedEntry ? 'detail' : null;
        } else if (view === 'detail') {
          e.preventDefault();
          view = null;
          selectedId = null;
        }
      }
    }
    window.addEventListener('keydown', handleKeydown);
    return () => window.removeEventListener('keydown', handleKeydown);
  });

  $effect(() => {
    let unlisten: (() => void) | null = null;
    listen(VAULT_AUTO_LOCKED, () => {
      entries = [];
      selectedId = null;
      view = null;
      status = 'Locked';
      // Close any open modals and clear sensitive inputs so decrypted data
      // isn't left visible on the locked screen.
      showSettings = false;
      showAuditLog = false;
      masterPassword = '';
      oldPw = ''; newPw = ''; newPw2 = '';
    }).then(fn => { unlisten = fn; });
    return () => { unlisten?.(); };
  });
</script>

{#if status === 'Loading'}
  <div class="center-screen"><p>加载中…</p></div>

{:else if status === 'Uninitialized'}
  <div class="center-screen">
    <div class="auth-card">
      <div class="auth-brand">
        <div class="auth-logo-ring"><Logo size={28} /></div>
        <h1 class="auth-title">Vaulto</h1>
        <p class="auth-subtitle">创建你的本地加密密码库</p>
      </div>
      <form onsubmit={e => { e.preventDefault(); createVault(); }}>
        <input type="password" bind:value={masterPassword} bind:this={pwInput}
          placeholder="设置主密码（至少 8 位）" disabled={creating} />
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
          placeholder="再次输入主密码" disabled={creating} />
        <button type="submit" disabled={creating}>
          {#if creating}<span class="spinner" aria-hidden="true"></span>创建中…{:else}创建密码库{/if}
        </button>
      </form>
      {#if error}<p class="error">{error}</p>{/if}
    </div>
  </div>

{:else if status === 'Locked'}
  <div class="center-screen">
    <div class="auth-card">
      <div class="auth-brand">
        <div class="auth-logo-ring"><Logo size={28} /></div>
        <h1 class="auth-title">Vaulto</h1>
        <p class="auth-subtitle">输入主密码以解锁</p>
      </div>
      <form onsubmit={e => { e.preventDefault(); unlock(); }}>
        <input type="password" bind:value={masterPassword} bind:this={pwInput}
          placeholder="主密码" disabled={cooldown > 0 || unlocking} />
        <button type="submit" disabled={cooldown > 0 || unlocking}>
          {#if unlocking}
            <span class="spinner" aria-hidden="true"></span>验证中…
          {:else if cooldown > 0}
            请等待 {cooldown} 秒…
          {:else}
            解锁
          {/if}
        </button>
      </form>
      {#if error}<p class="error">{error}</p>{/if}
      <p class="auth-footer">
        <button class="link-btn" onclick={openStorageSettings}>⚙ 存储目录设置</button>
      </p>
    </div>
  </div>

{:else}
  <div class="app-layout">
    <header class="topbar" data-tauri-drag-region>
      <span class="logo" data-tauri-drag-region><Logo size={18} /><span class="logo-name" data-tauri-drag-region>Vaulto</span></span>
      <div class="topbar-actions">
        <button class="btn-lock" onclick={openSettings}>设置</button>
        <button class="btn-lock" onclick={() => (showAuditLog = true)}>操作日志</button>
        <button class="btn-lock" onclick={lock}>锁定</button>
        <span class="win-controls">
          <button class="win-btn" title="最小化" onclick={() => getCurrentWindow().minimize()}>─</button>
          <button class="win-btn" title="最大化 / 还原" onclick={() => getCurrentWindow().toggleMaximize()}>□</button>
          <button class="win-btn win-close" title="关闭" onclick={() => getCurrentWindow().close()}>✕</button>
        </span>
      </div>
    </header>

    <div class="workspace">
      <EntryList
        {entries}
        {selectedId}
        onSelect={selectEntry}
        onAdd={openNew}
        bind:focusSearch={focusSearchTrigger}
      />

      <main class="right-panel">
        {#if actionError}
          <div class="action-error-banner">
            <span>{actionError}</span>
            <button class="banner-close" onclick={() => (actionError = '')}>✕</button>
          </div>
        {/if}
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
            <span class="empty-glyph" aria-hidden="true">🔐</span>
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
    <div class="modal-card settings-card" onclick={e => e.stopPropagation()}>
      <div class="settings-header">
        <h2>设置</h2>
        <button class="btn-icon-sm" onclick={() => (showSettings = false)} title="关闭">✕</button>
      </div>

      {#if !settingsLockedOnly}
      <!-- Section: Change password -->
      <section class="settings-section">
        <h3 class="section-title">修改主密码</h3>
        <form onsubmit={submitChangePassword}>
          <label class="settings-label">
            <span>当前密码</span>
            <input type="password" bind:value={oldPw} placeholder="当前主密码" disabled={pwSaving} />
          </label>
          <label class="settings-label">
            <span>新密码</span>
            <input type="password" bind:value={newPw} placeholder="新主密码（至少 8 位）" disabled={pwSaving} />
          </label>
          <label class="settings-label">
            <span>确认新密码</span>
            <input type="password" bind:value={newPw2} placeholder="再次输入新密码" disabled={pwSaving} />
          </label>
          {#if pwError}<p class="error">{pwError}</p>{/if}
          <div class="modal-actions">
            <button type="submit" class="btn-primary" disabled={pwSaving}>
              {#if pwSaving}<span class="spinner spinner-dark" aria-hidden="true"></span>加密重写中…{:else}保存{/if}
            </button>
          </div>
        </form>
      </section>
      {/if}

      <!-- Section: Vault directory — always shown -->
      <section class="settings-section">
        <h3 class="section-title">数据目录</h3>
        <p class="settings-desc">
          当前：<code class="dir-path">{vaultDir || '加载中…'}</code>
          {#if vaultDirCustom}<span class="badge-custom">自定义</span>{:else}<span class="badge-default">默认</span>{/if}
        </p>
        <p class="settings-hint">
          更改目录需先 <strong>锁定</strong> 密码库，原文件将复制到新目录，旧文件保留（建议手动删除）。
        </p>
        {#if status === 'Unlocked'}
          <p class="settings-warn">⚠ 当前密码库已解锁，请先锁定再迁移目录</p>
        {/if}
        <div class="dir-row">
          <input type="text" class="dir-input" bind:value={newVaultDir}
            placeholder="如：D:\MyVaults" disabled={dirSaving || status === 'Unlocked'} />
          <button class="btn-sm-primary" onclick={applyVaultDir} disabled={dirSaving || !newVaultDir.trim() || status === 'Unlocked'}>
            {dirSaving ? '迁移中…' : '应用'}
          </button>
          {#if vaultDirCustom}
            <button class="btn-sm-secondary" onclick={restoreDefaultDir} disabled={dirSaving || status === 'Unlocked'}>
              恢复默认
            </button>
          {/if}
        </div>
        {#if dirError}<p class="error">{dirError}</p>{/if}
      </section>

      {#if !settingsLockedOnly}
      <!-- Section: Tag management -->
      <section class="settings-section">
        <h3 class="section-title">标签管理</h3>
        {#if allTags.length === 0}
          <p class="settings-hint">暂无标签。</p>
        {:else}
          <div class="tag-chips">
            {#each allTags as t}
              <span class="tag-chip">{t}</span>
            {/each}
          </div>
        {/if}
        <div class="tag-row">
          <select class="tag-select" bind:value={tagRenameOld} disabled={tagSaving}>
            <option value="">选择要重命名的标签</option>
            {#each allTags as t}<option value={t}>{t}</option>{/each}
          </select>
          <span class="arrow">→</span>
          <input type="text" class="tag-input-sm" bind:value={tagRenameNew}
            placeholder="新标签名" disabled={tagSaving} />
          <button class="btn-sm-primary" onclick={applyTagRename}
            disabled={tagSaving || !tagRenameOld || !tagRenameNew.trim()}>
            重命名
          </button>
        </div>
        <div class="tag-row">
          <select class="tag-select" bind:value={tagDeleteName} disabled={tagSaving}>
            <option value="">选择要删除的标签</option>
            {#each allTags as t}<option value={t}>{t}</option>{/each}
          </select>
          <button class="btn-sm-danger" onclick={applyTagDelete}
            disabled={tagSaving || !tagDeleteName}>
            删除
          </button>
        </div>
        {#if tagError}<p class="error">{tagError}</p>{/if}
      </section>

      <!-- Section: Import / Export -->
      <section class="settings-section">
        <h3 class="section-title">导入 / 导出</h3>
        <p class="settings-hint">支持 Bitwarden CSV 和 1Password CSV 格式。导出为明文，请妥善保管。</p>

        <div class="ie-format-row">
          <span class="ie-label">格式</span>
          <select class="tag-select" bind:value={ieFormat} onchange={refreshExportPath} disabled={ieSaving}>
            <option value="bitwarden">Bitwarden CSV</option>
            <option value="onepassword">1Password CSV</option>
          </select>
        </div>

        <div class="ie-group">
          <p class="ie-group-title">导出</p>
          <div class="dir-row">
            <input type="text" class="dir-input" bind:value={exportPath}
              placeholder="导出文件完整路径，如 C:\Users\you\Desktop\export.csv"
              disabled={ieSaving} />
            <button class="btn-sm-primary" onclick={doExport}
              disabled={ieSaving || !exportPath.trim()}>
              {ieSaving && ieOp === 'export' ? '导出中…' : '导出'}
            </button>
          </div>
          {#if exportResult !== null}
            <p class="ie-ok">✓ 已导出 {exportResult} 条条目</p>
          {/if}
        </div>

        <div class="ie-group">
          <p class="ie-group-title">导入</p>
          <div class="dir-row">
            <input type="text" class="dir-input" bind:value={importPath}
              placeholder="CSV 文件完整路径"
              disabled={ieSaving} />
            <button class="btn-sm-secondary" onclick={doImport}
              disabled={ieSaving || !importPath.trim()}>
              {ieSaving && ieOp === 'import' ? '导入中…' : '导入'}
            </button>
          </div>
          {#if importResult !== null}
            <p class="ie-ok">✓ 已导入 {importResult.imported} 条
              {#if importResult.skipped > 0}，跳过 {importResult.skipped} 条{/if}
            </p>
            {#if importResult.errors.length > 0}
              <ul class="ie-errors">
                {#each importResult.errors as err}<li>{err}</li>{/each}
              </ul>
            {/if}
          {/if}
        </div>

        {#if ieError}<p class="error">{ieError}</p>{/if}
      </section>
      {/if}

      <div class="settings-footer">
        <button class="btn-secondary" onclick={() => (showSettings = false)}>关闭</button>
      </div>
    </div>
  </div>
{/if}

{#if showAuditLog}
  <AuditLogViewer onClose={() => (showAuditLog = false)} />
{/if}

<style>
  :global(*, *::before, *::after) { box-sizing: border-box; }
  /* Shared design tokens — mirror the literal values in component styles. */
  :global(:root) {
    --bg: #f8f9fa;
    --panel: #ffffff;
    --ink: #1e293b;
    --ink-soft: #64748b;
    --accent: #2563eb;
    --accent-ink: #1d4ed8;
    --line: #e2e8f0;
    --danger: #dc2626;
    --radius: 6px;
    --shadow: 0 2px 12px rgba(15, 23, 42, .08);
  }
  :global(body) {
    margin: 0;
    font-family: system-ui, -apple-system, sans-serif;
    background: var(--bg);
    color: var(--ink);
    line-height: 1.5;
    font-size: .9rem;
  }

  /* Auth screens — full-page dark background */
  .center-screen {
    display: flex; align-items: center; justify-content: center;
    min-height: 100vh;
    background: linear-gradient(135deg, #0f172a 0%, #1e293b 60%, #0f2444 100%);
  }

  .auth-card {
    background: rgba(255, 255, 255, .97);
    border: none;
    border-radius: 16px;
    padding: 2.75rem 2.25rem 2.25rem;
    width: 23rem;
    display: flex; flex-direction: column; gap: 1rem;
    box-shadow: 0 24px 60px rgba(0, 0, 0, .45), 0 0 0 1px rgba(255,255,255,.06);
  }

  /* Brand mark above the form */
  .auth-brand {
    display: flex; flex-direction: column; align-items: center; gap: .55rem;
    margin-bottom: .25rem;
  }
  .auth-logo-ring {
    width: 56px; height: 56px; border-radius: 16px;
    background: linear-gradient(135deg, #2563eb, #1e3a8a);
    display: flex; align-items: center; justify-content: center;
    box-shadow: 0 4px 16px rgba(37, 99, 235, .45);
    font-size: 1.75rem;
  }
  .auth-title {
    margin: 0; font-size: 1.45rem; font-weight: 700;
    color: #0f172a; letter-spacing: -.02em;
  }
  .auth-subtitle {
    margin: 0; color: #64748b; font-size: .88rem; text-align: center;
  }
  .auth-footer { margin: .2rem 0 0; text-align: center; }
  .link-btn {
    background: none; border: none; cursor: pointer;
    color: #64748b; font-size: .8rem; padding: .2rem .4rem; border-radius: 6px;
    transition: color .1s;
  }
  .link-btn:hover { color: #2563eb; }
  .link-btn:focus-visible { outline: 2px solid #93c5fd; outline-offset: 2px; }

  .auth-card form { display: flex; flex-direction: column; gap: .65rem; }
  .auth-card input {
    padding: .6rem .75rem; border: 1.5px solid #e2e8f0;
    border-radius: 8px; font-size: .95rem; outline: none;
    background: #f8fafc; color: #0f172a;
    transition: border-color .15s, box-shadow .15s, background .15s;
  }
  .auth-card input:focus {
    border-color: #2563eb; background: #fff;
    box-shadow: 0 0 0 3px rgba(37, 99, 235, .15);
  }
  .auth-card input:disabled { opacity: .55; cursor: not-allowed; }
  .auth-card button[type=submit] {
    margin-top: .25rem;
    padding: .65rem .95rem;
    background: linear-gradient(135deg, #2563eb, #1d4ed8);
    color: #fff; border: none; border-radius: 8px; cursor: pointer;
    font-size: .95rem; font-weight: 600; letter-spacing: .01em;
    box-shadow: 0 2px 10px rgba(37, 99, 235, .35);
    transition: opacity .15s, box-shadow .15s;
  }
  .auth-card button[type=submit]:hover { opacity: .93; box-shadow: 0 4px 16px rgba(37, 99, 235, .45); }
  .auth-card button[type=submit]:disabled { opacity: .55; cursor: not-allowed; box-shadow: none; }
  .auth-card button[type=submit]:focus-visible { outline: 2px solid #93c5fd; outline-offset: 2px; }
  .error { color: #dc2626; font-size: .82rem; margin: 0; }

  /* Inline banner for entry-level failures (replaces alert()) */
  .action-error-banner {
    position: absolute; top: .6rem; left: 50%; transform: translateX(-50%);
    background: #fee2e2; color: #991b1b;
    border: 1px solid #fca5a5; border-radius: 6px;
    padding: .35rem .5rem .35rem .8rem;
    display: flex; align-items: center; gap: .5rem;
    font-size: .82rem; z-index: 50; max-width: 80%;
  }
  .banner-close {
    background: none; border: none; cursor: pointer;
    color: #991b1b; font-size: .8rem; padding: 0 .2rem;
  }

  /* Loading spinner shared by busy buttons */
  .spinner {
    display: inline-block; width: .8rem; height: .8rem;
    border: 2px solid rgba(255,255,255,.45); border-top-color: #fff;
    border-radius: 50%;
    animation: spin .7s linear infinite;
    vertical-align: -2px; margin-right: .3rem;
  }
  .spinner-dark {
    border-color: rgba(255,255,255,.4); border-top-color: #fff;
  }
  @keyframes spin { to { transform: rotate(360deg); } }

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
    border-bottom: 1px solid rgba(255, 255, 255, .12);
    flex-shrink: 0;
  }
  .logo {
    display: flex; align-items: center; gap: .4rem;
    font-weight: 600; font-size: .9rem; letter-spacing: .02em;
    color: #f1f5f9;
  }
  .logo-name { line-height: 1; }
  .btn-lock {
    background: rgba(255,255,255,.1); color: #f1f5f9; border: none;
    padding: .3rem .75rem; border-radius: var(--radius); cursor: pointer; font-size: .95rem;
    transition: background .1s;
  }
  .btn-lock:hover { background: rgba(255,255,255,.18); }
  .btn-lock:focus-visible { outline: 2px solid #93c5fd; outline-offset: 1px; }
  .topbar-actions { display: flex; gap: .5rem; align-items: center; }
  .win-controls {
    display: flex; align-items: center; gap: 0;
    margin-left: .5rem;
    border-left: 1px solid rgba(255,255,255,.12);
    padding-left: .5rem;
  }
  .win-btn {
    background: none; border: none; cursor: pointer;
    color: #94a3b8; font-size: .78rem;
    width: 28px; height: 28px; border-radius: 4px;
    display: flex; align-items: center; justify-content: center;
    transition: background .1s, color .1s;
    -webkit-app-region: no-drag;
  }
  .win-btn:hover { background: rgba(255,255,255,.12); color: #f1f5f9; }
  .win-close:hover { background: #dc2626; color: #fff; }

  /* Settings modal */
  .modal-overlay {
    position: fixed; inset: 0;
    background: rgba(15, 23, 42, .45);
    backdrop-filter: blur(2px);
    display: flex; align-items: center; justify-content: center;
    z-index: 100;
  }
  .modal-card {
    background: var(--panel); border-radius: 10px;
    padding: 1.75rem 1.9rem; width: 22rem;
    display: flex; flex-direction: column; gap: .9rem;
    box-shadow: 0 8px 30px rgba(0,0,0,.2);
  }
  .modal-card h2 { margin: 0; font-size: 1.1rem; color: #1e293b; }

  /* Settings modal — multi-section layout */
  .settings-card {
    width: 36rem; max-width: 94vw; max-height: 86vh; overflow-y: auto; gap: 1rem;
    scrollbar-width: thin; scrollbar-color: #cbd5e1 transparent;
  }
  .settings-card::-webkit-scrollbar { width: 7px; }
  .settings-card::-webkit-scrollbar-thumb { background: #cbd5e1; border-radius: 4px; }
  .settings-header {
    display: flex; align-items: center; justify-content: space-between; flex-shrink: 0;
    padding-bottom: .6rem; border-bottom: 1px solid #e2e8f0; margin-bottom: .1rem;
  }
  .btn-icon-sm {
    background: none; border: none; cursor: pointer;
    color: #94a3b8; font-size: 1rem; padding: .2rem .4rem; border-radius: 6px;
  }
  .btn-icon-sm:hover { background: #f1f5f9; color: #374151; }
  .settings-section {
    background: #f8fafc; border: none; border-radius: 10px;
    padding: 1rem 1.15rem;
    display: flex; flex-direction: column; gap: .7rem;
  }
  .section-title {
    margin: 0; font-size: .8rem; color: #334155; font-weight: 700;
    display: flex; align-items: center; gap: .4rem;
  }
  .section-title::before {
    content: ''; width: 3px; height: 13px; border-radius: 2px;
    background: var(--accent); flex-shrink: 0;
  }
  .settings-label { display: flex; flex-direction: column; gap: .25rem; font-size: .82rem; }
  .settings-label > span { color: #374151; font-weight: 600; }
  .settings-desc { margin: 0; font-size: .8rem; color: #475569; line-height: 1.5; }
  .dir-path {
    font-family: ui-monospace, monospace; font-size: .74rem;
    background: #e2e8f0; padding: .12rem .4rem; border-radius: 4px;
    word-break: break-all;
  }
  .badge-custom, .badge-default {
    font-size: .7rem; padding: .05rem .4rem; border-radius: 999px;
    margin-left: .3rem; white-space: nowrap;
  }
  .badge-custom { background: #fef3c7; color: #92400e; }
  .badge-default { background: #e2e8f0; color: #64748b; }
  .settings-hint { margin: 0; font-size: .75rem; color: #94a3b8; line-height: 1.5; }
  .settings-warn {
    margin: 0; font-size: .78rem; color: #92400e;
    background: #fef9c3; border: 1px solid #fde68a;
    border-radius: 6px; padding: .35rem .6rem;
  }
  /* Rows that pack inputs + buttons — wrap so buttons don't overflow */
  .dir-row, .tag-row, .ie-format-row {
    display: flex; gap: .45rem; align-items: center; flex-wrap: wrap;
  }
  .dir-input {
    flex: 1 1 12rem; min-width: 0; padding: .38rem .55rem;
    border: 1px solid #cbd5e1; border-radius: 6px;
    font-size: .82rem; outline: none; background: #fff;
    transition: border-color .1s;
  }
  .dir-input:focus { border-color: #2563eb; box-shadow: 0 0 0 2px rgba(37,99,235,.12); }
  .btn-sm-primary {
    flex-shrink: 0; padding: .38rem .85rem; background: #2563eb; color: #fff; border: none;
    border-radius: 6px; cursor: pointer; font-size: .8rem; white-space: nowrap;
    transition: background .1s;
  }
  .btn-sm-primary:hover:not(:disabled) { background: #1d4ed8; }
  .btn-sm-primary:disabled { opacity: .45; cursor: not-allowed; }
  .btn-sm-secondary {
    flex-shrink: 0; padding: .38rem .85rem; background: #fff; color: #374151;
    border: 1px solid #cbd5e1; border-radius: 6px; cursor: pointer;
    font-size: .8rem; white-space: nowrap; transition: background .1s;
  }
  .btn-sm-secondary:hover:not(:disabled) { background: #f1f5f9; }
  .btn-sm-secondary:disabled { opacity: .45; cursor: not-allowed; }
  .btn-sm-danger {
    flex-shrink: 0; padding: .38rem .85rem; background: #fff; color: #dc2626;
    border: 1px solid #fca5a5; border-radius: 6px; cursor: pointer;
    font-size: .8rem; white-space: nowrap; transition: background .1s;
  }
  .btn-sm-danger:hover:not(:disabled) { background: #fee2e2; }
  .btn-sm-danger:disabled { opacity: .45; cursor: not-allowed; }
  .tag-chips { display: flex; flex-wrap: wrap; gap: .3rem; }
  .tag-chip {
    background: #e0e7ff; color: #3730a3; padding: .12rem .5rem; border-radius: 999px;
    font-size: .75rem; font-weight: 500;
  }
  .tag-select {
    flex: 1 1 8rem; min-width: 0; padding: .35rem .45rem;
    border: 1px solid #cbd5e1; border-radius: 6px;
    font-size: .8rem; background: #fff; outline: none; cursor: pointer;
  }
  .tag-select:focus { border-color: #2563eb; }
  .arrow { color: #94a3b8; font-size: .85rem; flex-shrink: 0; }
  .tag-input-sm {
    flex: 1 1 7rem; min-width: 0; padding: .35rem .5rem;
    border: 1px solid #cbd5e1; border-radius: 6px;
    font-size: .8rem; outline: none; background: #fff;
  }
  .tag-input-sm:focus { border-color: #2563eb; }
  .settings-footer { display: flex; justify-content: flex-end; padding-top: .2rem; }
  .ie-format-row { align-items: center; gap: .6rem; }
  .ie-label { font-size: .82rem; font-weight: 600; color: #374151; white-space: nowrap; }
  .ie-group { display: flex; flex-direction: column; gap: .45rem; }
  .ie-group-title {
    margin: 0; font-size: .78rem; font-weight: 600; color: #64748b;
    padding-bottom: .2rem; border-bottom: 1px solid #e2e8f0;
  }
  .ie-ok { margin: 0; font-size: .8rem; color: #16a34a; }
  .ie-errors {
    margin: .2rem 0 0 0; padding-left: 1.2rem; list-style: disc;
    font-size: .75rem; color: #b45309; max-height: 6rem; overflow-y: auto;
  }
  .modal-card form { display: flex; flex-direction: column; gap: .8rem; }
  .modal-card label { display: flex; flex-direction: column; gap: .25rem; font-size: .85rem; }
  .modal-card label > span { color: #374151; font-weight: 600; }
  .modal-card input {
    padding: .42rem .6rem; border: 1px solid #cbd5e1;
    border-radius: var(--radius); font-size: .9rem; outline: none;
    background: var(--panel); color: var(--ink);
    transition: border-color .1s, box-shadow .1s;
  }
  .modal-card input:focus {
    border-color: var(--accent);
    box-shadow: 0 0 0 2px rgba(37, 99, 235, .18);
  }
  .modal-actions { display: flex; gap: .6rem; }
  .btn-primary {
    background: var(--accent); color: #fff; border: none;
    padding: .42rem .95rem; border-radius: var(--radius); cursor: pointer; font-size: .9rem;
    transition: background .1s;
  }
  .btn-primary:hover { background: var(--accent-ink); }
  .btn-primary:disabled { background: #93c5fd; cursor: not-allowed; opacity: .6; }
  .btn-primary:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
  .btn-secondary {
    background: var(--panel); border: 1px solid #cbd5e1; color: #374151;
    padding: .42rem .95rem; border-radius: var(--radius); cursor: pointer; font-size: .9rem;
    transition: background .1s;
  }
  .btn-secondary:hover { background: #f1f5f9; }
  .btn-secondary:disabled { cursor: not-allowed; opacity: .6; }
  .btn-secondary:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
  .workspace {
    display: flex; flex: 1; overflow: hidden;
  }
  .right-panel {
    flex: 1; display: flex; overflow: hidden;
    background: var(--panel);
  }
  .empty-state {
    flex: 1; display: flex; flex-direction: column;
    align-items: center; justify-content: center; gap: .5rem;
    color: #9ca3af; font-size: .9rem;
  }
  .empty-glyph { font-size: 2.4rem; opacity: .35; line-height: 1; }
</style>
