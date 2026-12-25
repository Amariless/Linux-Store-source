<script lang="ts">
  import { untrack, type Snippet } from "svelte";
  import { store } from "../lib/store.svelte";
  import { trapFocus } from "../lib/focus";
  import Icon from "./Icon.svelte";
  /** Un botón que despliega un panel: se cierra con Escape, al pulsar fuera o
   *  con otro clic. `label` es lo que es; `value`, lo elegido. */
  let { label, value = "", on = false, width = 280, children }: { label: string; value?: string; on?: boolean; width?: number; children: Snippet<[() => void]> } = $props();
  let open = $state(false);
  let root: HTMLDivElement;
  let panel = $state<HTMLDivElement>();
  let place = $state({ x: 0, h: 400 });
  const close = () => (open = false);
  // Dentro de la ventana, por estrecha o baja que sea.
  function fit() {
    if (!panel) return;
    const r = root.getBoundingClientRect();
    const w = panel.offsetWidth;
    place = { x: Math.min(0, innerWidth - 20 - w - r.left), h: Math.max(220, innerHeight - r.bottom - 22) };
  }
  $effect(() => {
    if (!open || !panel) return;
    untrack(fit);
    return store.overlay(close);
  });
  function key(e: KeyboardEvent) {
    if (!open || e.key !== "Escape") return;
    // Solo esto: ni la ficha ni la búsqueda.
    e.stopImmediatePropagation();
    close();
  }
</script>

<svelte:window onkeydowncapture={key} onresize={() => open && fit()} onpointerdown={(e) => open && !root.contains(e.target as Node) && close()} />

<div class="root" bind:this={root}>
  <button class="chip" class:on aria-haspopup="dialog" aria-expanded={open} onclick={() => (open = !open)}>
    <span>{label}{#if value}: <strong>{value}</strong>{/if}</span><Icon name="chevron" size={14} />
  </button>
  {#if open}
    <div class="popover elevated" role="dialog" aria-label={label} bind:this={panel} use:trapFocus style="width:min({width}px, calc(100vw - 40px));max-height:{place.h}px;left:{place.x}px">{@render children(close)}</div>
  {/if}
</div>

<style>
  .root {
    position: relative;
  }
  .chip span {
    overflow: hidden;
    max-width: 260px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .chip :global(svg) {
    transform: rotate(90deg);
  }
  strong {
    font-weight: 600;
  }
  .popover {
    position: absolute;
    top: calc(100% + 6px);
    z-index: 12;
    padding: 14px;
    border-radius: var(--radius-m);
    background: var(--surface-container-high);
    box-shadow: 0 16px 44px -8px rgb(0 0 0 / 0.55);
    overflow-y: auto;
  }
  .popover:focus {
    outline: none;
  }
</style>
