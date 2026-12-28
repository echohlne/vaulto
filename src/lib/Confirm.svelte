<script lang="ts">
  let {
    message,
    confirmLabel = '确认',
    cancelLabel = '取消',
    danger = false,
    onConfirm,
    onCancel,
  }: {
    message: string;
    confirmLabel?: string;
    cancelLabel?: string;
    danger?: boolean;
    onConfirm: () => void;
    onCancel: () => void;
  } = $props();

  function handleKey(e: KeyboardEvent) {
    if (e.key === 'Escape') onCancel();
    if (e.key === 'Enter') onConfirm();
  }
</script>

<svelte:window onkeydown={handleKey} />

<!-- svelte-ignore a11y_click_events_have_key_events -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="overlay" onclick={onCancel}>
  <div class="dialog" onclick={e => e.stopPropagation()} role="dialog" aria-modal="true" tabindex="-1">
    <p class="message">{message}</p>
    <div class="actions">
      <button class="btn-cancel" onclick={onCancel}>{cancelLabel}</button>
      <button class={danger ? 'btn-confirm btn-danger' : 'btn-confirm'} onclick={onConfirm}>
        {confirmLabel}
      </button>
    </div>
  </div>
</div>

<style>
  .overlay {
    position: fixed; inset: 0;
    background: rgba(11, 18, 32, .45);
    backdrop-filter: blur(2px);
    display: flex; align-items: center; justify-content: center;
    z-index: 200;
  }
  .dialog {
    background: var(--panel);
    border-radius: var(--radius-l);
    box-shadow: var(--shadow-l);
    padding: 28px 28px 24px;
    width: 340px; max-width: 92vw;
    display: flex; flex-direction: column; gap: 20px;
  }
  .message {
    margin: 0;
    font-size: 14px; line-height: 1.6;
    color: var(--ink-2);
  }
  .actions {
    display: flex; justify-content: flex-end; gap: 8px;
  }
  .btn-cancel {
    background: none; border: 1px solid var(--line-strong);
    color: var(--ink-3);
    height: 34px; padding: 0 16px; border-radius: var(--radius-s);
    cursor: pointer; font-size: 13px; font-family: inherit;
    transition: all .15s ease;
  }
  .btn-cancel:hover { background: var(--bg); color: var(--ink-2); }
  .btn-cancel:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }

  .btn-confirm {
    background: var(--accent); color: #fff; border: none;
    height: 34px; padding: 0 20px; border-radius: var(--radius-s);
    cursor: pointer; font-size: 13px; font-weight: 600; font-family: inherit;
    transition: background .15s ease;
  }
  .btn-confirm:hover { background: var(--accent-hover); }
  .btn-confirm:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }

  .btn-confirm.btn-danger { background: var(--danger); }
  .btn-confirm.btn-danger:hover { background: #b91c1c; }
  .btn-confirm.btn-danger:focus-visible { outline-color: var(--danger); }
</style>
