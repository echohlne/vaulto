<script lang="ts">
  import { listen } from '@tauri-apps/api/event';
  import { getCurrentWindow } from '@tauri-apps/api/window';
  import { api, type EntryMeta, type ImportResult, errMsg, errCode } from './lib/api';
  import { checkPasswordStrength } from './lib/strength';
  import { VAULT_AUTO_LOCKED, VAULT_LOCKED } from './lib/events';
  import EntryList from './lib/EntryList.svelte';
  import EntryDetail from './lib/EntryDetail.svelte';
  import EntryEditor from './lib/EntryEditor.svelte';
  import AuditLogViewer from './lib/AuditLogViewer.svelte';
  import Logo from './lib/Logo.svelte';
  import Icon from './lib/Icon.svelte';
  import Confirm from './lib/Confirm.svelte';

  type VaultStatus = 'Loading' | 'Uninitialized' | 'Locked' | 'Unlocked';
  type View = 'detail' | 'editor';

  let status = $state<VaultStatus>('Loading');
  let statusError = $state(false);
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

  // ---- Import / Export -------------------------------------------------------
  let ieFormat = $state('bitwarden');
  let exportPath = $state('');
  let importPath = $state('');
  let nativeExportPath = $state('');
  let nativeImportPath = $state('');
  let ieSaving = $state(false);
  let ieOp = $state<'export' | 'import' | 'native-export' | 'native-import' | ''>('');
  let exportResult = $state<number | null>(null);
  let importResult = $state<ImportResult | null>(null);
  let nativeSaved = $state('');
  let ieError = $state('');

  async function refreshExportPath() {
    const isAutoFill = !exportPath ||
      /vaulto_(bitwarden|1password)_\d+\.csv$/.test(exportPath);
    if (!isAutoFill) return;
    try {
      exportPath = await api.defaultExportPath(ieFormat);
    } catch { /* non-fatal */ }
  }

  async function refreshNativeExportPath() {
    const isAutoFill = !nativeExportPath || /vaulto-backup_\d+\.vaulto$/.test(nativeExportPath);
    if (!isAutoFill) return;
    try {
      nativeExportPath = await api.defaultNativeExportPath();
    } catch { /* non-fatal */ }
  }

  // ---- Shared IO-operation runner -------------------------------------------
  interface IeOpConfig {
    op: 'export' | 'import' | 'native-export' | 'native-import';
    confirmMsg: string;
    allowOverwriteRetry?: boolean;
    doneMsg?: string;
    run: (overwrite: boolean) => Promise<void>;
    onSuccess: () => void;
  }

  let ieConfirmCfg = $state<IeOpConfig | null>(null);
  let ieOverwriteConfirm = $state(false);
  let ieOverwriteRun = $state<((overwrite: boolean) => Promise<void>) | null>(null);
  let ieOverwriteDoneMsg = $state('');
  let ieOverwriteOnSuccess = $state<(() => void) | null>(null);

  async function runIeOpAfterConfirm(cfg: IeOpConfig) {
    ieError = ''; nativeSaved = ''; exportResult = null; importResult = null;
    ieSaving = true; ieOp = cfg.op;
    try {
      await cfg.run(false);
      if (cfg.doneMsg) nativeSaved = cfg.doneMsg;
      cfg.onSuccess();
    } catch (e) {
      if (cfg.allowOverwriteRetry && errCode(e) === 'file_exists') {
        ieOverwriteRun = cfg.run;
        ieOverwriteDoneMsg = cfg.doneMsg ?? '';
        ieOverwriteOnSuccess = cfg.onSuccess;
        ieOverwriteConfirm = true;
      } else {
        ieError = errMsg(e);
      }
    } finally {
      ieSaving = false; ieOp = '';
    }
  }

  function runIeOp(cfg: IeOpConfig) {
    ieConfirmCfg = cfg;
  }

  async function doExport() {
    if (!exportPath.trim()) { ieError = '请填写导出文件路径'; return; }
    await runIeOp({
      op: 'export',
      confirmMsg: '导出的 CSV 包含明文密码，使用后请立即删除。确认导出？',
      allowOverwriteRetry: true,
      run: overwrite => api.exportVault(ieFormat, exportPath.trim(), overwrite)
        .then(n => { exportResult = n; }),
      onSuccess: () => {},
    });
  }

  async function doImport() {
    if (!importPath.trim()) { ieError = '请填写导入文件路径'; return; }
    await runIeOp({
      op: 'import',
      confirmMsg: '导入的条目将追加到当前密码库，不会删除已有数据。确认导入？',
      run: () => api.importVault(ieFormat, importPath.trim())
        .then(r => { importResult = r; }),
      onSuccess: () => { loadEntries(); },
    });
  }

  async function doNativeExport() {
    if (!nativeExportPath.trim()) { ieError = '请填写备份文件路径'; return; }
    await runIeOp({
      op: 'native-export',
      confirmMsg: '将导出一份加密的 Vaulto 备份文件（需用当前主密码恢复）。确认导出？',
      allowOverwriteRetry: true,
      doneMsg: '备份已导出',
      run: overwrite => api.exportVaultNative(nativeExportPath.trim(), overwrite),
      onSuccess: () => {},
    });
  }

  async function doNativeImport() {
    if (!nativeImportPath.trim()) { ieError = '请填写备份文件路径'; return; }
    await runIeOp({
      op: 'native-import',
      confirmMsg: '导入备份将替换当前密码库文件，替换将在重启 Vaulto 后生效。确认导入？',
      doneMsg: '备份已导入，重启 Vaulto 后生效',
      run: () => api.importVaultNative(nativeImportPath.trim()),
      onSuccess: () => {},
    });
  }

  // ---- Scheduled backup ------------------------------------------------------
  let backupSecs = $state(0);
  let backupSaving = $state(false);
  let backupError = $state('');
  let backupSaved = $state(false);
  let backupNowResult = $state('');

  const BACKUP_OPTIONS = [
    { value: 0, label: '关闭' },
    { value: 86400, label: '每天' },
    { value: 259200, label: '每 3 天' },
    { value: 604800, label: '每周' },
    { value: 2592000, label: '每 30 天' },
  ];

  // ---- Settings save-with-feedback helper ------------------------------------
  // One shared runner for every settings section that persists a value and
  // flashes a 2-second "已保存" indicator (backup interval, auto-lock, …).
  const savedFeedbackTimers: Partial<Record<'backup' | 'autoLock', ReturnType<typeof setTimeout>>> = {};

  async function saveSetting(
    key: 'backup' | 'autoLock',
    run: () => Promise<void>,
    setSaving: (v: boolean) => void,
    setError: (v: string) => void,
    setSaved: (v: boolean) => void,
  ) {
    setError('');
    setSaved(false);
    setSaving(true);
    try {
      await run();
      setSaved(true);
      if (savedFeedbackTimers[key]) clearTimeout(savedFeedbackTimers[key]);
      savedFeedbackTimers[key] = setTimeout(() => setSaved(false), 2000);
    } catch (e) {
      setError(errMsg(e));
    } finally {
      setSaving(false);
    }
  }

  async function loadBackupSettings() {
    try {
      backupSecs = await api.getBackupInterval();
    } catch { /* non-fatal */ }
  }

  async function saveBackupInterval() {
    await saveSetting(
      'backup',
      () => api.setBackupInterval(backupSecs),
      v => { backupSaving = v; },
      v => { backupError = v; },
      v => { backupSaved = v; },
    );
  }

  async function backupNow() {
    backupError = ''; backupNowResult = '';
    backupSaving = true;
    try {
      const name = await api.runBackupNow();
      backupNowResult = name ? `已创建备份：${name}` : '当前无密码库或无变更，未创建备份';
    } catch (e) {
      backupError = errMsg(e);
    } finally {
      backupSaving = false;
    }
  }

  let selectedEntry = $derived(entries.find(e => e.id === selectedId) ?? null);

  async function refreshStatus() {
    try {
      status = await api.vaultStatus();
      statusError = false;
    } catch {
      // Backend not ready or invoke failed: surface a recoverable error state
      // instead of hanging on 加载中 forever (Y23).
      statusError = true;
    }
  }

  async function loadEntries() {
    try {
      entries = await api.listEntries();
    } catch (e) {
      // Y26: a stale list is worse than a visible error — surface it.
      if (status === 'Unlocked') actionError = `刷新条目列表失败：${errMsg(e)}`;
      else entries = [];
    }
  }

  let deleting = $state(false);
  let actionError = $state('');

  /** Returns an error message if pw fails strength requirements, null if ok. */
  function masterPasswordError(pw: string): string | null {
    const r = checkPasswordStrength(pw);
    return r.ok ? null : r.hint;
  }

  async function createVault() {
    error = '';
    if (creating) return;
    const pwErr = masterPasswordError(masterPassword);
    if (pwErr) { error = pwErr; return; }
    if (masterPassword !== confirmPassword) {
      error = '两次输入的密码不一致';
      return;
    }
    creating = true;
    try {
      await api.createVault(masterPassword);
      masterPassword = '';
      confirmPassword = '';
      // Y23: refresh failures must not misreport the successful create.
      try {
        await refreshStatus();
        await loadEntries();
      } catch { /* status stays; non-fatal */ }
    } catch (e) {
      error = errMsg(e);
    } finally {
      creating = false;
    }
  }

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
      // Y23: refresh failures must not misreport the successful unlock.
      try {
        await refreshStatus();
        await loadEntries();
      } catch { /* status stays; non-fatal */ }
    } catch (e) {
      error = errMsg(e);
      startCooldownPoll();
    } finally {
      unlocking = false;
    }
  }

  /** Manual window drag: mousedown anywhere on the topbar that is not on an
   *  interactive control starts a native drag. Avoids relying on Tauri's
   *  injected data-tauri-drag-region script, which the app CSP blocks. */
  function handleTopbarDown(e: MouseEvent) {
    const target = e.target as HTMLElement;
    if (target.closest('button')) return;
    if (e.button !== 0) return;
    getCurrentWindow().startDragging().catch(() => {});
  }

  function handleAuthScreenDown(e: MouseEvent) {
    const target = e.target as HTMLElement;
    if (target.closest('button, input, a, select, textarea')) return;
    if (e.button !== 0) return;
    getCurrentWindow().startDragging().catch(() => {});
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
    if (editingEntry) {
      view = 'detail';
    } else {
      selectedId = newEntryId ?? entries[entries.length - 1]?.id ?? null;
      view = selectedId ? 'detail' : null;
    }
  }

  async function deleteEntry() {
    if (!selectedEntry || deleting) return;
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

  let settingsModalEl = $state<HTMLDivElement | null>(null);
  // Standalone bak-recovery dialog shown from the locked screen.
  let showBakRestore = $state(false);

  /** Minimal focus trap for the settings modal (X15): Tab cycles within the
   *  dialog; focus starts inside it when opened. Escape is handled by the
   *  global keydown effect. */
  function trapSettingsFocus(e: KeyboardEvent) {
    if (e.key !== 'Tab' || !settingsModalEl) return;
    const focusables = settingsModalEl.querySelectorAll<HTMLElement>(
      'button, input, select, textarea, a[href], [tabindex]:not([tabindex="-1"])'
    );
    if (focusables.length === 0) return;
    const first = focusables[0];
    const last = focusables[focusables.length - 1];
    if (e.shiftKey) {
      if (document.activeElement === first) {
        e.preventDefault();
        last.focus();
      }
    } else if (document.activeElement === last) {
      e.preventDefault();
      first.focus();
    }
  }

  // ---- .bak recovery (X14) -----------------------------------------------
  let bakExists = $state(false);
  let bakRestoring = $state(false);
  let bakRestoreError = $state('');
  let bakConfirmOpen = $state(false);
  let bakPassword = $state('');

  async function checkBakExists() {
    try { bakExists = await api.bakExists(); } catch { bakExists = false; }
  }

  async function openBakRestore() {
    bakRestoreError = '';
    bakConfirmOpen = false;
    bakPassword = '';
    await checkBakExists();
    showBakRestore = true;
  }

  async function doRestoreFromBak() {
    bakRestoreError = '';
    if (!bakPassword) { bakRestoreError = '请输入主密码以验证身份'; return; }
    bakRestoring = true;
    try {
      await api.restoreFromBak(bakPassword);
      bakExists = false;
      bakPassword = '';
      showBakRestore = false;
    } catch (e) {
      bakRestoreError = errMsg(e);
    } finally {
      bakRestoring = false;
    }
  }

  // ---- Auto-lock config ---------------------------------------------------
  // idle: seconds before locking on inactivity; default is an explicit 300.
  // unfocus: seconds before locking on window blur (0 = disabled).
  let autoLockIdle = $state(300);
  let autoLockUnfocus = $state(120);
  let autoLockSaving = $state(false);
  let autoLockError = $state('');
  let autoLockSaved = $state(false);

  async function loadAutoLockOptions() {
    try {
      const opts = await api.getAutoLockOptions();
      autoLockIdle = opts.idle_lock_secs;
      autoLockUnfocus = opts.unfocus_lock_secs;
    } catch { /* non-fatal */ }
  }

  async function saveAutoLockOptions() {
    await saveSetting(
      'autoLock',
      () => api.setAutoLockOptions(autoLockIdle, autoLockUnfocus),
      v => { autoLockSaving = v; },
      v => { autoLockError = v; },
      v => { autoLockSaved = v; },
    );
  }

  function initSettingsCommon() {
    dirError = '';
    ieError = ''; exportResult = null; importResult = null;
    nativeSaved = ''; backupNowResult = '';
    autoLockError = ''; autoLockSaved = false;
    loadVaultDir();
    loadAutoLockOptions();
    loadBackupSettings();
  }

  function openSettings() {
    oldPw = ''; newPw = ''; newPw2 = ''; pwError = '';
    initSettingsCommon();
    refreshExportPath();
    refreshNativeExportPath();
    showSettings = true;
  }

  async function submitChangePassword(e: SubmitEvent) {
    e.preventDefault();
    pwError = '';
    if (!oldPw.trim()) { pwError = '请输入当前密码'; return; }
    if (!newPw) { pwError = '新密码不能为空'; return; }
    const pwErr = masterPasswordError(newPw);
    if (pwErr) { pwError = pwErr; return; }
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
      }).catch(() => { /* cooldown unknown — treat as none */ });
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

  // Keyboard shortcuts. ESC closes modals in every app state; the rest are
  // active only while the vault is unlocked.
  $effect(() => {
    function handleKeydown(e: KeyboardEvent) {
      if (e.key === 'Escape') {
        if (showBakRestore) {
          e.preventDefault();
          showBakRestore = false;
          return;
        }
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

  function handleLock() {
    entries = [];
    selectedId = null;
    view = null;
    status = 'Locked';
    showSettings = false;
    showAuditLog = false;
    showBakRestore = false;
    masterPassword = '';
    oldPw = ''; newPw = ''; newPw2 = '';
  }

  $effect(() => {
    let unlisten: (() => void) | null = null;
    listen(VAULT_AUTO_LOCKED, handleLock)
      .then(fn => { unlisten = fn; });
    return () => { unlisten?.(); };
  });

  $effect(() => {
    let unlisten: (() => void) | null = null;
    listen(VAULT_LOCKED, handleLock)
      .then(fn => { unlisten = fn; });
    return () => { unlisten?.(); };
  });
</script>

{#if status === 'Loading'}
  <div class="center-screen">
    {#if statusError}
      <div class="auth-card">
        <p class="error" style="text-align:center">无法连接到后端，请检查应用状态。</p>
        <button class="auth-card-retry" onclick={() => { statusError = false; refreshStatus(); }}>重试</button>
      </div>
    {:else}
      <p class="loading-text">加载中…</p>
    {/if}
  </div>

{:else if status === 'Uninitialized'}
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="center-screen" onmousedown={handleAuthScreenDown}>
    <div class="auth-win-controls win-controls">
      <button class="win-btn" title="最小化" onclick={() => getCurrentWindow().minimize().catch(() => {})}>
        <svg width="10" height="10" viewBox="0 0 10 10" fill="none" aria-hidden="true"><line x1="1" y1="5" x2="9" y2="5" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/></svg>
      </button>
      <button class="win-btn" title="最大化 / 还原" onclick={() => getCurrentWindow().toggleMaximize().catch(() => {})}>
        <svg width="10" height="10" viewBox="0 0 10 10" fill="none" aria-hidden="true"><rect x="1" y="1" width="8" height="8" rx="1.5" stroke="currentColor" stroke-width="1.5"/></svg>
      </button>
      <button class="win-btn win-close" title="关闭（隐藏到托盘）" onclick={() => getCurrentWindow().close().catch(() => {})}>
        <svg width="10" height="10" viewBox="0 0 10 10" fill="none" aria-hidden="true"><path d="M2 2L8 8M8 2L2 8" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/></svg>
      </button>
    </div>
    <div class="auth-card">
      <div class="auth-brand">
        <div class="auth-logo-ring"><Logo size={28} /></div>
        <h1 class="auth-title">Vaulto</h1>
        <p class="auth-subtitle">创建你的本地加密密码库</p>
      </div>
      <form onsubmit={e => { e.preventDefault(); createVault(); }}>
        <input type="password" bind:value={masterPassword} bind:this={pwInput}
          placeholder="设置主密码（至少 12 位）" disabled={creating} />
        {#if createStrength}
          <div class="strength-bar">
            <span class="strength-label" style:color={createStrength.color}>{createStrength.label}</span>
            <div class="strength-track">
              <div class="strength-fill" style:background={createStrength.color}
                style:width={createStrength.width}></div>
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
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="center-screen" onmousedown={handleAuthScreenDown}>
    <div class="auth-win-controls win-controls">
      <button class="win-btn" title="最小化" onclick={() => getCurrentWindow().minimize().catch(() => {})}>
        <svg width="10" height="10" viewBox="0 0 10 10" fill="none" aria-hidden="true"><line x1="1" y1="5" x2="9" y2="5" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/></svg>
      </button>
      <button class="win-btn" title="最大化 / 还原" onclick={() => getCurrentWindow().toggleMaximize().catch(() => {})}>
        <svg width="10" height="10" viewBox="0 0 10 10" fill="none" aria-hidden="true"><rect x="1" y="1" width="8" height="8" rx="1.5" stroke="currentColor" stroke-width="1.5"/></svg>
      </button>
      <button class="win-btn win-close" title="关闭（隐藏到托盘）" onclick={() => getCurrentWindow().close().catch(() => {})}>
        <svg width="10" height="10" viewBox="0 0 10 10" fill="none" aria-hidden="true"><path d="M2 2L8 8M8 2L2 8" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/></svg>
      </button>
    </div>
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
      <button type="button" class="auth-card-link" onclick={openBakRestore}>恢复备份</button>
    </div>
  </div>

{:else}
  <div class="app-layout">
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <header class="topbar" onmousedown={handleTopbarDown}>
      <span class="logo">
        <Logo size={18} />
        <span class="logo-name">Vaulto</span>
      </span>
      <div class="topbar-spacer"></div>
      <div class="topbar-actions">
        <button class="topbar-btn" onclick={openSettings}>设置</button>
        <button class="topbar-btn" onclick={() => (showAuditLog = true)}>操作日志</button>
        <button class="topbar-btn topbar-btn-lock" onclick={lock}>锁定</button>
        <span class="win-controls">
          <button class="win-btn" title="最小化" onclick={() => getCurrentWindow().minimize().catch(() => {})}>
            <svg width="10" height="10" viewBox="0 0 10 10" fill="none" aria-hidden="true"><line x1="1" y1="5" x2="9" y2="5" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/></svg>
          </button>
          <button class="win-btn" title="最大化 / 还原" onclick={() => getCurrentWindow().toggleMaximize().catch(() => {})}>
            <svg width="10" height="10" viewBox="0 0 10 10" fill="none" aria-hidden="true"><rect x="1" y="1" width="8" height="8" rx="1.5" stroke="currentColor" stroke-width="1.5"/></svg>
          </button>
          <button class="win-btn win-close" title="关闭" onclick={() => getCurrentWindow().close().catch(() => {})}>
            <svg width="10" height="10" viewBox="0 0 10 10" fill="none" aria-hidden="true"><path d="M2 2L8 8M8 2L2 8" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/></svg>
          </button>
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
            <button class="banner-close" onclick={() => (actionError = '')}><Icon name="close" size={12} /></button>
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
            <div class="empty-glyph"><Logo size={40} /></div>
            <p>从左侧选择条目，或点击「新增条目」</p>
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
    role="dialog" aria-modal="true" tabindex="-1"
    bind:this={settingsModalEl}
    onkeydown={trapSettingsFocus}>
    <div class="modal-card settings-card" onclick={e => e.stopPropagation()}>
      <div class="settings-header">
        <h2>设置</h2>
        <button class="btn-icon-sm" onclick={() => (showSettings = false)} title="关闭">
          <Icon name="close" size={14} />
        </button>
      </div>

      <div class="settings-body">
        <section class="settings-section">
          <h3 class="section-title">修改主密码</h3>
          <form onsubmit={submitChangePassword}>
            <label class="field">
              <span>当前密码</span>
              <input type="password" bind:value={oldPw} placeholder="当前主密码" disabled={pwSaving} />
            </label>
            <label class="field">
              <span>新密码</span>
              <input type="password" bind:value={newPw} placeholder="新主密码（至少 12 位）" disabled={pwSaving} />
            </label>
            <label class="field">
              <span>确认新密码</span>
              <input type="password" bind:value={newPw2} placeholder="再次输入新密码" disabled={pwSaving} />
            </label>
            {#if pwError}<p class="error">{pwError}</p>{/if}
            <div class="section-actions">
              <button type="submit" class="btn-primary" disabled={pwSaving}>
                {#if pwSaving}<span class="spinner spinner-dark" aria-hidden="true"></span>加密重写中…{:else}保存{/if}
              </button>
            </div>
          </form>
        </section>

        <section class="settings-section">
          <h3 class="section-title">数据目录</h3>
          <p class="settings-desc">
            当前：<code class="dir-path">{vaultDir || '加载中…'}</code>
            {#if vaultDirCustom}<span class="badge-custom">自定义</span>{:else}<span class="badge-default">默认</span>{/if}
          </p>
          <div class="row">
            <input type="text" class="input" bind:value={newVaultDir}
              placeholder="如：D:\MyVaults" disabled={dirSaving} />
            <button class="btn-sm-primary" onclick={applyVaultDir}
              disabled={dirSaving || !newVaultDir.trim()}>
              {dirSaving ? '迁移中…' : '应用'}
            </button>
            {#if vaultDirCustom}
              <button class="btn-sm-secondary" onclick={restoreDefaultDir} disabled={dirSaving}>
                恢复默认
              </button>
            {/if}
          </div>
          <p class="settings-hint">迁移后自动锁定，需重新解锁；原文件将复制到新目录，旧文件保留（建议手动删除）。</p>
          {#if dirError}<p class="error">{dirError}</p>{/if}
        </section>

        <section class="settings-section">
          <h3 class="section-title">导入 / 导出</h3>
          <p class="settings-hint">支持 Bitwarden CSV 和 1Password CSV 格式。导出为明文，请妥善保管。</p>

          <div class="row">
            <span class="row-label">格式</span>
            <select class="input select" bind:value={ieFormat} onchange={refreshExportPath} disabled={ieSaving}>
              <option value="bitwarden">Bitwarden CSV</option>
              <option value="onepassword">1Password CSV</option>
            </select>
          </div>

          <div class="ie-group">
            <p class="ie-group-title">导出</p>
            <div class="row">
              <input type="text" class="input" bind:value={exportPath}
                placeholder="导出文件完整路径，如 C:\Users\you\Desktop\export.csv"
                disabled={ieSaving} />
              <button class="btn-sm-primary" onclick={doExport}
                disabled={ieSaving || !exportPath.trim()}>
                {ieSaving && ieOp === 'export' ? '导出中…' : '导出'}
              </button>
            </div>
            {#if exportResult !== null}
              <p class="ie-ok">已导出 {exportResult} 条条目</p>
            {/if}
          </div>

          <div class="ie-group">
            <p class="ie-group-title">导入</p>
            <div class="row">
              <input type="text" class="input" bind:value={importPath}
                placeholder="CSV 文件完整路径"
                disabled={ieSaving} />
              <button class="btn-sm-secondary" onclick={doImport}
                disabled={ieSaving || !importPath.trim()}>
                {ieSaving && ieOp === 'import' ? '导入中…' : '导入'}
              </button>
            </div>
            {#if importResult !== null}
              <p class="ie-ok">已导入 {importResult.imported} 条
                {#if importResult.skipped > 0}，跳过 {importResult.skipped} 条{/if}
              </p>
              {#if importResult.errors.length > 0}
                <ul class="ie-errors">
                  {#each importResult.errors as err}<li>{err}</li>{/each}
                </ul>
              {/if}
            {/if}
          </div>

          <div class="ie-group">
            <p class="ie-group-title">加密备份（Vaulto 原生格式）</p>
            <p class="settings-hint">导出为加密文件，仅可用当前主密码恢复，不会泄露明文。</p>
            <div class="row">
              <input type="text" class="input" bind:value={nativeExportPath}
                placeholder="备份文件完整路径，如 C:\Users\you\Desktop\vaulto_backup.vaulto"
                disabled={ieSaving} />
              <button class="btn-sm-primary" onclick={doNativeExport}
                disabled={ieSaving || !nativeExportPath.trim()}>
                {ieSaving && ieOp === 'native-export' ? '导出中…' : '导出备份'}
              </button>
            </div>
            <div class="row">
              <input type="text" class="input" bind:value={nativeImportPath}
                placeholder="备份文件完整路径（.vaulto）"
                disabled={ieSaving} />
              <button class="btn-sm-secondary" onclick={doNativeImport}
                disabled={ieSaving || !nativeImportPath.trim()}>
                {ieSaving && ieOp === 'native-import' ? '导入中…' : '导入备份'}
              </button>
            </div>
            {#if nativeSaved}<p class="ie-ok">{nativeSaved}</p>{/if}
          </div>

          {#if ieError}<p class="error">{ieError}</p>{/if}
        </section>

        <section class="settings-section">
          <h3 class="section-title">自动锁定</h3>
          <p class="settings-hint">解锁状态下长时间无操作或窗口失去焦点时自动锁定密码库。</p>
          <div class="row">
            <span class="row-label">无操作锁定</span>
            <select class="input select" bind:value={autoLockIdle} disabled={autoLockSaving}>
              <option value={300}>5 分钟（默认）</option>
              <option value={60}>1 分钟</option>
              <option value={900}>15 分钟</option>
              <option value={1800}>30 分钟</option>
            </select>
          </div>
          <div class="row">
            <span class="row-label">失焦锁定</span>
            <select class="input select" bind:value={autoLockUnfocus} disabled={autoLockSaving}>
              <option value={0}>关闭</option>
              <option value={30}>30 秒</option>
              <option value={60}>1 分钟</option>
              <option value={120}>2 分钟</option>
              <option value={300}>5 分钟</option>
            </select>
          </div>
          <div class="section-actions">
            <button class="btn-sm-primary" onclick={saveAutoLockOptions} disabled={autoLockSaving}>
              {autoLockSaving ? '保存中…' : '保存'}
            </button>
            {#if autoLockSaved}<span class="ie-ok">已保存</span>{/if}
          </div>
          {#if autoLockError}<p class="error">{autoLockError}</p>{/if}
        </section>

        <section class="settings-section">
          <h3 class="section-title">定时备份</h3>
          <p class="settings-hint">按设定间隔自动复制一份加密备份到密码库目录（保留最近 7 份）。</p>
          <div class="row">
            <span class="row-label">备份频率</span>
            <select class="input select" bind:value={backupSecs} disabled={backupSaving}>
              {#each BACKUP_OPTIONS as opt}
                <option value={opt.value}>{opt.label}</option>
              {/each}
            </select>
            <button class="btn-sm-primary" onclick={saveBackupInterval} disabled={backupSaving}>
              {backupSaving ? '保存中…' : '保存'}
            </button>
            <button class="btn-sm-secondary" onclick={backupNow} disabled={backupSaving}>
              立即备份
            </button>
            {#if backupSaved}<span class="ie-ok">已保存</span>{/if}
          </div>
          {#if backupNowResult}<p class="ie-ok">{backupNowResult}</p>{/if}
          {#if backupError}<p class="error">{backupError}</p>{/if}
        </section>

      </div>

      <div class="settings-footer">
        <button class="btn-secondary" onclick={() => (showSettings = false)}>关闭</button>
      </div>
    </div>
  </div>
{/if}

{#if showAuditLog}
  <AuditLogViewer onClose={() => (showAuditLog = false)} />
{/if}

{#if ieConfirmCfg}
  <Confirm
    message={ieConfirmCfg.confirmMsg}
    confirmLabel="确认"
    cancelLabel="取消"
    onConfirm={() => { const cfg = ieConfirmCfg!; ieConfirmCfg = null; runIeOpAfterConfirm(cfg); }}
    onCancel={() => { ieConfirmCfg = null; }}
  />
{/if}

{#if ieOverwriteConfirm}
  <Confirm
    message="目标文件已存在，确认覆盖？"
    confirmLabel="覆盖"
    cancelLabel="取消"
    danger={true}
    onConfirm={async () => {
      ieOverwriteConfirm = false;
      if (ieOverwriteRun) {
        ieSaving = true;
        try {
          await ieOverwriteRun(true);
          if (ieOverwriteDoneMsg) nativeSaved = ieOverwriteDoneMsg;
          ieOverwriteOnSuccess?.();
        } catch (e2) { ieError = errMsg(e2); }
        finally { ieSaving = false; ieOverwriteRun = null; ieOverwriteOnSuccess = null; }
      }
    }}
    onCancel={() => { ieOverwriteConfirm = false; ieOverwriteRun = null; ieOverwriteOnSuccess = null; }}
  />
{/if}

{#if showBakRestore}
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <div class="modal-overlay" onclick={() => { showBakRestore = false; bakPassword = ''; }}
    role="dialog" aria-modal="true" tabindex="-1">
    <div class="modal-card bak-restore-card" onclick={e => e.stopPropagation()}>
      <div class="bak-restore-header">
        <h2>恢复备份</h2>
        <button class="btn-icon-sm" onclick={() => { showBakRestore = false; bakPassword = ''; }} title="关闭">
          <Icon name="close" size={14} />
        </button>
      </div>
      {#if bakExists}
        <p class="bak-restore-hint">检测到自动快照（vault.enc.bak）。如当前密码库损坏，可从该快照恢复。需验证主密码才能执行。</p>
        <label class="bak-restore-field">
          <span>主密码</span>
          <input type="password" class="bak-restore-input" bind:value={bakPassword}
            placeholder="输入主密码以验证身份"
            disabled={bakRestoring}
            onkeydown={e => { if (e.key === 'Enter') doRestoreFromBak(); }} />
        </label>
        {#if bakRestoreError}<p class="bak-restore-error">{bakRestoreError}</p>{/if}
        <div class="bak-restore-footer">
          <button class="btn-secondary" onclick={() => { showBakRestore = false; bakPassword = ''; }}>取消</button>
          <button class="btn-sm-secondary" onclick={doRestoreFromBak}
            disabled={bakRestoring || !bakPassword}>
            {bakRestoring ? '验证并恢复中…' : '验证并恢复'}
          </button>
        </div>
      {:else}
        <p class="bak-restore-hint">未检测到自动快照（vault.enc.bak）。</p>
        <div class="bak-restore-footer">
          <button class="btn-secondary" onclick={() => { showBakRestore = false; }}>关闭</button>
        </div>
      {/if}
    </div>
  </div>
{/if}

<style>
  :global(*, *::before, *::after) { box-sizing: border-box; }

  :global(body) {
    margin: 0;
    font-family: -apple-system, 'Inter', system-ui, sans-serif;
    background: var(--bg);
    color: var(--ink);
    line-height: 1.5;
    font-size: 14px;
    -webkit-font-smoothing: antialiased;
  }

  /* ---- Auth screens ---------------------------------------------------- */
  .center-screen {
    display: flex; align-items: center; justify-content: center;
    min-height: 100vh; position: relative;
    background: linear-gradient(135deg, var(--navy-900) 0%, #1a1f3a 60%, var(--navy-800) 100%);
  }
  .auth-win-controls {
    position: absolute; top: 8px; right: 8px;
    margin-left: 0 !important; border-left: none !important; padding-left: 0 !important;
  }
  .loading-text { color: #94a3b8; font-size: 14px; }

  .auth-card {
    background: var(--panel);
    border-radius: 20px;
    padding: 40px;
    width: 360px;
    display: flex; flex-direction: column; gap: 16px;
    box-shadow: var(--shadow-l);
  }
  .auth-brand {
    display: flex; flex-direction: column; align-items: center; gap: 10px;
    margin-bottom: 8px;
  }
  .auth-logo-ring {
    width: 56px; height: 56px; border-radius: 16px;
    background: linear-gradient(135deg, var(--accent), var(--navy-800));
    display: flex; align-items: center; justify-content: center;
    box-shadow: 0 8px 24px rgba(79, 70, 229, .4);
    color: #fff;
  }
  .auth-title {
    margin: 0; font-size: 22px; font-weight: 700; color: var(--ink);
    letter-spacing: -.5px;
  }
  .auth-subtitle {
    margin: 0; color: var(--ink-3); font-size: 13px; text-align: center;
  }

  .auth-card form { display: flex; flex-direction: column; gap: 12px; }
  .auth-card input {
    height: 42px; padding: 0 14px;
    border: 1px solid var(--line-strong); border-radius: var(--radius-s);
    font-size: 14px; outline: none; font-family: inherit;
    background: var(--panel-soft); color: var(--ink);
    transition: border-color .15s ease, box-shadow .15s ease, background .15s ease;
  }
  .auth-card input:focus {
    border-color: var(--accent); background: var(--panel);
    box-shadow: 0 0 0 3px rgba(79, 70, 229, .18);
  }
  .auth-card input:disabled { opacity: .45; cursor: not-allowed; }
  .auth-card button[type=submit] {
    height: 44px;
    background: linear-gradient(135deg, var(--accent), var(--accent-hover));
    color: #fff; border: none; border-radius: var(--radius); cursor: pointer;
    font-size: 14px; font-weight: 600; font-family: inherit;
    box-shadow: 0 4px 14px rgba(79, 70, 229, .3);
    transition: opacity .15s ease, box-shadow .15s ease;
  }
  .auth-card button[type=submit]:hover { opacity: .93; box-shadow: 0 6px 18px rgba(79, 70, 229, .4); }
  .auth-card button[type=submit]:disabled { opacity: .5; cursor: not-allowed; box-shadow: none; }
  .auth-card button[type=submit]:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
  .error { color: var(--danger); font-size: 12px; margin: 0; }

  /* Auth screen secondary link/retry buttons (Y1, Y23) */
  .auth-card-link {
    background: none; border: none; cursor: pointer;
    color: var(--ink-4); font-size: 12px; font-family: inherit;
    text-decoration: underline; text-align: center; padding: 4px 0; margin-top: 4px;
    transition: color .15s ease;
  }
  .auth-card-link:hover { color: var(--accent); }
  .auth-card-link:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; border-radius: 2px; }
  .auth-card-retry {
    height: 36px; padding: 0 20px;
    background: var(--accent); color: #fff; border: none;
    border-radius: var(--radius-s); cursor: pointer;
    font-size: 13px; font-weight: 600; font-family: inherit;
    transition: background .15s ease;
  }
  .auth-card-retry:hover { background: var(--accent-hover); }

  /* Strength bar */
  .strength-bar { display: flex; align-items: center; gap: 8px; }
  .strength-label { font-size: 11px; font-weight: 600; white-space: nowrap; width: 1.5rem; }
  .strength-track {
    flex: 1; height: 3px; background: var(--line); border-radius: 2px; overflow: hidden;
  }
  .strength-fill {
    height: 100%; border-radius: 2px;
    transition: width .25s ease, background .25s ease;
  }

  /* ---- Spinner ---------------------------------------------------------- */
  /* .spinner / .spinner-dark / @keyframes spin live in theme.css (global) */

  /* ---- App layout & topbar ---------------------------------------------- */
  .app-layout { display: flex; flex-direction: column; height: 100vh; overflow: hidden; }
  .topbar {
    display: flex; align-items: center; gap: 12px;
    padding: 0 16px; height: 48px;
    background: var(--navy-900); color: #f1f5f9;
    border-bottom: 1px solid rgba(255, 255, 255, .08);
    flex-shrink: 0;
  }
  .logo {
    display: flex; align-items: center; gap: 8px;
    font-weight: 700; font-size: 14px; letter-spacing: -.01em;
    color: #f1f5f9;
  }
  .logo-name { line-height: 1; }
  .topbar-spacer { flex: 1; height: 100%; }
  .topbar-actions { display: flex; gap: 8px; align-items: center; }
  .topbar-btn {
    background: rgba(255,255,255,.08); color: #c7d2f0;
    border: 1px solid rgba(255,255,255,.1);
    height: 32px; padding: 0 12px; border-radius: var(--radius-s);
    cursor: pointer; font-size: 13px; font-family: inherit;
    transition: background .15s ease;
  }
  .topbar-btn:hover { background: rgba(255,255,255,.15); }
  .topbar-btn:focus-visible { outline: 2px solid var(--accent); outline-offset: 1px; }
  .topbar-btn-lock:hover { background: rgba(220, 38, 38, .35); border-color: rgba(220, 38, 38, .5); }

  .win-controls {
    display: flex; align-items: center; gap: 2px;
    margin-left: 8px;
    border-left: 1px solid rgba(255,255,255,.12);
    padding-left: 8px;
  }
  .win-btn {
    background: none; border: none; cursor: pointer;
    color: #94a3b8; font-size: 11px;
    width: 28px; height: 28px; border-radius: 6px;
    display: flex; align-items: center; justify-content: center;
    transition: background .15s ease, color .15s ease;
  }
  .win-btn:hover { background: rgba(255,255,255,.14); color: #f1f5f9; }
  .win-close:hover { background: var(--danger); color: #fff; }

  .workspace { display: flex; flex: 1; overflow: hidden; }
  .right-panel {
    flex: 1; display: flex; overflow: hidden;
    background: var(--panel); position: relative;
  }

  .action-error-banner {
    position: absolute; top: 12px; left: 50%; transform: translateX(-50%);
    background: var(--danger); color: #fff;
    border-radius: var(--radius-s);
    padding: 6px 8px 6px 14px;
    display: flex; align-items: center; gap: 8px;
    font-size: 13px; z-index: 50; max-width: 80%;
    box-shadow: var(--shadow);
  }
  .banner-close {
    background: none; border: none; cursor: pointer;
    color: #fff; padding: 2px; display: flex; align-items: center;
  }

  .empty-state {
    flex: 1; display: flex; flex-direction: column;
    align-items: center; justify-content: center; gap: 12px;
    color: var(--ink-4); font-size: 14px;
  }
  .empty-glyph { opacity: .3; color: var(--ink-3); display: flex; }

  /* ---- Settings modal ---------------------------------------------------- */
  /* .modal-overlay / .modal-card base styles live in theme.css (global). */
  .modal-card h2 { margin: 0; font-size: 16px; font-weight: 700; color: var(--ink); }

  .settings-card {
    width: 540px; max-width: 94vw; max-height: 88vh; padding: 32px;
    scrollbar-width: thin; scrollbar-color: var(--line-strong) transparent;
  }
  .settings-header {
    display: flex; align-items: center; justify-content: space-between;
    flex-shrink: 0; padding-bottom: 16px;
    border-bottom: 1px solid var(--line);
  }
  /* .btn-icon-sm base styles live in theme.css (global). */

  .settings-body {
    display: flex; flex-direction: column; gap: 0;
    overflow-y: auto; flex: 1; min-height: 0;
    scrollbar-width: thin; scrollbar-color: var(--line-strong) transparent;
  }
  .settings-body::-webkit-scrollbar { width: 7px; }
  .settings-body::-webkit-scrollbar-thumb { background: var(--line-strong); border-radius: 4px; }

  .settings-section {
    padding: 24px 0;
    display: flex; flex-direction: column; gap: 12px;
    border-bottom: 1px solid var(--line);
  }
  .settings-section:last-of-type { border-bottom: none; }
  .section-title {
    margin: 0; font-size: 12px; font-weight: 700; color: var(--ink-3);
    text-transform: uppercase; letter-spacing: .08em;
  }
  .settings-desc { margin: 0; font-size: 13px; color: var(--ink-2); line-height: 1.6; }
  .settings-hint { margin: 0; font-size: 12px; color: var(--ink-4); line-height: 1.6; }
  .dir-path {
    font-family: ui-monospace, monospace; font-size: 12px;
    background: var(--bg); padding: 2px 6px; border-radius: 4px;
    word-break: break-all;
  }
  .badge-custom, .badge-default {
    font-size: 11px; padding: 2px 8px; border-radius: 999px;
    margin-left: 6px; white-space: nowrap;
  }
  .badge-custom { background: var(--warn-soft); color: var(--warn-ink); }
  .badge-default { background: var(--bg); color: var(--ink-3); }

  .row {
    display: flex; gap: 8px; align-items: center; flex-wrap: wrap;
  }
  .row-label { font-size: 12px; font-weight: 600; color: var(--ink-2); white-space: nowrap; }
  .input {
    flex: 1 1 12rem; min-width: 0; height: 36px; padding: 0 12px;
    border: 1px solid var(--line-strong); border-radius: var(--radius-s);
    font-size: 13px; outline: none; font-family: inherit;
    background: var(--panel); color: var(--ink);
    transition: border-color .15s ease, box-shadow .15s ease;
  }
  .input:focus { border-color: var(--accent); box-shadow: 0 0 0 3px rgba(79, 70, 229, .18); }
  .input:disabled { opacity: .45; cursor: not-allowed; }
  .input.select { cursor: pointer; flex: 0 1 10rem; }

  .field { display: flex; flex-direction: column; gap: 6px; font-size: 12px; font-weight: 600; color: var(--ink-2); }
  .settings-section form { display: flex; flex-direction: column; gap: 12px; }
  .settings-section form input {
    height: 36px; padding: 0 12px;
    border: 1px solid var(--line-strong); border-radius: var(--radius-s);
    font-size: 13px; outline: none; font-family: inherit;
    background: var(--panel); color: var(--ink);
    transition: border-color .15s ease, box-shadow .15s ease;
  }
  .settings-section form input:focus {
    border-color: var(--accent); box-shadow: 0 0 0 3px rgba(79, 70, 229, .18);
  }
  .section-actions { display: flex; gap: 8px; }

  .btn-primary {
    background: var(--accent); color: #fff; border: none;
    height: 36px; padding: 0 20px; border-radius: var(--radius-s);
    cursor: pointer; font-size: 13px; font-weight: 600; font-family: inherit;
    transition: background .15s ease;
  }
  .btn-primary:hover { background: var(--accent-hover); }
  .btn-primary:disabled { opacity: .5; cursor: not-allowed; }
  .btn-primary:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
  .btn-secondary {
    background: var(--panel); border: 1px solid var(--line-strong); color: var(--ink-2);
    height: 36px; padding: 0 16px; border-radius: var(--radius-s);
    cursor: pointer; font-size: 13px; font-family: inherit;
    transition: background .15s ease;
  }
  .btn-secondary:hover { background: var(--bg); }
  .btn-secondary:disabled { cursor: not-allowed; opacity: .45; }

  .btn-sm-primary, .btn-sm-secondary {
    flex-shrink: 0; height: 36px; padding: 0 16px;
    border-radius: var(--radius-s); cursor: pointer;
    font-size: 13px; font-family: inherit; white-space: nowrap;
    transition: background .15s ease;
  }
  .btn-sm-primary { background: var(--accent); color: #fff; border: none; }
  .btn-sm-primary:hover:not(:disabled) { background: var(--accent-hover); }
  .btn-sm-secondary { background: var(--panel); color: var(--ink-2); border: 1px solid var(--line-strong); }
  .btn-sm-secondary:hover:not(:disabled) { background: var(--bg); }
  .btn-sm-primary:disabled, .btn-sm-secondary:disabled {
    opacity: .45; cursor: not-allowed;
  }
  .settings-footer {
    display: flex; justify-content: flex-end; padding-top: 20px;
    border-top: 1px solid var(--line);
  }

  .ie-group { display: flex; flex-direction: column; gap: 8px; }
  .ie-group-title {
    margin: 0; font-size: 12px; font-weight: 700; color: var(--ink-3);
  }
  .bak-restore-card {
    width: 400px; max-width: 94vw;
    padding: 28px 32px 24px;
    display: flex; flex-direction: column; gap: 16px;
  }
  .bak-restore-header {
    display: flex; align-items: center; justify-content: space-between;
    padding-bottom: 16px; border-bottom: 1px solid var(--line);
  }
  .bak-restore-hint {
    margin: 0; font-size: 13px; color: var(--ink-3); line-height: 1.65;
  }
  .bak-restore-field {
    display: flex; flex-direction: column; gap: 6px;
    font-size: 12px; font-weight: 600; color: var(--ink-2);
  }
  .bak-restore-input {
    height: 36px; padding: 0 12px;
    border: 1px solid var(--line-strong); border-radius: var(--radius-s);
    font-size: 13px; outline: none; font-family: inherit;
    background: var(--panel); color: var(--ink);
    transition: border-color .15s ease, box-shadow .15s ease;
  }
  .bak-restore-input:focus {
    border-color: var(--accent); box-shadow: 0 0 0 3px rgba(79,70,229,.18);
  }
  .bak-restore-input:disabled { opacity: .45; cursor: not-allowed; }
  .bak-restore-error { margin: 0; font-size: 12px; color: var(--error); }
  .bak-restore-footer {
    display: flex; justify-content: flex-end; gap: 8px;
    padding-top: 8px; border-top: 1px solid var(--line);
  }
  .ie-errors {
    margin: 4px 0 0; padding-left: 18px; list-style: disc;
    font-size: 12px; color: var(--warn-ink); max-height: 96px; overflow-y: auto;
  }
</style>
