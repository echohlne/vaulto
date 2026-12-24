<script lang="ts">
  import type { EntryMeta } from './api';

  let {
    entries,
    selectedId,
    onSelect,
    onAdd,
  }: {
    entries: EntryMeta[];
    selectedId: string | null;
    onSelect: (id: string) => void;
    onAdd: () => void;
  } = $props();

  let search = $state('');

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
    return `background: hsl(${hue},55%,88%); color: hsl(${hue},45%,32%);`;
  }

  function initial(title: string): string {
    return (title.trim()[0] ?? '?').toUpperCase();
  }
</script>

<aside class="list-panel">
  <div class="search-row">
    <input
      class="search"
      type="search"
      placeholder="搜索…"
      bind:value={search}
    />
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

  <button class="btn-add" onclick={onAdd}>＋ 新增条目</button>
</aside>

<style>
  .list-panel {
    width: 260px;
    min-width: 200px;
    border-right: 1px solid #e0e0e0;
    display: flex;
    flex-direction: column;
    background: #f8f9fa;
  }
  .search-row { padding: .6rem .75rem; border-bottom: 1px solid #e0e0e0; }
  .search {
    width: 100%; box-sizing: border-box;
    padding: .4rem .6rem; border: 1px solid #cbd5e1;
    border-radius: 5px; font-size: .875rem;
    background: #fff; outline: none;
  }
  .search:focus { border-color: #2563eb; }
  .entries {
    list-style: none; margin: 0; padding: .3rem 0;
    flex: 1; overflow-y: auto;
  }
  .entry-item {
    display: flex; align-items: center; gap: .55rem;
    padding: .55rem .75rem; cursor: pointer;
    border-left: 3px solid transparent;
    transition: background .1s;
    /* keyboard focus indicator replacing the removed role="button" */
  }
  .entry-item:focus-visible { outline: 2px solid #2563eb; outline-offset: -2px; }
  .entry-item:hover { background: #eef2ff; }
  .entry-item.selected {
    background: #e0e7ff;
    border-left-color: #2563eb;
  }
  .avatar {
    width: 24px; height: 24px; flex-shrink: 0;
    border-radius: 6px;
    display: flex; align-items: center; justify-content: center;
    font-size: .72rem; font-weight: 700;
    user-select: none;
  }
  .entry-text {
    display: flex; flex-direction: column;
    min-width: 0;
  }
  .entry-title {
    font-size: .875rem; font-weight: 500;
    white-space: nowrap; overflow: hidden; text-overflow: ellipsis;
  }
  .entry-user {
    font-size: .78rem; color: #6b7280;
    white-space: nowrap; overflow: hidden; text-overflow: ellipsis;
  }
  .empty {
    padding: 1.2rem .75rem; color: #9ca3af; font-size: .85rem; text-align: center;
  }
  .btn-add {
    margin: .5rem .75rem .75rem;
    padding: .45rem; background: #2563eb; color: #fff;
    border: none; border-radius: 6px; cursor: pointer; font-size: .875rem;
  }
  .btn-add:hover { background: #1d4ed8; }
</style>
