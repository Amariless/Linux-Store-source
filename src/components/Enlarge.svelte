<script lang="ts">
  import type { Snippet } from "svelte";
  import Icon from "./Icon.svelte";
  /** Hace que un icono o una portada se pueda abrir en grande. Con `off` (no hay
   *  imagen que ampliar) se queda como estaba. */
  let { label, radius = "22%", off = false, onclick, children }: { label: string; radius?: string; off?: boolean; onclick: () => void; children: Snippet } = $props();
</script>

{#if off}{@render children()}{:else}
  <button style="border-radius:{radius}" title={label} aria-label={label} {onclick}>
    {@render children()}
    <span><Icon name="zoom" size={16} /></span>
  </button>
{/if}

<style>
  button {
    position: relative;
    display: block;
    flex: none;
    padding: 0;
    background: none;
    cursor: zoom-in;
    transition: transform var(--t-med) var(--ease-emph);
  }
  :global(html.pi) button:hover {
    transform: scale(1.03);
  }
  span {
    position: absolute;
    right: 4px;
    bottom: 4px;
    z-index: 2;
    display: grid;
    place-items: center;
    width: 28px;
    height: 28px;
    border-radius: 50%;
    background: rgb(0 0 0 / 0.62);
    color: #fff;
    opacity: 0;
    transition: opacity var(--t-fast) var(--ease);
  }
  :global(html.pi) button:hover span,
  button:focus-visible span {
    opacity: 1;
  }
</style>
