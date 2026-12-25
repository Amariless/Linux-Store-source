<script lang="ts">
  import { fade, fly } from "svelte/transition";
  import { num, t, tk, tn } from "../../src/lib/i18n.svelte";
  import { coverShot, mediaUrl } from "../../src/lib/api";
  import { bytes, date } from "../../src/lib/format";
  import { dragScroll } from "../../src/lib/scroll";
  import { store } from "../../src/lib/store.svelte";
  import AppIcon from "../../src/components/AppIcon.svelte";
  import By from "../../src/components/By.svelte";
  import Enlarge from "../../src/components/Enlarge.svelte";
  import Heart from "../../src/components/Heart.svelte";
  import Icon from "../../src/components/Icon.svelte";
  import Lightbox from "../../src/components/Lightbox.svelte";
  import Readme from "../../src/components/Readme.svelte";
  import TrustCard from "../../src/components/TrustCard.svelte";
  import { cf, cfApi, problem, type File, type Page, type Problem } from "./curseforge.svelte";
  import Notice from "./Notice.svelte";

  let { id }: { id: number } = $props();
  let page = $state.raw<Page | null>(null);
  let error = $state.raw<Problem | null>(null);
  let files = $state.raw<File[]>([]);
  let more = $state(false);
  let busy = $state(false);
  let pageNo = 0;
  let shot = $state<number | null>(null);

  async function load() {
    error = null;
    try {
      page = await cfApi.page(id);
      files = page.files;
      more = page.more;
      pageNo = 0;
    } catch (e) {
      error = problem(e);
    }
  }
  load();
  async function loadFiles() {
    busy = true;
    try {
      const r = await cfApi.files(id, pageNo + 1);
      pageNo++;
      const have = new Set(files.map((f) => f.id));
      files = [...files, ...r.files.filter((f) => !have.has(f.id))];
      more = r.more;
    } catch (e) {
      store.showToast(problem(e).text, "error");
    }
    busy = false;
  }

  const p = $derived(page?.project);
  const mine = $derived(cf.installed.filter((i) => i.project === id));
  const job = $derived(store.busy[`curseforge:${id}`]);
  /** Lo último estable que se puede descargar; si no hay, lo último. */
  const best = $derived(p?.open ? (files.find((f) => f.open && f.release === 1) ?? files.find((f) => f.open)) : undefined);
  const shots = $derived((p?.shots ?? []).map(([thumb, full]) => ({ thumb, full, w: 0, h: 0 })));
  /** Lo que se ve en grande: el logotipo y, detrás, las capturas. */
  const views = $derived([...(p?.logo ? [coverShot(t("Icono de {name}", { name: p.name }), p.logo, p.logo_full)] : []), ...shots]);
  const RELEASE: Record<number, string> = { 2: tk("Beta"), 3: tk("Alfa") };
  const get = (file: File) => page && (cf.installing = { page, file });
  function onKey(e: KeyboardEvent) {
    if (e.key === "Escape" && store.tab === "curseforge" && !store.detail && !store.settingsOpen && !cf.installing && !(e.target as HTMLElement)?.closest("input, select")) store.closeMod();
  }
</script>

<svelte:window onkeydown={onKey} />

