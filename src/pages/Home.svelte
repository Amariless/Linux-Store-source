<script lang="ts">
  import { t } from "../lib/i18n.svelte";
  import { api, mediaUrl, type AppEntry, type HomeLists, type SourceKind } from "../lib/api";
  import { categoryLabel } from "../lib/format";
  import { store } from "../lib/store.svelte";
  import AppIcon from "../components/AppIcon.svelte";
  import Icon from "../components/Icon.svelte";
  import Shelf from "../components/Shelf.svelte";
  import SkeletonGrid from "../components/SkeletonGrid.svelte";

  /** Categorías con estantería propia; las demás, en los chips de arriba. */
  // La clase la pone Rust antes de cargar la página: env llega más tarde.
  const light = document.documentElement.classList.contains("lite");
  const FEATURED = light ? ["Game", "AudioVideo"] : ["Game", "AudioVideo", "Graphics", "Development"];
  const SHELF = light ? 8 : 16;

  let lists = $state<HomeLists | null>(null);
  let popular = $state<AppEntry[]>([]);
  let rated = $state<AppEntry[]>([]);
  let cats = $state<{ id: string; items: AppEntry[] }[]>([]);
  let shot = $state<string | null>(null);
  let loaded = $state(false);
  let failed = $state<string | null>(null);
  let retry = $state(0);
  let seq = 0;

  /** Captura de la app del día, ya descargada y decodificada: así aparece
   *  entera con la portada en vez de saltar un momento después. */
  /** La captura entra con un fundido, también si ya estaba en caché. */
  function reveal(img: HTMLImageElement) {
    const show = () => requestAnimationFrame(() => img.classList.add("on"));
    if (img.complete && img.naturalWidth > 0) show();
    else img.addEventListener("load", show, { once: true });
  }

  async function preload(src: string | null): Promise<string | null> {
    const url = mediaUrl(src);
    if (!url) return null;
    const img = new Image();
    img.src = url;
    return img.decode().then(
      () => url,
      () => null,
    );
  }

  /** Las listas de Flathub (app del día…) aún no han llegado: su sitio se
   *  reserva, para que la página no salte. */
  let waiting = $state(true);

  async function loadLists(my: number, srcs: SourceKind[]) {
    let l: HomeLists;
    try {
      l = await api.home(srcs);
    } catch (e) {
      // Sin ellas la portada sigue sirviendo: solo falta la selección.
      console.error("portada", e);
      if (my === seq) waiting = false;
      return null;
    }
    if (my !== seq) return null;
    const day = l.day;
    // Sin captura se vuelve a pedir: su ficha pudo no estar cargada todavía.
    if (day && (day.id !== lists?.day?.id || !shot)) {
      shot = null;
      Promise.resolve(l.day_shot ?? api.homeShot())
        .then(preload)
        .then((u) => lists?.day?.id === day.id && (shot = u))
        .catch((e) => console.error("captura", e));
    }
    lists = l;
    waiting = false;
    return l;
  }

  async function load() {
    const srcs = $state.snapshot(store.sources);
    const my = ++seq;
    const homeP = loadLists(my, srcs);
    let p: AppEntry[];
    try {
      p = await api.browse(null, srcs, 0, light ? 12 : 24);
    } catch (e) {
      if (my === seq) failed = String(e);
      store.booted = true;
      return;
    }
    if (my !== seq) return;
    failed = null;
    popular = p;
    loaded = true;
    if (!p.length) {
      // La primera vez no hay nada guardado: un momento de margen y después
      // la interfaz, que ya se puede usar, con su esqueleto.
      setTimeout(() => (store.booted = true), store.catalogLoading ? 1500 : 0);
      return;
    }
    // Las listas guardadas llegan enseguida: se entra con todo puesto.
    if (!store.booted) await Promise.race([homeP, new Promise((r) => setTimeout(r, 250))]);
    store.booted = true;
    const l = await homeP;
    const all = await Promise.all([api.browse(null, srcs, 0, 80, "rating"), ...FEATURED.map((id) => api.browse(id, srcs, 0, 60))]).catch((e) => {
      store.showToast(String(e), "error");
      return null;
    });
    if (my !== seq || !all) return;
    const [r, ...c] = all;
    // Cada app, una sola vez en toda la portada: hay más que descubrir.
    const key = (a: AppEntry) => a.appstream_id?.toLowerCase() ?? a.source + a.id;
    const seen = new Set([...p, ...(l?.week ?? []), ...(l?.day ? [l.day] : [])].map(key));
    const take = (items: AppEntry[]) => items.filter((a) => !seen.has(key(a)) && seen.add(key(a))).slice(0, SHELF);
    if (l) lists = { ...l, trending: take(l.trending), fresh: take(l.fresh) };
    rated = take(r);
    cats = FEATURED.map((id, i) => ({ id, items: take(c[i]) }));
  }
  $effect(() => {
    store.catalogTick;
    store.installedTick;
    store.homeTick;
    store.sources;
    retry;
    load();
  });
  const week = $derived((lists?.week ?? []).slice(0, 5));
