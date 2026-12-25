<script lang="ts">
  import type { Snippet } from "svelte";
  import { wishlist, type Wanted } from "../lib/wishlist.svelte";
  import Heart from "./Heart.svelte";

  /** Una tarjeta con su corazón en la esquina. El botón se crea al pasar por
   *  ella (o al llegar con el teclado): en una lista de cientos no pesa. */
  let { what, children }: { what: Wanted; children: Snippet } = $props();
  const on = $derived(wishlist.has(what.store, what.id));
  let near = $state(false);
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="wished" class:kept={on} onmouseenter={() => (near = true)} onfocusin={() => (near = true)}>
  {@render children()}
  {#if near || on}<Heart {what} card />{/if}
</div>

<style>
  .wished {
    position: relative;
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    min-width: 0;
  }
</style>
