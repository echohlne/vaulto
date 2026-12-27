<script lang="ts">
  import { api, type EntryMeta, formatTs } from './api';
  import Icon from './Icon.svelte';

  let {
    entry,
    onEdit,
    onDelete,
    onClose,
  }: {
    entry: EntryMeta;
    onEdit: () => void;
    onDelete: () => void;
    onClose: () => void;
  } = $props();

  type CopyKey = 'password' | 'username' | 'totp';
  let copyState = $state<Record<CopyKey, 'idle' | 'copying' | 'copied' | 'error'>>({
    password: 'idle',
    username: 'idle',
    totp: 'idle',
  });

  let copyTimers: Partial<Record<CopyKey, ReturnType<typeof setTimeout>>> = {};

  function setCopy(key: CopyKey, s: 'copied' | 'error') {
    copyState[key] = s;
    if (copyTimers[key]) clearTimeout(copyTimers[key]);
    copyTimers[key] = setTimeout(() => { copyState[key] = 'idle'; }, 2000);
  }

  async function copyPassword() {
    if (copyState.password !== 'idle') return;
    copyState.password = 'copying';
    try {
      await api.copyPassword(entry.id);
      setCopy('password', 'copied');
    } catch {
      setCopy('password', 'error');
    }
  }

  async function copyUsername() {
    if (copyState.username !== 'idle') return;
    copyState.username = 'copying';
    try {
      await api.copyUsername(entry.id);
      setCopy('username', 'copied');
    } catch {
      setCopy('username', 'error');
    }
  }

  async function copyTotp() {
    if (copyState.totp !== 'idle') return;
    copyState.totp = 'copying';
    try {
      await api.copyTotpSecret(entry.id);
      setCopy('totp', 'copied');
    } catch {
      setCopy('totp', 'error');
    }
  }

  async function confirmDelete() {
    if (confirm(`确认删除「${entry.title}」？此操作不可撤销。`)) {
      onDelete();
    }
  }

  // ---- Reveal password -----------------------------------------------
  let revealedPw = $state<string | null>(null);
  let revealCountdown = $state(0);
  let revealTimer: ReturnType<typeof setInterval> | null = null;
  let revealing = $state(false);

  function hidePassword() {
    revealedPw = null;
    revealCountdown = 0;
    if (revealTimer) { clearInterval(revealTimer); revealTimer = null; }
  }

  async function toggleReveal() {
    if (revealedPw !== null) { hidePassword(); return; }
    if (revealing) return;
    revealing = true;
    try {
      const pw = await api.getPassword(entry.id);
      revealedPw = pw;
      revealCountdown = 10;
      revealTimer = setInterval(() => {
        revealCountdown -= 1;
        if (revealCountdown <= 0) hidePassword();
      }, 1000);
    } catch { /* vault locked mid-session */ }
    finally { revealing = false; }
  }

  $effect(() => { entry.id; hidePassword(); });

  $effect(() => {
    return () => {
      hidePassword();
      for (const t of Object.values(copyTimers)) {
        if (t) clearTimeout(t);
      }
    };
  });
</script>