</script>

{#if failed && !popular.length}
  <div class="empty">
    <Icon name="warn" />
    <p>{t("No se pudo cargar la portada.")}</p>
    <p class="muted small">{failed}</p>
    <button class="btn tonal" onclick={() => retry++}><Icon name="refresh" size={18} />{t("Reintentar")}</button>
  </div>
{:else if !loaded || (popular.length === 0 && store.catalogLoading)}
  <div class="wait">
    {#if loaded}<p class="muted loading" role="status">{t("Cargando el catálogo por primera vez…")}</p>{/if}
    <SkeletonGrid count={12} />
  </div>
{:else if popular.length === 0}
  <div class="empty">
    <Icon name={store.catalogErrors.length ? "warn" : "box"} />
    {#if store.catalogErrors.length}
      <p>{t("No se pudo cargar el catálogo.")}</p>
      {#each store.catalogErrors as e (e.kind)}<p class="muted small">{e.label}: {e.error}</p>{/each}
    {:else if store.sources.length}
      <p>{t("No hay apps aquí con estas fuentes.")}</p>
    {:else}
      <p>{t("{distro} no incluye una lista de apps con nombre, icono y descripción.", { distro: store.env?.distro.name })}</p>
      <p class="muted small">{t("Cualquier paquete se puede buscar por su nombre, arriba.")}</p>
    {/if}
    {#if !store.catalogErrors.length && (store.env?.flathub === "no-flatpak" || store.env?.flathub === "no-remote")}
      <button class="btn filled" onclick={() => (store.flathubOpen = true)}><Icon name="globe" size={18} />{t("Activar Flathub")}</button>
    {:else}
      <button class="btn tonal" onclick={() => store.reloadCatalog()}><Icon name="refresh" size={18} />{t("Reintentar")}</button>
    {/if}
  </div>
{:else}
  {#if waiting}
    <div class="picks both" aria-hidden="true">
      <section><h2 class="section-title">{t("App del día")}</h2><div class="day skeleton"></div></section>
      <section><h2 class="section-title">{t("Selección de la semana")}</h2><div class="week skeleton"></div></section>
    </div>
  {:else if lists?.day || week.length}
    <div class="picks" class:both={lists?.day && week.length}>
      {#if lists?.day}
        {@const day = lists.day}
        <section>
          <h2 class="section-title">{t("App del día")}</h2>
          <button class="day" onclick={() => store.openDetail(day)} onmouseenter={() => store.prefetch(day)}>
            <span class="about">
              <AppIcon src={day.icon} name={day.name} size={72} eager />
              <span class="name">{day.name}</span>
              <span class="summary">{day.summary}</span>
            </span>
            {#if shot}<img src={shot} alt="" draggable="false" use:reveal onerror={() => (shot = null)} />{/if}
          </button>
        </section>
      {/if}
      {#if week.length}
        <section>
          <h2 class="section-title">{t("Selección de la semana")}</h2>
          <div class="week">
            {#each week as a (a.source + a.id)}
              <button onclick={() => store.openDetail(a)} onmouseenter={() => store.prefetch(a)}>
                <AppIcon src={a.icon} name={a.name} size={36} eager />
                <span class="two"><span class="name">{a.name}</span><span class="summary">{a.summary}</span></span>
              </button>
            {/each}
          </div>
        </section>
      {/if}
    </div>
  {/if}

  <Shelf title={t("Populares")} items={popular} rows={2} onmore={() => (store.category = "all")} />
  <Shelf title={t("En tendencia")} items={lists?.trending ?? []} />
  <Shelf title={t("Novedades")} items={lists?.fresh ?? []} />
  {#if store.reviews}
    <Shelf
      title={t("Mejor valoradas")}
      items={rated}
      onmore={() => {
        store.order = "rating";
        store.category = "all";
      }}
    />
  {/if}
  {#each cats as c (c.id)}
    <Shelf title={categoryLabel(c.id)} items={c.items} onmore={() => (store.category = c.id)} />
  {/each}
  {#if store.env?.flathub === "no-flatpak" || store.env?.flathub === "no-remote"}
    <div class="more-apps card">
      <p>{t("Flathub publica miles de apps que funcionan igual en cualquier distribución. Cada una trae sus propias dependencias y no toca los paquetes del sistema.")}</p>
      <button class="btn tonal" onclick={() => (store.flathubOpen = true)}><Icon name="globe" size={18} />{t("Activar Flathub")}</button>
    </div>
  {/if}
  <div class="end"><button class="btn tonal" onclick={() => (store.category = "all")}><Icon name="grid" />{t("Ver todas las apps")}</button></div>
{/if}

<style>
  .wait {
    margin-top: 28px;
  }
  .more-apps {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 24px;
    margin-top: 32px;
    padding: 16px 20px;
  }
  .more-apps p {
    max-width: 65ch;
  }
  .more-apps .btn {
    flex: none;
  }
  .loading {
    margin-bottom: 14px;
  }
  .picks.both {
    display: grid;
    grid-template-columns: minmax(0, 1.75fr) minmax(0, 1fr);
    gap: 14px;
  }
  .picks .section-title {
    margin: 24px 0 12px;
  }
  .day {
    position: relative;
    display: flex;
    width: 100%;
    height: 276px;
    padding: 0;
    overflow: hidden;
    text-align: left;
    border-radius: var(--radius-l);
    background: var(--surface-container);
    box-shadow: var(--shadow-card);
    transition: background-color var(--t-fast) var(--ease);
  }
  :global(html.pi) .day:hover {
    background: var(--surface-container-high);
  }
  .about {
    flex: none;
    width: 44%;
    padding: 24px;
    display: flex;
    flex-direction: column;
    justify-content: center;
    gap: 8px;
  }
  .day .name {
    margin-top: 8px;
    font-size: 24px;
    font-weight: 600;
    letter-spacing: -0.01em;
    line-height: 1.15;
    overflow-wrap: anywhere;
  }
  .day .summary {
    color: var(--on-surface-variant);
    line-height: 1.45;
    display: -webkit-box;
    -webkit-line-clamp: 3;
    line-clamp: 3;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }
  /* La captura asoma por la esquina, apoyada en la tarjeta. */
  .day img {
    position: absolute;
    left: 44%;
    top: 32px;
    width: 72%;
    height: 320px;
    object-fit: cover;
    object-position: left top;
    border-radius: 12px 0 0 0;
    box-shadow: 0 10px 30px rgb(0 0 0 / 0.28);
    opacity: 0;
    transition:
      opacity 240ms var(--ease),
      transform 320ms var(--ease-emph);
  }
  .day img:global(.on) {
    opacity: 1;
  }
  :global(html.pi) .day:hover img {
    transform: translate(-6px, -6px);
  }
  .week {
    display: grid;
    grid-auto-rows: 1fr;
    height: 276px;
    padding: 6px;
    border-radius: var(--radius-l);
    background: var(--surface-container-low);
    box-shadow: var(--shadow-card);
  }
  .week button {
    display: flex;
    align-items: center;
    gap: 12px;
    min-width: 0;
    padding: 0 12px;
    text-align: left;
    border-radius: 18px;
    transition: background-color var(--t-fast) var(--ease);
  }
  :global(html.pi) .week button:hover {
    background: var(--surface-container-high);
  }
  .two {
    min-width: 0;
    display: grid;
  }
  .two .name {
    font-weight: 600;
  }
  .two .summary {
    font-size: 12px;
    color: var(--on-surface-variant);
  }
  .two span {
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .end {
    display: grid;
    place-items: center;
    margin-top: 40px;
  }
  @media (max-width: 900px) {
    .picks.both {
      grid-template-columns: minmax(0, 1fr);
    }
  }
</style>
