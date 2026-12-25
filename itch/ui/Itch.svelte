<script lang="ts">
  import { untrack } from "svelte";
  import { coverShot, mediaUrl } from "../../src/lib/api";
  import { t, tn } from "../../src/lib/i18n.svelte";
  import { store } from "../../src/lib/store.svelte";
  import AppIcon from "../../src/components/AppIcon.svelte";
  import Enlarge from "../../src/components/Enlarge.svelte";
  import Icon from "../../src/components/Icon.svelte";
  import Lightbox from "../../src/components/Lightbox.svelte";
  import Shelf from "../../src/components/Shelf.svelte";
  import SkeletonGrid from "../../src/components/SkeletonGrid.svelte";
  import Card from "./Card.svelte";
  import Filters from "./Filters.svelte";
  import GamePage from "./GamePage.svelte";
  import Notice from "./Notice.svelte";
  import { atPrice, itch, itchApi, LINUX, NONE, onPlatform, plain, platformName, priceName, problem, tagName, underMax, type Filter, type Item, type Problem } from "./itch.svelte";

  let page: HTMLDivElement;
  const s = $derived(itch.status);
  const user = $derived(s?.user ?? null);

  // ---------- Portada ----------
  let shelves = $state.raw<{ id: string; title: string; filter: Partial<Filter>; items: Item[] }[]>([]);
  let stale = $state.raw<Problem | null>(null);
  let error = $state.raw<Problem | null>(null);
  let seq = 0;
  async function loadHome(my: number) {
    const want: { id: string; title: string; filter: Partial<Filter> }[] = [
      { id: "new", title: t("Nuevos y populares"), filter: { order: "new-and-popular" } },
      { id: "top", title: t("Mejor valorados"), filter: { order: "top-rated" } },
      { id: "free", title: t("Gratis"), filter: { price: "free" } },
      { id: "sale", title: t("En oferta"), filter: { price: "on-sale" } },
      { id: "tools", title: t("Herramientas para crear juegos"), filter: { tools: true } },
    ];
    // Cada una por su lado: si falla una, salen las demás.
    const r = await Promise.allSettled(want.map((w) => itchApi.list({ ...NONE, ...w.filter }, itch.platforms, 1)));
    if (my !== seq) return;
    const failed = r.find((x) => x.status === "rejected");
    const ok = want.flatMap((w, i) => {
      const x = r[i];
      return x.status === "fulfilled" && x.value.items.length ? [{ ...w, items: x.value.items.slice(0, 18) }] : [];
    });
    shelves = ok;
    stale = r.map((x) => (x.status === "fulfilled" ? x.value.stale : null)).find((p) => p) ?? (failed && ok.length ? problem(failed.reason) : null);
    if (!ok.length) throw failed?.reason ?? t("itch.io no ha devuelto ningún juego.");
  }

  // ---------- Listas, búsqueda y biblioteca ----------
  let items = $state.raw<Item[] | null>(null);
  let more = $state(false);
  let moreBusy = $state(false);
  let pageNo = 1;
  /** Lo buscado, como género: por su nombre de aquí («plataformas» vale por «De
   *  plataformas») o por el de itch.io. */
  const asTag = $derived.by(() => {
    const q = plain(itch.query).replace(/^de /, "");
    if (!q) return "";
    return itch.tags.find((x) => plain(tagName(x.slug)).replace(/^de /, "") === q || plain(x.name) === q)?.slug ?? q.replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "");
  });
  const listing = $derived(itch.library || !!itch.query || !!itch.filter);

  async function load() {
    const my = ++seq;
    items = null;
    error = stale = null;
    more = false;
    pageNo = 1;
    try {
      if (itch.library) {
        const v = await itchApi.library();
        if (my === seq) items = v;
      } else if (listing) {
        if (itch.query) await itch.loadTags();
        // Con cuenta, delante, lo que ya se conoce con ese nombre.
        const [l, near] = await Promise.all([itchApi.list(ask, itch.platforms, 1), itch.query && user ? itchApi.search(itch.query).catch(() => []) : []]);
        if (my !== seq) return;
        const have = new Set(near.map((i) => i.url));
        items = [...near, ...l.items.filter((i) => !have.has(i.url))];
        more = l.more;
        stale = l.stale;
        await fill();
      } else await loadHome(my);
    } catch (e) {
      if (my === seq) error = problem(e);
    }
  }
  const f = $derived(itch.filter ?? NONE);
  /** Lo que se le pide a itch.io. Sin cuenta, lo buscado es una etiqueta más. */
  const ask = $derived(asTag ? { ...f, tags: [...new Set([...f.tags, asTag])] } : f);
  /** itch.io ya filtra sus listas, menos por precio máximo; lo que viene de tu
   *  cuenta, no. En la biblioteca el precio da igual. */
  const own = $derived(!!itch.query && !!user);
  const shown = $derived((items ?? []).filter((i) => (itch.library ? onPlatform(i, itch.platforms) : (!own || (onPlatform(i, itch.platforms) && atPrice(i, f.price))) && underMax(i, f.max))));
  const hidden = $derived((items?.length ?? 0) - shown.length);
  /** Los filtros puestos, para decirlos cuando esconden algo. */
  const filters = $derived([
    itch.platforms.length ? itch.platforms.map(platformName).join(", ") : "",
    ...(itch.library ? [] : [f.price && priceName(f.price), f.max !== null ? t("Hasta {price} $", { price: f.max }) : "", ...f.tags.map(tagName)]),
  ].filter(Boolean).join(" · "));
  /** Con un precio máximo puede quedar poco de cada página: se miran unas
   *  cuantas más antes de pararse. */
  async function fill() {
    const my = seq;
    for (let n = 0; n < 5 && my === seq && more && f.max !== null && shown.length < 12; n++) await loadMore();
  }
  $effect(() => {
    f.max;
    untrack(fill);
  });
  async function loadMore() {
    if (moreBusy || !more || !items) return;
    const my = seq;
    moreBusy = true;
    try {
      const l = await itchApi.list(ask, itch.platforms, pageNo + 1);
      if (my === seq) {
        pageNo++;
        const have = new Set(items.map((i) => i.url));
        const fresh = l.items.filter((i) => !have.has(i.url));
        items = [...items, ...fresh];
        more = l.more && fresh.length > 0;
      }
    } catch (e) {
      if (my === seq) {
        more = false;
        store.showToast(problem(e).text, "error");
      }
    }
    moreBusy = false;
  }
  const onScroll = () => {
    if (listing && page.scrollTop + page.clientHeight > page.scrollHeight - 1400) loadMore();
  };

  // Nada hasta que se abre la pestaña (App la monta antes, oculta).
  let key = "";
  $effect(() => {
    if (store.tab !== "itch") return;
    if (!s) {
      untrack(() => itch.loadStatus().catch((e) => (error = problem(e))));
      return;
    }
    // Lo que se filtra aquí no obliga a pedirlo otra vez.
    const k = JSON.stringify(itch.library ? ["library", user?.id] : listing ? [{ ...ask, max: null, tags: f.tags }, itch.platforms, itch.query, itch.query && user?.id] : ["home", itch.platforms]);
    if (k === key) return;
    key = k;
    if (page) page.scrollTop = 0;
    untrack(load);
  });
  async function retry() {
    error = null;
    try {
      await itch.loadStatus();
    } catch (e) {
      error = problem(e);
      return;
    }
    load();
  }

  const kind = $derived(itch.library ? "library" : f.tools ? "tools" : "games");
  const title = $derived(
    itch.library
      ? t("Tu biblioteca")
      : itch.query
        ? t("Resultados en itch.io")
          : f.tags.length
            ? f.tags.map(tagName).join(" + ")
            : f.tools
              ? t("Herramientas para crear juegos")
              : t("Todos los juegos"),
  );

  // ---------- Perfil ----------
  /** Se ha pulsado «Cerrar sesión»: falta confirmarlo. */
  let account = $state(false);
  let photo = $state(false);
  $effect(() => {
    if (!itch.library) account = false;
    // El nombre y la foto pueden haber cambiado desde que se entró.
    else untrack(() => itchApi.me().then(() => itch.loadStatus(), () => {}));
  });
  async function logout() {
    account = false;
    try {
      await itchApi.logout();
      await itch.loadStatus();
      if (itch.library) itch.open(null);
    } catch (e) {
      store.showToast(problem(e).text, "error");
    }
  }
