<script lang="ts">
  import { untrack } from 'svelte';
  import { api, type EntryInput, type EntryMeta, errMsg } from './api';
  import PasswordGenerator from './PasswordGenerator.svelte';
  import Icon from './Icon.svelte';
  import Confirm from './Confirm.svelte';

  let {
    entry,
    onSave,
    onCancel,
  }: {
    entry: EntryMeta | null; // null = new entry
    onSave: (newEntryId?: string) => void;
    onCancel: () => void;
  } = $props();

  /** Field length caps — mirror the backend validation limits in
   *  src-tauri/src/entry.rs (named consts there). Keep both sides in sync. */
  const LIMITS = {
    title: 200,
    username: 200,
    password: 1000,
    url: 500,
    tag: 30,
    tagsMax: 20,
  } as const;

  let title = $state('');
  let username = $state('');
  let password = $state('');
  let url = $state('');
  let notes = $state('');
  let tags = $state<string[]>([]);
  let totpSecret = $state('');
  let clearTotp = $state(false);
  let tagDraft = $state('');
  let showPw = $state(false);
  let showGen = $state(false);
  let error = $state('');
  let saving = $state(false);

  $effect(() => {
    const id = entry?.id ?? null;
    untrack(() => {
      title      = entry?.title    ?? '';
      username   = entry?.username ?? '';
      url        = entry?.url      ?? '';
      notes      = entry?.notes    ?? '';
      tags       = [...(entry?.tags ?? [])];
      clearTotp  = false;
      totpSecret = '';
      password   = '';
      if (entry !== null && id !== null && entry.has_totp) {
        api.getTotpSecret(id).then(s => {
          if (entry?.id === id) totpSecret = s;
        }).catch(() => {
          // Non-fatal: TOTP field stays empty; user can re-enter if needed.
        });
      }
    });
  });

  let pwTrimmed = $derived(password.trim());
  /** True when the raw password differs from its trimmed form — applies in both new and edit mode. */
  let pwHasEdgeSpaces = $derived(password.length > 0 && pwTrimmed !== password);
  /** True when the password field has content but it is all whitespace.
   *  Edit mode: treated as "leave unchanged". New mode: blocked (empty error). */
  let pwIsWhitespaceOnly = $derived(password.length > 0 && pwTrimmed === '');

  function commitTagDraft() {
    const parts = tagDraft.split(/[,，]/).map(t => t.trim()).filter(Boolean);
    for (const p of parts) {
      if (!tags.includes(p) && tags.length < LIMITS.tagsMax) tags = [...tags, p];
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
    if (clearTotp) {
      clearTotp = false;
    } else {
      clearTotp = true;
      totpSecret = '';
    }
  }

  let confirmOverwritePw = $state(false);
  let pendingInput = $state<EntryInput | null>(null);

  async function submit(e: SubmitEvent) {
    e.preventDefault();
    error = '';
    if (!title.trim()) { error = '标题不能为空'; return; }
    if (!entry && !pwTrimmed) { error = '密码不能为空'; return; }
    // Password is submitted VERBATIM (leading/trailing spaces are part of the
    // secret, matching backend import behavior). Whitespace-only input in edit
    // mode means "leave the existing password unchanged".
    const pwOut = pwIsWhitespaceOnly ? '' : password;
    const input: EntryInput = {
      title: title.trim(), kind: entry?.kind ?? 'login',
      username: username.trim(), password: pwOut,
      url: url.trim(), totp_secret: clearTotp ? '' : totpSecret.trim(),
      clear_totp: clearTotp, notes, tags,
    };
    if (entry && pwOut.length > 0) {
      pendingInput = input;
      confirmOverwritePw = true;
      return;
    }
    await doSave(input);
  }

  async function doSave(input: EntryInput) {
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
    <div class="field-group">
      <label class="label" for="f-title">标题 *</label>
      <input id="f-title" type="text" maxlength={LIMITS.title} bind:value={title} placeholder="如：GitHub" />
    </div>

    <div class="field-group">
      <label class="label" for="f-user">用户名</label>
      <input id="f-user" type="text" maxlength={LIMITS.username} bind:value={username} placeholder="登录名 / 邮箱" autocomplete="username" />
    </div>

    <div class="field-group">
      <label class="label" for="f-pw">密码{entry ? '' : ' *'}</label>
      <div class="pw-row">
        <input
          id="f-pw"
          type={showPw ? 'text' : 'password'}
          maxlength={LIMITS.password}
          bind:value={password}
          placeholder={entry ? '留空保持原密码' : '密码'}
          autocomplete="new-password"
        />
        <button type="button" class="pw-row-btn" onclick={() => (showPw = !showPw)}
          title={showPw ? '隐藏密码' : '显示密码'}>
          {#if showPw}<Icon name="eyeoff" size={14} />{:else}<Icon name="eye" size={14} />{/if}
        </button>
        <button type="button" class="pw-row-btn" onclick={() => (showGen = !showGen)}
          title="密码生成器"><Icon name="dice" size={14} /></button>
      </div>
      {#if pwIsWhitespaceOnly}
          <p class="hint warn">{entry ? '全为空格，将视为留空（保持原密码不变）' : '密码不能全为空格'}</p>
        {:else if pwHasEdgeSpaces}
          <p class="hint warn">首尾含空格，保存时会自动去除</p>
        {:else if entry && pwTrimmed.length > 0}
          <p class="hint ok">将更新密码</p>
        {:else if entry}
          <p class="hint muted">留空则保持原密码不变</p>
        {/if}
    </div>

    {#if showGen}
      <div class="gen-panel">
        <PasswordGenerator onUse={pw => { password = pw; showPw = true; showGen = false; }} />
      </div>
    {/if}

    <div class="field-group">
      <label class="label" for="f-totp">TOTP 密钥（可选）</label>
      <div class="pw-row">
        <input id="f-totp" type="text" bind:value={totpSecret}
          placeholder={entry ? '留空保持原密钥' : 'Base32 密钥或 otpauth:// URI'}
          autocomplete="off"
          disabled={clearTotp}
        />
        {#if entry && (totpSecret || clearTotp)}
          <button type="button" class={['pw-row-btn', clearTotp && 'active-undo'].join(' ')}
            onclick={handleClearTotp}
            title={clearTotp ? '撤销清除（保留原密钥）' : '清除 TOTP 密钥'}>
            {#if clearTotp}<Icon name="undo" size={14} />{:else}<Icon name="trash" size={14} />{/if}
          </button>
        {/if}
      </div>
      {#if clearTotp}
        <p class="hint warn">保存后将清除 TOTP 密钥（点 ↩ 可撤销）</p>
      {:else if entry}
        <p class="hint muted">留空则保持原密钥不变</p>
      {/if}
    </div>

    <div class="field-group">
      <label class="label" for="f-url">网址</label>
      <input id="f-url" type="text" maxlength={LIMITS.url} bind:value={url} placeholder="https://…" />
    </div>

    <div class="field-group">
      <span class="label">标签</span>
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
          maxlength={LIMITS.tag}
          bind:value={tagDraft}
          onkeydown={onTagKeydown}
          onblur={commitTagDraft}
        />
      </div>
    </div>

    <div class="field-group">
      <label class="label" for="f-notes">备注</label>
      <textarea id="f-notes" bind:value={notes} rows="4" placeholder="可选"></textarea>
    </div>

    {#if error}<p class="form-error">{error}</p>{/if}

    <div class="form-actions">
      <button type="submit" class="btn-primary" disabled={saving}>
        {#if saving}<span class="spinner spinner-dark" aria-hidden="true"></span>{/if}
        {saving ? '保存中…' : '保存'}
      </button>
      <button type="button" class="btn-ghost" disabled={saving} onclick={onCancel}>取消</button>
    </div>
  </form>

  {#if confirmOverwritePw}
    <Confirm
      message="将立即覆盖该条目的原密码。"
      confirmLabel="覆盖"
      cancelLabel="取消"
      danger={true}
      onConfirm={() => { confirmOverwritePw = false; if (pendingInput) doSave(pendingInput); }}
      onCancel={() => { confirmOverwritePw = false; pendingInput = null; }}
    />
  {/if}
</article>

<style>
  .editor {
    flex: 1; padding: 24px 32px;
    overflow-y: auto;
    scrollbar-width: thin; scrollbar-color: var(--line-strong) transparent;
  }
  .editor::-webkit-scrollbar { width: 7px; }
  .editor::-webkit-scrollbar-thumb { background: var(--line-strong); border-radius: 4px; }

  h2 {
    margin: 0 0 20px; font-size: 16px; font-weight: 700; color: var(--ink);
  }
  form { display: flex; flex-direction: column; gap: 16px; max-width: 420px; }

  .field-group { display: flex; flex-direction: column; gap: 6px; }
  .label {
    font-size: 12px; font-weight: 600; color: var(--ink-2);
    text-transform: uppercase; letter-spacing: .05em;
  }
  input, textarea {
    height: 36px; padding: 0 12px;
    border: 1px solid var(--line-strong); border-radius: var(--radius-s);
    font-size: 13px; font-family: inherit;
    background: var(--panel); color: var(--ink);
    outline: none; width: 100%; box-sizing: border-box;
    transition: border-color .15s ease, box-shadow .15s ease;
  }
  input:focus, textarea:focus {
    border-color: var(--accent);
    box-shadow: 0 0 0 3px rgba(79, 70, 229, .18);
  }
  input:disabled { opacity: .45; cursor: not-allowed; }
  textarea { height: auto; padding: 8px 12px; resize: vertical; }

  .pw-row { display: flex; gap: 6px; align-items: center; }
  .pw-row input { flex: 1; }

  .pw-row-btn {
    display: flex; align-items: center; justify-content: center;
    width: 36px; height: 36px; flex-shrink: 0;
    background: var(--panel-soft); border: 1px solid var(--line-strong);
    border-radius: var(--radius-s); cursor: pointer; color: var(--ink-3);
    transition: all .15s ease;
  }
  .pw-row-btn:hover { background: var(--bg); border-color: var(--accent); color: var(--accent); }
  .pw-row-btn:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
  .pw-row-btn.active-undo {
    background: var(--success-soft); border-color: var(--success); color: var(--success);
  }

  .gen-panel {
    border: 1px solid var(--line); border-radius: var(--radius);
    padding: 16px; background: var(--panel-soft);
  }

  .hint { margin: 4px 0 0; font-size: 12px; }
  .hint.muted { color: var(--ink-4); }
  .hint.ok { color: var(--success); }
  .hint.warn { color: var(--warn-ink); }

  /* Tags */
  .tags-box {
    display: flex; flex-wrap: wrap; gap: 6px; align-items: center;
    min-height: 36px;
    border: 1px solid var(--line-strong); border-radius: var(--radius-s);
    padding: 4px 8px; background: var(--panel); cursor: text;
    transition: border-color .15s ease, box-shadow .15s ease;
  }
  .tags-box:focus-within {
    border-color: var(--accent);
    box-shadow: 0 0 0 3px rgba(79, 70, 229, .18);
  }
  .tag {
    display: inline-flex; align-items: center; gap: 4px;
    background: var(--accent-soft); color: var(--accent-ink);
    padding: 2px 8px; border-radius: 999px;
    font-size: 12px; font-weight: 500;
  }
  .tag-x {
    background: none; border: none; cursor: pointer;
    color: var(--accent-ink); padding: 0; font-size: 14px; line-height: 1;
  }
  .tag-x:hover { color: var(--danger); }
  .tag-input {
    border: none; outline: none; flex: 1; min-width: 80px;
    padding: 2px 0; height: auto;
    font-size: 13px; font-family: inherit; background: transparent;
  }

  .form-error { margin: 0; font-size: 12px; color: var(--danger); }

  .form-actions { display: flex; gap: 8px; }
  .btn-primary {
    display: flex; align-items: center; gap: 6px;
    background: var(--accent); color: #fff; border: none;
    height: 36px; padding: 0 20px; border-radius: var(--radius-s);
    cursor: pointer; font-size: 13px; font-weight: 600; font-family: inherit;
    transition: background .15s ease;
  }
  .btn-primary:hover { background: var(--accent-hover); }
  .btn-primary:disabled { opacity: .5; cursor: not-allowed; }
  .btn-primary:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }

  .btn-ghost {
    background: none; border: 1px solid var(--line-strong); color: var(--ink-3);
    height: 36px; padding: 0 16px; border-radius: var(--radius-s);
    cursor: pointer; font-size: 13px; font-family: inherit;
    transition: all .15s ease;
  }
  .btn-ghost:hover { background: var(--bg); color: var(--ink-2); }
  .btn-ghost:disabled { cursor: not-allowed; opacity: .45; }

  /* .spinner / .spinner-dark / @keyframes spin live in theme.css (global). */
</style>
