<script lang="ts">
  import { t, tn } from "../lib/i18n.svelte";
  import { fade, fly, scale } from "svelte/transition";
  import { api, coverShot, mediaUrl, type AppDetail, type SourceKind } from "../lib/api";
  import { bytes, categoryLabel, SOURCE_ORDER, SOURCE_SHORT } from "../lib/format";
  import { dragScroll, glideTo } from "../lib/scroll";
  import { store } from "../lib/store.svelte";
  import AppIcon from "./AppIcon.svelte";
  import By from "./By.svelte";
  import Enlarge from "./Enlarge.svelte";
  import Heart from "./Heart.svelte";
  import Icon from "./Icon.svelte";
  import Lightbox from "./Lightbox.svelte";
  import Reviews from "./Reviews.svelte";
  import Stars from "./Stars.svelte";
  import TrustCard from "./TrustCard.svelte";

  let { source, id }: { source: SourceKind; id: string } = $props();
  let d = $state<AppDetail | null>(null);
  let error = $state<string | null>(null);
  /** Lo que se ve en grande: el icono y, detrás, las capturas. */
  const views = $derived(d ? [...(d.entry.icon ? [coverShot(t("Icono de {name}", { name: d.entry.name }), d.entry.icon, d.icon_big)] : []), ...d.screenshots] : []);
  const first = $derived(views.length - (d?.screenshots.length ?? 0));
  /** Imagen abierta en grande (índice). */
  let lightbox = $state<number | null>(null);

  // Cada captura con su proporción real: mismo alto para todas, ancho según
  // la imagen (con un tope). Hasta que carga se usa el tamaño que da Flathub.
  let ratios = $state<Record<number, number>>({});
  const ratio = (i: number, w: number, h: number) => ratios[i] ?? (w && h ? w / h : 16 / 10);
  function shotLoaded(i: number, e: Event) {
    const img = e.currentTarget as HTMLImageElement;
    if (img.naturalWidth && img.naturalHeight) ratios[i] = img.naturalWidth / img.naturalHeight;
  }
  // Flechas del carrusel: solo hacia donde queda algo.
  let shotsEl = $state<HTMLDivElement>();
  let shotsW = $state(0);
  let shotsAt = $state({ start: true, end: true });
  function measureShots() {
    if (shotsEl) shotsAt = { start: shotsEl.scrollLeft < 8, end: shotsEl.scrollLeft > shotsEl.scrollWidth - shotsEl.clientWidth - 8 };
  }
  $effect(() => {
    shotsW;
    ratios;
    d;
    requestAnimationFrame(measureShots);
  });
  const shotsPage = (dir: number) => shotsEl && glideTo(shotsEl, "scrollLeft", shotsEl.scrollLeft + dir * shotsEl.clientWidth * 0.8, 90);
  $effect(() => {
    store.installedTick;
    const s = source,
      i = id;
    error = null;
    // Otro paquete: las proporciones de las capturas ya no valen.
    ratios = {};
    lightbox = null;
    api
      .detail(s, i)
      .then((r) => {
        if (s === source && i === id) d = r;
      })
      .catch((e) => (error = String(e)));
  });

  const job = $derived(store.busy[`${source}:${id}`]);

  // La misma app en cada fuente: se puede cambiar de paquete (qué se instala y
  // de qué paquete son las reseñas). Orden fijo para que no bailen al cambiar.
  const packages = $derived(
    d ? [{ ...d.entry, current: true }, ...d.alternatives.map((a) => ({ ...a, current: false }))].sort((a, b) => SOURCE_ORDER[a.source] - SOURCE_ORDER[b.source]) : [],
  );
  const loadingOther = $derived(!!d && (d.entry.source !== source || d.entry.id !== id));
  const installed = $derived(!!d && (d.entry.installed || !!d.installed_version));
  /** Actualización pendiente de este paquete (si ya se ha comprobado). */
  const upd = $derived(d ? store.updates?.updates.find((u) => u.source === d!.entry.source && u.id === d!.entry.id) : undefined);
  // pacman solo actualiza el sistema entero: se lleva a Actualizaciones.
  const updAllOnly = $derived(!!upd && !!store.updates?.all_only.includes(upd.source));
  async function update() {
    if (!upd) return;
    if (updAllOnly) {
      store.detail = null;
      store.tab = "updates";
      return;
    }
    try {
      await api.update(upd.source, upd.id, upd.scope);
    } catch (e) {
      store.showToast(String(e), "error");
    }
  }

  async function copy(text: string) {
    try {
      await navigator.clipboard.writeText(text);
      store.showToast(t("Enlace copiado"));
    } catch {
      store.showToast(t("No se pudo copiar: selecciona el texto y usa Ctrl+C"), "error");
    }
  }

  function close() {
    store.closeDetail();
  }
  function onKey(e: KeyboardEvent) {
    if (e.key === "Escape") {
      // Escribiendo (p. ej. una reseña): Esc no cierra la ficha.
      if ((e.target as HTMLElement)?.closest("input, textarea")) return;
      if (!store.installTarget && !store.removeTarget && !store.repairTarget && !store.resetTarget) close();
    }
  }