</script>

<div class="page" bind:this={page} onscroll={onScroll}>
  <p class="caution" role="note">
    <Icon name="warn" size={20} />
    <span>
      <strong>{t("itch.io no firma ni revisa los juegos: cualquiera puede subir uno.")}</strong>
      {s && !s.isolate ? t("Este equipo no permite aislarlos, así que podrían ver tus archivos: instala solo los de autores en los que confíes.") : t("Aquí se abren aislados: no ven tus archivos. Aun así, instala solo los de autores en los que confíes.")}
    </span>
  </p>

  <div class="bar">
    <div class="seg" role="group" aria-label={t("Lista")}>
      <button class:on={kind === "games"} aria-pressed={kind === "games"} onclick={() => itch.open(null)}><Icon name="game" size={16} />{t("Juegos")}</button>
      <button class:on={kind === "tools"} aria-pressed={kind === "tools"} onclick={() => itch.open({ tools: true })}><Icon name="tool" size={16} />{t("Herramientas")}</button>
      {#if user}<button class:on={kind === "library"} aria-pressed={kind === "library"} onclick={() => itch.openLibrary()}><Icon name="grid" size={16} />{t("Tu biblioteca")}</button>{/if}
    </div>
    {#if user}
      {#if !itch.library}<button class="btn small text me" title={t("Tu perfil de itch.io")} aria-label={t("Tu perfil de itch.io")} onclick={() => itch.openLibrary()}><AppIcon src={user.cover} name={user.name} size={24} person />{user.name}</button>{/if}
    {:else if s?.supported}
      <button class="btn small tonal" onclick={() => (itch.setup = { page: null })}><Icon name="user" size={16} />{t("Entrar en itch.io")}</button>
    {/if}
  </div>

  {#if s && !itch.library}
    <div class="cats">
      <div class="chips">
      {#if !f.tools}<button class="chip" class:on={!listing} aria-pressed={!listing} onclick={() => itch.open(null)}><Icon name="compass" size={16} />{t("Destacados")}</button>{/if}
      <button class="chip" class:on={listing} aria-pressed={listing} onclick={() => !listing && itch.set({})}><Icon name="grid" size={16} />{t("Todos")}</button>
      </div>
      <Filters />
    </div>
  {/if}

  {#if itch.library && user}
    <section class="profile card" aria-label={t("Tu perfil de itch.io")}>
      <Enlarge label={t("Ampliar la foto")} radius="50%" off={!mediaUrl(user.cover)} onclick={() => (photo = true)}><AppIcon src={user.cover} name={user.name} size={84} person /></Enlarge>
      <div class="names">
        <h1 class="selectable">{user.name}</h1>
        <p class="muted selectable">{[user.username && `@${user.username}`, user.developer && t("Publica juegos")].filter(Boolean).join(" · ")}</p>
      </div>
      <div class="links">
        {#if account}
          <span>{t("¿Cerrar la sesión de {name}?", { name: user.name })}</span>
          <button class="btn small text" onclick={() => (account = false)}>{t("Cancelar")}</button>
          <button class="btn small tonal" onclick={logout}>{t("Cerrar sesión")}</button>
        {:else}
          {#if user.url}<button class="btn small tonal" onclick={() => store.openLink(user.url)}><Icon name="external" size={16} />{t("Tu página pública")}</button>{/if}
          {#if s}<button class="btn small tonal" onclick={() => store.openLink(s.purchases_page)}><Icon name="cart" size={16} />{t("Tus compras")}</button>{/if}
          <button class="btn small text" onclick={() => (account = true)}>{t("Cerrar sesión")}</button>
        {/if}
      </div>
    </section>
  {/if}

  {#if listing}
    <div class="head">
      <div>
        <h1 class="page-title">{title}</h1>
        <p class="muted">
          {#if itch.query}{user ? t("Lo del género «{query}» y lo tuyo que se llama así.", { query: itch.query }) : t("Lo del género «{query}».", { query: itch.query })}
          {:else if items && !more}{tn(shown.length, "{n} resultado", "{n} resultados")}
          {:else if itch.platforms.join() === LINUX.join()}{t("Solo lo que tiene versión para Linux")}
          {:else if itch.platforms.length}{t("Lo que hay para {list}", { list: itch.platforms.map(platformName).join(", ") })}
          {:else}{t("De todas las plataformas")}{/if}
        </p>
      </div>
      {#if itch.library}<Filters price={false} tags={false} order={false} />{/if}
    </div>
  {/if}

  {#if itch.query}
    <p class="note"><Icon name="info" size={18} /><span>{t("Aquí solo se puede buscar por género. Por nombre, en la web de itch.io.")}</span><button class="btn small tonal" onclick={() => itchApi.webSearch(itch.query).catch((e) => store.showToast(problem(e).text, "error"))}><Icon name="search" size={16} />{t("Buscar «{query}» en itch.io", { query: itch.query })}</button></p>
  {/if}

  {#if error}
    <Notice p={error} {retry} />
  {:else}
    {#if stale}<Notice p={stale} {retry} soft />{/if}
    {#if !listing}
      {#each shelves as x (x.id)}
        <Shelf title={x.title} items={x.items} min={250} onmore={() => itch.open(x.filter)}>
          {#snippet card(i: Item)}<Card item={i} />{/snippet}
        </Shelf>
      {:else}<div style="height:24px"></div><SkeletonGrid />{/each}
    {:else if !items}
      <SkeletonGrid />
    {:else if !shown.length}
      <div class="empty">
        <Icon name="game" />
        {#if hidden || (!itch.library && !itch.query && filters)}
          <p>{t("Nada que mostrar con estos filtros.")}<br /><strong>{filters}</strong></p>
          <div class="row">
            <button class="btn tonal" onclick={() => itch.clear()}>{t("Quitar filtros")}</button>
            {#if itch.platforms.length}<button class="btn text" onclick={() => itch.setPlatforms([])}>{t("Ver todas las plataformas")}</button>{/if}
          </div>
        {:else}
        <p>{itch.library ? t("Aún no tienes juegos en tu cuenta. Los gratuitos se instalan sin añadirlos.") : itch.query ? t("Sin resultados para «{query}».", { query: itch.query }) : t("itch.io no ha devuelto ningún juego.")}</p>
        {/if}
      </div>
    {:else}
      <div class="grid">{#each shown as i (i.url)}<Card item={i} />{/each}</div>
      {#if hidden}<p class="hidden muted"><Icon name="info" size={16} />{tn(hidden, "Hay {n} más que no cumple los filtros ({list}).", "Hay {n} más que no cumplen los filtros ({list}).", { list: filters })} <button class="btn small text" onclick={() => itch.clear()}>{t("Quitar filtros")}</button></p>{/if}
      {#if more}<div class="end"><button class="btn tonal" disabled={moreBusy} onclick={loadMore}>{moreBusy ? t("Cargando…") : t("Cargar más")}</button></div>{/if}
    {/if}
  {/if}
</div>

{#if photo && user?.cover}<Lightbox shots={[coverShot(t("Foto de {name}", { name: user.name }), user.cover)]} onclose={() => (photo = false)} />{/if}

{#if itch.game}
  {#key itch.game}<GamePage url={itch.game} />{/key}
{/if}

<style>
  .caution {
    display: flex;
    gap: 12px;
    align-items: start;
    margin-bottom: 18px;
    padding: 11px 16px;
    border-radius: var(--radius-m);
    background: var(--error-container);
    color: var(--on-error-container);
    font-size: 13.5px;
    line-height: 1.45;
  }
  .caution :global(svg) {
    flex: none;
  }
  .caution strong {
    font-weight: 600;
  }
  .bar {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    align-items: center;
    margin-bottom: 14px;
  }
  .seg {
    display: inline-flex;
    margin-right: auto;
    padding: 3px;
    border-radius: 12px;
    background: var(--surface-container);
  }
  .seg button {
    display: flex;
    gap: 7px;
    align-items: center;
    height: 32px;
    padding: 0 16px;
    border-radius: 9px;
    font-size: 13px;
    font-weight: 500;
    color: var(--on-surface-variant);
  }
  .seg button.on {
    background: var(--selected);
    color: var(--on-selected);
  }
  .me {
    gap: 8px;
    max-width: 260px;
    padding-left: 6px;
    overflow: hidden;
  }
  .profile {
    display: flex;
    flex-wrap: wrap;
    gap: 14px 20px;
    align-items: center;
    padding: 20px 24px;
  }
  .names {
    flex: 1 1 200px;
    min-width: 0;
  }
  .names h1 {
    font-size: 22px;
    font-weight: 650;
    overflow-wrap: anywhere;
  }
  .links {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    align-items: center;
    font-size: 13px;
  }
  .head {
    display: flex;
    flex-wrap: wrap;
    gap: 14px 24px;
    align-items: end;
    justify-content: space-between;
    margin: 26px 0 18px;
  }
  .note {
    display: flex;
    flex-wrap: wrap;
    gap: 10px 12px;
    align-items: center;
    margin-bottom: 18px;
    padding: 10px 14px;
    border-radius: var(--radius-m);
    background: var(--surface-container-low);
    font-size: 13.5px;
  }
  .note span {
    flex: 1 1 260px;
  }
  .cats {
    display: flex;
    flex-wrap: wrap;
    gap: 10px 20px;
    align-items: start;
  }
  .row,
  .hidden {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    align-items: center;
    justify-content: center;
  }
  .hidden {
    margin-top: 24px;
    font-size: 13px;
  }
  .grid {
    grid-template-columns: repeat(auto-fill, minmax(250px, 1fr));
  }
  .end {
    display: grid;
    place-items: center;
    margin-top: 28px;
  }
</style>
