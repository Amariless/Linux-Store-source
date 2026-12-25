<script lang="ts">
  import { num, t, tk, tn } from "../lib/i18n.svelte";
  import { fade, fly } from "svelte/transition";
  import { api, coverShot, mediaUrl, type GhAsset, type GhKind, type GhLink, type GhProject, type GhSignal, type Trust } from "../lib/api";
  import { bytes, date } from "../lib/format";
  import { compact, langColor, loadColors } from "../lib/github.svelte";
  import { store } from "../lib/store.svelte";
  import AppIcon from "./AppIcon.svelte";
  import By from "./By.svelte";
  import Enlarge from "./Enlarge.svelte";
  import Lightbox from "./Lightbox.svelte";
  import Heart from "./Heart.svelte";
  import Icon from "./Icon.svelte";
  import Readme from "./Readme.svelte";
  import TrustCard from "./TrustCard.svelte";

  let { name }: { name: string } = $props();
  let p = $state.raw<GhProject | null>(null);
  let error = $state<string | null>(null);
  let others = $state.raw<GhSignal[] | null>(null);
  let tag = $state("");
  /** Su icono (o la foto del autor), en grande. */
  let big = $state(false);
  const pic = $derived(p && mediaUrl(p.repo.icon ?? p.repo.avatar) ? (p.repo.icon ?? p.repo.avatar) : null);
  let releasesEl = $state<HTMLElement>();

  async function load() {
    error = null;
    try {
      p = await api.ghProject(name);
      tag = best(p)?.tag ?? "";
      const ids = links(p).flatMap((l) => (l.id ? [l.id] : []));
      others = await api.ghSafety(p.repo.full_name, ids).catch(() => []);
    } catch (e) {
      error = String(e);
    }
  }
  load();
  loadColors();

  const trust = $derived.by<Trust>(() => {
    const r = p?.repo;
    if (r?.attested) return { level: "ok", title: t("Con certificado de origen de GitHub"), text: t("GitHub guarda constancia de que sus archivos se hicieron con el código de este proyecto. Al descargar uno se mira si tiene el suyo."), keys: [] };
    if (r?.signed) return { level: "ok", title: t("El autor firma sus archivos"), text: t("Publica una firma junto a cada descarga. Linux Store la ve, pero no tiene una clave de confianza con la que comprobarla por ti."), keys: [] };
    return { level: "warn", title: t("Sin firma"), text: t("No hay forma de comprobar quién hizo sus archivos. Instálalo solo si confías en el autor."), keys: [] };
  });

  const fits = (a: GhAsset) => !a.why;
  /** La última estable con algo para este equipo; si no hay, la última. */
  function best(p: GhProject) {
    const stable = p.releases.filter((r) => !r.prerelease);
    return stable.find((r) => r.assets.some(fits)) ?? stable[0] ?? p.releases[0];
  }
  const release = $derived(p?.releases.find((r) => r.tag === tag));
  const latest = $derived(p?.releases.find((r) => !r.prerelease) ?? p?.releases[0]);
  const good = $derived(release?.assets.filter(fits) ?? []);
  const rest = $derived(release?.assets.filter((a) => !fits(a)) ?? []);
  const signals = $derived([...(p?.signals ?? []), ...(others ?? [])]);
  const distro = $derived(store.env?.distro.name ?? "Linux");

  const KIND: Partial<Record<GhKind, string>> = { appimage: "AppImage", deb: ".deb", rpm: ".rpm", pacman: "pacman", bundle: "Flatpak", windows: "Windows", mac: "macOS", android: "Android", archive: tk("Comprimido"), other: tk("Otro") };
  const full = (n: number) => num(n);
  const label = (k: GhKind) => t(KIND[k] ?? k);
  const brings = $derived([...new Set(rest.map((a) => label(a.kind)))].join(", "));

  /** Enlaces del README que llevan a una descarga, sin repetir. */
  function links(p: GhProject): (GhLink & { text: string })[] {
    const seen = new Map<string, GhLink & { text: string }>();
    for (const b of p.readme)
      for (const s of [...b.spans, ...(b.rows ?? []).flat(2)])
        if (s.link && s.link.kind !== "web" && s.link.kind !== "releases" && !seen.has(s.link.url)) seen.set(s.link.url, { ...s.link, text: s.text.trim() });
    return [...seen.values()];
  }
  /** Los que no son ya un archivo de la lista de arriba. */
  const found = $derived.by(() => {
    const listed = new Set(p?.releases.flatMap((r) => r.assets.map((a) => a.url)));
    return p ? links(p).filter((l) => !listed.has(l.url)).slice(0, 8) : [];
  });
  const linkName = (l: { text: string; url: string }) => (l.text && !l.text.startsWith("http") ? l.text : decodeURI(l.url.split(/[?#]/)[0].split("/").pop() || l.url));

  function follow(l: GhLink) {
    if (l.kind === "releases" && p?.releases.length) releasesEl?.scrollIntoView({ behavior: "smooth", block: "start" });
    else if (l.kind === "flathub" && l.id) openFlathub(l.id, l.url);
    else if (l.kind === "file" || l.kind === "maybe") store.ghFile = l.url;
    else store.openLink(l.url);
  }
  async function openFlathub(id: string, url: string) {
    // Si el catálogo no la tiene, su página.
    const known = await api.detail("flatpak", id).then(
      () => true,
      () => false,
    );
    if (known) store.openDetail({ source: "flatpak", id });
    else store.openLink(url);
  }

  function onKey(e: KeyboardEvent) {
    if (e.key === "Escape" && store.tab === "github" && !store.detail && !store.ghFile && !store.settingsOpen && !(e.target as HTMLElement)?.closest("input, select")) store.closeRepo();
  }
</script>

<svelte:window onkeydown={onKey} />

{#snippet file(a: GhAsset)}
  <li>
    <span class="badge" class:ok={fits(a)}>{label(a.kind)}</span>
    <span class="fname selectable">
      <span>{a.name}</span>
      <span class="muted">{bytes(a.size)} · {[date(a.updated), a.why].filter(Boolean).join(" · ")}</span>
    </span>
    <button class="btn small {fits(a) ? 'filled' : 'text'}" aria-label="{t('Descargar')}: {a.name}" onclick={() => (store.ghFile = a.url)}><Icon name="download" size={16} />{t("Descargar")}</button>
  </li>
{/snippet}

<div class="detail" in:fly={{ x: 18, duration: 220, opacity: 0 }} out:fade={{ duration: 130 }}>
  <div class="scroll">
    <button class="btn text back" onclick={() => store.closeRepo()}><Icon name="back" size={18} />{t("Volver")}</button>

    {#if error}
      <div class="empty">
        <Icon name="warn" />
        <p class="selectable">{error}</p>
        <button class="btn tonal" onclick={load}>{t("Reintentar")}</button>
      </div>
    {:else if !p}
      <div class="header">
        <div class="skeleton" style="width:80px;height:80px;border-radius:20px"></div>
        <div style="flex:1;display:grid;gap:10px">
          <div class="skeleton" style="height:26px;width:30%"></div>
          <div class="skeleton" style="height:14px;width:60%"></div>
        </div>
      </div>
      <div class="skeleton" style="height:220px;margin-top:24px"></div>
    {:else}
      <div class="header">
        <Enlarge label={t("Ampliar el icono")} radius={p.repo.icon ? "22%" : "50%"} off={!pic} onclick={() => (big = true)}><AppIcon src={p.repo.icon ?? p.repo.avatar} backup={p.repo.icon ? p.repo.avatar : null} name={p.repo.name} size={88} person={!p.repo.icon} /></Enlarge>
        <div class="titles">
          <h1 class="selectable">{p.repo.name}</h1>
          <p class="muted selectable">{p.repo.description}</p>
          <div class="stats selectable">
            <By name={p.repo.owner} onclick={() => p && store.searchGithub(`user:${p.repo.owner}`)} />
            <span class="stat" title={t("{n} estrellas en GitHub", { n: full(p.repo.stars) })}><Icon name="star" size={16} />{compact(p.repo.stars)}</span>
            {#if p.repo.downloads}<span class="stat" title={t("{n} descargas de su última versión", { n: full(p.repo.downloads) })}><Icon name="download" size={16} />{compact(p.repo.downloads)}</span>{/if}
            <span class="stat" title={t("{n} copias de otras personas (forks)", { n: full(p.repo.forks) })}><Icon name="branch" size={16} />{compact(p.repo.forks)}</span>
            {#if latest}<span class="stat plain">{latest.name} · {date(latest.date)}</span>{/if}
          </div>
        </div>
        <button class="btn outlined" onclick={() => p && store.openLink(p.repo.url)}><Icon name="external" />{t("Ver en GitHub")}</button>
        <Heart what={{ store: "github", id: p.repo.full_name, name: p.repo.name, by: p.repo.owner, icon: p.repo.icon ?? p.repo.avatar, price: null }} />
      </div>

      {#if p.repo.abandoned}
        <TrustCard trust={{ level: "bad", title: t("Proyecto abandonado"), text: p.repo.archived ? t("El autor lo ha archivado. Los fallos de seguridad que aparezcan ya no se arreglarán.") : t("Lleva más de dos años sin cambios ni versiones nuevas. Los fallos de seguridad que aparezcan quizá no se arreglen."), keys: [] }} />
      {/if}
      {#if p.releases.length}<TrustCard {trust} />{/if}

      <div class="body">
        <div class="main">
          <section class="card box" bind:this={releasesEl}>
            <div class="top">
              <h2>{t("Descargas")}</h2>
              {#if p.releases.length > 1}
                <select bind:value={tag} aria-label={t("Versión")}>
                  {#each p.releases as r (r.tag)}<option value={r.tag}>{r.name}{r.prerelease ? ` (${t("de prueba")})` : ""}</option>{/each}
                </select>
              {:else if release}<span class="muted">{release.name}</span>{/if}
            </div>
            {#if p.releases_error}
              <p class="muted">{p.releases_error}</p>
            {:else if !release}
              <p class="none"><Icon name="info" size={18} />{t("Este proyecto no publica versiones en GitHub. Mira si su README dice cómo descargarlo.")}</p>
            {:else}
              {#if good.length}
                {#if latest && latest.tag !== release.tag && !latest.assets.some(fits)}
                  <p class="muted small">{t("La última versión, {tag}, no trae nada para tu equipo. Esta es la más nueva que sí.", { tag: latest.name })}</p>
                {/if}
                <ul>{#each good as a (a.url)}{@render file(a)}{/each}</ul>
              {:else}
                <p class="none">
                  <Icon name="info" size={18} />
                  <span>
                    {t("Esta versión no trae nada que se pueda instalar en {distro}.", { distro })}
                    {#if rest.length}<span class="muted">{t("Lo que trae es: {list}.", { list: brings })}</span>{/if}
                  </span>
                </p>
              {/if}
              {#if rest.length}
                <details>
                  <summary>{tn(rest.length, "{n} archivo que no se puede instalar aquí", "{n} archivos que no se pueden instalar aquí")}</summary>
                  <ul>{#each rest as a (a.url)}{@render file(a)}{/each}</ul>
                </details>
              {/if}
            {/if}
            {#if found.length}
              <div class="found">
                <h3>{t("Enlaces de descarga en el README")}</h3>
                <div class="chips">
                  {#each found as l (l.url)}
                    <button class="chip" title={l.url} onclick={() => follow(l)}><Icon name={l.kind === "flathub" ? "shield" : "download"} size={16} />{linkName(l)}</button>
                  {/each}
                </div>
              </div>
            {/if}
          </section>

          {#if p.repo.languages.length || p.repo.topics.length}
            <section class="card box">
              {#if p.repo.languages.length}
                <h2>{t("Lenguajes")}</h2>
                <div class="langbar" aria-hidden="true">
                  {#each p.repo.languages as [l, n]}<i style="flex:{n};background:{langColor(l)}"></i>{/each}
                </div>
                <ul class="langs">
                  {#each p.repo.languages as [l, n]}<li><i style="background:{langColor(l)}"></i>{l}<span class="muted">{num(n)} %</span></li>{/each}
                </ul>
              {/if}
              {#if p.repo.topics.length}
                <h2>{t("Temas")}</h2>
                <div class="chips">{#each p.repo.topics as x}<button class="chip" onclick={() => store.searchGithub(`topic:${x}`)}>{x}</button>{/each}</div>
              {/if}
            </section>
          {/if}
        </div>

        <aside class="card box">
          <h2>{t("Seguridad")}</h2>
          <div class="signals">
            {#each signals as s}
              <div class="signal {s.level}">
                <Icon name={s.level === "ok" ? "check" : s.level === "warn" ? "warn" : "info"} size={18} />
                <div>
                  <p>{s.text}</p>
                  {#if s.detail}<p class="muted">{s.detail}</p>{/if}
                  {#if s.flathub}<button class="btn tonal small" onclick={() => s.flathub && openFlathub(s.flathub, `https://flathub.org/apps/${s.flathub}`)}>{t("Ver en Flathub")}</button>{/if}
                </div>
              </div>
            {/each}
            {#if !others}<div class="skeleton" style="height:34px"></div>{/if}
          </div>
          <dl class="selectable">
            <dt>{t("Creado")}</dt><dd>{date(p.repo.created)}</dd>
            <dt>{t("Último cambio")}</dt><dd>{date(p.repo.pushed)}</dd>
            <dt>{t("Licencia")}</dt><dd>{p.repo.license ?? t("No la indica")}</dd>
            {#if p.repo.homepage}<dt>{t("Web")}</dt><dd><button class="link" onclick={() => p?.repo.homepage && store.openLink(p.repo.homepage)}>{p.repo.homepage.replace(/^https:\/\/(www\.)?/, "").replace(/\/$/, "")}</button></dd>{/if}
          </dl>
        </aside>
      </div>

      <section class="card doc">
        <h2 class="sub">README</h2>
        {#if p.readme.length}<Readme blocks={p.readme} onlink={follow} />{:else}<p class="muted">{p.readme_error ?? t("Sin descripción.")}</p>{/if}
      </section>
    {/if}
  </div>
</div>

{#if big && p && pic}<Lightbox shots={[coverShot(p.repo.icon ? t("Icono de {name}", { name: p.repo.name }) : t("Foto de {name}", { name: p.repo.owner }), pic, pic.replace(/([?&])s=160$/, (_, a) => `${a}s=460`))]} onclose={() => (big = false)} />{/if}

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
    gap: 20px;
    align-items: center;
  }
  .header :global(img) {
    border-radius: 20px;
  }
  .titles {
    flex: 1;
    min-width: 0;
    display: grid;
    gap: 5px;
  }
  h1 {
    font-size: 28px;
    font-weight: 650;
    letter-spacing: -0.015em;
    overflow-wrap: anywhere;
  }
  h2 {
    font-size: 17px;
    font-weight: 600;
  }
  h3 {
    margin-bottom: 8px;
    font-size: 13px;
    font-weight: 600;
  }
  .small {
    font-size: 12.5px;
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
    aside {
      grid-row: 1;
    }
  }
  .box {
    padding: 18px;
  }
  .main > .box {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 12px;
  }
  .main {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 16px;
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
  .stat.plain {
    font-weight: 400;
    color: var(--on-surface-variant);
  }
  .stat :global(svg) {
    color: var(--on-surface-variant);
  }
  .langbar {
    display: flex;
    gap: 2px;
    height: 10px;
    border-radius: 5px;
    overflow: hidden;
  }
  ul.langs {
    display: flex;
    flex-wrap: wrap;
    gap: 6px 18px;
    font-size: 13px;
  }
  .langs li {
    display: inline-flex;
    gap: 7px;
    padding: 0;
  }
  .langs i {
    width: 10px;
    height: 10px;
    border-radius: 50%;
  }
  /* El README, en una hoja centrada con un ancho cómodo de leer. */
  .doc {
    max-width: 920px;
    margin: 24px auto 0;
    padding: 28px clamp(20px, 5%, 48px) 40px;
  }
  .sub {
    margin: 0 0 18px;
    padding-bottom: 12px;
    border-bottom: 1px solid var(--outline-variant);
  }
  .top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    min-height: 34px;
  }
  select {
    height: 34px;
    max-width: 60%;
    padding: 0 10px;
    border: 1px solid var(--outline-variant);
    border-radius: 10px;
    background: var(--surface-container);
    color: var(--on-surface);
    font: inherit;
    font-size: 13px;
  }
  ul {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 4px;
    margin: 0;
    padding: 0;
    list-style: none;
  }
  li {
    display: grid;
    grid-template-columns: 84px minmax(0, 1fr) auto;
    gap: 12px;
    align-items: center;
    padding: 8px 0;
  }
  li .badge {
    justify-self: start;
  }
  .fname {
    display: grid;
    gap: 2px;
    overflow-wrap: anywhere;
    font-size: 13.5px;
  }
  .fname .muted {
    font-size: 12px;
  }
  .none {
    display: flex;
    gap: 10px;
    align-items: start;
    padding: 12px 14px;
    border-radius: var(--radius-s);
    background: var(--surface-container);
    line-height: 1.45;
  }
  .none :global(svg) {
    flex: none;
    margin-top: 1px;
  }
  .none .muted {
    display: block;
    font-size: 13px;
  }
  summary {
    width: fit-content;
    padding: 4px 0;
    font-size: 13px;
    color: var(--primary-text);
    cursor: pointer;
  }
  .found {
    padding-top: 12px;
    border-top: 1px solid var(--outline-variant);
  }
  .found .chip {
    max-width: 100%;
    overflow: hidden;
    white-space: nowrap;
  }
  .signals {
    display: grid;
    gap: 14px;
    margin-top: 14px;
  }
  .signal {
    display: flex;
    gap: 10px;
    font-size: 13px;
    line-height: 1.45;
  }
  .signal :global(svg) {
    flex: none;
    margin-top: 1px;
    color: var(--on-surface-variant);
  }
  .signal.ok > :global(svg) {
    color: var(--secondary-text);
  }
  .signal.warn {
    padding: 10px 12px;
    border-radius: var(--radius-s);
    background: var(--error-container);
    color: var(--on-error-container);
  }
  .signal.warn > :global(svg) {
    color: inherit;
  }
  .signal .muted {
    margin-top: 3px;
    font-size: 12px;
  }
  .signal .btn {
    margin-top: 8px;
  }
  dl {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr);
    gap: 8px 14px;
    margin: 18px 0 0;
    padding-top: 16px;
    border-top: 1px solid var(--outline-variant);
    font-size: 13px;
  }
  dt {
    color: var(--on-surface-variant);
  }
  dd {
    margin: 0;
    overflow-wrap: anywhere;
  }
  .link {
    padding: 0;
    text-align: left;
    color: var(--primary-text);
    overflow-wrap: anywhere;
  }
</style>
