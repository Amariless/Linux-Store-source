<script lang="ts">
  import { untrack } from "svelte";
  import { coverShot, mediaUrl } from "../../src/lib/api";
  import { num, t, tn } from "../../src/lib/i18n.svelte";
  import { store } from "../../src/lib/store.svelte";
  import AppIcon from "../../src/components/AppIcon.svelte";
  import Enlarge from "../../src/components/Enlarge.svelte";
  import Icon from "../../src/components/Icon.svelte";
  import Lightbox from "../../src/components/Lightbox.svelte";
  import Refresh from "../../src/components/Refresh.svelte";
  import Shelf from "../../src/components/Shelf.svelte";
  import SkeletonGrid from "../../src/components/SkeletonGrid.svelte";
  import Adult from "./Adult.svelte";
  import Card from "./Card.svelte";
  import Filters from "./Filters.svelte";
  import GamePage from "./GamePage.svelte";
  import Notice from "./Notice.svelte";
  import { atPrice, itch, itchApi, LINUX, NONE, onPlatform, overMin, plain, platformName, priceName, problem, tagName, underMax, type Filter, type Item, type List, type Problem } from "./itch.svelte";

  let page: HTMLDivElement;
  const s = $derived(itch.status);
  const user = $derived(s?.user ?? null);

  // ---------- Portada ----------
  let shelves = $state.raw<{ id: string; title: string; filter: Partial<Filter>; items: Item[] }[]>([]);
  let stale = $state.raw<Problem | null>(null);
  let error = $state.raw<Problem | null>(null);
  let seq = 0;
  async function loadHome(my: number, fresh = false) {
    const want: { id: string; title: string; filter: Partial<Filter> }[] = [
      { id: "new", title: t("Nuevos y populares"), filter: { order: "new-and-popular" } },
      { id: "top", title: t("Mejor valorados"), filter: { order: "top-rated" } },
      { id: "free", title: t("Gratis"), filter: { price: "free" } },
      { id: "sale", title: t("En oferta"), filter: { price: "on-sale" } },
      { id: "tools", title: t("Herramientas para crear juegos"), filter: { tools: true } },
    ];
    // Cada una por su lado: si falla una, salen las demás. Se enseñan por orden
    // según llegan, sin esperar a la más lenta.
    const got: Item[][] = [];
    const show = () => {
      const n = got.findIndex((x) => !x);
      return want.slice(0, n < 0 ? got.length : n).flatMap((w, i) => (got[i].length ? [{ ...w, items: got[i] }] : []));
    };
    const r = await Promise.allSettled(
      want.map(async (w, i) => {
        try {
          const l = await itchApi.list({ ...NONE, ...w.filter }, itch.platforms, 1);
          got[i] = l.items.slice(0, 18);
          return l;
        } catch (e) {
          got[i] = [];
          throw e;
        } finally {
          if (my === seq && !fresh) shelves = show();
        }
      }),
    );
    if (my !== seq) return;
    const failed = r.find((x) => x.status === "rejected");
    const ok = show();
    if (ok.length) shelves = ok;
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
  /** La búsqueda por nombre (con cuenta) va por sus propias páginas, delante de lo
   *  del género. null: no se busca por nombre o no se ha podido. */
  let names = $state.raw<{ page: number; more: boolean } | null>(null);
  /** Hay un género que se llama como lo buscado. */
  const genre = $derived(!!asTag && itch.tags.some((x) => x.slug === asTag));
  /** Se están mirando las notas para filtrar por ellas. */
  let rating = $state(false);

  // La biblioteca suele contestar al momento, y muchas están vacías: los huecos
  // de carga aparecían y se iban en un parpadeo. Se enseña lo que se sabía de
  // ella y, si no se sabe nada, los huecos solo salen cuando de verdad tarda (y
  // entonces se quedan lo justo para poder verlos).
  const EMPTY = "itch-library-empty";
  let known: { id: number; items: Item[] } | null = null;
  let slow = $state(false);
  async function loadLibrary(my: number, fresh: boolean) {
    const id = user?.id ?? 0;
    if (!fresh) items = known?.id === id ? known.items : localStorage.getItem(EMPTY) === String(id) ? [] : null;
    let since = 0;
    const timer = setTimeout(() => {
      if (my !== seq || items) return;
      slow = true;
      since = Date.now();
    }, 400);
    try {
      const v = await itchApi.library();
      if (since) await new Promise((r) => setTimeout(r, since + 500 - Date.now()));
      if (my !== seq) return;
      known = { id, items: v };
      if (v.length) localStorage.removeItem(EMPTY);
      else localStorage.setItem(EMPTY, String(id));
      items = v;
    } finally {
      clearTimeout(timer);
    }
  }

  /** `fresh`: lo mismo otra vez, sin quitar lo que hay hasta que llegue. */
  async function load(fresh = false) {
    const my = ++seq;
    if (!fresh || error) {
      items = null;
      error = stale = null;
    }
    slow = false;
    more = false;
    names = fresh ? names : null;
    pageNo = 1;
    try {
      if (itch.library) await loadLibrary(my, fresh);
      else if (listing) {
        if (itch.query) await itch.loadTags();
        // Con cuenta se busca por nombre; lo del género, detrás y solo si existe.
        const none: List = { items: [], more: false, stale: null };
        const byName = itch.query && user ? itchApi.search(itch.query, 1).catch((e): List => ({ ...none, stale: problem(e) })) : null;
        // Si una de las dos falla, vale la otra.
        const byGenre = () => itchApi.list(ask, itch.platforms, 1);
        const soft = (e: unknown): List => ({ ...none, stale: problem(e) });
        const also = !byName ? byGenre() : genre ? byGenre().catch(soft) : null;
        const [near, found] = await Promise.all([byName ?? none, also]);
        if (my !== seq) return;
        // No se ha podido buscar por nombre: como sin cuenta, por género.
        const l = found ?? (near.stale && asTag ? await byGenre().catch(soft) : none);
        if (my !== seq) return;
        names = byName && !near.stale ? { page: 1, more: near.more } : null;
        const have = new Set(near.items.map((i) => i.url));
        const all = [...near.items, ...l.items.filter((i) => !have.has(i.url))];
        await rate(all);
        if (my !== seq) return;
        items = all;
        more = near.more || l.more;
        stale = near.stale ?? l.stale;
        await fill();
      } else await loadHome(my, fresh);
    } catch (e) {
      if (my !== seq) return;
      // Con algo que enseñar, se dice encima.
      if (listing ? items?.length : fresh && shelves.length) stale = problem(e);
      else error = problem(e);
    }
  }
  async function refresh() {
    await itchApi.fresh();
    await load(true);
  }
  const f = $derived(itch.filter ?? NONE);
  const authorName = (u: string) => new URL(u).hostname.match(/^(.+)\.itch\.io$/)?.[1] ?? u.slice(u.lastIndexOf("/") + 1);
  /** Lo que se le pide a itch.io. Sin cuenta, lo buscado es una etiqueta más. */
  const ask = $derived(asTag ? { ...f, tags: [...new Set([...f.tags, asTag])] } : f);
  /** itch.io ya filtra sus listas, menos por precio máximo; lo que viene de tu
   *  cuenta, no. En la biblioteca el precio da igual. */
  const own = $derived((!!itch.query && !!user) || !!f.author);
  const shown = $derived((items ?? []).filter((i) => (itch.library ? onPlatform(i, itch.platforms) : (!own || (onPlatform(i, itch.platforms) && atPrice(i, f.price))) && underMax(i, f.max) && overMin(i, f.min))).filter((i) => itch.adult.mode !== "hide" || itch.veil(i.url, i.adult) !== "adult"));
  /** Los que no salen por ser para adultos, que se dicen aparte. */
  const adults = $derived(itch.adult.mode === "hide" ? (items ?? []).filter((i) => itch.veil(i.url, i.adult) === "adult").length : 0);
  const hidden = $derived((items?.length ?? 0) - shown.length - adults);
  /** Se ha pedido justo eso: antes de enseñar nada, se pregunta. */
  const asking = $derived(!itch.library && ask.tags.some((x) => s?.adult_tags.includes(x)) && (itch.adult.mode === "hide" || (itch.adult.mode === "censor" && !itch.adult.chosen)));
  /** Los filtros puestos, para decirlos cuando esconden algo. */
  const filters = $derived([
    itch.platforms.length ? itch.platforms.map(platformName).join(", ") : "",
    ...(itch.library ? [] : [f.price && priceName(f.price), f.max !== null ? t("Hasta {price} $", { price: f.max }) : "", f.min !== null ? `★ ${t("{n} o más", { n: num(f.min) })}` : "", ...f.tags.map(tagName)]),
  ].filter(Boolean).join(" · "));
  /** Para filtrar por nota hay que saberla. */
  async function rate(v: Item[]) {
    if (f.min === null || itch.library) return;
    rating = true;
    await itch.rate(v);
    rating = false;
  }
  /** Con un precio máximo o una nota mínima puede quedar poco de cada página: se
   *  miran unas cuantas más antes de pararse (menos con la nota, que va juego a
   *  juego). */
  async function fill() {
    const my = seq;
    if (items) await rate(items);
    for (let n = 0; n < (f.min === null ? 5 : 3) && my === seq && more && (f.max !== null || f.min !== null) && shown.length < 12; n++) await loadMore();
  }
  $effect(() => {
    f.max;
    f.min;
    untrack(fill);
  });
  async function loadMore() {
    if (moreBusy || !more || !items) return;
    const my = seq;
    moreBusy = true;
    try {
      // Primero todo lo que se llama así; después, lo del género.
      const named = names?.more ? names : null;
      const l = named ? await itchApi.search(itch.query, named.page + 1) : await itchApi.list(ask, itch.platforms, pageNo + 1);
      const have = new Set(items.map((i) => i.url));
      const fresh = l.items.filter((i) => !have.has(i.url));
      if (my === seq) await rate(fresh);
      if (my === seq) {
        items = [...items, ...fresh];
        more = l.more && fresh.length > 0;
        if (named) {
          names = { page: named.page + 1, more };
          more ||= genre;
        } else pageNo++;
      }
    } catch (e) {
      if (my === seq) {
        // Sin más por nombre, aún queda lo del género.
        more = !!names?.more && genre;
        if (names) names = { ...names, more: false };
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
    const k = JSON.stringify(itch.library ? ["library", user?.id] : listing ? [{ ...ask, max: null, min: null, tags: f.tags }, itch.platforms, itch.query, itch.query && user?.id] : ["home", itch.platforms]);
    if (k === key) return;
    key = k;
    if (page) page.scrollTop = 0;
    untrack(() => load());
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
        : f.author
          ? t("Todo lo de {name}", { name: authorName(f.author) })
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
    <Refresh run={refresh} />
  </div>

  {#if s && !itch.library}
    <div class="cats">
      <div class="chips">
      {#if !f.tools}<button class="chip" class:on={!listing} aria-pressed={!listing} onclick={() => itch.open(null)}><Icon name="compass" size={16} />{t("Destacados")}</button>{/if}
      <button class="chip" class:on={listing} aria-pressed={listing} onclick={() => (itch.query || itch.library || f.author ? itch.open({ ...f, author: "" }) : !listing && itch.set({}))}><Icon name="grid" size={16} />{t("Todos")}</button>
      </div>
      <Filters tags={!f.author} order={!f.author} />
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
          {#if itch.query}{!names ? t("Lo del género «{query}».", { query: itch.query }) : genre ? t("Lo que se llama así y, detrás, lo del género «{query}».", { query: itch.query }) : t("Lo que itch.io encuentra con ese nombre.")}
          {:else if itch.library && !items}&nbsp;
          {:else if items && !more && !asking}{tn(shown.length, "{n} resultado", "{n} resultados")}
          {:else if itch.platforms.join() === LINUX.join()}{t("Solo lo que tiene versión para Linux")}
          {:else if itch.platforms.length}{t("Lo que hay para {list}", { list: itch.platforms.map(platformName).join(", ") })}
          {:else}{t("De todas las plataformas")}{/if}
        </p>
      </div>
      {#if itch.library}<Filters price={false} tags={false} order={false} />{/if}
    </div>
  {/if}

  {#snippet web()}<button class="btn small tonal" onclick={() => itchApi.webSearch(itch.query).catch((e) => store.showToast(problem(e).text, "error"))}><Icon name="search" size={16} />{t("Buscar «{query}» en itch.io", { query: itch.query })}</button>{/snippet}
  {#if itch.query && items && !names}
    <p class="note"><Icon name="info" size={18} /><span>{user ? t("No se ha podido buscar por nombre. Prueba en la web de itch.io.") : t("Sin entrar en itch.io solo se puede buscar por género.")}</span>{#if !user && s?.supported}<button class="btn small text" onclick={() => (itch.setup = { page: null })}>{t("Entrar en itch.io")}</button>{/if}{@render web()}</p>
  {/if}

  {#if asking}
    <Adult />
  {:else if error}
    <Notice p={error} {retry} />
  {:else}
    {#if stale}<Notice p={stale} {retry} soft />{/if}
    {#if !listing}
      {#each shelves as x (x.id)}
        <Shelf title={x.title} items={x.items} min={250} onmore={() => itch.open(x.filter)}>
          {#snippet card(i: Item)}<Card item={i} />{/snippet}
        </Shelf>
      {:else}<div style="height:24px"></div><SkeletonGrid />{/each}
      {#if shelves.length}<div class="end"><button class="btn tonal" onclick={() => itch.set({})}><Icon name="grid" />{t("Ver todos los juegos")}</button></div>{/if}
    {:else if !items || (rating && !shown.length)}
      {#if rating}<p class="muted" role="status">{t("Mirando las notas…")}</p>{/if}
      {#if !itch.library || slow}<SkeletonGrid />{/if}
    {:else if !shown.length}
      <div class="empty">
        <Icon name="game" />
        {#if adults && !hidden}
          <p>{tn(adults, "{n} juego para adultos, oculto.", "{n} juegos para adultos, ocultos.")}</p>
        {:else if hidden || (!itch.library && !itch.query && filters)}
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
      {#if adults}<p class="hidden muted"><Icon name="hidden" size={16} />{tn(adults, "{n} juego para adultos, oculto.", "{n} juegos para adultos, ocultos.")} <button class="btn small text" onclick={() => store.openSettings("itch")}>{t("Cambiarlo en Ajustes")}</button></p>{/if}
      {#if more}<div class="end"><button class="btn tonal" disabled={moreBusy} onclick={loadMore}>{moreBusy ? t("Cargando…") : t("Cargar más")}</button></div>{/if}
    {/if}
    {#if itch.query && names && items && !more}<div class="end">{@render web()}</div>{/if}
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
