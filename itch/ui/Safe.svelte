<script lang="ts">
  import type { Snippet } from "svelte";
  import { t } from "../../src/lib/i18n.svelte";
  import Icon from "../../src/components/Icon.svelte";

  /** Un fallo de la interfaz de itch.io se queda aquí dentro: el resto de la
   *  app sigue. `quiet`: sin cartel (diálogos y apartados). */
  let { children, quiet = false }: { children: Snippet; quiet?: boolean } = $props();
</script>

<svelte:boundary onerror={(e) => console.error("[itch]", e)}>
  {@render children()}
  {#snippet failed(e, reset)}
    {#if !quiet}
      <div class="page">
        <div class="empty">
          <Icon name="warn" />
          <p>{t("La pestaña de itch.io ha fallado. El resto de la tienda sigue funcionando.")}</p>
          <p class="muted selectable">{String(e)}</p>
          <button class="btn tonal" onclick={reset}>{t("Reintentar")}</button>
        </div>
      </div>
    {/if}
  {/snippet}
</svelte:boundary>
