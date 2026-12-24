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

  type CopyKey = 'password' | 'username';
  let copyState = $state<Record<CopyKey, 'idle' | 'copying' | 'copied' | 'error'>>({
    password: 'idle',
    username: 'idle',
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

  async function confirmDelete() {
    if (confirm(`确认删除「${entry.title}」？此操作不可撤销。`)) {
      onDelete();
    }
  }
</script>

<article class="detail">
  <header class="detail-header">
    <h2 class="title">{entry.title || '(无标题)'}</h2>
    <button class="btn-icon" onclick={onClose} title="关闭">✕</button>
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
        <span class="pw-mask">••••••••</span>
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

  <div class="actions">
    <button class="btn-primary" onclick={onEdit}>编辑</button>
    <button class="btn-danger" onclick={confirmDelete}>删除</button>
  </div>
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
  .title { margin: 0; font-size: 1.3rem; flex: 1; word-break: break-word; }
  .btn-icon {
    background: none; border: none; cursor: pointer;
    color: #9ca3af; font-size: 1rem; padding: .2rem .4rem;
    border-radius: 4px;
  }
  .btn-icon:hover { background: #f1f5f9; color: #374151; }
  .fields { margin: 0; display: flex; flex-direction: column; gap: .8rem; }
  .field { display: flex; flex-direction: column; gap: .2rem; }
  dt { font-size: .78rem; font-weight: 600; color: #6b7280; text-transform: uppercase; letter-spacing: .04em; }
  dd {
    margin: 0; display: flex; align-items: center; gap: .5rem;
    font-size: .95rem; word-break: break-all;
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
    color: #6b7280; font-size: 1rem; padding: 0 .25rem;
    border-radius: 3px; transition: color .1s;
  }
  .copy-inline:hover { color: #2563eb; }
  .copy-inline.copied { color: #16a34a; }
  .copy-inline.errored { color: #dc2626; }
  .pw-mask { letter-spacing: .15em; color: #374151; }
  .btn-copy-pw {
    padding: .3rem .75rem; border: 1px solid #cbd5e1;
    border-radius: 5px; cursor: pointer; font-size: .82rem;
    background: #f8f9fa; transition: background .1s, color .1s;
  }
  .btn-copy-pw:hover { background: #e0e7ff; border-color: #2563eb; color: #2563eb; }
  .btn-copy-pw.copied { background: #dcfce7; border-color: #16a34a; color: #16a34a; }
  .btn-copy-pw.errored { background: #fee2e2; border-color: #dc2626; color: #dc2626; }
  a { color: #2563eb; text-decoration: none; word-break: break-all; }
  a:hover { text-decoration: underline; }
  .meta { font-size: .75rem; color: #9ca3af; margin: 0; }
  .actions { display: flex; gap: .6rem; margin-top: auto; }
  .btn-primary {
    background: #2563eb; color: #fff; border: none;
    padding: .45rem 1.1rem; border-radius: 5px; cursor: pointer; font-size: .9rem;
  }
  .btn-primary:hover { background: #1d4ed8; }
  .btn-danger {
    background: #fff; color: #dc2626; border: 1px solid #fca5a5;
    padding: .45rem 1.1rem; border-radius: 5px; cursor: pointer; font-size: .9rem;
  }
  .btn-danger:hover { background: #fee2e2; }
</style>