<article class="detail">
  <header class="detail-header">
    <h2 class="title">{entry.title || '(无标题)'}</h2>
    <div class="header-actions">
      <button class="btn-action" onclick={onEdit} title="编辑">
        <Icon name="edit" size={14} />
        <span>编辑</span>
      </button>
      <button class="btn-action btn-danger" onclick={confirmDelete} title="删除">
        <Icon name="trash" size={14} />
        <span>删除</span>
      </button>
      <button class="btn-icon" onclick={onClose} title="关闭">
        <Icon name="close" size={14} />
      </button>
    </div>
  </header>

  <dl class="fields">
    <div class="field">
      <dt>用户名</dt>
      <dd>
        {#if entry.username}
          <span class="field-value">{entry.username}</span>
          <button
            class={['copy-btn', copyState.username === 'copied' && 'copied', copyState.username === 'error' && 'errored'].filter(Boolean).join(' ')}
            disabled={copyState.username !== 'idle'}
            onclick={copyUsername}
            title="复制用户名"
          >
            <Icon name="copy" size={12} />
            {copyState.username === 'copied' ? '已复制' : copyState.username === 'error' ? '失败' : '复制'}
          </button>
        {:else}
          <span class="field-empty">—</span>
        {/if}
      </dd>
    </div>

    <div class="field">
      <dt>密码</dt>
      <dd class="dd-pw">
        <span class="pw-value">
          {#if revealedPw !== null}
            <code class="pw-revealed">{revealedPw}</code>
            <span class="reveal-countdown">{revealCountdown}s</span>
          {:else}
            <span class="pw-mask">••••••••••</span>
          {/if}
        </span>
        <div class="pw-actions">
          <button class="btn-outline" disabled={revealing} onclick={toggleReveal} title={revealedPw !== null ? '隐藏' : '显示'}>
            {#if revealedPw !== null}
              <Icon name="eyeoff" size={13} />
            {:else}
              <Icon name="eye" size={13} />
            {/if}
            {revealedPw !== null ? '隐藏' : revealing ? '…' : '显示'}
          </button>
          <button
            class={['btn-outline', 'btn-copy-pw', copyState.password === 'copied' && 'copied', copyState.password === 'error' && 'errored'].filter(Boolean).join(' ')}
            disabled={copyState.password !== 'idle'}
            onclick={copyPassword}
          >
            <Icon name="copy" size={13} />
            {copyState.password === 'copying' ? '复制中…' : copyState.password === 'copied' ? '已复制' : copyState.password === 'error' ? '失败' : '复制密码'}
          </button>
        </div>
      </dd>
    </div>

    <div class="field">
      <dt>网址</dt>
      <dd>
        {#if entry.url}
          <a href={entry.url} target="_blank" rel="noreferrer noopener" class="field-value link">{entry.url}</a>
        {:else}
          <span class="field-empty">—</span>
        {/if}
      </dd>
    </div>

    <div class="field">
      <dt>TOTP</dt>
      <dd>
        {#if entry.has_totp}
          <span class="field-value totp-hint">密钥已存储</span>
          <button
            class={['btn-outline', copyState.totp === 'copied' && 'copied', copyState.totp === 'error' && 'errored'].filter(Boolean).join(' ')}
            disabled={copyState.totp !== 'idle'}
            onclick={copyTotp}
            title="复制 TOTP 密钥（30 秒后自动清除剪贴板）"
          >
            <Icon name="copy" size={13} />
            {copyState.totp === 'copying' ? '复制中…' : copyState.totp === 'copied' ? '已复制' : copyState.totp === 'error' ? '失败' : '复制密钥'}
          </button>
        {:else}
          <span class="field-empty">未设置</span>
        {/if}
      </dd>
    </div>

    <div class="field">
      <dt>备注</dt>
      <dd class={entry.notes ? 'notes' : ''}>
        {#if entry.notes}
          {entry.notes}
        {:else}
          <span class="field-empty">—</span>
        {/if}
      </dd>
    </div>

    {#if entry.tags && entry.tags.length > 0}
      <div class="field">
        <dt>标签</dt>
        <dd class="tags-row">
          {#each entry.tags as tag}
            <span class="tag">{tag}</span>
          {/each}
        </dd>
      </div>
    {/if}
  </dl>

  <p class="meta">
    创建 {formatTs(entry.created_at)} · 修改 {formatTs(entry.updated_at)}
  </p>
</article>

<style>
  .detail {
    flex: 1; padding: 32px;
    display: flex; flex-direction: column; gap: 24px;
    overflow-y: auto;
    scrollbar-width: thin; scrollbar-color: var(--line-strong) transparent;
  }
  .detail::-webkit-scrollbar { width: 7px; }
  .detail::-webkit-scrollbar-thumb { background: var(--line-strong); border-radius: 4px; }

  .detail-header {
    display: flex; align-items: flex-start; gap: 12px;
  }
  .title {
    margin: 0; font-size: 18px; font-weight: 700; flex: 1;
    word-break: break-word; color: var(--ink);
    line-height: 1.3;
  }
  .header-actions { display: flex; align-items: center; gap: 6px; flex-shrink: 0; margin-top: 2px; }

  .btn-action {
    display: flex; align-items: center; gap: 5px;
    background: none; border: 1px solid var(--line-strong);
    height: 30px; padding: 0 10px; border-radius: var(--radius-s);
    cursor: pointer; font-size: 12px; font-family: inherit;
    color: var(--ink-2);
    transition: all .15s ease;
  }
  .btn-action:hover { background: var(--bg); border-color: var(--line-strong); }
  .btn-action:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
  .btn-action.btn-danger { color: var(--danger); border-color: #fca5a5; }
  .btn-action.btn-danger:hover { background: var(--danger-soft); }

  .btn-icon {
    background: none; border: none; cursor: pointer;
    color: var(--ink-4); padding: 6px; border-radius: var(--radius-s);
    display: flex; align-items: center;
    transition: all .15s ease;
  }
  .btn-icon:hover { background: var(--bg); color: var(--ink-2); }
  .btn-icon:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }

  .fields { margin: 0; display: flex; flex-direction: column; gap: 20px; }
  .field { display: flex; flex-direction: column; gap: 6px; }

  dt {
    font-size: 10px; font-weight: 700; color: var(--ink-4);
    text-transform: uppercase; letter-spacing: .08em;
  }
  dd {
    margin: 0; display: flex; align-items: center; gap: 8px;
    font-size: 14px; word-break: break-all;
  }
  dd.notes {
    display: block; white-space: pre-wrap;
    color: var(--ink-2); line-height: 1.6; font-size: 14px;
  }
  .tags-row { display: flex; flex-wrap: wrap; gap: 6px; align-items: center; }
  .tag {
    background: var(--accent-soft); color: var(--accent-ink);
    padding: 3px 10px; border-radius: 999px;
    font-size: 12px; font-weight: 500;
  }

  .field-value { color: var(--ink); flex: 0 1 auto; }
  .totp-hint { font-size: 13px; color: var(--ink-3); font-style: italic; }

  .dd-pw { flex-wrap: wrap; gap: 10px; }
  .pw-value { display: flex; align-items: center; gap: 8px; }
  .pw-actions { display: flex; align-items: center; gap: 6px; }

  .pw-mask {
    font-family: ui-monospace, monospace; letter-spacing: .15em;
    color: var(--ink-3); font-size: 16px;
  }
  .pw-revealed {
    font-family: ui-monospace, monospace; font-size: 14px;
    color: var(--ink); word-break: break-all;
    background: var(--panel-soft); border: 1px solid var(--line);
    border-radius: var(--radius-s); padding: 4px 8px;
  }
  .reveal-countdown {
    font-size: 11px; color: var(--warn-ink); font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }

  .btn-outline {
    display: flex; align-items: center; gap: 5px;
    background: none; border: 1px solid var(--line-strong); color: var(--ink-2);
    height: 28px; padding: 0 10px; border-radius: var(--radius-s);
    cursor: pointer; font-size: 12px; font-family: inherit; white-space: nowrap;
    transition: all .15s ease;
  }
  .btn-outline:hover { background: var(--bg); border-color: var(--accent); color: var(--accent); }
  .btn-outline:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
  .btn-outline:disabled { cursor: not-allowed; opacity: .45; }
  .btn-outline.copied { background: var(--success-soft); border-color: var(--success); color: var(--success); }
  .btn-outline.errored { background: var(--danger-soft); border-color: var(--danger); color: var(--danger); }

  .btn-copy-pw {
    white-space: nowrap;
  }

  .copy-btn {
    display: flex; align-items: center; gap: 4px;
    background: none; border: 1px solid var(--line-strong); color: var(--ink-3);
    height: 24px; padding: 0 8px; border-radius: var(--radius-s);
    cursor: pointer; font-size: 11px; font-family: inherit;
    transition: all .15s ease;
  }
  .copy-btn:hover { background: var(--bg); color: var(--accent); border-color: var(--accent); }
  .copy-btn:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
  .copy-btn:disabled { cursor: not-allowed; opacity: .45; }
  .copy-btn.copied { background: var(--success-soft); border-color: var(--success); color: var(--success); }
  .copy-btn.errored { background: var(--danger-soft); border-color: var(--danger); color: var(--danger); }

  .link { color: var(--accent); text-decoration: none; }
  .link:hover { text-decoration: underline; }

  .field-empty { color: var(--ink-4); font-style: italic; font-size: 13px; }
</style>
