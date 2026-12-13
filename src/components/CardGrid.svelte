<script lang="ts">
  import type { AppEntry } from "../lib/api";
  import AppCard from "./AppCard.svelte";

  /** `offset`: tarjetas que ya hay encima en la página (la cascada de
   *  entrada sigue desde ahí en vez de empezar otra vez a la vez). */
  let { items, offset = 0 }: { items: AppEntry[]; offset?: number } = $props();

  // Render progresivo: las primeras tarjetas (las que se ven) salen ya, con su
  // animación de entrada; el resto se añade después, por tandas y sin
  // animación (quedan fuera de la vista), cuando la entrada ya ha terminado
  // para no quitarle fotogramas.
  const FIRST = 24;
  const STEP = 8;
  let limit = $state(FIRST);
  let firstKey = "";
  $effect(() => {
    const k = items[0] ? items[0].source + items[0].id : "";
    const n = items.length;
    if (k !== firstKey) {
      firstKey = k;
      limit = FIRST;
    }
    let timer: ReturnType<typeof setTimeout>;
    const grow = () => {
      if (limit < n) {
        limit = Math.min(n, limit + STEP);
        timer = setTimeout(grow, 16);
      }
    };
    timer = setTimeout(grow, limit === FIRST ? 520 : 0);
    return () => clearTimeout(timer);
  });
  const shown = $derived(items.length > limit ? items.slice(0, limit) : items);
</script>

<div class="grid">
  {#each shown as app, i (app.source + app.id)}<AppCard {app} index={offset + i} animate={i < FIRST} />{/each}
</div>
