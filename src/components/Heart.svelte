<script lang="ts">
  import { t } from "../lib/i18n.svelte";
  import { store } from "../lib/store.svelte";
  import { wishlist, type Wanted } from "../lib/wishlist.svelte";
  import Icon from "./Icon.svelte";

  /** Guardar en la lista de deseados. `card`: en la esquina de una tarjeta,
   *  donde solo sale al pasar por ella o si ya está guardado. */
  let { what, card = false }: { what: Wanted; card?: boolean } = $props();
  const on = $derived(wishlist.has(what.store, what.id));
  const label = $derived(on ? t("Quitar {name} de tus deseados", { name: what.name }) : t("Añadir {name} a tus deseados", { name: what.name }));
  let busy = false;
  async function toggle() {
    if (busy) return;
    busy = true;
    try {
      const added = await wishlist.toggle(what);
      store.showToast(added ? t("{name} está en tus deseados", { name: what.name }) : t("{name} ya no está en tus deseados", { name: what.name }));
    } catch (e) {
      store.showToast(String(e), "error");
    }
    busy = false;
  }
</script>

<button class="icon-btn heart" class:on class:card aria-pressed={on} title={on ? t("Quitar de deseados") : t("Añadir a deseados")} aria-label={label} onclick={toggle}><Icon name="heart" size={card ? 18 : 20} /></button>

<style>
  .heart.on {
    color: var(--error);
  }
  .heart.on :global(svg) {
    fill: currentColor;
  }
  .card {
    position: absolute;
    top: 8px;
    right: 8px;
    z-index: 2;
    width: 32px;
    height: 32px;
    background: var(--surface-container-highest);
    opacity: 0;
    pointer-events: none;
    transition: opacity var(--t-fast) var(--ease);
  }
  .card.on,
  .card:focus-visible,
  :global(html.pi .wished:hover) .card {
    opacity: 1;
    pointer-events: auto;
  }
  :global(html.pi) .card:hover {
    background: var(--surface-container-highest);
    color: var(--error);
  }
</style>