</script>

<svelte:window onkeydown={onKey} />

<div class="detail" class:switching={loadingOther} in:fly={{ x: 18, duration: 220, opacity: 0 }} out:fade={{ duration: 130 }}>
  <div class="scroll">
    <button class="btn text back" onclick={close}><Icon name="back" size={18} />{t("Volver")}</button>

    {#if error}
      <div class="empty"><Icon name="warn" /><p class="selectable">{error}</p></div>
    {:else if !d}
      <div class="header">
        <div class="skeleton" style="width:112px;height:112px;border-radius:28px"></div>
        <div style="flex:1;display:grid;gap:10px">
          <div class="skeleton" style="height:28px;width:40%"></div>
          <div class="skeleton" style="height:14px;width:60%"></div>
          <div class="skeleton" style="height:14px;width:25%"></div>
        </div>
      </div>
      <div class="shots">{#each Array(3) as _}<div class="skeleton shot-sk"></div>{/each}</div>
    {:else}
      <div class="header">
        <div class="big-icon" in:scale={{ start: 0.9, duration: 260 }}>
          <Enlarge label={t("Ampliar el icono")} off={!mediaUrl(d.entry.icon)} onclick={() => (lightbox = 0)}><AppIcon src={d.entry.icon} name={d.entry.name} size={112} /></Enlarge>
        </div>
        <div class="titles">
          <h1 class="selectable">{d.entry.name}</h1>
          <p class="muted summary selectable">{d.entry.summary}</p>
          <div class="tags">
            {#each packages as p (p.source + p.id)}
              {#if p.current}
                <span class="badge {p.source} pkg" title={p.installed ? t("Paquete seleccionado (instalado)") : t("Paquete seleccionado")}>{SOURCE_SHORT[p.source]}{#if p.installed}<Icon name="check" size={12} />{/if}</span>
              {:else}
                <button
                  class="badge {p.source} pkg alt"
                  title={p.installed ? t("Cambiar al paquete de {source} (instalado)", { source: SOURCE_SHORT[p.source] }) : t("Cambiar al paquete de {source}", { source: SOURCE_SHORT[p.source] })}
                  onclick={() => store.openDetail(p, true)}
                  onmouseenter={() => store.prefetch(p)}
                >{SOURCE_SHORT[p.source]}{#if p.installed}<Icon name="check" size={12} />{/if}</button>
              {/if}
            {/each}
            {#if store.reviews && d.entry.rating && d.entry.rating_n}
              <span class="rating" title={tn(d.entry.rating_n, "{n} voto en ODRS para este paquete", "{n} votos en ODRS para este paquete")}><Stars value={d.entry.rating} />{d.entry.rating.toFixed(1)}</span>
            {/if}
            {#if d.developer}{@const who = d.developer}<span class="small"><By name={who} plain onclick={d.more_by > 1 ? () => store.searchBy(who) : undefined} /></span>{/if}
          </div>
        </div>
        <div class="actions">
          {#if job}
            <div class="job">
              <div class="ring" style="--p:{job.progress ?? 0}"><span>{Math.round((job.progress ?? 0) * 100)}%</span></div>
              <span class="muted small">{job.phase ?? (job.state === "queued" ? t("En cola") : t("Trabajando…"))}</span>
            </div>
          {:else if installed}
            {#if d.can_open}
              <button class="btn filled install" onclick={() => d && store.launch(d.entry)}><Icon name="external" />{t("Abrir")}</button>
            {/if}
            {#if upd}
              {@const all = updAllOnly ? undefined : store.updatingAll(upd.source)}
              <button
                class="btn tonal"
                disabled={!!all}
                title={updAllOnly ? t("En esta distro los paquetes del sistema se actualizan todos juntos") : `${upd.current || "?"} → ${upd.new}`}
                onclick={update}><Icon name="download" />{updAllOnly ? t("Actualizar sistema") : all ? (all.state === "queued" ? t("En cola") : t("Actualizando")) : t("Actualizar")}</button
              >
            {/if}
            <button class="btn danger" onclick={() => d && (store.removeTarget = { source: d.entry.source, id: d.entry.id, name: d.entry.name, scope: null })}>
              <Icon name="trash" />{t("Desinstalar")}
            </button>
            {#if d.can_open}
              <button class="icon-btn" title={t("Abrir la carpeta de {name}", { name: d.entry.name })} aria-label={t("Abrir la carpeta de {name}", { name: d.entry.name })} onclick={() => d && store.openFolder(d.entry)}><Icon name="folder" size={20} /></button>
            {/if}
          {:else}
            <button class="btn filled install" onclick={() => d && (store.installTarget = d.entry)}><Icon name="download" />{t("Instalar")}</button>
          {/if}
          <Heart what={{ store: d.entry.source, id: d.entry.id, name: d.entry.name, by: d.developer ?? "", icon: d.entry.icon, price: null }} />
        </div>
      </div>

      <TrustCard trust={d.trust} extra={d.verified_developer ? t("El desarrollador está verificado: la publica quien la hace.") : null} />
      {#if d.payment && !installed}
        <div class="aside-note">
          <Icon name="star" size={18} />
          <p>{#if d.payment.price}<strong>{t("El autor propone pagar {price} $.", { price: d.payment.price })}</strong>{" "}{/if}{t("Es opcional: se instala entera sin pagar nada.")}</p>
          {#if d.payment.url}<button class="btn small tonal" onclick={() => store.openLink(d!.payment!.url!)}><Icon name="external" size={16} />{t("Apoyar al autor")}</button>{/if}
        </div>
      {/if}
      {#each d.notes as n}<div class="aside-note"><Icon name="warn" size={18} /><p>{n}</p></div>{/each}

      {#if d.screenshots.length}
        <!-- svelte-ignore a11y_no_static_element_interactions -->
        <div class="carousel">
        <div class="shots" use:dragScroll bind:this={shotsEl} bind:clientWidth={shotsW} onscroll={measureShots}>
          {#each d.screenshots as s, i}
            <button class="shot" class:loaded={ratios[i]} style="--i:{i};--r:{ratio(i, s.w, s.h)}" onclick={() => (lightbox = first + i)}>
              <img src={mediaUrl(s.thumb)} alt={t("Captura {i}", { i: i + 1 })} loading={i < 3 ? "eager" : "lazy"} decoding="async" draggable="false" onload={(e) => shotLoaded(i, e)} />
            </button>
          {/each}
        </div>
        {#if !shotsAt.start}<button class="icon-btn prev" aria-label={t("Capturas anteriores")} onclick={() => shotsPage(-1)}><Icon name="back" size={20} /></button>{/if}
        {#if !shotsAt.end}<button class="icon-btn next" aria-label={t("Capturas siguientes")} onclick={() => shotsPage(1)}><Icon name="back" size={20} /></button>{/if}
        </div>
        {#if d.borrowed_from}<p class="muted small borrowed">{t("Capturas e información de {source}: es la misma app.", { source: d.borrowed_from })}</p>{/if}
      {/if}
      {#if d.entry.repo === "local"}
        <p class="muted small borrowed">{d.can_open ? t("Instalada fuera de los repositorios (AUR o un paquete local). Puedes abrirla o desinstalarla desde aquí; para actualizarla, usa la herramienta con la que la instalaste.") : t("Instalada fuera de los repositorios (AUR o un paquete local). Puedes desinstalarla desde aquí; para actualizarla, usa la herramienta con la que la instalaste.")}</p>
      {/if}

      <div class="body">
        <div class="desc selectable">
          {#each d.description as p}
            <p class:li={p.startsWith("•")}>{p}</p>
          {:else}
            <p class="muted">{t("Sin descripción.")}</p>
          {/each}
          <!-- Un paquete suelto sin lanzador (del AUR, por ejemplo) no tiene reseñas en ODRS. -->
          {#if d.entry.repo !== "local" || d.entry.desktop}<Reviews source={d.entry.source} id={d.entry.id} />{/if}
        </div>
        <aside class="info card">
          <dl class="selectable">
            <dt>{t("Fuente")}</dt>
            <dd>{d.entry.repo === "local" ? `${SOURCE_SHORT[d.entry.source]} · ${t("fuera de los repositorios")}` : `${d.source_label}${d.entry.repo ? ` · ${d.entry.repo}` : ""}`}</dd>
            <dt>{t("Categoría")}</dt>
            <dd>{categoryLabel(d.entry.category)}</dd>
            <dt>{t("Versión")}</dt>
            <dd>{d.entry.version || "—"}</dd>
            {#if d.installed_version}<dt>{t("Instalada")}</dt><dd>{d.installed_version}</dd>{/if}
            <dt>{t("Descarga")}</dt>
            <dd>{bytes(d.download_size)}</dd>
            <dt>{t("Tamaño instalado")}</dt>
            <dd>{bytes(d.installed_size)}</dd>
            {#if d.license}<dt>{t("Licencia")}</dt><dd>{d.license}</dd>{/if}
            <dt>{t("Identificador")}</dt>
            <dd class="mono">{d.entry.id}</dd>
            {#if d.homepage}
              <dt>{t("Web")}</dt>
              <dd class="mono web">
                <span title={d.homepage}>{d.homepage.replace(/^https:\/\/(www\.)?/, "").replace(/\/$/, "")}</span>
                <button class="icon-btn xs" title={t("Copiar enlace")} aria-label={t("Copiar enlace")} onclick={() => copy(d!.homepage!)}><Icon name="doc" size={14} /></button>
              </dd>
            {/if}
          </dl>
          {#if installed && !job && (d.can_open || (d.entry.repo !== "local" && d.entry.source !== "snap"))}
            {@const me = { source: d.entry.source, id: d.entry.id, name: d.entry.name }}
            <div class="care">
              <h3>{t("Si no funciona bien")}</h3>
              {#if d.entry.repo !== "local" && me.source !== "snap"}
                <button class="btn tonal small" onclick={() => (store.repairTarget = { ...me, scope: null })}><Icon name="tool" size={16} />{t("Reparar")}</button>
              {/if}
              {#if d.can_open}
                <button class="btn text small" onclick={() => (store.resetTarget = me)}>{t("Restablecer datos…")}</button>
              {/if}
            </div>
          {/if}
        </aside>
      </div>
    {/if}
  </div>
</div>

{#if lightbox !== null && d}
  <Lightbox shots={views} start={lightbox} onclose={() => (lightbox = null)} />
{/if}

<style>
  .aside-note {
    display: flex;
    gap: 12px;
    align-items: center;
    margin-top: 10px;
    padding: 10px 18px;
    border-radius: var(--radius-m);
    background: var(--surface-container-low);
    font-size: 13px;
  }
  .aside-note p {
    flex: 1;
    max-width: 78ch;
  }
  .aside-note strong {
    font-weight: 600;
  }
  .aside-note :global(svg) {
    flex: none;
  }
  .care {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
    margin-top: 16px;
    padding-top: 14px;
    border-top: 1px solid var(--outline-variant);
  }
  .care h3 {
    flex-basis: 100%;
    margin-bottom: 4px;
    font-size: 13px;
    font-weight: 600;
  }
  .detail {
    position: absolute;
    inset: 0;
    background: var(--background);
    z-index: 5;
  }
  .scroll {
    height: 100%;
    overflow-y: auto;
    /* Centrado en pantallas anchas (máx. 1440 px de contenido). */
    padding: 14px max(32px, calc((100% - 1440px) / 2)) 120px;
  }
  .back {
    margin-left: -12px;
    margin-bottom: 8px;
  }
  .header {
    display: flex;
    gap: 24px;
    align-items: center;
  }
  .big-icon {
    filter: drop-shadow(0 12px 22px rgb(0 0 0 / 0.35));
  }
  .titles {
    flex: 1;
    min-width: 0;
    display: grid;
    gap: 6px;
  }
  h1 {
    font-size: 30px;
    font-weight: 650;
    letter-spacing: -0.015em;
  }
  .summary {
    font-size: 15px;
  }
  .tags {
    display: flex;
    gap: 8px;
    align-items: center;
    flex-wrap: wrap;
  }
  .small {
    font-size: 12px;
  }
  .install {
    height: 48px;
    padding: 0 28px;
    font-size: 15px;
  }
  .job {
    display: grid;
    justify-items: center;
    gap: 6px;
    min-width: 140px;
  }
  .ring {
    --size: 56px;
    width: var(--size);
    height: var(--size);
    border-radius: 50%;
    display: grid;
    place-items: center;
    background: conic-gradient(var(--primary) calc(var(--p) * 360deg), var(--surface-container-highest) 0);
    transition: background 300ms var(--ease);
    position: relative;
  }
  .ring::before {
    content: "";
    position: absolute;
    inset: 5px;
    border-radius: 50%;
    background: var(--background);
  }
  .ring span {
    position: relative;
    font-size: 12px;
    font-weight: 600;
  }

  .carousel {
    position: relative;
  }
  .carousel > .icon-btn {
    position: absolute;
    top: calc(50% + 6px);
    margin-top: -20px;
    z-index: 2;
    background: var(--surface-container-highest);
    color: var(--on-surface);
    box-shadow: 0 2px 10px rgb(0 0 0 / 0.35);
  }
  .carousel > .prev {
    left: 8px;
  }
  .carousel > .next {
    right: 8px;
    transform: rotate(180deg);
  }
  .shots {
    display: flex;
    gap: 14px;
    /* No «auto»: ver dragScroll. */
    overflow: hidden;
    /* Desplazamiento libre (sin imán): se arrastra a cualquier posición.
       Un pequeño margen para que el zoom al pasar el ratón no se recorte,
       y la primera captura alineada con el contenido. */
    margin: 24px -6px 0;
    padding: 6px 6px 14px;
    cursor: grab;
  }
  .shots:global(.dragging) {
    cursor: grabbing;
  }
  .shots:global(.dragging) .shot {
    pointer-events: none;
  }
  .borrowed {
    margin-top: 2px;
  }
  .shot,
  .shot-sk {
    flex: none;
    height: 300px;
    aspect-ratio: var(--r, 1.6);
    /* Las muy anchas se recortan por los lados en vez de verse diminutas. */
    max-width: 620px;
    border-radius: var(--radius-m);
    overflow: hidden;
    background: var(--surface-container);
  }
  /* Cargada: sin fondo, así no asoman franjas de color a los lados. */
  .shot.loaded {
    background: none;
  }
  .shot {
    padding: 0;
    animation: rise 480ms var(--ease-emph) backwards;
    animation-delay: calc(var(--i) * 50ms);
    transition: transform var(--t-med) var(--ease-emph);
  }
  :global(html.pi) .shot:hover {
    transform: scale(1.02);
  }
  @keyframes rise {
    from {
      opacity: 0;
    }
  }
  .shot img {
    display: block;
    width: 100%;
    height: 100%;
    object-fit: cover;
    border-radius: inherit;
  }
  /* Selector de paquete: el elegido en color, los demás en gris. */
  .pkg {
    display: inline-flex;
    align-items: center;
    gap: 3px;
  }
  button.pkg {
    cursor: pointer;
    transition:
      color var(--t-fast) var(--ease),
      box-shadow var(--t-fast) var(--ease);
  }
  /* Las demás fuentes: neutras y con borde, legibles; al pasar el ratón
     toman su color para invitar al cambio. */
  .pkg.alt {
    background: transparent;
    box-shadow: inset 0 0 0 1px var(--outline-variant);
    color: var(--on-surface-variant);
  }
  :global(html.pi) .pkg.alt:hover {
    box-shadow: inset 0 0 0 1px currentColor;
  }
  :global(html.pi) .pkg.alt.flatpak:hover {
    color: var(--primary-badge);
  }
  :global(html.pi) .pkg.alt:is(.pacman, .apt, .dnf, .zypper):hover {
    color: var(--tertiary-badge);
  }
  :global(html.pi) .pkg.alt.snap:hover {
    color: var(--secondary-badge);
  }
  .detail.switching .scroll {
    opacity: 0.7;
    transition: opacity 150ms var(--ease) 120ms;
  }
  .rating {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 13px;
    font-weight: 600;
  }

  .body {
    display: grid;
    grid-template-columns: 1fr 320px;
    gap: 28px;
    margin-top: 24px;
    align-items: start;
  }
  @media (max-width: 900px) {
    .body {
      grid-template-columns: 1fr;
    }
  }
  .desc {
    display: grid;
    gap: 12px;
    line-height: 1.6;
    font-size: 14.5px;
    max-width: 760px;
  }
  .desc .li {
    margin-top: -6px;
    padding-left: 8px;
  }
  .info {
    padding: 18px;
  }
  dl {
    display: grid;
    grid-template-columns: auto 1fr;
    gap: 8px 14px;
    margin: 0;
    font-size: 13px;
  }
  dt {
    color: var(--on-surface-variant);
  }
  dd {
    margin: 0;
    overflow-wrap: anywhere;
  }
  .web {
    display: flex;
    gap: 6px;
    align-items: start;
  }
  .web span {
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .icon-btn.xs {
    width: 24px;
    height: 24px;
    flex: none;
    margin-top: -3px;
  }
  .actions {
    display: flex;
    gap: 10px;
    align-items: center;
  }
  .mono {
    font-family: "JetBrains Mono", ui-monospace, monospace;
    font-size: 12px;
  }
</style>
