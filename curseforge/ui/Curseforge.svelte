<script lang="ts">
  import { untrack } from "svelte";
  import { num, t, tn } from "../../src/lib/i18n.svelte";
  import { mediaUrl } from "../../src/lib/api";
  import { date } from "../../src/lib/format";
  import { store } from "../../src/lib/store.svelte";
  import AppIcon from "../../src/components/AppIcon.svelte";
  import Icon from "../../src/components/Icon.svelte";
  import Refresh from "../../src/components/Refresh.svelte";
  import Wished from "../../src/components/Wished.svelte";
  import SkeletonGrid from "../../src/components/SkeletonGrid.svelte";
  import { cf, cfApi, problem, sortName, type Named, type Problem, type Project } from "./curseforge.svelte";
  import Install from "./Install.svelte";
  import ModPage from "./ModPage.svelte";
  import Notice from "./Notice.svelte";

  let page: HTMLDivElement;
  let classes = $state.raw<{ game: number; list: Named[] } | null>(null);
  let items = $state.raw<Project[] | null>(null);
  let total = $state(0);
  let more = $state(false);
  let moreBusy = $state(false);
  let pageNo = 0;
  let error = $state.raw<Problem | null>(null);
  let seq = 0;

  /** `fresh`: lo mismo otra vez, sin quitar lo que hay hasta que llegue. */
  async function load(fresh = false) {
    const my = ++seq;
    if (!fresh || error) items = error = null;
    more = false;
    pageNo = 0;
    try {
      if (!cf.status) await cf.loadStatus();
      cf.games ??= await cfApi.games();
      if (my !== seq) return;
      const games = cf.games;
      if (!games.length) {
        items = [];
        return;
      }
      if (!games.some((g) => g.id === cf.game)) cf.pick((games.find((g) => g.id === 432) ?? games[0]).id);
      const game = cf.game!;
      if (classes?.game !== game) {
        // Sin los apartados se puede seguir mirando.
        const list = await cfApi.classes(game).catch(() => []);
        if (my !== seq) return;
        classes = { game, list };
      }
      const r = await cfApi.search(game, cf.cls, cf.query, cf.author?.id ?? null, cf.sort || (cf.status?.sorts[0]?.id ?? 2), 0);
      if (my !== seq) return;
      items = r.items;
      more = r.more;
      total = r.total;
    } catch (e) {
      if (my !== seq) return;
      if (fresh && items) store.showToast(problem(e).text, "error");
      else error = problem(e);
    }
  }
  async function loadMore() {
    if (moreBusy || !more || !items) return;
    const my = seq;
    moreBusy = true;
    try {
      const r = await cfApi.search(cf.game!, cf.cls, cf.query, cf.author?.id ?? null, cf.sort || (cf.status?.sorts[0]?.id ?? 2), pageNo + 1);
      if (my === seq) {
        pageNo++;
        const have = new Set(items.map((i) => i.id));
        items = [...items, ...r.items.filter((i) => !have.has(i.id))];
        more = r.more;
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
    if (page.scrollTop + page.clientHeight > page.scrollHeight - 1200) loadMore();
  };

  // Nada hasta que se abre la pestaña.
  let key = "";
  $effect(() => {
    if (store.tab !== "curseforge") return;
    const k = JSON.stringify([cf.game, cf.cls, cf.query, cf.author?.id, cf.sort]);
    if (k === key) return;
    key = k;
    if (page) page.scrollTop = 0;
    untrack(() => load()).then(() => (key = JSON.stringify([cf.game, cf.cls, cf.query, cf.author?.id, cf.sort])));
  });
  const have = $derived(new Set(cf.installed.map((i) => i.project)));
  const count = (n: number) => num(n, { notation: "compact" });
</script>

<div class="page" bind:this={page} onscroll={onScroll}>
  <p class="caution" role="note">
    <Icon name="warn" size={20} />
    <span><strong>{t("CurseForge es provisional en Linux Store.")}</strong> {t("Los archivos no van firmados: se comprueba que lo descargado sea lo que publica CurseForge, no lo que hace. Instala solo los de autores en los que confíes.")}</span>
  </p>

  <div class="bar">
    {#if cf.games?.length}
      <label>{t("Juego")}<select value={cf.game} onchange={(e) => cf.pick(Number(e.currentTarget.value))}>{#each cf.games as g (g.id)}<option value={g.id}>{g.name}</option>{/each}</select></label>
      <label>{t("Ordenar")}<select value={cf.sort || cf.status?.sorts[0]?.id} onchange={(e) => cf.order(Number(e.currentTarget.value))}>{#each cf.status?.sorts ?? [] as s (s.id)}<option value={s.id}>{sortName(s.name)}</option>{/each}</select></label>
    {/if}
    <span class="refresh"><Refresh run={() => load(true)} busy={!items && !error} /></span>
  </div>
  {#if cf.games?.length}
    {#if classes?.game === cf.game && classes.list.length}
      <div class="chips">
        <button class="chip" class:on={cf.cls === null} aria-pressed={cf.cls === null} onclick={() => (cf.cls = null)}><Icon name="grid" size={16} />{t("Todo")}</button>
        {#each classes.list as c (c.id)}<button class="chip" class:on={cf.cls === c.id} aria-pressed={cf.cls === c.id} onclick={() => (cf.cls = c.id)}>{c.name}</button>{/each}
      </div>
    {/if}
  {/if}

  {#if error}
    <Notice p={error} retry={() => load()} />
  {:else if !items}
    <div style="height:18px"></div>
    <SkeletonGrid />
  {:else if !items.length}
    <div class="empty"><Icon name="box" /><p>{cf.query ? t("Sin resultados para «{query}».", { query: cf.query }) : cf.games?.length ? t("Nada que mostrar con estos filtros.") : t("Tu clave no da acceso a ningún juego.")}</p>
      {#if cf.cls !== null || cf.query || cf.author}<button class="btn tonal" onclick={() => ((cf.cls = null), cf.search(""))}>{t("Quitar filtros")}</button>{/if}</div>
  {:else}
    <p class="muted count">{tn(total, "{n} resultado", "{n} resultados")}{#if cf.query || cf.author}{" · "}{cf.author ? t("Todo lo de {name}", { name: cf.author.name }) : `«${cf.query}»`} <button class="link" onclick={() => cf.search("")}>{t("Quitar la búsqueda")}</button>{/if}</p>
    <div class="grid">
      {#each items as p (p.id)}
        <Wished what={{ store: "curseforge", id: String(p.id), name: p.name, by: p.author, icon: null, price: null }}>
        <button class="mod card" onclick={() => (cf.project = p.id)}>
          <AppIcon src={mediaUrl(p.logo) ? p.logo : null} name={p.name} size={56} />
          <span class="text">
            <span class="name">{p.name}</span>
            <span class="by">{p.author}</span>
            <span class="about">{p.text}</span>
            <span class="tags">
              {#if have.has(p.id)}<span class="badge ok"><Icon name="check" size={12} />{t("Descargado")}</span>{/if}
              {#if !p.open}<span class="badge">{t("Solo en su web")}</span>{/if}
              <span class="muted">{tn(p.downloads, "{n} descarga", "{n} descargas", { n: count(p.downloads) })}{p.updated ? ` · ${date(p.updated)}` : ""}</span>
            </span>
          </span>
        </button>
        </Wished>
      {/each}
    </div>
    {#if more}<div class="end"><button class="btn tonal" disabled={moreBusy} onclick={loadMore}>{moreBusy ? t("Cargando…") : t("Cargar más")}</button></div>{/if}
  {/if}
</div>

{#if cf.project}{#key cf.project}<ModPage id={cf.project} />{/key}{/if}
{#if cf.installing}<Install page={cf.installing.page} file={cf.installing.file} />{/if}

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
    gap: 10px 18px;
    margin-bottom: 14px;
  }
  .bar .refresh {
    margin-left: auto;
  }
  .bar label {
    display: flex;
    gap: 8px;
    align-items: center;
    font-size: 13px;
    color: var(--on-surface-variant);
  }
  select {
    height: 32px;
    max-width: 260px;
    padding: 0 10px;
    border: 1px solid var(--outline-variant);
    border-radius: 10px;
    background: var(--surface-container);
    color: var(--on-surface);
    font: inherit;
    font-size: 13px;
  }
  .count {
    margin: 20px 0 12px;
    font-size: 13px;
  }
  .link {
    color: var(--primary-text);
    text-decoration: underline;
  }
  .grid {
    grid-template-columns: repeat(auto-fill, minmax(300px, 1fr));
  }
  .mod {
    display: flex;
    gap: 14px;
    align-items: start;
    min-width: 0;
    height: 142px;
    padding: 14px;
    text-align: left;
    content-visibility: auto;
    contain-intrinsic-size: auto 142px;
  }
  :global(html.pi) .mod:hover {
    background: var(--card-hover);
  }
  .text {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-width: 0;
    height: 100%;
  }
  .name,
  .by {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .name {
    font-weight: 600;
  }
  .by {
    font-size: 12.5px;
    color: var(--on-surface-variant);
  }
  .about {
    display: -webkit-box;
    margin-top: 4px;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
    font-size: 13px;
    line-height: 1.35;
    color: var(--on-surface-variant);
  }
  .tags {
    display: flex;
    gap: 8px;
    align-items: center;
    margin-top: auto;
    overflow: hidden;
    font-size: 12px;
    white-space: nowrap;
  }
  .end {
    display: grid;
    place-items: center;
    margin-top: 28px;
  }
</style>
