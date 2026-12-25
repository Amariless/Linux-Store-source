<script lang="ts">
  import { t } from "../lib/i18n.svelte";
  import { fade, scale } from "svelte/transition";
  import { mediaUrl, type Shot } from "../lib/api";
  import { Velocity } from "../lib/scroll";
  import { store } from "../lib/store.svelte";
  import { trapFocus } from "../lib/focus";
  import Icon from "./Icon.svelte";

  /** `natural`: no agrandar las imágenes más allá de su tamaño. */
  let { shots, start = 0, natural = false, onclose }: { shots: Shot[]; start?: number; natural?: boolean; onclose: () => void } = $props();

  // svelte-ignore state_referenced_locally
  let index = $state(start);
  // Desplazamiento del arrastre en curso (px) y si se está arrastrando.
  let dx = $state(0);
  let dragging = $state(false);
  let track: HTMLDivElement;
  let drag = { x: 0, moved: false, id: -1 };
  const speed = new Velocity();
  $effect(() => store.overlay(() => onclose()));
  /** Imágenes a tamaño completo ya cargadas (hasta entonces, la miniatura). */
  let loaded = $state<Record<number, boolean>>({});
  let failed = $state<Record<number, boolean>>({});
  /** Proporción de cada captura: la de la miniatura que da la fuente o, al
   *  cargar, la real. El marco tiene ese tamaño desde el principio, así que
   *  la imagen grande sustituye a la miniatura sin saltos. */
  let ratios = $state<Record<number, number>>({});
  /** Ancho real, para no agrandar un icono hasta que se vea borroso. */
  let widths = $state<Record<number, number>>({});
  /** El ancho máximo del marco, si lo tiene. */
  function most(s: Shot, i: number) {
    if (natural && s.w) return Math.max(s.w, 320);
    if (!s.cover) return 0;
    // Un dibujo vectorial se ve bien a cualquier tamaño.
    return /\.svg$/i.test(s.full) ? 512 : Math.max(widths[i] ?? 0, 256);
  }
  const ratio = (i: number) => ratios[i] ?? (shots[i].w && shots[i].h ? shots[i].w / shots[i].h : 16 / 10);
  function measured(i: number, e: Event) {
    const img = e.currentTarget as HTMLImageElement;
    if (img.naturalWidth && img.naturalHeight && !ratios[i]) ratios[i] = img.naturalWidth / img.naturalHeight;
    widths[i] = Math.max(widths[i] ?? 0, img.naturalWidth);
  }

  const n = $derived(shots.length);
  const go = (i: number) => (index = Math.max(0, Math.min(n - 1, i)));

  function down(e: PointerEvent) {
    if (e.button !== 0 || (e.target as HTMLElement).closest("button")) return;
    drag = { x: e.clientX, moved: false, id: e.pointerId };
    speed.reset(e.clientX);
    dragging = true;
    dx = 0;
  }
  function move(e: PointerEvent) {
    if (!dragging || e.pointerId !== drag.id) return;
    speed.add(e.clientX);
    let d = e.clientX - drag.x;
    if (!drag.moved && Math.abs(d) > 6) {
      drag.moved = true;
      // Sin salto al empezar a arrastrar.
      drag.x = e.clientX;
      d = 0;
      track.setPointerCapture(e.pointerId);
    }
    if (!drag.moved) return;
    // Resistencia en los extremos: se nota que no hay más.
    if ((index === 0 && d > 0) || (index === n - 1 && d < 0)) d *= 0.3;
    dx = d;
  }
  function up(e: PointerEvent) {
    if (!dragging || e.pointerId !== drag.id) return;
    dragging = false;
    if (drag.moved) {
      const w = track.clientWidth || 1;
      const v = speed.value;
      // Manda hacia dónde se suelta: un gesto rápido basta.
      if (v < -0.35 || (v < 0.1 && dx < -w * 0.3)) go(index + 1);
      else if (v > 0.35 || (v > -0.1 && dx > w * 0.3)) go(index - 1);
    } else if (!(e.target as HTMLElement).closest("img")) {
      // Un clic fuera de la imagen (sin arrastrar) cierra.
      onclose();
    }
    dx = 0;
  }

  // Touchpad: deslizar en horizontal también pasa de imagen.
  let wheelAcc = 0;
  let wheelLock = 0;
  function wheel(e: WheelEvent) {
    if (Math.abs(e.deltaX) <= Math.abs(e.deltaY)) return;
    e.preventDefault();
    if (performance.now() < wheelLock) return;
    wheelAcc += e.deltaX;
    if (Math.abs(wheelAcc) > 60) {
      go(index + (wheelAcc > 0 ? 1 : -1));
      wheelAcc = 0;
      wheelLock = performance.now() + 350;
    }
  }

  // Antes que nadie: Escape cierra solo esto, no la ficha de debajo.
  function key(e: KeyboardEvent) {
    if (e.key === "Escape") {
      e.stopImmediatePropagation();
      onclose();
    } else if (e.key === "ArrowRight") go(index + 1);
    else if (e.key === "ArrowLeft") go(index - 1);
    else return;
    e.preventDefault();
  }
</script>

<svelte:window onkeydowncapture={key} />

