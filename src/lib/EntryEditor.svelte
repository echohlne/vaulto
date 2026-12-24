<script lang="ts">
  import { api, type EntryInput, type EntryMeta } from './api';
  import PasswordGenerator from './PasswordGenerator.svelte';

  let {
    entry,
    onSave,
    onCancel,
  }: {
    entry: EntryMeta | null; // null = new entry
    onSave: () => void;
    onCancel: () => void;
  } = $props();

  let title = $state('');
  let username = $state('');
  let password = $state('');
  let url = $state('');
  let notes = $state('');
  let showPw = $state(false);
  let showGen = $state(false);
  let error = $state('');
  let saving = $state(false);

  // Populate fields when entry prop is set (new entry = null → empty form).
  $effect(() => {
    title    = entry?.title    ?? '';
    username = entry?.username ?? '';
    url      = entry?.url      ?? '';
    notes    = entry?.notes    ?? '';
    password = '';
  });

  async function submit(e: SubmitEvent) {
    e.preventDefault();
    error = '';
    if (!title.trim()) {
      error = '标题不能为空';
      return;
    }
    if (!entry && !password) {
      error = '密码不能为空';
      return;
    }
    const input: EntryInput = {
      title: title.trim(),
      username: username.trim(),
      password,
      url: url.trim(),
      notes,
    };
    saving = true;
    try {
      if (entry) {
        await api.updateEntry(entry.id, input);
      } else {
        await api.addEntry(input);
      }
      onSave();
    } catch (e) {
      error = String(e);
    } finally {
      saving = false;
    }
  }
</script>

<article class="editor">
  <h2>{entry ? '编辑条目' : '新增条目'}</h2>

  <form onsubmit={submit}>
    <label>
      <span>标题 *</span>
      <input type="text" bind:value={title} placeholder="如：GitHub" />
    </label>

    <label>
      <span>用户名</span>
      <input type="text" bind:value={username} placeholder="登录名 / 邮箱" />
    </label>

    <label>
      <span>密码 {entry ? '(留空表示不修改)' : '*'}</span>
      <div class="pw-row">
        <input
          type={showPw ? 'text' : 'password'}
          bind:value={password}
          placeholder={entry ? '留空保持原密码' : '密码'}
          autocomplete="new-password"
        />
        <button type="button" class="btn-icon" onclick={() => (showPw = !showPw)}
          title={showPw ? '隐藏' : '显示'}>
          {showPw ? '🙈' : '👁'}
        </button>
        <button type="button" class="btn-icon" onclick={() => (showGen = !showGen)}
          title="密码生成器">🎲</button>
      </div>
    </label>

    {#if showGen}
      <PasswordGenerator onUse={pw => { password = pw; showPw = true; showGen = false; }} />
    {/if}

    <label>
      <span>网址</span>
      <input type="text" bind:value={url} placeholder="https://…" />
    </label>

    <label>
      <span>备注</span>
      <textarea bind:value={notes} rows="4" placeholder="可选"></textarea>
    </label>

    {#if error}<p class="error">{error}</p>{/if}

    <div class="actions">
      <button type="submit" class="btn-primary" disabled={saving}>
        {saving ? '保存中…' : '保存'}
      </button>
      <button type="button" class="btn-secondary" onclick={onCancel}>取消</button>
    </div>
  </form>
</article>

<style>
  .editor {
    flex: 1; padding: 1.75rem 2rem;
    overflow-y: auto;
  }
  h2 { margin: 0 0 1rem; font-size: 1.15rem; }
  form { display: flex; flex-direction: column; gap: .9rem; max-width: 26rem; }
  label { display: flex; flex-direction: column; gap: .25rem; font-size: .85rem; }
  label > span { color: #374151; font-weight: 600; }
  input, textarea {
    padding: .45rem .6rem; border: 1px solid #cbd5e1;
    border-radius: 5px; font-size: .9rem; font-family: inherit;
    background: #fff; outline: none; width: 100%; box-sizing: border-box;
  }
  input:focus, textarea:focus { border-color: #2563eb; }
  textarea { resize: vertical; }
  .pw-row { display: flex; gap: .35rem; align-items: stretch; }
  .pw-row input { flex: 1; }
  .btn-icon {
    background: #f1f5f9; border: 1px solid #cbd5e1; border-radius: 5px;
    cursor: pointer; padding: 0 .55rem; font-size: .95rem;
  }
  .btn-icon:hover { background: #e0e7ff; }
  .actions { display: flex; gap: .6rem; }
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
  .error { color: #dc2626; font-size: .85rem; margin: 0; }
</style>
