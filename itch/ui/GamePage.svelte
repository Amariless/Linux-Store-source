<script lang="ts">
  import { untrack } from "svelte";
  import { fade, fly } from "svelte/transition";
  import { num, t, tn } from "../../src/lib/i18n.svelte";
  import { coverShot, mediaUrl, type GhLink } from "../../src/lib/api";
  import { bytes } from "../../src/lib/format";
  import { dragScroll, glideTo } from "../../src/lib/scroll";
  import { store } from "../../src/lib/store.svelte";
  import By from "../../src/components/By.svelte";
  import Enlarge from "../../src/components/Enlarge.svelte";
  import Heart from "../../src/components/Heart.svelte";
  import Icon from "../../src/components/Icon.svelte";
  import Lightbox from "../../src/components/Lightbox.svelte";
  import Readme from "../../src/components/Readme.svelte";
  import TrustCard from "../../src/components/TrustCard.svelte";
  import Adult from "./Adult.svelte";
  import { openFolder, play } from "./actions";
  import Notice from "./Notice.svelte";
  import { itch, itchApi, problem, tagName, type Page, type Problem } from "./itch.svelte";

  let { url }: { url: string } = $props();
  let p = $state.raw<Page | null>(null);
  let error = $state.raw<Problem | null>(null);
  let shot = $state<number | null>(null);
  let noCover = $state(false);

  async function load() {
    error = null;
    try {
      p = await itchApi.page(url);
      if (!p.partial) itch.learn({ [p.url]: { rating: p.rating, adult: p.adult, at: 1 } });
    } catch (e) {
      error = problem(e);
    }
  }
  load();

  const game = $derived(itch.games.find((g) => g.id === p?.id) ?? itch.installed(url));
  const job = $derived(store.busy[`itch:${game?.id ?? p?.id}`]);
  const upd = $derived(itch.updates.find((u) => u.id === game?.id));
  const shots = $derived((p?.shots ?? []).map(([thumb, full]) => ({ thumb, full, w: 0, h: 0 })));
  /** Lo que se ve en grande: la portada y, detrás, las capturas. */
  const views = $derived([...(p?.cover && !noCover ? [coverShot(t("Portada de {name}", { name: p.title }), p.cover, p.cover_full)] : []), ...shots]);
  // Las capturas se pasan arrastrando o con las flechas, que solo salen hacia
  // donde queda algo.
  let strip = $state<HTMLDivElement>();
  let width = $state(0);
  let at = $state({ start: true, end: true });
  function measure() {
    if (strip) at = { start: strip.scrollLeft < 8, end: strip.scrollLeft > strip.scrollWidth - strip.clientWidth - 8 };
  }
  $effect(() => {
    width;
    shots;
    requestAnimationFrame(measure);
  });
  const slide = (dir: number) => strip && glideTo(strip, "scrollLeft", strip.scrollLeft + dir * strip.clientWidth * 0.8, 90);
  const web = () => itchApi.web(url).catch((e) => store.showToast(problem(e).text, "error"));
  /** La página se ha leído entera y no hay nada para Linux. */
  const none = $derived(!!p && !p.partial && p.files.length > 0 && !p.files.some((f) => f.linux));
  const supported = $derived(itch.status?.supported !== false);
  const user = $derived(itch.status?.user ?? null);

  // ---------- De pago ----------
  /** De quién es, si cuesta dinero: null = no se sabe (sin sesión, o itch.io no
   *  ha contestado). */
  let own = $state.raw<{ owned: boolean; demo: boolean } | null>(null);
  let asking = $state(false);
  let asked = 0;
  async function askOwn() {
    if (!p?.price || !user || !supported || game || asking) return;
    asking = true;
    asked = Date.now();
    own = await itchApi.own(p.id).catch(() => null);
    asking = false;
  }
  $effect(() => {
    p;
    user?.id;
    untrack(() => {
      own = null;
      askOwn();
    });
  });
  /** Al volver del navegador, por si lo acaba de comprar. */
  function back() {
    if (store.tab === "itch" && p?.price && !own?.owned && Date.now() - asked > 4000) askOwn();
  }
  const sells = $derived(!!p?.price && !own?.owned);
  const demo = $derived(own?.demo || !!p?.files.some((f) => f.demo && f.linux));

  function follow(l: GhLink) {
    // Otro juego de itch.io se abre aquí.
    if (/^https:\/\/[\w-]+\.itch\.io\/[\w-]+\/?$/.test(l.url)) itch.game = l.url.replace(/\/$/, "");
    else store.openLink(l.url);
  }
  async function update() {
    if (!game) return;
    try {
      await itchApi.update(game.id);
    } catch (e) {
      store.showToast(problem(e).text, "error");
    }
  }
  const close = () => store.closeGame();
  function onKey(e: KeyboardEvent) {
    if (e.key === "Escape" && store.tab === "itch" && !store.detail && !store.settingsOpen && !itch.setup && !itch.options && !itch.removing && !(e.target as HTMLElement)?.closest("input, select")) close();
  }
