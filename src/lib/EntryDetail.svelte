<script lang="ts">
  import { api, type EntryMeta, formatTs } from './api';
  import Icon from './Icon.svelte';
  import Confirm from './Confirm.svelte';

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

  let confirmDelete = $state(false);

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

  const COPY_APIS: Record<CopyKey, (id: string) => Promise<void>> = {
    password: id => api.copyPassword(id),
    username: id => api.copyUsername(id),
    totp: id => api.copyTotpSecret(id),
  };

  async function copyField(key: CopyKey) {
    if (copyState[key] !== 'idle') return;
    copyState[key] = 'copying';
    try {
      await COPY_APIS[key](entry.id);
      setCopy(key, 'copied');
    } catch {
      setCopy(key, 'error');
    }
  }

  async function requestDelete() {
    confirmDelete = true;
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
    const reqId = entry.id;
    try {
      const pw = await api.getPassword(reqId);
      if (entry.id !== reqId) return; // stale — user switched entry before response arrived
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
    <div class="entry-avatar" aria-hidden="true">{(entry.title || '?')[0].toUpperCase()}</div>
    <div class="header-info">
      <h2 class="title">{entry.title || '(无标题)'}</h2>
      {#if entry.url}<span class="header-url" title={entry.url}>{entry.url}</span>{/if}
    </div>
    <div class="header-actions">
      <button class="btn-action" onclick={onEdit} title="编辑">
        <Icon name="edit" size={14} />
        <span>编辑</span>
      </button>
      <button class="btn-action btn-danger" onclick={requestDelete} title="删除">
        <Icon name="trash" size={14} />
        <span>删除</span>
      </button>
      <button class="btn-icon" onclick={onClose} title="关闭">
        <Icon name="close" size={14} />
      </button>
    </div>
  </header>

  <div class="fields-card"><dl class="fields">
    <div class="field">
      <dt>用户名</dt>
      <dd>
        {#if entry.username}
          <span class="field-value">{entry.username}</span>
          <button
            class={['copy-btn', copyState.username === 'copied' && 'copied', copyState.username === 'error' && 'errored'].filter(Boolean).join(' ')}
            disabled={copyState.username !== 'idle'}
            onclick={() => copyField('username')}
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
            onclick={() => copyField('password')}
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
            onclick={() => copyField('totp')}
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
  </dl></div>

  <p class="meta">
    创建 {formatTs(entry.created_at)} · 修改 {formatTs(entry.updated_at)}
  </p>
</article>

{#if confirmDelete}
  <Confirm
    message={`将永久删除条目「${entry.title}」且不可恢复。`}
    confirmLabel="删除"
    cancelLabel="取消"
    danger={true}
    onConfirm={() => { confirmDelete = false; onDelete(); }}
    onCancel={() => { confirmDelete = false; }}
  />
{/if}

<style>
  .detail {
    flex: 1; padding: 24px 28px;
    display: flex; flex-direction: column; gap: 16px;
    overflow-y: auto; background: var(--bg);
    scrollbar-width: thin; scrollbar-color: var(--line-strong) transparent;
  }
  .detail::-webkit-scrollbar { width: 7px; }
  .detail::-webkit-scrollbar-thumb { background: var(--line-strong); border-radius: 4px; }

  /* Header card */
  .detail-header {
    display: flex; align-items: center; gap: 14px; flex-shrink: 0;
    background: var(--panel); border-radius: var(--radius);
    border: 1px solid var(--line); box-shadow: var(--shadow-s);
    padding: 18px 20px;
  }
  .entry-avatar {
    width: 44px; height: 44px; border-radius: 12px; flex-shrink: 0;
    background: linear-gradient(135deg, var(--accent) 0%, #3730a3 100%);
    color: #fff; font-size: 18px; font-weight: 700;
    display: flex; align-items: center; justify-content: center;
    box-shadow: 0 4px 12px rgba(79,70,229,.28);
    user-select: none; text-transform: uppercase;
  }
  .header-info { flex: 1; min-width: 0; }
  .title {
    margin: 0; font-size: 16px; font-weight: 700;
    color: var(--ink); line-height: 1.3; word-break: break-word;
  }
  .header-url {
    display: block; margin-top: 3px;
    font-size: 12px; color: var(--ink-4);
    white-space: nowrap; overflow: hidden; text-overflow: ellipsis;
  }
  .header-actions { display: flex; align-items: center; gap: 6px; flex-shrink: 0; }

  .btn-action {
    display: flex; align-items: center; gap: 5px;
    background: var(--panel-soft); border: 1px solid var(--line-strong);
    height: 30px; padding: 0 12px; border-radius: var(--radius-s);
    cursor: pointer; font-size: 12px; font-family: inherit; color: var(--ink-2);
    font-weight: 500;
    transition: all .15s ease;
  }
  .btn-action:hover { background: var(--accent-soft); border-color: var(--accent); color: var(--accent-ink); }
  .btn-action:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
  .btn-action.btn-danger { color: var(--danger); border-color: #fca5a5; background: var(--danger-soft); }
  .btn-action.btn-danger:hover { background: #fecaca; border-color: var(--danger); color: #991b1b; }

  .btn-icon {
    background: none; border: none; cursor: pointer;
    color: var(--ink-4); padding: 6px; border-radius: var(--radius-s);
    display: flex; align-items: center; transition: all .15s ease;
  }
  .btn-icon:hover { background: var(--line); color: var(--ink-2); }
  .btn-icon:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }

  /* Fields card */
  .fields-card {
    background: var(--panel); border-radius: var(--radius);
    border: 1px solid var(--line); box-shadow: var(--shadow-s);
    overflow: hidden;
  }
  .fields { margin: 0; display: flex; flex-direction: column; }
  .field {
    display: flex; flex-direction: column; gap: 5px;
    padding: 14px 20px; border-bottom: 1px solid var(--line);
  }
  .field:last-child { border-bottom: none; }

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
    padding: 3px 10px; border-radius: 999px; font-size: 12px; font-weight: 500;
  }

  .field-value { color: var(--ink); flex: 0 1 auto; }
  .totp-hint { font-size: 13px; color: var(--ink-3); font-style: italic; }

  .dd-pw { flex-wrap: wrap; gap: 10px; }
  .pw-value { display: flex; align-items: center; gap: 8px; }
  .pw-actions { display: flex; align-items: center; gap: 6px; }

  .pw-mask {
    font-family: inherit; letter-spacing: .2em;
    color: var(--ink-3); font-size: 18px;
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
    background: var(--panel-soft); border: 1px solid var(--line-strong); color: var(--ink-2);
    height: 28px; padding: 0 11px; border-radius: var(--radius-s);
    cursor: pointer; font-size: 12px; font-family: inherit; white-space: nowrap;
    transition: all .15s ease;
  }
  .btn-outline:hover { background: var(--accent-soft); border-color: var(--accent); color: var(--accent-ink); }
  .btn-outline:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
  .btn-outline:disabled { cursor: not-allowed; opacity: .45; }
  .btn-outline.copied { background: var(--success-soft); border-color: var(--success); color: var(--success); }
  .btn-outline.errored { background: var(--danger-soft); border-color: var(--danger); color: var(--danger); }

  .btn-copy-pw { white-space: nowrap; }

  .copy-btn {
    display: flex; align-items: center; gap: 4px;
    background: var(--panel-soft); border: 1px solid var(--line-strong); color: var(--ink-3);
    height: 24px; padding: 0 9px; border-radius: var(--radius-s);
    cursor: pointer; font-size: 11px; font-family: inherit; transition: all .15s ease;
  }
  .copy-btn:hover { background: var(--accent-soft); color: var(--accent-ink); border-color: var(--accent); }
  .copy-btn:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
  .copy-btn:disabled { cursor: not-allowed; opacity: .45; }
  .copy-btn.copied { background: var(--success-soft); border-color: var(--success); color: var(--success); }
  .copy-btn.errored { background: var(--danger-soft); border-color: var(--danger); color: var(--danger); }

  .link { color: var(--accent); text-decoration: none; }
  .link:hover { text-decoration: underline; }

  .field-empty { color: var(--ink-4); font-style: italic; font-size: 13px; }

  .meta {
    margin: 0; font-size: 11px; color: var(--ink-4); text-align: center; padding: 4px 0;
  }
</style>
