<script lang="ts">
  // Inline SVG icon set (lucide-style stroke icons) — replaces emoji glyphs so
  // every surface renders identical, themeable vector icons.
  const paths: Record<string, string> = {
    edit: 'M12 20h9 M16.5 3.5a2.1 2.1 0 0 1 3 3L7 19l-4 1 1-4Z',
    trash: 'M3 6h18 M8 6V4h8v2 M6 6l1 14h10l1-14',
    close: 'M18 6 6 18 M6 6l12 12',
    eye: 'M2 12s3.5-7 10-7 10 7 10 7-3.5 7-10 7-10-7-10-7Z M12 15a3 3 0 1 0 0-6 3 3 0 0 0 0 6Z',
    eyeoff: 'M3 3l18 18 M10.6 10.6a3 3 0 0 0 4.2 4.2 M9.9 5.2A10.9 10.9 0 0 1 12 5c6.5 0 10 7 10 7a17.5 17.5 0 0 1-2.9 3.9 M6.1 6.1A17 17 0 0 0 2 12s3.5 7 10 7c1.4 0 2.7-.3 3.8-.8',
    dice: 'M3 3h18v18H3Z M8 8h.01 M16 8h.01 M8 16h.01 M16 16h.01 M12 12h.01',
    undo: 'M9 14 4 9l5-5 M4 9h10a6 6 0 0 1 0 12h-3',
    search: 'M11 19a8 8 0 1 0 0-16 8 8 0 0 0 0 16Z M21 21l-4.3-4.3',
    plus: 'M12 5v14 M5 12h14',
    shield: 'M12 22s8-4 8-10V5l-8-3-8 3v7c0 6 8 10 8 10Z',
    chevleft: 'M15 18l-6-6 6-6',
    chevright: 'M9 18l6-6-6-6',
    copy: 'M9 9h11v11H9Z M5 15H4V4h11v1',
  };
  let { name, size = 16 }: { name: string; size?: number } = $props();
  const d = $derived(paths[name] ?? '');
</script>

<svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor"
  stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
  <path d={d} />
</svg>
