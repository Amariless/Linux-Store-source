<script lang="ts">
  import { t } from "../lib/i18n.svelte";
  import { SOURCE_SHORT } from "../lib/format";
  import { store } from "../lib/store.svelte";
  import type { SourceKind } from "../lib/api";
  /** `all`: también las quitadas en Ajustes (en Instaladas siguen estando). */
  let { all = false }: { all?: boolean } = $props();
  const available = $derived(store.env?.sources.filter((s) => s.available && (all || !store.isHidden(s.kind))) ?? []);
  function toggle(k: SourceKind) {
    store.sources = store.sources.includes(k) ? store.sources.filter((x) => x !== k) : [k];
  }
</script>

{#if available.length > 1}
  <div class="chips">
    <button class="chip" class:on={store.sources.length === 0} aria-pressed={store.sources.length === 0} onclick={() => (store.sources = [])}>{t("Todas las fuentes")}</button>
    {#each available as s}
      <button class="chip" class:on={store.sources.includes(s.kind)} aria-pressed={store.sources.includes(s.kind)} onclick={() => toggle(s.kind)} title={s.label}>
        {SOURCE_SHORT[s.kind]}
        {#if s.status.state === "loading"}<span class="dot" aria-hidden="true"></span><span class="sr-only">{t("(cargando)")}</span>{/if}
      </button>
    {/each}
  </div>
{/if}

<style>
  .dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--primary);
    animation: pulse 1s ease-in-out infinite alternate;
  }
  @keyframes pulse {
    to {
      opacity: 0.2;
    }
  }
</style>
