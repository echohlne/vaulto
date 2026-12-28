<script lang="ts">
  import { api, type AuditLog, formatTs, filterLogs, errMsg } from './api';
  import Icon from './Icon.svelte';

  let { onClose }: { onClose: () => void } = $props();

  let logs = $state<AuditLog[]>([]);
  let loading = $state(true);
  let loadError = $state('');

  let filterAction = $state('all');
  let filterDateFrom = $state('');
  let filterDateTo = $state('');
  let pageSize = $state(20);
  let page = $state(1);

  function actionLabel(code: string): string {
    const map: Record<string, string> = {
      vault_created: '创建密码库', unlocked: '解锁', locked: '手动锁定',
      auto_locked: '自动锁定', entry_added: '新增条目', entry_updated: '编辑条目',
      entry_deleted: '删除条目', password_copied: '复制密码',
      username_copied: '复制用户名', totp_copied: '复制 TOTP 密钥',
      master_password_changed: '修改主密码', tag_renamed: '重命名标签',
      tag_deleted: '删除标签', exported: '导出条目', imported: '导入条目',
      backup_created: '自动备份',
    };
    return map[code] ?? code;
  }

  function rowLabel(log: AuditLog): string {
    return log.label || actionLabel(log.action);
  }

  function badgeClass(action: string): string {
    if (action === 'entry_added') return 'badge-success';
    if (action === 'entry_deleted') return 'badge-danger';
    if (action === 'master_password_changed') return 'badge-warn';
    return 'badge-accent';
  }

  let actionOptions = $derived([
    { value: 'all', label: '全部操作' },
    ...Array.from(new Set(logs.map(l => l.action)))
      .sort()
      .map(a => ({ value: a, label: actionLabel(a) })),
  ]);

  let filtered = $derived(filterLogs(logs, filterAction, filterDateFrom, filterDateTo));

  let totalPages = $derived(Math.max(1, Math.ceil(filtered.length / pageSize)));
  let pageLogs = $derived(filtered.slice((page - 1) * pageSize, page * pageSize));

  $effect(() => { filterAction; filterDateFrom; filterDateTo; pageSize; page = 1; });

  $effect(() => {
    api.listAuditLogs().then(result => {
      logs = result;
      loading = false;
    }).catch(e => {
      loadError = errMsg(e);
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
      <button class="btn-close" onclick={onClose} title="关闭">
        <Icon name="close" size={14} />
      </button>
    </div>

    <div class="filter-bar">
      <select class="filter-select" bind:value={filterAction}>
        {#each actionOptions as opt}
          <option value={opt.value}>{opt.label}</option>
        {/each}
      </select>
      <input class="date-input" type="date" bind:value={filterDateFrom} title="开始日期" />
      <span class="date-sep">—</span>
      <input class="date-input" type="date" bind:value={filterDateTo} title="结束日期" />
      {#if filterAction !== 'all' || filterDateFrom || filterDateTo}
        <button class="btn-clear" onclick={() => { filterAction = 'all'; filterDateFrom = ''; filterDateTo = ''; }}>
          清除筛选
        </button>
      {:else}
        <span class="filter-hint">选择后自动筛选</span>
      {/if}
    </div>

    {#if loading}
      <div class="state-msg"><p>加载中…</p></div>
    {:else if loadError}
      <div class="state-msg">
        <div class="empty-icon"><Icon name="shield" size={32} /></div>
        <p class="load-error">{loadError}</p>
        <button class="btn-retry" onclick={() => { loading = true; loadError = ''; api.listAuditLogs().then(r => { logs = r; loading = false; }).catch(e => { loadError = errMsg(e); loading = false; }); }}>重试</button>
      </div>
    {:else if filtered.length === 0}
      <div class="state-msg">
        <div class="empty-icon"><Icon name="shield" size={32} /></div>
        <p>{ logs.length === 0 ? '暂无记录' : '无匹配记录' }</p>
      </div>
    {:else}
      <div class="table-wrap">
        <table class="log-table">
          <thead>
            <tr>
              <th class="col-ts">时间</th>
              <th class="col-action">操作</th>
              <th class="col-detail">详情</th>
            </tr>
          </thead>
          <tbody>
            {#each pageLogs as log, i (log.ts + log.action + i)}
              <tr class="log-row">
                <td class="col-ts log-ts">{formatTs(log.ts)}</td>
                <td class="col-action">
                  <span class={['action-badge', badgeClass(log.action)].join(' ')}>
                    {rowLabel(log)}
                  </span>
                </td>
                <td class="col-detail log-detail">{log.detail}</td>
              </tr>
            {/each}
          </tbody>
        </table>
      </div>

      {#if totalPages > 1}
        <div class="pagination">
          <button class="page-btn" disabled={page <= 1} onclick={() => page--}>
            <Icon name="chevleft" size={14} />
          </button>
          <span class="page-info">第 {page} / {totalPages} 页（共 {filtered.length} 条）</span>
          <button class="page-btn" disabled={page >= totalPages} onclick={() => page++}>
            <Icon name="chevright" size={14} />
          </button>
          <select class="page-size-select" bind:value={pageSize} title="每页条数">
            <option value={20}>20条/页</option>
            <option value={50}>50条/页</option>
            <option value={100}>100条/页</option>
          </select>
        </div>
      {:else}
        <p class="page-info-simple">共 {filtered.length} 条记录</p>
      {/if}
    {/if}
  </div>
</div>

<style>
  .modal-card {
    padding: 24px 28px; width: 860px; max-width: 94vw;
    display: flex; flex-direction: column; gap: 16px;
    max-height: 88vh;
  }
  .log-header {
    display: flex; align-items: center; justify-content: space-between; flex-shrink: 0;
  }
  .log-header h2 { margin: 0; font-size: 15px; font-weight: 700; color: var(--ink); }
  .btn-close {
    background: none; border: none; cursor: pointer;
    color: var(--ink-4); padding: 6px; border-radius: var(--radius-s);
    display: flex; align-items: center;
    transition: all .15s ease;
  }
  .btn-close:hover { background: var(--bg); color: var(--ink-2); }
  .btn-close:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }

  .filter-bar {
    display: flex; align-items: center; gap: 8px; flex-wrap: wrap; flex-shrink: 0;
    padding: 10px 14px; background: var(--bg);
    border: 1px solid var(--line); border-radius: var(--radius-s);
  }
  .filter-select, .date-input {
    height: 32px; padding: 0 10px;
    border: 1px solid var(--line-strong); border-radius: var(--radius-s);
    font-size: 13px; font-family: inherit;
    background: var(--panel); outline: none; cursor: pointer; color: var(--ink);
    transition: border-color .15s ease;
  }
  .filter-select { min-width: 140px; }
  .filter-select:focus, .date-input:focus {
    border-color: var(--accent);
    box-shadow: 0 0 0 3px rgba(79, 70, 229, .18);
  }
  .date-sep { color: var(--ink-4); font-size: 12px; }
  .btn-clear {
    height: 32px; padding: 0 12px;
    border: 1px solid #fca5a5; border-radius: var(--radius-s);
    background: var(--panel); color: var(--danger);
    font-size: 12px; font-family: inherit; cursor: pointer;
    transition: background .15s ease;
  }
  .btn-clear:hover { background: var(--danger-soft); }
  .filter-hint { font-size: 12px; color: var(--ink-4); }

  .table-wrap {
    overflow-y: auto; flex: 1; min-height: 0;
    scrollbar-width: thin; scrollbar-color: var(--line-strong) transparent;
    border: 1px solid var(--line); border-radius: var(--radius-s);
  }
  .table-wrap::-webkit-scrollbar { width: 7px; }
  .table-wrap::-webkit-scrollbar-thumb { background: var(--line-strong); border-radius: 4px; }

  .log-table { width: 100%; border-collapse: collapse; font-size: 13px; }
  thead tr {
    border-bottom: 2px solid var(--line);
    position: sticky; top: 0; background: var(--panel-soft);
  }
  th {
    padding: 10px; text-align: left;
    font-size: 11px; font-weight: 700; color: var(--ink-4);
    text-transform: uppercase; letter-spacing: .07em; white-space: nowrap;
  }
  .col-ts { width: 110px; }
  .col-action { width: 130px; }
  .log-row { border-bottom: 1px solid var(--line); }
  .log-row:last-child { border-bottom: none; }
  .log-row:hover { background: var(--panel-soft); }
  td { padding: 10px; vertical-align: top; }
  .log-ts {
    font-family: ui-monospace, monospace; color: var(--ink-4);
    white-space: nowrap; font-size: 11px;
  }
  .action-badge {
    display: inline-block; padding: 2px 10px; border-radius: 999px;
    font-size: 11px; font-weight: 600; white-space: nowrap;
  }
  .badge-success { background: var(--success-soft); color: var(--success); }
  .badge-danger  { background: var(--danger-soft);  color: var(--danger);  }
  .badge-warn    { background: var(--warn-soft);     color: var(--warn-ink); }
  .badge-accent  { background: var(--accent-soft);   color: var(--accent-ink); }
  .log-detail { color: var(--ink-3); word-break: break-word; }

  .pagination {
    display: flex; align-items: center; justify-content: center; gap: 12px;
    flex-shrink: 0; padding-top: 4px;
  }
  .page-btn {
    display: flex; align-items: center; justify-content: center;
    width: 28px; height: 28px;
    border: 1px solid var(--line-strong); border-radius: var(--radius-s);
    background: var(--panel); cursor: pointer; color: var(--ink-2);
    transition: all .15s ease;
  }
  .page-btn:hover:not(:disabled) { background: var(--bg); border-color: var(--accent); color: var(--accent); }
  .page-btn:disabled { opacity: .4; cursor: not-allowed; }
  .page-size-select {
    height: 28px; padding: 0 6px;
    border: 1px solid var(--line-strong); border-radius: var(--radius-s);
    font-size: 12px; font-family: inherit;
    background: var(--panel); color: var(--ink-2); outline: none; cursor: pointer;
  }
  .page-info { font-size: 13px; color: var(--ink-3); }
  .page-info-simple { font-size: 12px; color: var(--ink-4); margin: 0; text-align: right; flex-shrink: 0; }

  .state-msg {
    display: flex; flex-direction: column; align-items: center; gap: 12px;
    padding: 48px 0; color: var(--ink-4); font-size: 14px;
  }
  .empty-icon { opacity: .3; color: var(--ink-3); }
  .load-error { color: var(--danger); font-size: 13px; margin: 0; }
  .btn-retry {
    height: 30px; padding: 0 16px;
    border: 1px solid var(--line-strong); border-radius: var(--radius-s);
    background: var(--panel-soft); color: var(--ink-2);
    font-size: 12px; font-family: inherit; cursor: pointer;
    transition: all .15s ease;
  }
  .btn-retry:hover { background: var(--accent-soft); border-color: var(--accent); color: var(--accent-ink); }
  .btn-retry:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
</style>
