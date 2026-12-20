<script lang="ts">
  import { mediaUrl } from "../lib/api";
  import { initials } from "../lib/format";
  /** `backup`: si `src` falla o no es cuadrada (un rótulo no vale de icono).
   *  `person`: es la foto de alguien, no el icono de una app. */
  let { src, name, size = 56, eager = false, backup = null, person = false }: { src: string | null; name: string; size?: number; eager?: boolean; backup?: string | null; person?: boolean } = $props();
  let second = $state(false);
  let failed = $state(false);
  let loaded = $state(false);
  let instant = $state(false);
  const url = $derived(mediaUrl(second ? backup : src));
  $effect(() => {
    // Nueva imagen: reiniciar estado.
    src;
    second = false;
  });
  $effect(() => {
    url;
    failed = false;
    loaded = false;
    instant = false;
  });
  /** Si la imagen ya está en caché, aparece sin animación (no "parpadea"). */
  function ready(img: HTMLImageElement) {
    if (img.complete && img.naturalWidth > 0 && !odd(img)) {
      instant = true;
      loaded = true;
    }
  }
  const odd = (img: HTMLImageElement) => !!backup && !second && Math.max(img.naturalWidth, img.naturalHeight) > 1.35 * Math.min(img.naturalWidth, img.naturalHeight);
  const fail = () => (backup && !second ? (second = true) : (failed = true));
  // Color estable por nombre para el avatar de reserva.
  const hue = $derived([...name].reduce((a, c) => (a * 31 + c.charCodeAt(0)) % 360, 7));
</script>

<div class="icon" style="width:{size}px;height:{size}px;--h:{hue}">
  {#if url && !failed}
    <img
      src={url}
      alt=""
      class:loaded
      class:instant
      class:person={person || second}
      loading={eager ? "eager" : "lazy"}
      decoding="async"
      use:ready
      onload={(e) => (odd(e.currentTarget as HTMLImageElement) ? fail() : (loaded = true))}
      onerror={fail}
      draggable="false"
    />
    {#if !loaded}<span class="placeholder"></span>{/if}
  {:else}
    <span class="fallback" style="font-size:{size * 0.36}px">{initials(name)}</span>
  {/if}
</div>

<style>
  .icon {
    position: relative;
    flex: none;
    display: grid;
    place-items: center;
  }
  img {
    width: 100%;
    height: 100%;
    object-fit: contain;
    opacity: 0;
    transition:
      opacity 180ms var(--ease),
      transform 320ms var(--ease-emph);
    position: relative;
    z-index: 1;
  }
  /* La foto del autor, redonda: no se confunde con un icono. */
  img.person {
    border-radius: 50%;
  }
  img.loaded {
    opacity: 1;
  }
  img.instant {
    transition: transform 320ms var(--ease-emph);
  }
  /* Mientras carga: un hueco neutro del mismo tamaño (sin iniciales que
     luego cambien por el icono). */
  .placeholder {
    position: absolute;
    inset: 10%;
    border-radius: 26%;
    background: var(--surface-container-high);
  }
  .fallback {
    position: absolute;
    inset: 8%;
    border-radius: 28%;
    display: grid;
    place-items: center;
    font-weight: 600;
    background: color-mix(in oklch, var(--primary-container) 70%, oklch(0.6 0.12 var(--h)));
    color: var(--on-primary-container);
  }
</style>
