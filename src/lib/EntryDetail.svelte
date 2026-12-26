<script lang="ts">
  import { api, type EntryMeta, formatTs } from './api';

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

  // Hide when the entry changes (user navigates to another entry).
  $effect(() => { entry.id; hidePassword(); });

  // Clean up ALL timers on component destroy (R7 / review R-FE14).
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
      <button class="btn-edit" onclick={onEdit} title="编辑">✏️ 编辑</button>
      <button class="btn-delete" onclick={confirmDelete} title="删除">🗑 删除</button>
      <button class="btn-icon" onclick={onClose} title="关闭">✕</button>
    </div>
  </header>

  <dl class="fields">
    {#if entry.username}
      <div class="field">
        <dt>用户名</dt>
        <dd>
          <span>{entry.username}</span>
          <button
            class={[
              'copy-inline',
              copyState.username === 'copied' && 'copied',
              copyState.username === 'error' && 'errored',
              copyState.username !== 'idle' && 'busy',
            ].filter(Boolean).join(' ')}
            disabled={copyState.username !== 'idle'}
            onclick={copyUsername}
            title="复制用户名"
          >
            {copyState.username === 'copied' ? '✓' : copyState.username === 'error' ? '✗' : '⎘'}
          </button>
        </dd>
      </div>
    {/if}

    <div class="field">
      <dt>密码</dt>
      <dd>
        {#if revealedPw !== null}
          <span class="pw-revealed">{revealedPw}</span>
          <span class="reveal-countdown">{revealCountdown}s</span>
        {:else}
          <span class="pw-mask">••••••••</span>
        {/if}
        <button
          class="btn-reveal"
          disabled={revealing}
          onclick={toggleReveal}
          title={revealedPw !== null ? '隐藏密码' : '显示密码（10 秒后自动隐藏）'}
        >
          {revealedPw !== null ? '隐藏' : revealing ? '…' : '👁 显示'}
        </button>
        <button
          class={[
            'btn-copy-pw',
            copyState.password === 'copied' && 'copied',
            copyState.password === 'error' && 'errored',
          ].filter(Boolean).join(' ')}
          disabled={copyState.password !== 'idle'}
          onclick={copyPassword}
        >
          {copyState.password === 'copying' ? '复制中…' : copyState.password === 'copied' ? '已复制 ✓' : copyState.password === 'error' ? '失败' : '复制密码'}
        </button>
      </dd>
    </div>

    {#if entry.url}
      <div class="field">
        <dt>网址</dt>
        <dd>
          <a href={entry.url} target="_blank" rel="noreferrer noopener">{entry.url}</a>
        </dd>
      </div>
    {/if}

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

    {#if entry.has_totp}
      <div class="field">
        <dt>TOTP</dt>
        <dd>
          <!-- R7: hint clarified; copy goes through guarded backend command -->
          <span class="totp-hint">TOTP 密钥已存储，可复制至 Authenticator 应用</span>
          <button
            class={[
              'btn-copy-totp',
              copyState.totp === 'copied' && 'copied',
              copyState.totp === 'error' && 'errored',
            ].filter(Boolean).join(' ')}
            disabled={copyState.totp !== 'idle'}
            onclick={copyTotp}
            title="复制 TOTP 密钥（30 秒后自动清除剪贴板）"
          >
            {copyState.totp === 'copying' ? '复制中…' : copyState.totp === 'copied' ? '已复制 ✓' : copyState.totp === 'error' ? '失败' : '复制密钥'}
          </button>
        </dd>
      </div>
    {/if}

    {#if entry.notes}
      <div class="field">
        <dt>备注</dt>
        <dd class="notes">{entry.notes}</dd>
      </div>
    {/if}
  </dl>

  <p class="meta">
    创建于 {formatTs(entry.created_at)} &nbsp;·&nbsp; 修改于 {formatTs(entry.updated_at)}
  </p>
</article>

<style>
  .detail {
    flex: 1; padding: 1.75rem 2rem;
    display: flex; flex-direction: column; gap: 1.1rem;
    overflow-y: auto;
  }
  .detail-header {
    display: flex; align-items: flex-start; gap: .5rem;
  }
  .title { margin: 0; font-size: 1.2rem; flex: 1; word-break: break-word; color: #1e293b; }
  .header-actions { display: flex; align-items: center; gap: .3rem; flex-shrink: 0; }
  .btn-edit {
    background: none; border: 1px solid #cbd5e1; cursor: pointer;
    color: #374151; font-size: .78rem; padding: .2rem .55rem;
    border-radius: 6px; transition: background .1s, border-color .1s;
    white-space: nowrap;
  }
  .btn-edit:hover { background: #e0e7ff; border-color: #2563eb; color: #2563eb; }
  .btn-edit:focus-visible { outline: 2px solid #2563eb; outline-offset: 2px; }
  .btn-delete {
    background: none; border: 1px solid #fca5a5; cursor: pointer;
    color: #dc2626; font-size: .78rem; padding: .2rem .55rem;
    border-radius: 6px; transition: background .1s;
    white-space: nowrap;
  }
  .btn-delete:hover { background: #fee2e2; }
  .btn-delete:focus-visible { outline: 2px solid #dc2626; outline-offset: 2px; }
  .btn-icon {
    background: none; border: none; cursor: pointer;
    color: #94a3b8; font-size: 1rem; padding: .2rem .4rem;
    border-radius: 6px; transition: background .1s, color .1s;
  }
  .btn-icon:hover { background: #f1f5f9; color: #374151; }
  .btn-icon:focus-visible { outline: 2px solid #2563eb; outline-offset: 2px; }
  .meta { font-size: .75rem; color: #9ca3af; margin: 0; }
  .fields { margin: 0; display: flex; flex-direction: column; gap: .8rem; }
  .field { display: flex; flex-direction: column; gap: .2rem; }
  dt { font-size: .75rem; font-weight: 600; color: #64748b; text-transform: uppercase; letter-spacing: .06em; }
  dd {
    margin: 0; display: flex; align-items: center; gap: .5rem;
    font-size: .9rem; word-break: break-all;
  }
  dd.notes {
    display: block;
    white-space: pre-wrap;
    color: #374151;
    line-height: 1.5;
  }
  .tags-row { display: flex; flex-wrap: wrap; gap: .3rem; align-items: center; }
  .tag {
    background: #e0e7ff; color: #3730a3;
    padding: .15rem .5rem; border-radius: 999px;
    font-size: .75rem; font-weight: 500;
  }
  .copy-inline {
    background: none; border: none; cursor: pointer;
    color: #64748b; font-size: 1rem; padding: 0 .25rem;
    border-radius: 3px; transition: color .1s;
  }
  .copy-inline:hover { color: #2563eb; }
  .copy-inline:focus-visible { outline: 2px solid #2563eb; outline-offset: 2px; }
  .copy-inline.copied { color: #16a34a; }
  .copy-inline.errored { color: #dc2626; }
  .copy-inline.busy { cursor: not-allowed; opacity: .6; }
  .pw-mask { letter-spacing: .15em; color: #374151; }
  .pw-revealed {
    font-family: ui-monospace, Consolas, monospace;
    font-size: .95rem; color: #1e293b; word-break: break-all;
    background: #f8fafc; border: 1px solid #e2e8f0; border-radius: 6px;
    padding: .15rem .5rem;
  }
  .reveal-countdown {
    font-size: .75rem; color: #d97706; font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }
  .btn-reveal {
    padding: .3rem .75rem; border: 1px solid #cbd5e1;
    border-radius: 6px; cursor: pointer; font-size: .82rem;
    background: #f8f9fa; transition: background .1s, color .1s, border-color .1s;
  }
  .btn-reveal:hover { background: #e0e7ff; border-color: #2563eb; color: #2563eb; }
  .btn-reveal:disabled { cursor: not-allowed; opacity: .6; }
  .btn-copy-pw {
    padding: .3rem .75rem; border: 1px solid #cbd5e1;
    border-radius: 6px; cursor: pointer; font-size: .82rem;
    background: #f8f9fa; transition: background .1s, color .1s, border-color .1s;
  }
  .btn-copy-pw:hover { background: #e0e7ff; border-color: #2563eb; color: #2563eb; }
  .btn-copy-pw:focus-visible { outline: 2px solid #2563eb; outline-offset: 2px; }
  .btn-copy-pw:disabled { cursor: not-allowed; opacity: .6; }
  .btn-copy-pw.copied { background: #dcfce7; border-color: #16a34a; color: #16a34a; }
  .btn-copy-pw.errored { background: #fee2e2; border-color: #dc2626; color: #dc2626; }
  .totp-hint { font-size: .78rem; color: #94a3b8; }
  .btn-copy-totp {
    padding: .3rem .75rem; border: 1px solid #cbd5e1;
    border-radius: 6px; cursor: pointer; font-size: .82rem;
    background: #f8f9fa; transition: background .1s, border-color .1s, color .1s;
  }
  .btn-copy-totp:hover { background: #e0e7ff; border-color: #2563eb; color: #2563eb; }
  .btn-copy-totp:focus-visible { outline: 2px solid #2563eb; outline-offset: 2px; }
  .btn-copy-totp:disabled { cursor: not-allowed; opacity: .6; }
  .btn-copy-totp.copied { background: #dcfce7; border-color: #16a34a; color: #16a34a; }
  .btn-copy-totp.errored { background: #fee2e2; border-color: #dc2626; color: #dc2626; }
  a { color: #2563eb; text-decoration: none; word-break: break-all; }
  a:hover { text-decoration: underline; }
  .meta { font-size: .75rem; color: #9ca3af; margin: 0; }
</style>
