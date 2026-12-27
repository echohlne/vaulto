<script lang="ts">
  // Shared brand mark — an inline SVG padlock so every surface (auth screens,
  // topbar) renders the identical icon instead of platform emoji fonts.
  let { size = 20 }: { size?: number } = $props();
</script>

<svg
  class="logo-mark"
  width={size}
  height={size}
  viewBox="0 0 24 24"
  fill="none"
  aria-hidden="true"
>
  <!-- shackle -->
  <path
    d="M7 10V7a5 5 0 0 1 10 0v3"
    stroke="currentColor"
    stroke-width="2"
    stroke-linecap="round"
  />
  <!-- body -->
  <rect x="4" y="10" width="16" height="11" rx="2.5" fill="currentColor" />
  <!-- keyhole -->
  <circle cx="12" cy="15.5" r="1.6" fill="var(--logo-bg, #1e293b)" />
</svg>

<style>
  .logo-mark {
    display: inline-block;
    vertical-align: middle;
  }
</style>