<div class="detail" in:fly={{ x: 18, duration: 220, opacity: 0 }} out:fade={{ duration: 130 }}>
  <div class="scroll">
    <button class="btn text back" onclick={() => store.closeMod()}><Icon name="back" size={18} />{t("Volver")}</button>
    {#if error}
      <Notice p={error} retry={load} />
    {:else if !page || !p}
      <div class="header"><div class="skeleton" style="width:84px;height:84px;border-radius:18px"></div><div style="flex:1;display:grid;gap:10px"><div class="skeleton" style="height:26px;width:30%"></div><div class="skeleton" style="height:14px;width:60%"></div></div></div>
      <div class="skeleton" style="height:220px;margin-top:24px"></div>
    {:else}
      <div class="header">
        <Enlarge label={t("Ampliar el icono")} off={!mediaUrl(p.logo)} onclick={() => (shot = 0)}><AppIcon src={p.logo} name={p.name} size={84} /></Enlarge>
        <div class="titles">
          <h1 class="selectable">{p.name}</h1>
          <p class="muted selectable">{#each p.authors as a, i (a.id)}{i ? ", " : ""}<By name={a.name} plain={i > 0} onclick={() => cf.by(a)} />{/each} · {tn(p.downloads, "{n} descarga", "{n} descargas", { n: num(p.downloads) })}{p.updated ? ` · ${date(p.updated)}` : ""}</p>
          <p class="selectable">{p.text}</p>
        </div>
        <div class="acts">
          {#if job}<span class="muted" role="status">{job.phase ?? t("En cola")}{job.progress ? ` · ${Math.round(job.progress * 100)} %` : ""}</span>
          {:else if best}<button class="btn filled" onclick={() => get(best)}><Icon name="download" />{t("Descargar")}</button>{/if}
          <button class="btn {best ? 'outlined' : 'filled'}" onclick={() => store.openLink(p.url)}><Icon name="external" />{t("Ver en CurseForge")}</button>
          <Heart what={{ store: "curseforge", id: String(p.id), name: p.name, by: p.author, icon: null, price: null }} />
        </div>
      </div>

      {#if !p.open}<p class="none"><Icon name="info" size={18} />{t("Su autor no permite descargarlo desde otras apps. Descárgalo desde su página de CurseForge.")}</p>
      {:else if !best && !page.partial}<p class="none"><Icon name="info" size={18} />{t("Ahora mismo no tiene ningún archivo que se pueda descargar desde aquí.")}</p>{/if}
      {#if mine.length}<p class="none"><Icon name="check" size={18} /><span>{t("Ya lo tienes:")} {#each mine as i, n}{n ? ", " : ""}<span class="selectable">{i.path}</span>{/each}</span></p>{/if}
      {#if page.partial}<Notice p={page.partial} retry={load} />{/if}
      {#if p.open}<TrustCard trust={{ level: "warn", title: t("Sin firma"), text: t("Lo descargado se compara con la suma SHA-1 que da CurseForge: si no coincide, no se guarda. Eso no dice quién lo hizo ni qué hace."), keys: [] }} />{/if}

      {#if shots.length}
        <div class="shots" use:dragScroll>
          {#each shots as x, i (x.thumb)}<button aria-label={t("Ver captura {n}", { n: i + 1 })} onclick={() => (shot = views.length - shots.length + i)}><img src={mediaUrl(x.thumb)} alt="" loading="lazy" draggable="false" onerror={(e) => ((e.currentTarget as HTMLElement).parentElement!.hidden = true)} /></button>{/each}
        </div>
      {/if}

      <div class="body">
        <section class="card doc">
          {#if page.description.length}<Readme blocks={page.description} onlink={(l) => store.openLink(l.url)} />{:else}<p class="muted">{t("Sin descripción.")}</p>{/if}
        </section>
        <aside class="card box">
          {#if page.needs.length}
            <h2>{t("Necesita además")}</h2>
            <div class="chips">{#each page.needs as n (n.id)}<button class="chip" onclick={() => (cf.project = n.id)}>{n.name}</button>{/each}</div>
          {/if}
          <h2>{t("Archivos")}</h2>
          <ul>
            {#each files as f (f.id)}
              <li>
                <span class="f"><span class="selectable">{f.name}</span><span class="muted">{RELEASE[f.release] ? `${t(RELEASE[f.release])} · ` : ""}{f.versions.slice(0, 6).join(", ")}{f.versions.length > 6 ? "…" : ""} · {bytes(f.size)} · {date(f.date)}</span></span>
                {#if p.open && f.open}<button class="icon-btn" disabled={!!job} title={t("Descargar {name}", { name: f.name })} aria-label={t("Descargar {name}", { name: f.name })} onclick={() => get(f)}><Icon name="download" size={18} /></button>{/if}
              </li>
            {:else}<li class="muted">{t("Sin archivos.")}</li>{/each}
          </ul>
          {#if more}<button class="btn small text" disabled={busy} onclick={loadFiles}>{busy ? t("Cargando…") : t("Cargar más")}</button>{/if}
          {#if p.tags.length}<h2>{t("Etiquetas")}</h2><p class="muted">{p.tags.join(", ")}</p>{/if}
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
    margin-top: 6px;
    font-size: 15px;
    font-weight: 600;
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
    margin: 16px 0;
    padding: 12px 14px;
    border-radius: var(--radius-s);
    background: var(--surface-container);
    font-size: 13.5px;
    line-height: 1.45;
    overflow-wrap: anywhere;
  }
  .none :global(svg) {
    flex: none;
    margin-top: 1px;
  }
  .shots {
    display: flex;
    gap: 12px;
    margin-top: 22px;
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
    height: 180px;
    max-width: 420px;
    object-fit: cover;
  }
  .body {
    display: grid;
    grid-template-columns: minmax(0, 1fr) 340px;
    gap: 18px;
    align-items: start;
    margin-top: 20px;
  }
  @media (max-width: 900px) {
    .body {
      grid-template-columns: minmax(0, 1fr);
    }
  }
  .doc {
    min-width: 0;
    padding: 20px 24px;
  }
  .box {
    display: grid;
    gap: 10px;
    min-width: 0;
    padding: 16px 18px;
    font-size: 13px;
  }
  ul {
    display: grid;
    gap: 2px;
    margin: 0;
    padding: 0;
    list-style: none;
  }
  li {
    display: flex;
    gap: 8px;
    align-items: center;
    padding: 6px 0;
    border-top: 1px solid color-mix(in srgb, var(--outline-variant) 50%, transparent);
  }
  .f {
    display: grid;
    flex: 1;
    gap: 2px;
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .f .muted {
    font-size: 12px;
  }
</style>
