<script lang="ts" generics="T">
  import type { Snippet } from "svelte";
  import { t } from "../lib/i18n.svelte";
  import type { AppEntry } from "../lib/api";
  import { later } from "../lib/later";
  import { dragScroll, glideTo } from "../lib/scroll";
  import AppCard from "./AppCard.svelte";
  import Icon from "./Icon.svelte";

  /** Estantería horizontal: se pasa con las flechas, arrastrando o con el
   *  touchpad. Las columnas coinciden con las de las cuadrículas. */
  let { title, items, rows = 1, min = 260, onmore, card }: { title: string; items: T[]; rows?: number; min?: number; onmore?: () => void; card?: Snippet<[T]> } = $props();

  const GAP = 14;
  /** Primero lo que cabe; lo demás de la fila, un momento después y estantería
   *  a estantería. Una página con ocho llegaba a parar la tienda 150 ms. */
  const first = $derived(Math.ceil(innerWidth / min) * rows);
  let full = $state(false);
  $effect(() => later(() => (full = true)));
  const shown = $derived(full ? items : items.slice(0, first));

  /** Sin elementos no hay fila. */
  let row = $state<HTMLDivElement>();
  /** El relleno de los lados, como en el estilo. */
  const PAD = 5;
  let width = $state(0);
  const cols = $derived(Math.max(1, Math.floor((width - 2 * PAD + GAP) / (min + GAP))));
  let at = $state({ start: true, end: false });
  function measure() {
    if (row) at = { start: row.scrollLeft < 2, end: row.scrollLeft > row.scrollWidth - row.clientWidth - 2 };
  }
  $effect(() => {
    width;
    shown;
    measure();
  });
  const page = (d: number) => row && glideTo(row, "scrollLeft", row.scrollLeft + d * (row.clientWidth - 2 * PAD + GAP), 90);
</script>

{#if items.length}
  <section>
    <div class="head">
      <h2 class="section-title">{title}</h2>
      {#if onmore}<button class="btn text small" onclick={onmore}>{t("Ver todo")}</button>{/if}
      {#if !(at.start && at.end)}
        <div class="arrows">
          <button class="icon-btn" aria-label={t("{title}: anteriores", { title })} disabled={at.start} onclick={() => page(-1)}><Icon name="back" size={18} /></button>
          <button class="icon-btn next" aria-label={t("{title}: siguientes", { title })} disabled={at.end} onclick={() => page(1)}><Icon name="back" size={18} /></button>
        </div>
      {/if}
    </div>
    <div class="row" use:dragScroll bind:this={row} bind:clientWidth={width} onscroll={measure} style="--rows:{rows};--cols:{cols}">
      {#if card}{#each shown as it}{@render card(it)}{/each}
      {:else}{#each shown as unknown as AppEntry[] as app (app.source + app.id)}<AppCard {app} animate={false} />{/each}{/if}
    </div>
  </section>
{/if}

<style>
  .head {
    display: flex;
    align-items: center;
    gap: 6px;
    margin: 30px 0 12px;
    min-height: 36px;
  }
  .head .section-title {
    margin: 0;
  }
  .arrows {
    margin-left: auto;
    display: flex;
    gap: 2px;
  }
  .arrows .icon-btn {
    width: 34px;
    height: 34px;
  }
  .arrows .icon-btn:disabled {
    opacity: 0.3;
    pointer-events: none;
  }
  .next :global(svg) {
    transform: rotate(180deg);
  }
  .row {
    display: grid;
    grid-auto-flow: column;
    grid-template-rows: repeat(var(--rows), auto);
    grid-auto-columns: calc((100% - (var(--cols) - 1) * 14px) / var(--cols));
    gap: 14px;
    /* No «auto»: ver dragScroll. */
    overflow: hidden;
    /* Sitio para la sombra y la subida de las tarjetas al pasar el ratón, y
       para el borde del foco. */
    padding: 6px 5px 22px;
    margin: -6px -5px -22px;
  }
  .row:global(.dragging) {
    cursor: grabbing;
  }
  .row:global(.dragging) > :global(*) {
    pointer-events: none;
  }
</style>
