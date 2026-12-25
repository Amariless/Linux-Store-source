<script lang="ts">
  import type { Snippet } from "svelte";
  import { fade, scale } from "svelte/transition";
  import { store } from "../lib/store.svelte";
  import { onTop, trapFocus } from "../lib/focus";
  let { onclose, width = 560, children }: { onclose: () => void; width?: number; children: Snippet } = $props();

  // La altura sigue al contenido con una transición: si cambia (se carga
  // algo, se despliega una sección), el diálogo crece o encoge suavemente en
  // vez de saltar.
  let inner: HTMLDivElement;
  let box: HTMLDivElement;
  let height = $state<number | null>(null);
  let animate = $state(false);
  $effect(() => {
    const ro = new ResizeObserver(() => {
      const h = inner.offsetHeight + 48;
      if (height !== null && h !== height) animate = true;
      height = h;
    });
    ro.observe(inner);
    return () => ro.disconnect();
  });
  $effect(() => store.overlay(() => onclose()));
  // Solo se cierra si el clic también empezó fuera: seleccionar un texto del
  // diálogo y soltar el ratón fuera no lo cierra.
  let outside = false;
  function onKey(e: KeyboardEvent) {
    if (e.key === "Escape" && onTop(box)) {
      // Ni lo que haya debajo: al cerrarse este, pasaría a ser el de encima.
      e.stopImmediatePropagation();
      onclose();
    }
  }
</script>

<svelte:window onkeydown={onKey} />

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="backdrop" transition:fade={{ duration: 180 }} onmousedown={(e) => (outside = e.target === e.currentTarget)} onclick={(e) => outside && e.target === e.currentTarget && onclose()}>
  <div
    class="dialog elevated"
    class:animate
    role="dialog"
    aria-modal="true"
    bind:this={box}
    use:trapFocus
    style="width:min({width}px, calc(100vw - 48px)){height === null ? '' : `;height:${height}px`}"
    transition:scale={{ start: 0.94, duration: 260, opacity: 0 }}
  >
    <div bind:this={inner}>{@render children()}</div>
  </div>
</div>

<style>
  .backdrop {
    position: fixed;
    inset: var(--titlebar-h) 0 0 0;
    background: rgb(0 0 0 / 0.45);
    display: grid;
    place-items: center;
    z-index: 30;
  }
  .dialog {
    max-height: calc(100vh - var(--titlebar-h) - 48px);
    overflow-y: auto;
    background: var(--surface-container-high);
    border-radius: 28px;
    padding: 24px;
    box-shadow: 0 24px 60px -12px rgb(0 0 0 / 0.55);
  }
  .dialog:focus {
    outline: none;
  }
  .dialog.animate {
    transition: height 280ms var(--ease);
  }
</style>
