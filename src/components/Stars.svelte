<script lang="ts">
  import { t } from "../lib/i18n.svelte";
  // Cinco estrellas con relleno parcial (4,3 → cuatro llenas y un tercio).
  let { value, size = 14 }: { value: number; size?: number } = $props();
  const pct = $derived(Math.max(0, Math.min(5, value)) * 20);
</script>

<span class="stars" style="font-size:{size}px" role="img" aria-label={t("{value} de 5 estrellas", { value: value.toFixed(1) })}>
  <span class="bg">★★★★★</span>
  <span class="fg" style="width:{pct}%">★★★★★</span>
</span>

<style>
  .stars {
    position: relative;
    display: inline-block;
    line-height: 1;
    letter-spacing: 1px;
    white-space: nowrap;
  }
  .bg {
    color: color-mix(in srgb, var(--on-surface) 18%, transparent);
  }
  .fg {
    position: absolute;
    inset: 0 auto 0 0;
    overflow: hidden;
    color: var(--tertiary, var(--primary));
  }
</style>