</script>

<svelte:window onkeydown={onKey} onfocus={back} />

<div class="detail" in:fly={{ x: 18, duration: 220, opacity: 0 }} out:fade={{ duration: 130 }}>
  <div class="scroll">
    <button class="btn text back" onclick={close}><Icon name="back" size={18} />{t("Volver")}</button>

    {#if error && !p}
      {#if game}
        <!-- Lo instalado no depende de itch.io. -->
        <div class="header"><div class="titles"><h1 class="selectable">{game.title}</h1><p class="muted">{t("de {owner}", { owner: game.author })}</p></div>
          <button class="btn filled" onclick={() => game && play(game)}><Icon name="game" />{t("Jugar")}</button></div>
      {/if}
      <Notice p={error} retry={load} page={url} />
      <button class="btn text" onclick={() => store.openLink(url)}><Icon name="external" />{t("Ver en itch.io")}</button>
    {:else if !p}
      <div class="header">
        <div class="skeleton cover"></div>
        <div style="flex:1;display:grid;gap:10px">
          <div class="skeleton" style="height:26px;width:30%"></div>
          <div class="skeleton" style="height:14px;width:60%"></div>
        </div>
      </div>
      <div class="skeleton" style="height:220px;margin-top:24px"></div>
    {:else if p.adult && itch.veil(p.url, true)}
      <Adult game={{ url: p.url, title: p.title }} onback={close} />
    {:else}
      <div class="header">
        {#if mediaUrl(p.cover) && !noCover}<Enlarge label={t("Ampliar la portada")} radius="16px" onclick={() => (shot = 0)}><img class="cover" src={mediaUrl(p.cover)} alt="" draggable="false" onerror={() => (noCover = true)} /></Enlarge>{/if}
        <div class="titles">
          <h1 class="selectable">{p.title}</h1>
          <p><By name={p.author} onclick={() => p && itch.by(p.url)} /></p>
          <div class="stats selectable">
            {#if p.rating}<span class="stat" title={tn(p.rating[1], "{n} valoración en itch.io", "{n} valoraciones en itch.io")}><Icon name="star" size={16} />{num(p.rating[0], { maximumFractionDigits: 1 })}</span>{/if}
            <span class="stat">{p.price ?? t("Gratis")}{#if p.off}<s class="was">{p.full}</s><span class="badge ok">−{p.off} %</span>{/if}</span>
            {#if own?.owned}<span class="stat plain"><Icon name="check" size={16} />{t("Ya es tuyo")}</span>{/if}
            {#if game}<span class="stat plain">{t("Instalado")}: {game.version || game.file} · {bytes(game.size)}</span>{/if}
          </div>
        </div>
        <div class="acts">
          {#if job}
            <span class="muted" role="status">{job.phase ?? t("En cola")}{job.progress ? ` · ${Math.round(job.progress * 100)} %` : ""}</span>
          {:else if game}
            <button class="btn filled" onclick={() => game && play(game)}><Icon name="game" />{t("Jugar")}</button>
            {#if upd}<button class="btn tonal" title="{upd.current} → {upd.new}" onclick={update}><Icon name="download" />{t("Actualizar")}</button>{/if}
            <button class="icon-btn" title={t("Abrir la carpeta de {name}", { name: game.title })} aria-label={t("Abrir la carpeta de {name}", { name: game.title })} onclick={() => game && openFolder(game)}><Icon name="folder" size={20} /></button>
            <button class="icon-btn" title={t("Opciones")} aria-label={t("Opciones de {name}", { name: game.title })} onclick={() => (itch.options = game ?? null)}><Icon name="cog" size={20} /></button>
            <button class="icon-btn" title={t("Desinstalar")} aria-label={t("Desinstalar {name}", { name: game.title })} onclick={() => (itch.removing = game ?? null)}><Icon name="trash" size={20} /></button>
          {:else if sells && asking && !own}
            <span class="muted" role="status">{t("Mirando si ya es tuyo…")}</span>
          {:else if sells}
            <button class="btn {none ? 'outlined' : 'filled'}" title={t("Se paga en itch.io, en tu navegador")} onclick={() => p && store.openLink(p.buy)}><Icon name="cart" />{t("Comprar por {price}", { price: p.price ?? "" })}</button>
            {#if demo && supported}<button class="btn tonal" onclick={() => (itch.setup = { page: p })}><Icon name="download" />{t("Probar la demo")}</button>{/if}
            {#if !own && supported && !none}<button class="btn text" onclick={() => (itch.setup = { page: p })}>{user ? t("Ya lo tengo: instalar") : t("Ya lo tengo: iniciar sesión")}</button>{/if}
          {:else if p.web && !p.files.length}
            <button class="btn filled" onclick={() => p && store.openLink(p.url)}><Icon name="game" />{t("Jugar en el navegador")}</button>
          {:else if supported}
            <button class="btn filled" disabled={none} onclick={() => (itch.setup = { page: p })}><Icon name="download" />{t("Instalar")}</button>
          {/if}
          <button class="btn {sells ? 'text' : 'outlined'}" onclick={() => p && store.openLink(p.url)}><Icon name="external" />{t("Ver en itch.io")}</button>
          <Heart what={{ store: "itch", id: p.url, name: p.title, by: p.author, icon: p.cover, price: p.price }} />
        </div>
      </div>

      {#if p.stale}<Notice p={p.stale} retry={load} page={url} soft />{/if}
      {#if none}<p class="none"><Icon name="info" size={18} />{t("Su autor no ha subido ninguna versión para Linux.")}</p>
      {:else if !supported}<p class="none"><Icon name="info" size={18} />{t("itch.io no tiene instalador para el procesador de este equipo: descárgalo desde su página.")} <button class="btn small text" onclick={web}>{t("Abrir la versión web")}</button></p>{/if}
      {#if game && !game.cave}<p class="none"><Icon name="info" size={18} /><span>{t("Lo instalaste desde la versión web, así que no se actualiza solo. Para ponerlo al día, descárgalo e instálalo otra vez: tus partidas se quedan.")}</span> <button class="btn small text" onclick={web}>{t("Abrir la versión web")}</button></p>{/if}
      <TrustCard
        trust={{
          level: "warn",
          title: t("Sin firma"),
          text: itch.status?.isolate ? t("itch.io no comprueba quién hizo sus archivos ni lo que hacen. Se abre aislado: no ve tus archivos, solo su propia carpeta.") : t("itch.io no comprueba quién hizo sus archivos ni lo que hacen. Instálalo solo si confías en el autor."),
          keys: [],
        }}
      />
      {#if p.suggested}<p class="none pay"><Icon name="info" size={18} />{t("Es gratis. Si te gusta, el autor propone pagar {price} en itch.io.", { price: p.suggested })}</p>{/if}

      {#if shots.length}
        <div class="carousel">
        <div class="shots" use:dragScroll bind:this={strip} bind:clientWidth={width} onscroll={measure}>
          {#each shots as x, i (x.thumb)}<button aria-label={t("Ver captura {n}", { n: i + 1 })} onclick={() => (shot = views.length - shots.length + i)}><img src={mediaUrl(x.thumb)} alt="" loading="lazy" draggable="false" onload={measure} onerror={(e) => ((e.currentTarget as HTMLElement).parentElement!.hidden = true)} /></button>{/each}
        </div>
        {#if !at.start}<button class="icon-btn prev" aria-label={t("Capturas anteriores")} onclick={() => slide(-1)}><Icon name="back" size={20} /></button>{/if}
        {#if !at.end}<button class="icon-btn next" aria-label={t("Capturas siguientes")} onclick={() => slide(1)}><Icon name="back" size={20} /></button>{/if}
        </div>
      {/if}

      <div class="body">
        <section class="card doc">
          {#if p.description.length}<Readme blocks={p.description} onlink={follow} />
          {:else if p.partial}<p class="muted">{t("No se ha podido leer la descripción: la página de itch.io ha cambiado o no contesta. Instalar puede seguir funcionando.")}</p>
          {:else}<p class="muted">{t("Sin descripción.")}</p>{/if}
        </section>
        <aside class="card box">
          {#if p.files.length}
            <h2>{t("Archivos")}</h2>
            <ul>
              {#each p.files as f}<li class:off={!f.linux}><span>{f.name}{#if f.demo}{" "}<span class="badge">{t("Demo")}</span>{/if}</span><span class="muted">{f.linux ? "Linux" : t("No es para Linux")}{f.size ? ` · ${f.size}` : ""}</span></li>{/each}
            </ul>
          {/if}
          {#if p.facts.length}
            <dl class="selectable">{#each p.facts as [k, v]}<dt>{t(k)}</dt><dd>{v}</dd>{/each}</dl>
          {/if}
          {#if p.tags.length}
            <h2>{t("Etiquetas")}</h2>
            <div class="chips">{#each p.tags as x}<button class="chip" onclick={() => itch.open({ tags: [x] })}>{tagName(x)}</button>{/each}</div>
          {/if}
        </aside>
      </div>
    {/if}
  </div>
</div>

{#if shot !== null}<Lightbox shots={views} start={shot} onclose={() => (shot = null)} />{/if}

<style>
  .detail {
    position: absolute;
    inset: 0;
    z-index: 5;
    background: var(--background);
  }
  .scroll {
    height: 100%;
    overflow-y: auto;
    padding: 14px max(32px, calc((100% - 1440px) / 2)) 120px;
  }
  .back {
    margin-left: -12px;
    margin-bottom: 8px;
  }
  .header {
    display: flex;
    flex-wrap: wrap;
    gap: 20px;
    align-items: center;
  }
  .cover {
    display: block;
    width: 176px;
    height: 140px;
    border-radius: 16px;
    object-fit: cover;
  }
  .titles {
    display: grid;
    flex: 1 1 260px;
    gap: 5px;
    min-width: 0;
  }
  h1 {
    font-size: 28px;
    font-weight: 650;
    letter-spacing: -0.015em;
    overflow-wrap: anywhere;
  }
  h2 {
    font-size: 15px;
    font-weight: 600;
  }
  .stats {
    display: flex;
    flex-wrap: wrap;
    gap: 6px 16px;
    align-items: center;
    margin-top: 3px;
    font-size: 13.5px;
  }
  .stat {
    display: inline-flex;
    gap: 5px;
    align-items: center;
    font-weight: 600;
  }
  .was {
    font-weight: 400;
    color: var(--on-surface-variant);
  }
  .stat.plain {
    font-weight: 400;
    color: var(--on-surface-variant);
  }
  .acts {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    align-items: center;
  }
  .none {
    display: flex;
    gap: 10px;
    align-items: start;
    margin-top: 16px;
    padding: 12px 14px;
    border-radius: var(--radius-s);
    background: var(--surface-container);
    font-size: 13.5px;
    line-height: 1.45;
  }
  .none :global(svg) {
    flex: none;
    margin-top: 1px;
  }
  .carousel {
    position: relative;
    margin-top: 22px;
  }
  .shots {
    display: flex;
    gap: 12px;
    padding-bottom: 6px;
    /* No «auto»: ver dragScroll. */
    overflow: hidden;
    cursor: grab;
  }
  .shots:global(.dragging) {
    cursor: grabbing;
  }
  .shots:global(.dragging) button {
    pointer-events: none;
  }
  .carousel > .icon-btn {
    position: absolute;
    top: calc(50% - 3px);
    margin-top: -20px;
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
  .shots button {
    flex: none;
    padding: 0;
    border-radius: var(--radius-s);
    overflow: hidden;
    background: var(--surface-container);
  }
  .shots button:global([hidden]) {
    display: none;
  }
  .shots img {
    display: block;
    height: 190px;
    min-width: 120px;
  }
  .body {
    display: grid;
    grid-template-columns: minmax(0, 1fr) 320px;
    gap: 24px;
    align-items: start;
    margin-top: 24px;
  }
  @media (max-width: 900px) {
    .body {
      grid-template-columns: minmax(0, 1fr);
    }
  }
  .doc {
    padding: 26px clamp(20px, 5%, 44px) 34px;
  }
  .box {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 12px;
    padding: 18px;
  }
  ul {
    display: grid;
    gap: 10px;
    margin: 0;
    padding: 0;
    list-style: none;
    font-size: 13px;
  }
  li {
    display: grid;
    gap: 2px;
    overflow-wrap: anywhere;
  }
  li.off {
    opacity: 0.65;
  }
  li .muted {
    font-size: 12px;
  }
  dl {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr);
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
</style>
