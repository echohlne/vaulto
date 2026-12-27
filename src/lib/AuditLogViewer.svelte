<script lang="ts">
  import { api, type AuditLog, formatTs } from './api';

  let { onClose }: { onClose: () => void } = $props();

  let logs = $state<AuditLog[]>([]);
  let loading = $state(true);

  // ---- filters & pagination -----------------------------------------------
  let filterAction = $state('all');
  let filterDateFrom = $state('');
  let filterDateTo = $state('');
  const PAGE_SIZE = 20;
  let page = $state(1);

  const ACTION_LABELS: Record<string, string> = {
    vault_created:          '创建密码库',
    unlocked:               '解锁',
    locked:                 '手动锁定',
    auto_locked:            '自动锁定',
    entry_added:            '新增条目',
    entry_updated:          '编辑条目',
    entry_deleted:          '删除条目',
    password_copied:        '复制密码',
    username_copied:        '复制用户名',
    totp_copied:            '复制 TOTP 密钥',
    master_password_changed:'修改主密码',
    tag_renamed:            '重命名标签',
    tag_deleted:            '删除标签',
    exported:               '导出条目',
    imported:               '导入条目',
  };

  function actionLabel(code: string): string {
    // log.label is populated server-side for new events; fall back to the
    // local map for old vaults that pre-date the label field.
    return ACTION_LABELS[code] ?? code;
  }

  // For rows already loaded, prefer the stored label (server-side truth);
  // fall back to the local map so old vaults without the field still work.
  function rowLabel(log: AuditLog): string {
    return log.label || ACTION_LABELS[log.action] || log.action;
  }

  // Collect distinct action codes from the loaded logs for the filter dropdown.
  let actionOptions = $derived([
    { value: 'all', label: '全部操作' },
    ...Array.from(new Set(logs.map(l => l.action)))
      .sort()
      .map(a => ({ value: a, label: actionLabel(a) })),
  ]);

  // Parse a YYYY-MM-DD date string as local midnight (not UTC).
  function localDayStart(s: string): number {
    const [y, m, d] = s.split('-').map(Number);
    return new Date(y, m - 1, d).getTime();
  }
  function localDayEnd(s: string): number {
    const [y, m, d] = s.split('-').map(Number);
    return new Date(y, m - 1, d, 23, 59, 59, 999).getTime();
  }

  // All logs already in reverse-chronological order (newest first).
  let filtered = $derived.by(() => {
    let result = [...logs].reverse(); // newest first
    if (filterAction !== 'all') result = result.filter(l => l.action === filterAction);
    if (filterDateFrom) {
      const from = localDayStart(filterDateFrom);
      result = result.filter(l => {
        if (!l.ts.startsWith('unix:')) return true;
        return parseInt(l.ts.slice(5)) * 1000 >= from;
      });
    }
    if (filterDateTo) {
      const to = localDayEnd(filterDateTo);
      result = result.filter(l => {
        if (!l.ts.startsWith('unix:')) return true;
        return parseInt(l.ts.slice(5)) * 1000 <= to;
      });
    }
    return result;
  });

  let totalPages = $derived(Math.max(1, Math.ceil(filtered.length / PAGE_SIZE)));
  let pageLogs = $derived(filtered.slice((page - 1) * PAGE_SIZE, page * PAGE_SIZE));

  // Reset to page 1 when filters change.
  $effect(() => { filterAction; filterDateFrom; filterDateTo; page = 1; });

  $effect(() => {
    api.listAuditLogs().then(result => {
      logs = result;
      loading = false;
    }).catch(() => { loading = false; });
  });
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<!-- svelte-ignore a11y_click_events_have_key_events -->
<div class="modal-overlay" onclick={onClose} role="dialog" aria-modal="true" tabindex="-1">
  <div class="modal-card" onclick={e => e.stopPropagation()}>

    <div class="log-header">
      <h2>操作日志</h2>
      <button class="btn-close" onclick={onClose} title="关闭">✕</button>
    </div>

    <!-- Filter bar -->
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
      <p class="state-msg">加载中…</p>
    {:else if filtered.length === 0}
      <p class="state-msg">{ logs.length === 0 ? '暂无记录' : '无匹配记录' }</p>
    {:else}
      <!-- Table -->
      <div class="table-wrap">
        <table class="log-table">
          <thead>
            <tr>
              <th class="col-ts">操作时间</th>
              <th class="col-action">操作类型</th>
              <th class="col-detail">详情</th>
            </tr>
          </thead>
          <tbody>
            {#each pageLogs as log, i (log.ts + log.action + i)}
              <tr class="log-row">
                <td class="col-ts log-ts">{formatTs(log.ts)}</td>
                <td class="col-action">
                  <span class={['action-badge', `action-${log.action}`].join(' ')}>
                    {rowLabel(log)}
                  </span>
                </td>
                <td class="col-detail log-detail">{log.detail}</td>
              </tr>
            {/each}
          </tbody>
        </table>
      </div>

      <!-- Pagination -->
      {#if totalPages > 1}
        <div class="pagination">
          <button class="page-btn" disabled={page <= 1} onclick={() => page--}>‹</button>
          <span class="page-info">第 {page} / {totalPages} 页（共 {filtered.length} 条）</span>
          <button class="page-btn" disabled={page >= totalPages} onclick={() => page++}>›</button>
        </div>
      {:else}
        <p class="page-info-simple">共 {filtered.length} 条记录</p>
      {/if}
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
    background: #fff; border-radius: 12px;
    padding: 1.5rem 1.75rem; width: 52rem; max-width: 96vw;
    display: flex; flex-direction: column; gap: .85rem;
    box-shadow: 0 8px 40px rgba(0,0,0,.2);
    max-height: 85vh;
  }
  .log-header {
    display: flex; align-items: center; justify-content: space-between; flex-shrink: 0;
  }
  .log-header h2 { margin: 0; font-size: 1.1rem; color: #1e293b; }
  .btn-close {
    background: none; border: none; cursor: pointer;
    color: #94a3b8; font-size: 1rem; padding: .2rem .4rem; border-radius: 6px;
    transition: background .1s, color .1s;
  }
  .btn-close:hover { background: #f1f5f9; color: #374151; }
  .btn-close:focus-visible { outline: 2px solid #2563eb; outline-offset: 2px; }

  /* Filter bar */
  .filter-bar {
    display: flex; align-items: center; gap: .6rem; flex-wrap: wrap; flex-shrink: 0;
    padding: .5rem .75rem; background: #f8f9fa; border-radius: 8px;
    border: 1px solid #e2e8f0;
  }
  .filter-select {
    padding: .3rem .5rem; border: 1px solid #cbd5e1; border-radius: 6px;
    font-size: .82rem; background: #fff; outline: none; cursor: pointer;
  }
  .filter-select:focus { border-color: #2563eb; }
  .date-input {
    padding: .35rem .5rem; border: 1px solid #cbd5e1; border-radius: 6px;
    font-size: .82rem; background: #fff; outline: none;
    cursor: pointer; min-width: 7.5rem;
    color-scheme: light;
    transition: border-color .1s, box-shadow .1s;
  }
  .date-input:hover { border-color: #2563eb; }
  .date-input:focus {
    border-color: #2563eb;
    box-shadow: 0 0 0 2px rgba(37, 99, 235, .18);
  }
  .date-sep { color: #94a3b8; font-size: .82rem; }
  .filter-hint { font-size: .75rem; color: #94a3b8; white-space: nowrap; }
  .btn-clear {
    padding: .28rem .6rem; border: 1px solid #fca5a5; border-radius: 6px;
    background: #fff; color: #dc2626; font-size: .78rem; cursor: pointer;
    transition: background .1s;
  }
  .btn-clear:hover { background: #fee2e2; }

  /* Table */
  .table-wrap {
    overflow-y: auto; flex: 1;
    scrollbar-width: thin; scrollbar-color: #cbd5e1 transparent;
  }
  .table-wrap::-webkit-scrollbar { width: 8px; }
  .table-wrap::-webkit-scrollbar-thumb { background: #cbd5e1; border-radius: 4px; }
  .log-table {
    width: 100%; border-collapse: collapse; font-size: .82rem;
  }
  thead tr {
    border-bottom: 2px solid #e2e8f0; position: sticky; top: 0;
    background: #fff;
  }
  th {
    padding: .4rem .5rem; text-align: left;
    font-size: .72rem; font-weight: 700; color: #64748b;
    text-transform: uppercase; letter-spacing: .06em; white-space: nowrap;
  }
  .col-ts     { width: 11rem; }
  .col-action { width: 8rem; }
  .col-detail { }
  .log-row { border-bottom: 1px solid #f1f5f9; }
  .log-row:last-child { border-bottom: none; }
  .log-row:hover { background: #f8f9fa; }
  td { padding: .42rem .5rem; vertical-align: top; }
  .log-ts {
    font-family: ui-monospace, monospace; color: #9ca3af; white-space: nowrap;
  }
  .action-badge {
    display: inline-block; padding: .1rem .45rem; border-radius: 999px;
    font-size: .75rem; font-weight: 600; white-space: nowrap;
    background: #f1f5f9; color: #475569;
  }
  .action-badge.action-entry_deleted { background: #fee2e2; color: #991b1b; }
  .action-badge.action-entry_added { background: #dcfce7; color: #166534; }
  .action-badge.action-master_password_changed { background: #fef3c7; color: #92400e; }
  .action-badge.action-unlocked { background: #e0e7ff; color: #3730a3; }
  .log-detail { color: #64748b; word-break: break-word; }

  /* Pagination */
  .pagination {
    display: flex; align-items: center; justify-content: center; gap: .75rem;
    flex-shrink: 0; padding-top: .25rem;
  }
  .page-btn {
    padding: .3rem .7rem; border: 1px solid #cbd5e1; border-radius: 6px;
    background: #fff; cursor: pointer; font-size: .9rem; color: #374151;
    transition: background .1s;
  }
  .page-btn:hover:not(:disabled) { background: #f1f5f9; }
  .page-btn:disabled { opacity: .4; cursor: not-allowed; }
  .page-info { font-size: .82rem; color: #64748b; }
  .page-info-simple { font-size: .78rem; color: #9ca3af; margin: 0; text-align: right; flex-shrink: 0; }
  .state-msg { margin: 0; color: #9ca3af; font-size: .875rem; text-align: center; padding: 1.5rem 0; }
</style>
