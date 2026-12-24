<script lang="ts">
  import { untrack } from "svelte";
  import { t, tn } from "../../src/lib/i18n.svelte";
  import { store } from "../../src/lib/store.svelte";
  import Icon from "../../src/components/Icon.svelte";
  import Shelf from "../../src/components/Shelf.svelte";
  import SkeletonGrid from "../../src/components/SkeletonGrid.svelte";
  import Card from "./Card.svelte";
  import GamePage from "./GamePage.svelte";
  import Notice from "./Notice.svelte";
  import { genreName, itch, itchApi, NONE, orderName, priceName, problem, type Filter, type Item, type Problem } from "./itch.svelte";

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
    const r = await Promise.allSettled(want.map((w) => itchApi.list({ ...NONE, ...w.filter }, 1)));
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
  /** Sin cuenta, itch.io solo deja buscar por etiqueta. */
  const asTag = $derived(itch.query && !user ? itch.query.toLowerCase().normalize("NFD").replace(/[\u0300-\u036f]/g, "").replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "") : "");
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
      } else if (itch.query && user) {
        const v = await itchApi.search(itch.query);
        if (my === seq) items = v;
      } else if (itch.query || itch.filter) {
        const l = await itchApi.list(itch.filter ?? { ...NONE, tag: asTag }, 1);
        if (my !== seq) return;
        items = l.items;
        more = l.more;
        stale = l.stale;
      } else await loadHome(my);
    } catch (e) {
      if (my === seq) error = problem(e);
    }
  }
  async function loadMore() {
    const f = itch.filter ?? (asTag ? { ...NONE, tag: asTag } : null);
    if (moreBusy || !more || !items || !f) return;
    const my = seq;
    moreBusy = true;
    try {
      const l = await itchApi.list(f, pageNo + 1);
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
    const k = JSON.stringify([itch.filter, itch.library, itch.query, itch.library || itch.query ? user?.id : 0]);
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

  const f = $derived(itch.filter ?? NONE);
  const set = (x: Partial<Filter>) => itch.open({ ...f, ...x });
  const kind = $derived(itch.library ? "library" : f.tools ? "tools" : "games");
  const title = $derived(
    itch.library
      ? t("Tu biblioteca")
      : itch.query && user
        ? t("Resultados en itch.io")
        : asTag || f.tag
          ? t("Etiqueta: {name}", { name: (asTag || f.tag).replaceAll("-", " ") })
          : f.genre
            ? genreName(f.genre)
            : f.tools
              ? t("Herramientas para crear juegos")
              : t("Todos los juegos"),
  );

  let account = $state(false);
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
      {#if account}
        <span class="who">{t("¿Cerrar la sesión de {name}?", { name: user.name })}</span>
        <button class="btn small text" onclick={() => (account = false)}>{t("Cancelar")}</button>
        <button class="btn small tonal" onclick={logout}>{t("Cerrar sesión")}</button>
      {:else}<button class="btn small text" title={t("Cerrar sesión")} onclick={() => (account = true)}><Icon name="user" size={16} />{user.name}</button>{/if}
    {:else if s?.supported}
      <button class="btn small tonal" onclick={() => (itch.setup = { page: null })}><Icon name="user" size={16} />{t("Entrar en itch.io")}</button>
    {/if}
  </div>

  {#if s && !itch.library}
    <div class="chips cats">
      {#if !f.tools}<button class="chip" class:on={!listing} aria-pressed={!listing} onclick={() => itch.open(null)}><Icon name="compass" size={16} />{t("Destacados")}</button>{/if}
      <button class="chip" class:on={!!itch.filter && !f.genre && !f.tag} aria-pressed={!!itch.filter && !f.genre && !f.tag} onclick={() => set({ genre: "", tag: "" })}><Icon name="grid" size={16} />{t("Todos")}</button>
      {#each f.tools ? [] : s.genres as g}
        <button class="chip" class:on={f.genre === g} aria-pressed={f.genre === g} onclick={() => set({ genre: g })}>{genreName(g)}</button>
      {/each}
    </div>
  {/if}

  {#if listing}
    <div class="head">
      <div>
        <h1 class="page-title">{title}</h1>
        <p class="muted">
          {#if itch.query && !user}{t("Sin cuenta, itch.io solo deja buscar por etiqueta. Entra para buscar por nombre.")}
          {:else if items && !more}{tn(items.length, "{n} para Linux", "{n} para Linux")}
          {:else}{t("Solo lo que tiene versión para Linux")}{/if}
        </p>
      </div>
      {#if s && itch.filter}
        <div class="tools">
          {#if f.tag}<button class="chip on" title={t("Quitar la etiqueta")} onclick={() => set({ tag: "" })}>{f.tag.replaceAll("-", " ")}<Icon name="close" size={14} /></button>{/if}
          <select bind:value={() => f.price, (v) => set({ price: v })} aria-label={t("Precio")}>{#each s.prices as p}<option value={p}>{priceName(p)}</option>{/each}</select>
          <select bind:value={() => f.order, (v) => set({ order: v })} aria-label={t("Ordenar")}>{#each s.orders as o}<option value={o}>{orderName(o)}</option>{/each}</select>
        </div>
      {/if}
    </div>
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
    {:else if !items.length}
      <div class="empty">
        <Icon name="game" />
        <p>{itch.library ? t("Aún no tienes juegos en tu cuenta. Los gratuitos se instalan sin añadirlos.") : itch.query ? t("Sin resultados para «{query}».", { query: itch.query }) : t("Nada que mostrar con estos filtros.")}</p>
      </div>
    {:else}
      <div class="grid">{#each items as i (i.url)}<Card item={i} />{/each}</div>
      {#if more}<div class="end"><button class="btn tonal" disabled={moreBusy} onclick={loadMore}>{moreBusy ? t("Cargando…") : t("Cargar más")}</button></div>{/if}
    {/if}
  {/if}
</div>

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
  .who {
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
  .tools {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }
  select {
    height: 32px;
    max-width: 220px;
    padding: 0 10px;
    border: 1px solid var(--outline-variant);
    border-radius: 10px;
    background: var(--surface-container);
    color: var(--on-surface);
    font: inherit;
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
