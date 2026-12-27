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
  let viewMode = $state<'flat' | 'grouped'>('flat');
  let collapsed = $state(new Set<string>());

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

  /** Groups filtered entries by tag; entries with no tags go into 未分组. */
  let groups = $derived.by(() => {
    const tagMap = new Map<string, EntryMeta[]>();
    const untagged: EntryMeta[] = [];
    for (const e of filtered) {
      const tags = [...new Set(e.tags ?? [])];
      if (tags.length === 0) {
        untagged.push(e);
      } else {
        for (const tag of tags) {
          if (!tagMap.has(tag)) tagMap.set(tag, []);
          tagMap.get(tag)!.push(e);
        }
      }
    }
    const result: { tag: string; entries: EntryMeta[] }[] = [];
    for (const [tag, ents] of tagMap) result.push({ tag, entries: ents });
    result.sort((a, b) => a.tag.localeCompare(b.tag));
    if (untagged.length > 0) result.push({ tag: '未分组', entries: untagged });
    return result;
  });

  function toggleCollapse(tag: string) {
    const next = new Set(collapsed);
    if (next.has(tag)) next.delete(tag); else next.add(tag);
    collapsed = next;
  }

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
    <div class="view-toggle">
      <button class={viewMode === 'flat' ? 'toggle-btn active' : 'toggle-btn'} onclick={() => (viewMode = 'flat')}>平铺</button>
      <button class={viewMode === 'grouped' ? 'toggle-btn active' : 'toggle-btn'} onclick={() => (viewMode = 'grouped')}>分组</button>
    </div>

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
    {#if viewMode === 'flat'}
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
    {:else}
      {#if groups.length === 0}
        <li class="empty">{search ? '无匹配条目' : '密码库为空'}</li>
      {:else}
        {#if groups.length === 1 && groups[0].tag === '未分组' && !search}
          <li class="group-hint">
            <span class="group-hint-icon"><Icon name="shield" size={14} /></span>
            <span>分组依据是<strong>条目标签</strong>：在新增 / 编辑条目的「标签」栏输入并回车即可添加，条目会自动出现在对应分组。</span>
          </li>
        {/if}
        {#each groups as group}
          <li class="group-header">
            <button class="group-toggle" onclick={() => toggleCollapse(group.tag)}>
              <span class={['chevron', !collapsed.has(group.tag) && 'open'].filter(Boolean).join(' ')}>
                <Icon name="chevright" size={12} />
              </span>
              <span class="group-name">{group.tag}</span>
              <span class="group-count">{group.entries.length}</span>
            </button>
          </li>
          {#if !collapsed.has(group.tag)}
            {#each group.entries as entry (entry.id)}
              <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
              <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
              <li
                class={['entry-item', 'entry-grouped', selectedId === entry.id && 'selected'].filter(Boolean).join(' ')}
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
            {/each}
          {/if}
        {/each}
      {/if}
    {/if}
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

  .view-toggle {
    display: flex; gap: 4px;
    background: rgba(15, 23, 42, .05);
    border-radius: var(--radius-s); padding: 3px;
  }
  .toggle-btn {
    flex: 1; height: 28px; font-size: 12px; font-family: inherit;
    border: none; border-radius: 6px;
    background: transparent; cursor: pointer; color: var(--ink-3);
    transition: all .15s ease;
  }
  .toggle-btn:hover { color: var(--ink-2); }
  .toggle-btn:focus-visible { outline: 2px solid var(--accent); outline-offset: 1px; }
  .toggle-btn.active {
    background: var(--panel); color: var(--ink);
    box-shadow: var(--shadow-s); font-weight: 600;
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
  .entry-item.entry-grouped { padding-left: 28px; }
  .entry-item:focus-visible { outline: 2px solid var(--accent); outline-offset: -2px; }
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

  .group-header { padding: 0; }
  .group-toggle {
    width: 100%; display: flex; align-items: center; gap: 6px;
    height: 32px; padding: 0 12px 0 14px;
    background: none; border: none; cursor: pointer; font-family: inherit;
    text-align: left; border-radius: 0;
    transition: background .15s ease;
  }
  .group-toggle:hover { background: rgba(79, 70, 229, .05); }
  .group-toggle:focus-visible { outline: 2px solid var(--accent); outline-offset: -2px; }
  .chevron {
    display: inline-flex; color: var(--ink-4);
    transition: transform .15s ease; transform: rotate(0deg);
  }
  .chevron.open { transform: rotate(90deg); }
  .group-name {
    font-size: 12px; font-weight: 600; color: var(--ink-4);
    text-transform: uppercase; letter-spacing: .06em; flex: 1;
    white-space: nowrap; overflow: hidden; text-overflow: ellipsis;
  }
  .group-count {
    font-size: 11px; color: var(--ink-4);
    background: rgba(15, 23, 42, .06); border-radius: 999px;
    padding: 1px 7px;
  }

  .group-hint {
    margin: 4px 12px 8px;
    padding: 10px 12px;
    background: var(--accent-soft); border: 1px solid var(--accent-soft);
    border-radius: var(--radius-s);
    font-size: 12px; color: var(--accent-ink); line-height: 1.6;
    list-style: none;
    display: flex; gap: 8px; align-items: flex-start;
  }
  .group-hint-icon { color: var(--accent-ink); display: flex; margin-top: 2px; flex-shrink: 0; }
  .group-hint strong { font-weight: 700; }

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
