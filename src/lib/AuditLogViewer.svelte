<script lang="ts">
  import { api, type AuditLog } from './api';

  let { onClose }: { onClose: () => void } = $props();

  let logs = $state<AuditLog[]>([]);
  let loading = $state(true);

  const ACTION_LABELS: Record<string, string> = {
    vault_created: '创建密码库',
    unlocked: '解锁',
    locked: '手动锁定',
    auto_locked: '自动锁定',
    entry_added: '新增条目',
    entry_updated: '编辑条目',
    entry_deleted: '删除条目',
    password_copied: '复制密码',
    username_copied: '复制用户名',
    master_password_changed: '修改主密码',
  };

  function actionLabel(code: string): string {
    return ACTION_LABELS[code] ?? code;
  }

  $effect(() => {
    api.listAuditLogs().then(result => {
      logs = [...result].reverse();
      loading = false;
    }).catch(() => {
      loading = false;
    });
  });
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<!-- svelte-ignore a11y_click_events_have_key_events -->
<div class="modal-overlay" onclick={onClose} role="dialog" aria-modal="true" tabindex="-1">
  <div class="modal-card" onclick={e => e.stopPropagation()}>
    <div class="log-header">
      <h2>操作日志</h2>
      <button class="btn-close" onclick={onClose}>✕</button>
    </div>

    {#if loading}
      <p class="state-msg">加载中…</p>
    {:else if logs.length === 0}
      <p class="state-msg">暂无记录</p>
    {:else}
      <ul class="log-list">
        {#each logs as log, i (log.ts + log.action + i)}
          <li class="log-row">
            <span class="log-ts">{log.ts}</span>
            <span class="log-action">{actionLabel(log.action)}</span>
            <span class="log-detail">{log.detail}</span>
          </li>
        {/each}
      </ul>
    {/if}
  </div>
</div>

<style>
  .modal-overlay {
    position: fixed; inset: 0;
    background: rgba(15, 23, 42, .45);
    backdrop-filter: blur(2px);
    display: flex; align-items: center; justify-content: center;
    z-index: 100;
  }
  .modal-card {
    background: #fff; border-radius: 10px;
    padding: 1.5rem 1.75rem; width: 36rem; max-width: 95vw;
    display: flex; flex-direction: column; gap: .8rem;
    box-shadow: 0 8px 30px rgba(0,0,0,.2);
    max-height: 80vh;
  }
  .log-header {
    display: flex; align-items: center; justify-content: space-between;
    flex-shrink: 0;
  }
  .log-header h2 { margin: 0; font-size: 1.1rem; color: #1e293b; }
  .btn-close {
    background: none; border: none; cursor: pointer;
    color: #94a3b8; font-size: 1rem; padding: .2rem .4rem; border-radius: 6px;
    transition: background .1s, color .1s;
  }
  .btn-close:hover { background: #f1f5f9; color: #374151; }
  .btn-close:focus-visible { outline: 2px solid #2563eb; outline-offset: 2px; }
  .state-msg { margin: 0; color: #9ca3af; font-size: .875rem; text-align: center; padding: 1rem 0; }
  .log-list {
    list-style: none; margin: 0; padding: 0;
    overflow-y: auto; flex: 1;
    scrollbar-width: thin;
    scrollbar-color: #cbd5e1 transparent;
  }
  .log-list::-webkit-scrollbar { width: 8px; }
  .log-list::-webkit-scrollbar-thumb { background: #cbd5e1; border-radius: 4px; }
  .log-list::-webkit-scrollbar-track { background: transparent; }
  .log-row {
    display: grid;
    grid-template-columns: 10rem 7rem 1fr;
    gap: .5rem;
    padding: .45rem .2rem;
    border-bottom: 1px solid #f1f5f9;
    font-size: .82rem;
    align-items: start;
  }
  .log-row:last-child { border-bottom: none; }
  .log-row:hover { background: #f8f9fa; }
  .log-ts {
    font-family: ui-monospace, monospace;
    color: #9ca3af; white-space: nowrap;
  }
  .log-action { font-weight: 600; color: #374151; white-space: nowrap; }
  .log-detail { color: #64748b; word-break: break-word; }
</style>
