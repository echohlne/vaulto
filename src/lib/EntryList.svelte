<script lang="ts">
  import type { EntryMeta } from './api';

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
      // Deduplicate tags per entry so a duplicated tag can never push the
      // same entry twice into one group (Svelte each-key duplicate crash).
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
    return `background: hsl(${hue},55%,88%); color: hsl(${hue},45%,32%);`;
  }

  function initial(title: string): string {
    return (title.trim()[0] ?? '?').toUpperCase();
  }
</script>

<aside class="list-panel">
  <div class="view-toggle">
    <button class={viewMode === 'flat' ? 'toggle-btn active' : 'toggle-btn'} onclick={() => (viewMode = 'flat')}>平铺</button>
    <button class={viewMode === 'grouped' ? 'toggle-btn active' : 'toggle-btn'} onclick={() => (viewMode = 'grouped')}>分组</button>
  </div>
  <div class="search-row">
    <input
      class="search"
      type="search"
      placeholder="搜索…"
      bind:value={search}
      bind:this={searchEl}
    />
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
            分组依据是<strong>条目标签</strong>：在新增 / 编辑条目的「标签」栏输入并回车即可添加，条目会自动出现在对应分组。
          </li>
        {/if}
        {#each groups as group}
          <li class="group-header">
            <button class="group-toggle" onclick={() => toggleCollapse(group.tag)}>
              <span class={['chevron', !collapsed.has(group.tag) && 'open'].filter(Boolean).join(' ')}>›</span>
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

  <button class="btn-add" onclick={onAdd}>＋ 新增条目</button>
</aside>

<style>
  .list-panel {
    width: 260px;
    min-width: 200px;
    border-right: 1px solid #e2e8f0;
    display: flex;
    flex-direction: column;
    background: #f8f9fa;
  }
  .view-toggle {
    display: flex; padding: .4rem .75rem; gap: .3rem;
    border-bottom: 1px solid #e2e8f0;
  }
  .toggle-btn {
    flex: 1; padding: .28rem .5rem; font-size: .78rem;
    border: 1px solid #cbd5e1; border-radius: 6px;
    background: #fff; cursor: pointer; color: #64748b;
    transition: background .1s, color .1s;
  }
  .toggle-btn:hover { background: #f1f5f9; }
  .toggle-btn:focus-visible { outline: 2px solid #2563eb; outline-offset: 1px; }
  .toggle-btn.active { background: #2563eb; color: #fff; border-color: #2563eb; }
  .search-row { padding: .6rem .75rem; border-bottom: 1px solid #e2e8f0; }
  .search {
    width: 100%; box-sizing: border-box;
    padding: .42rem .6rem; border: 1px solid #cbd5e1;
    border-radius: 6px; font-size: .875rem;
    background: #fff; outline: none;
    transition: border-color .1s, box-shadow .1s;
  }
  .search:focus {
    border-color: #2563eb;
    box-shadow: 0 0 0 2px rgba(37, 99, 235, .18);
  }
  .entries {
    list-style: none; margin: 0; padding: .3rem 0;
    flex: 1; overflow-y: auto;
    scrollbar-width: thin;
    scrollbar-color: #cbd5e1 transparent;
  }
  .entries::-webkit-scrollbar { width: 8px; }
  .entries::-webkit-scrollbar-thumb { background: #cbd5e1; border-radius: 4px; }
  .entries::-webkit-scrollbar-track { background: transparent; }
  .group-header {
    padding: 0;
  }
  .group-toggle {
    width: 100%; display: flex; align-items: center; gap: .4rem;
    padding: .35rem .75rem; background: none; border: none; cursor: pointer;
    text-align: left; border-bottom: 1px solid #e9ecef;
  }
  .group-toggle:hover { background: #eef2ff; }
  .group-toggle:focus-visible { outline: 2px solid #2563eb; outline-offset: -2px; }
  .chevron {
    display: inline-block; font-size: .85rem; color: #9ca3af;
    transition: transform .15s; transform: rotate(0deg);
  }
  .chevron.open { transform: rotate(90deg); }
  .group-name {
    font-size: .72rem; font-weight: 600; color: #94a3b8;
    text-transform: uppercase; letter-spacing: .06em; flex: 1;
  }
  .group-count {
    font-size: .72rem; color: #9ca3af;
    background: #e5e7eb; border-radius: 999px;
    padding: .05rem .4rem;
  }
  .entry-item {
    display: flex; align-items: center; gap: .55rem;
    padding: .6rem .75rem; cursor: pointer;
    border-left: 3px solid transparent;
    transition: background .1s;
  }
  .entry-item.entry-grouped { padding-left: 1.25rem; }
  .entry-item:focus-visible { outline: 2px solid #2563eb; outline-offset: -2px; }
  .entry-item:hover { background: #f1f5f9; }
  .entry-item.selected {
    background: #e0e7ff;
    border-left-color: #2563eb;
  }
  .avatar {
    width: 28px; height: 28px; flex-shrink: 0;
    border-radius: 50%;
    display: flex; align-items: center; justify-content: center;
    font-size: .75rem; font-weight: 700;
    user-select: none;
  }
  .entry-text {
    display: flex; flex-direction: column;
    min-width: 0;
  }
  .entry-title {
    font-size: .875rem; font-weight: 500;
    white-space: nowrap; overflow: hidden; text-overflow: ellipsis;
    color: #1e293b;
  }
  .entry-user {
    font-size: .75rem; color: #64748b;
    white-space: nowrap; overflow: hidden; text-overflow: ellipsis;
  }
  .empty {
    padding: 1.5rem .75rem; color: #9ca3af; font-size: .85rem; text-align: center;
  }
  .group-hint {
    margin: .5rem .75rem .2rem;
    padding: .55rem .7rem;
    background: #eff6ff; border: 1px solid #bfdbfe; border-radius: 8px;
    font-size: .77rem; color: #1e40af; line-height: 1.55;
    list-style: none;
  }
  .group-hint strong { font-weight: 700; }
  .btn-add {
    margin: .5rem .75rem .75rem;
    padding: .42rem .95rem; background: #2563eb; color: #fff;
    border: none; border-radius: 6px; cursor: pointer; font-size: .875rem;
    transition: background .1s;
  }
  .btn-add:hover { background: #1d4ed8; }
  .btn-add:focus-visible { outline: 2px solid #2563eb; outline-offset: 2px; }
</style>
