<script lang="ts">
  // Swiss monochrome architectural monogram with one flat muted-cobalt index bar.
  let { size = 28, animate = false }: { size?: number; animate?: boolean } = $props();
</script>

<svg
  class="logo"
  class:animate
  width={size}
  height={size}
  viewBox="0 0 64 64"
  fill="none"
  aria-hidden="true"
>
  <rect x="2" y="2" width="60" height="60" rx="12" fill="var(--logo-bg)" />
  <rect x="2.5" y="2.5" width="59" height="59" rx="11.5" stroke="var(--logo-frame)" stroke-width="1" />
  <rect class="bar-l" x="16" y="16" width="8" height="32" rx="1.5" fill="var(--logo-ink)" />
  <rect class="bar-r" x="40" y="16" width="8" height="32" rx="1.5" fill="var(--logo-ink)" />
  <rect class="bar-m" x="24" y="29" width="16" height="6" fill="var(--logo-accent)" />
</svg>

<style>
  .logo {
    display: block;
    flex: none;
  }

  .animate .bar-l {
    animation: fade-bar 260ms var(--ease-out) backwards;
  }
  .animate .bar-r {
    animation: fade-bar 260ms var(--ease-out) 60ms backwards;
  }
  .animate .bar-m {
    animation: fade-bar 260ms var(--ease-out) 120ms backwards;
  }

  @keyframes fade-bar {
    from {
      opacity: 0;
    }
  }
</style>
