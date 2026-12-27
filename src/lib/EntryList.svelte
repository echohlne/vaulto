<script lang="ts">
  import type { EntryMeta } from './api';
  import Icon from './Icon.svelte';

  let {
    entries,
    selectedId,
    onSelect,
    onAdd,
    focusSearch = $bindable(0),
  }: {
    entries: EntryMeta[];
    selectedId: string | null;
    onSelect: (id: string) => void;
    onAdd: () => void;
    focusSearch?: number;
  } = $props();

  let search = $state('');
  let searchEl = $state<HTMLInputElement | null>(null);

  $effect(() => {
    if (focusSearch > 0) searchEl?.focus();
  });

  let filtered = $derived(
    search.trim() === ''
      ? entries
      : entries.filter(e =>
          e.title.toLowerCase().includes(search.toLowerCase()) ||
          e.username.toLowerCase().includes(search.toLowerCase()) ||
          (e.url ?? '').toLowerCase().includes(search.toLowerCase()) ||
          (e.tags ?? []).some(t => t.toLowerCase().includes(search.toLowerCase()))
        )
  );

  /** Deterministic hue from a string — same title always gets same colour. */
  function titleHue(title: string): number {
    let h = 0;
    for (let i = 0; i < title.length; i++) {
      h = (h * 31 + title.charCodeAt(i)) & 0xffff;
    }
    return h % 360;
  }

  function avatarStyle(title: string): string {
    const hue = titleHue(title);
    return `background: hsl(${hue} 55% 90%); color: hsl(${hue} 45% 32%);`;
  }

  function initial(title: string): string {
    return (title.trim()[0] ?? '?').toUpperCase();
  }
</script>

<aside class="list-panel">
  <div class="panel-top">
    <div class="search-wrap">
      <span class="search-icon"><Icon name="search" size={14} /></span>
      <input
        class="search"
        type="search"
        placeholder="搜索…"
        bind:value={search}
        bind:this={searchEl}
      />
    </div>
  </div>

  <ul class="entries">
    {#each filtered as entry (entry.id)}
      <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
      <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
      <li
        class={['entry-item', selectedId === entry.id && 'selected'].filter(Boolean).join(' ')}
        tabindex="0"
        onclick={() => onSelect(entry.id)}
        onkeydown={e => e.key === 'Enter' && onSelect(entry.id)}
      >
        <span class="avatar" style={avatarStyle(entry.title)} aria-hidden="true">
          {initial(entry.title)}
        </span>
        <div class="entry-text">
          <span class="entry-title">{entry.title || '(无标题)'}</span>
          <span class="entry-user">{entry.username || ''}</span>
        </div>
      </li>
    {:else}
      <li class="empty">
        {search ? '无匹配条目' : '密码库为空'}
      </li>
    {/each}
  </ul>

  <button class="btn-add" onclick={onAdd}>
    <Icon name="plus" size={14} />
    新增条目
  </button>
</aside>

<style>
  .list-panel {
    width: 260px; min-width: 200px;
    border-right: 1px solid var(--line);
    display: flex; flex-direction: column;
    background: var(--bg);
  }

  .panel-top {
    display: flex; flex-direction: column; gap: 8px;
    padding: 12px; border-bottom: 1px solid var(--line);
  }

  .search-wrap { position: relative; display: flex; }
  .search-icon {
    position: absolute; left: 10px; top: 50%; transform: translateY(-50%);
    color: var(--ink-4); display: flex; pointer-events: none;
  }
  .search {
    width: 100%; height: 34px;
    padding: 0 10px 0 30px;
    border: 1px solid var(--line); border-radius: var(--radius-s);
    font-size: 13px; font-family: inherit; outline: none;
    background: var(--panel); color: var(--ink);
    transition: border-color .15s ease, box-shadow .15s ease;
  }
  .search:focus {
    border-color: var(--accent);
    box-shadow: 0 0 0 3px rgba(79, 70, 229, .18);
  }
  .search::placeholder { color: var(--ink-4); }

  .entries {
    list-style: none; margin: 0; padding: 8px 0;
    flex: 1; overflow-y: auto;
    scrollbar-width: thin; scrollbar-color: var(--line-strong) transparent;
  }
  .entries::-webkit-scrollbar { width: 7px; }
  .entries::-webkit-scrollbar-thumb { background: var(--line-strong); border-radius: 4px; }
  .entries::-webkit-scrollbar-track { background: transparent; }

  .entry-item {
    display: flex; align-items: center; gap: 10px;
    height: 48px; padding: 0 12px; cursor: pointer;
    border-left: 3px solid transparent; border-radius: 0;
    transition: background .15s ease;
  }
  .entry-item:hover { background: rgba(79, 70, 229, .06); }
  .entry-item.selected {
    background: var(--accent-soft);
    border-left-color: var(--accent);
  }

  .avatar {
    width: 32px; height: 32px; flex-shrink: 0;
    border-radius: 50%;
    display: flex; align-items: center; justify-content: center;
    font-size: 11px; font-weight: 500;
    user-select: none;
  }
  .entry-text { display: flex; flex-direction: column; min-width: 0; }
  .entry-title {
    font-size: 14px; font-weight: 500;
    white-space: nowrap; overflow: hidden; text-overflow: ellipsis;
    color: var(--ink);
  }
  .entry-user {
    font-size: 12px; color: var(--ink-3);
    white-space: nowrap; overflow: hidden; text-overflow: ellipsis;
  }

  .empty {
    padding: 32px 16px; color: var(--ink-4); font-size: 13px; text-align: center;
  }

  .btn-add {
    margin: 8px 12px;
    height: 36px; width: calc(100% - 24px);
    background: var(--accent); color: #fff; border: none;
    border-radius: var(--radius-s); cursor: pointer;
    font-size: 13px; font-weight: 600; font-family: inherit;
    display: flex; align-items: center; justify-content: center; gap: 6px;
    transition: background .15s ease;
    flex-shrink: 0;
  }
  .btn-add:hover { background: var(--accent-hover); }
  .btn-add:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
</style>