<div class="lightbox" role="dialog" aria-modal="true" aria-label={shots[index].label ?? t("Capturas de pantalla")} use:trapFocus transition:fade={{ duration: 180 }}>
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    class="track"
    class:dragging
    bind:this={track}
    style="transform:translateX(calc({-index * 100}% + {dx}px))"
    onpointerdown={down}
    onpointermove={move}
    onpointerup={up}
    onpointercancel={up}
    onwheel={wheel}
  >
    {#each shots as s, i}
      <div class="slide">
        <!-- Solo se cargan la actual y sus vecinas. -->
        {#if Math.abs(i - index) <= 1}
          <div class="frame" class:cover={s.cover} style="--r:{ratio(i)};{most(s, i) ? `max-width:${most(s, i)}px` : ''}" in:scale={{ start: 0.94, duration: i === start ? 280 : 0 }}>
            {#if !loaded[i]}<img class="thumb" class:last={failed[i]} src={mediaUrl(s.thumb)} alt="" draggable="false" onload={(e) => measured(i, e)} />{/if}
            <img
              class="full"
              class:show={loaded[i]}
              src={mediaUrl(s.full)}
              alt={s.label ?? t("Captura {i} de {n}", { i: i + 1, n })}
              draggable="false"
              onerror={() => (failed[i] = true)}
              onload={(e) => {
                measured(i, e);
                loaded[i] = true;
              }}
            />
          </div>
        {/if}
      </div>
    {/each}
  </div>

  {#if n > 1}
    <button class="nav prev" class:hide={index === 0} disabled={index === 0} title={t("Anterior (←)")} aria-label={t("Captura anterior")} onclick={() => go(index - 1)}><Icon name="back" size={22} /></button>
    <button class="nav next" class:hide={index === n - 1} disabled={index === n - 1} title={t("Siguiente (→)")} aria-label={t("Captura siguiente")} onclick={() => go(index + 1)}><Icon name="back" size={22} /></button>
    <div class="dots">
      {#each shots as _, i}
        <button class="dot" class:on={i === index} aria-label={shots[i].label ?? t("Captura {i}", { i: i + 1 })} aria-current={i === index ? "true" : undefined} onclick={() => go(i)}></button>
      {/each}
    </div>
  {/if}
  <button class="nav close" title={t("Cerrar (Esc)")} aria-label={t("Cerrar capturas")} onclick={onclose}><Icon name="close" size={20} /></button>
</div>

<style>
  .lightbox:focus {
    outline: none;
  }
  .lightbox {
    position: fixed;
    inset: var(--titlebar-h) 0 0 0;
    z-index: 40;
    background: rgb(0 0 0 / 0.82);
    overflow: hidden;
    user-select: none;
  }
  .track {
    display: flex;
    height: 100%;
    transition: transform 320ms var(--ease-emph);
    will-change: transform;
    touch-action: pan-y;
    cursor: grab;
  }
  .track.dragging {
    transition: none;
    cursor: grabbing;
  }
  .slide {
    flex: 0 0 100%;
    height: 100%;
    display: grid;
    place-items: center;
    padding: 36px 72px 48px;
  }
  /* Marco con la proporción de la captura, lo más grande que quepa. */
  .frame {
    --W: calc(100vw - 144px);
    --H: calc(100vh - var(--titlebar-h) - 84px);
    position: relative;
    display: grid;
    width: min(var(--W), calc(var(--H) * var(--r)));
    aspect-ratio: var(--r);
    border-radius: var(--radius-m);
    overflow: hidden;
    box-shadow: 0 20px 60px rgb(0 0 0 / 0.5);
  }
  .frame img {
    grid-area: 1 / 1;
    width: 100%;
    height: 100%;
    object-fit: cover;
    -webkit-user-drag: none;
  }
  /* Un icono puede ser transparente: sin marco ni recorte. */
  .frame.cover {
    border-radius: 0;
    box-shadow: none;
  }
  .frame.cover img {
    object-fit: contain;
  }
  /* La miniatura ocupa el sitio hasta que llega la imagen grande (o se queda,
     si esa no se puede cargar). */
  .frame .thumb:not(.last) {
    filter: blur(1.5px);
  }
  .frame .full {
    opacity: 0;
    transition: opacity 200ms var(--ease);
  }
  .frame .full.show {
    opacity: 1;
  }
  .nav {
    position: absolute;
    display: grid;
    place-items: center;
    width: 44px;
    height: 44px;
    padding: 0;
    border-radius: 50%;
    background: rgb(0 0 0 / 0.45);
    color: #fff;
    transition:
      opacity var(--t-med) var(--ease),
      background-color var(--t-fast) var(--ease),
      transform var(--t-fast) var(--ease);
  }
  :global(html.pi) .nav:hover {
    background: rgb(0 0 0 / 0.7);
  }
  .nav:active {
    transform: scale(0.92);
  }
  .prev,
  .next {
    top: 50%;
    margin-top: -22px;
  }
  .prev {
    left: 16px;
  }
  .next {
    right: 16px;
  }
  .next :global(svg) {
    transform: rotate(180deg);
  }
  .nav.hide {
    opacity: 0;
    pointer-events: none;
  }
  .close {
    top: 14px;
    right: 16px;
  }
  .dots {
    position: absolute;
    left: 50%;
    bottom: 16px;
    transform: translateX(-50%);
    display: flex;
    gap: 8px;
  }
  .dot {
    width: 8px;
    height: 8px;
    padding: 0;
    border-radius: 50%;
    background: rgb(255 255 255 / 0.35);
    transition:
      background-color var(--t-fast) var(--ease),
      transform var(--t-fast) var(--ease);
  }
  .dot.on {
    background: #fff;
    transform: scale(1.25);
  }
</style>
