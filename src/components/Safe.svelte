<script lang="ts">
  import type { Component, Snippet } from "svelte";
  import { t } from "../lib/i18n.svelte";
  import { api } from "../lib/api";
  import { store } from "../lib/store.svelte";
  import Icon from "./Icon.svelte";

  /** Un fallo de lo que hay dentro se queda dentro: el resto de la app sigue.
   *  `quiet`: sin cartel. `load`: un componente que solo se carga al usarlo. */
  let { name, quiet = false, children, load, props = {} }: { name: string; quiet?: boolean; children?: Snippet; load?: () => Promise<{ default: Component<any> }>; props?: Record<string, unknown> } = $props();

  // Un tropiezo suelto se arregla volviendo a montarlo; si se repite, el cartel.
  let last = 0;
  function failedOnce(e: unknown, reset: () => void) {
    console.error(`[${name}]`, e);
    api.noteUi(`${name}: ${e instanceof Error ? `${e.message}\n${e.stack ?? ""}` : String(e)}`).catch(() => {});
    if (Date.now() - last > 5000) setTimeout(reset);
    last = Date.now();
  }
</script>

{#snippet broken(e: unknown, reset?: () => void)}
  {#if !quiet}
    <div class="page">
      <div class="empty">
        <Icon name="warn" />
        <p>{t("{name} ha fallado. El resto de la tienda sigue funcionando.", { name })}</p>
        <p class="muted selectable">{String(e)}</p>
        {#if reset}<button class="btn tonal" onclick={reset}>{t("Reintentar")}</button>{/if}
        <button class="btn text" onclick={() => store.openJournal()}><Icon name="folder" size={18} />{t("Abrir el registro")}</button>
      </div>
    </div>
  {/if}
{/snippet}

<svelte:boundary onerror={failedOnce}>
  {#if load}
    {#await load() then m}
      <m.default {...props} />
    {:catch e}{@render broken(e)}{/await}
  {:else}{@render children?.()}{/if}
  {#snippet failed(e, reset)}{@render broken(e, reset)}{/snippet}
</svelte:boundary>
