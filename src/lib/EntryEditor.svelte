<script lang="ts">
  import { untrack } from 'svelte';
  import { api, type EntryInput, type EntryMeta, errMsg } from './api';
  import PasswordGenerator from './PasswordGenerator.svelte';

  let {
    entry,
    onSave,
    onCancel,
  }: {
    entry: EntryMeta | null; // null = new entry
    onSave: (newEntryId?: string) => void;
    onCancel: () => void;
  } = $props();

  let title = $state('');
  let username = $state('');
  let password = $state('');
  let url = $state('');
  let notes = $state('');
  let tags = $state<string[]>([]);
  let totpSecret = $state('');
  let clearTotp = $state(false); // true = send __CLEAR__ sentinel
  let tagDraft = $state('');
  let showPw = $state(false);
  let showGen = $state(false);
  let error = $state('');
  let saving = $state(false);

  // FIX-13: only reset the form when the entry *id* changes, not on every
  // field update (avoids silent wipeout of unsaved edits during loadEntries).
  $effect(() => {
    const id = entry?.id ?? null;  // track only id
    untrack(() => {
      title      = entry?.title    ?? '';
      username   = entry?.username ?? '';
      url        = entry?.url      ?? '';
      notes      = entry?.notes    ?? '';
      tags       = [...(entry?.tags ?? [])];
      clearTotp  = false;
      totpSecret = '';
      password   = '';
      // Load the TOTP secret separately — it is not part of EntryMeta.
      // Guard against stale async responses when the user switches entries
      // quickly (N13): only apply the result when the entry id hasn't changed.
      if (entry !== null && id !== null) {
        api.getTotpSecret(id).then(s => {
          if (entry?.id === id) totpSecret = s;
        }).catch(() => {});
      }
    });
  });

  let pwTrimmed = $derived(password.trim());
  let pwHasSpaces = $derived(entry !== null && password.length > 0 && pwTrimmed !== password);
  let pwEffectivelyEmpty = $derived(entry !== null && password.length > 0 && pwTrimmed === '');

  function commitTagDraft() {
    const parts = tagDraft.split(/[,，]/).map(t => t.trim()).filter(Boolean);
    for (const p of parts) {
      if (!tags.includes(p) && tags.length < 20) tags = [...tags, p];
    }
    tagDraft = '';
  }

  function onTagKeydown(e: KeyboardEvent) {
    if (e.key === 'Enter' || e.key === ',') {
      e.preventDefault();
      commitTagDraft();
    } else if (e.key === 'Backspace' && tagDraft === '' && tags.length > 0) {
      tags = tags.slice(0, -1);
    }
  }

  function removeTag(t: string) {
    tags = tags.filter(x => x !== t);
  }

  function handleClearTotp() {
    // Toggle: first click marks the secret for removal, second click undoes it (N14).
    if (clearTotp) {
      clearTotp = false;
    } else {
      clearTotp = true;
      totpSecret = '';
    }
  }

  async function submit(e: SubmitEvent) {
    e.preventDefault();
    error = '';
    if (!title.trim()) {
      error = '标题不能为空';
      return;
    }
    if (!entry && !pwTrimmed) {
      error = '密码不能为空';
      return;
    }
    if (entry && pwTrimmed.length > 0) {
      if (!confirm('确认修改密码？此操作不可撤销。')) return;
    }
    // R6/N12: empty totp = keep existing; explicit clear_totp flag = erase.
    const input: EntryInput = {
      title: title.trim(),
      kind: entry?.kind ?? 'login',
      username: username.trim(),
      password: pwTrimmed,
      url: url.trim(),
      totp_secret: clearTotp ? '' : totpSecret.trim(),
      clear_totp: clearTotp,
      notes,
      tags,
    };
    saving = true;
    try {
      if (entry) {
        await api.updateEntry(entry.id, input);
        onSave();
      } else {
        const meta = await api.addEntry(input);
        onSave(meta.id);
      }
    } catch (e) {
      error = errMsg(e);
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
      <input type="text" maxlength="200" bind:value={title} placeholder="如：GitHub" />
    </label>

    <label>
      <span>用户名</span>
      <input type="text" maxlength="200" bind:value={username} placeholder="登录名 / 邮箱" />
    </label>

    <label>
      <span>密码{entry ? '' : ' *'}</span>
      <div class="pw-row">
        <input
          type={showPw ? 'text' : 'password'}
          maxlength="1000"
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
      {#if entry}
        {#if pwEffectivelyEmpty}
          <p class="pw-hint warn">⚠ 全为空格，将视为留空（保持原密码不变）</p>
        {:else if pwHasSpaces}
          <p class="pw-hint warn">⚠ 首尾含空格，保存时会自动去除</p>
        {:else if pwTrimmed.length > 0}
          <p class="pw-hint ok">✓ 将更新密码</p>
        {:else}
          <p class="pw-hint muted">留空则保持原密码不变</p>
        {/if}
      {/if}
    </label>

    {#if showGen}
      <PasswordGenerator onUse={pw => { password = pw; showPw = true; showGen = false; }} />
    {/if}

    <label>
      <span>TOTP 密钥（可选）</span>
      <div class="pw-row">
        <input type="text" bind:value={totpSecret}
          placeholder={entry ? '留空保持原密钥' : 'Base32 密钥或 otpauth:// URI'}
          autocomplete="off"
          disabled={clearTotp}
        />
        {#if entry && (totpSecret || clearTotp)}
          <button type="button" class="btn-icon btn-danger-sm" onclick={handleClearTotp}
            title={clearTotp ? '撤销清除（保留原密钥）' : '清除 TOTP 密钥'}>
            {clearTotp ? '↩' : '🗑'}
          </button>
        {/if}
      </div>
      {#if clearTotp}
        <p class="pw-hint warn">⚠ 保存后将清除 TOTP 密钥（点 ↩ 可撤销）</p>
      {:else if entry}
        <p class="pw-hint muted">留空则保持原密钥不变</p>
      {/if}
    </label>

    <label>
      <span>网址</span>
      <input type="text" maxlength="500" bind:value={url} placeholder="https://…" />
    </label>

    <div class="field-tags">
      <span class="field-label">标签</span>
      <div class="tags-box">
        {#each tags as tag (tag)}
          <span class="tag">
            {tag}
            <button type="button" class="tag-x" onclick={() => removeTag(tag)} title="移除">×</button>
          </span>
        {/each}
        <input
          class="tag-input"
          type="text"
          placeholder={tags.length === 0 ? '输入后按回车添加' : ''}
          maxlength="30"
          bind:value={tagDraft}
          onkeydown={onTagKeydown}
          onblur={commitTagDraft}
        />
      </div>
    </div>

    <label>
      <span>备注</span>
      <textarea bind:value={notes} rows="4" placeholder="可选"></textarea>
    </label>

    {#if error}<p class="error">{error}</p>{/if}

    <div class="actions">
      <button type="submit" class="btn-primary" disabled={saving}>
        {saving ? '保存中…' : '保存'}
      </button>
      <button type="button" class="btn-secondary" disabled={saving} onclick={onCancel}>取消</button>
    </div>
  </form>
</article>

<style>
  .editor {
    flex: 1; padding: 1.75rem 2rem;
    overflow-y: auto;
  }
  h2 { margin: 0 0 1rem; font-size: 1.15rem; color: #1e293b; }
  form { display: flex; flex-direction: column; gap: .9rem; max-width: 26rem; }
  label { display: flex; flex-direction: column; gap: .25rem; font-size: .85rem; }
  label > span { color: #374151; font-weight: 600; }
  input, textarea {
    padding: .42rem .6rem; border: 1px solid #cbd5e1;
    border-radius: 6px; font-size: .9rem; font-family: inherit;
    background: #fff; outline: none; width: 100%; box-sizing: border-box;
    color: #1e293b;
    transition: border-color .1s, box-shadow .1s;
  }
  input:focus, textarea:focus {
    border-color: #2563eb;
    box-shadow: 0 0 0 2px rgba(37, 99, 235, .18);
  }
  input:disabled, textarea:disabled { opacity: .6; cursor: not-allowed; }
  textarea { resize: vertical; }
  .pw-row { display: flex; gap: .35rem; align-items: stretch; }
  .pw-row input { flex: 1; }
  .btn-icon {
    background: #f1f5f9; border: 1px solid #cbd5e1; border-radius: 6px;
    cursor: pointer; padding: 0 .55rem; font-size: .95rem;
    transition: background .1s;
  }
  .btn-icon:hover { background: #e0e7ff; }
  .btn-icon:focus-visible { outline: 2px solid #2563eb; outline-offset: 2px; }
  .btn-danger-sm { color: #dc2626; }
  .btn-danger-sm:hover { background: #fee2e2; }
  .actions { display: flex; gap: .6rem; }
  .field-tags { display: flex; flex-direction: column; gap: .25rem; font-size: .85rem; }
  .field-label { color: #374151; font-weight: 600; }
  .tags-box {
    display: flex; flex-wrap: wrap; gap: .3rem; align-items: center;
    border: 1px solid #cbd5e1; border-radius: 6px;
    padding: .3rem .4rem; background: #fff;
    cursor: text;
    transition: border-color .1s, box-shadow .1s;
  }
  .tags-box:focus-within {
    border-color: #2563eb;
    box-shadow: 0 0 0 2px rgba(37, 99, 235, .18);
  }
  .tag {
    display: inline-flex; align-items: center; gap: .2rem;
    background: #e0e7ff; color: #3730a3;
    padding: .12rem .35rem .12rem .5rem;
    border-radius: 999px; font-size: .78rem; font-weight: 500;
  }
  .tag-x {
    background: none; border: none; cursor: pointer; color: inherit;
    padding: 0; font-size: .9rem; line-height: 1;
  }
  .tag-x:hover { color: #dc2626; }
  .tag-input {
    border: none; outline: none; flex: 1; min-width: 8rem;
    padding: .1rem; font-size: .9rem; font-family: inherit; background: transparent;
  }
  .pw-hint { margin: .15rem 0 0; font-size: .78rem; }
  .pw-hint.muted  { color: #9ca3af; }
  .pw-hint.ok     { color: #16a34a; }
  .pw-hint.warn   { color: #d97706; }
  .btn-primary {
    background: #2563eb; color: #fff; border: none;
    padding: .42rem .95rem; border-radius: 6px; cursor: pointer; font-size: .9rem;
    transition: background .1s;
  }
  .btn-primary:hover { background: #1d4ed8; }
  .btn-primary:disabled { background: #93c5fd; cursor: not-allowed; opacity: .6; }
  .btn-primary:focus-visible { outline: 2px solid #2563eb; outline-offset: 2px; }
  .btn-secondary {
    background: #fff; border: 1px solid #cbd5e1; color: #374151;
    padding: .42rem .95rem; border-radius: 6px; cursor: pointer; font-size: .9rem;
    transition: background .1s;
  }
  .btn-secondary:hover { background: #f1f5f9; }
  .btn-secondary:disabled { cursor: not-allowed; opacity: .6; }
  .btn-secondary:focus-visible { outline: 2px solid #2563eb; outline-offset: 2px; }
  .error { color: #dc2626; font-size: .85rem; margin: 0; }
</style>
