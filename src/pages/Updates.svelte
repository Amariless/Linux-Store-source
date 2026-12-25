<script lang="ts">
  import { t, tn } from "../lib/i18n.svelte";
  import { slide } from "svelte/transition";
  import { api, type GhUpdate, type SourceKind, type UpdateInfo } from "../lib/api";
  import { bytes, date, isFlatpak, SOURCE_SHORT } from "../lib/format";
  import { store } from "../lib/store.svelte";
  import AppIcon from "../components/AppIcon.svelte";
  import Icon from "../components/Icon.svelte";
  import Safe from "../components/Safe.svelte";
  import { cf } from "../../curseforge/ui/curseforge.svelte";
  import ItchUpdates from "../../itch/ui/Updates.svelte";
  import ItchSafe from "../../itch/ui/Safe.svelte";
  import { itch } from "../../itch/ui/itch.svelte";

  const report = $derived(store.updates);
  const loading = $derived(store.updatesLoading);
  const check = () => store.checkUpdates(undefined, true);

  $effect(() => {
    if (store.env && !store.updates && !store.updatesLoading) store.checkUpdates();
  });

  const groups = $derived.by(() => {
    const m = new Map<SourceKind, UpdateInfo[]>();
    for (const u of report?.updates ?? []) {
      if (!m.has(u.source)) m.set(u.source, []);
      m.get(u.source)!.push(u);
    }
    // Primero las apps, por nombre; los paquetes del sistema, aparte.
    return [...m.entries()].map(([source, ups]) => ({
      source,
      apps: ups.filter((u) => u.app).sort((a, b) => a.name.localeCompare(b.name)),
      system: ups.filter((u) => !u.app),
    }));
  });
  /** Paquetes del sistema desplegados, por fuente. */
  let open = $state<Record<string, boolean>>({});
  /** Grupos plegados enteros (se recuerda entre sesiones). */
  let folded = $state<Record<string, boolean>>(JSON.parse(localStorage.getItem("updates-folded") ?? "{}"));
  $effect(() => localStorage.setItem("updates-folded", JSON.stringify(folded)));

  const count = $derived((report?.updates.length ?? 0) + store.ghUpdates.length + itch.updates.length + cf.updates.length);
  const notes = $derived([...(report?.notes ?? []), ...store.ghNotes, ...(itch.note ? [`itch.io: ${itch.note.text}`] : []), ...(cf.note ? [`CurseForge: ${cf.note.text}`] : [])]);
  const total = $derived(Object.values(report?.download ?? {}).reduce((a, b) => a + (b ?? 0), 0));

  // Paquetes que solo se aplican del todo al reiniciar.
  const RESTART = /^(linux(-[a-z0-9]+)*|kernel(-core|-default)?|nvidia(-[a-z0-9]+)*|systemd|glibc|libc6|mesa|amd-ucode|intel-ucode)$/;
  const NOT_RESTART = /-(headers|docs|api-headers|firmware.*|tools|utils|settings)$/;
  const restart = $derived(
    (report?.updates ?? [])
      .filter((u) => !isFlatpak(u.source) && RESTART.test(u.id) && !NOT_RESTART.test(u.id))
      .map((u) => u.id),
  );

  async function run(source: SourceKind, id: string | null, scope: "system" | "user" | null) {
    try {
      await api.update(source, id, scope);
    } catch (e) {
      store.showToast(String(e), "error");
    }
  }

  /** Queda alguna que no esté ya en la cola. */
  const free = (s: SourceKind, ups: UpdateInfo[]) => !store.updatingAll(s) && ups.some((u) => !store.busy[`${s}:${u.id}`]);
</script>

{#snippet versions(u: UpdateInfo)}
  <span class="ver">
    <span class="muted mono selectable">{u.current || "?"}</span>
    <Icon name="chevron" size={14} />
    {#if u.new && u.new === u.current}
      <!-- Flathub republica a veces el paquete sin cambiar la versión de la app. -->
      <span class="new selectable" title={t("La versión de la app es la misma; lo que cambia es el paquete")}>{t("nueva compilación")}</span>
    {:else}
      <span class="new mono selectable">{u.new}</span>
    {/if}
  </span>
{/snippet}

{#snippet github(u: GhUpdate)}
  <div class="app">
    <button class="who" onclick={() => ((store.repo = u.repo), (store.tab = "github"))} title={t("Ver el proyecto {name}", { name: u.repo })}>
      <AppIcon src={u.icon} name={u.name} size={36} />
      <span class="two"><span class="name">{u.name}</span><span class="muted from">{u.repo} · {date(u.date)}</span></span>
    </button>
    <span class="ver">
      {#if u.new === u.current}
        <span class="new selectable">{t("nueva compilación")}</span>
      {:else}
        <span class="muted mono selectable">{u.current}</span>
        <Icon name="chevron" size={14} />
        <span class="new mono selectable">{u.new}</span>
      {/if}
    </span>
    <span class="muted small size">{bytes(u.size)}</span>
    <button class="btn small text" aria-label="{t('Revisar')}: {u.name}" onclick={() => (store.ghFile = u.url)}>{t("Revisar")}</button>
  </div>
{/snippet}

{#snippet action(u: UpdateInfo, allOnly: boolean)}
  {@const own = store.busy[`${u.source}:${u.id}`]}
  {@const job = own ?? store.updatingAll(u.source)}
  {#if allOnly}
    <span></span>
  {:else if job}
    <span class="muted small">{job.state === "queued" ? t("En cola") : own ? `${Math.round((own.progress ?? 0) * 100)} %` : t("Actualizando")}</span>
  {:else}
    <button class="btn small text" onclick={() => run(u.source, u.id, u.scope)}>{t("Actualizar")}</button>
  {/if}
{/snippet}

<div class="page">
  <div class="head">
    <div>
      <h1 class="page-title">{t("Actualizaciones")}</h1>
      <p class="muted">
        {#if loading}{count ? tn(count, "{n} actualización disponible", "{n} actualizaciones disponibles") + " · " : ""}{t("Comprobando {sources}…", { sources: store.updatesWaiting.map((k) => SOURCE_SHORT[k]).join(", ") })}{:else if report}{count === 0
            ? t("Todo está al día")
            : tn(count, "{n} actualización disponible", "{n} actualizaciones disponibles") + (total ? ` · ${t("{size} de descarga", { size: bytes(total) })}` : "")}{/if}
      </p>
    </div>
    <button class="btn tonal" onclick={check} disabled={loading}><span class:spinning={loading}><Icon name="refresh" size={18} /></span>{t("Comprobar")}</button>
  </div>

  {#if restart.length}
    <p class="restart"><Icon name="warn" size={16} />{t("Incluye {list}: al terminar, reinicia el equipo para usar las versiones nuevas.", { list: restart.slice(0, 3).join(", ") + (restart.length > 3 ? "…" : "") })}</p>
  {:else if report?.restart}
    <p class="restart"><Icon name="refresh" size={16} />{t("Reinicia el equipo cuando puedas para terminar de aplicar las últimas actualizaciones.")}</p>
  {/if}

  {#if notes.length}
    <div class="notes">
      {#each notes as n}<p><Icon name="warn" size={16} />{n}</p>{/each}
    </div>
  {/if}

  {#if loading && !report}
    {#each Array(2) as _}
      <div class="group card"><div class="skeleton" style="height:18px;width:30%;margin-bottom:14px"></div>{#each Array(4) as _}<div class="skeleton" style="height:12px;margin:10px 0;width:70%"></div>{/each}</div>
    {/each}
  {:else if report && count === 0 && (loading || store.updatesFailed)}
    <!-- Aún no se puede decir que todo esté al día. -->
  {:else if report && count === 0}
    <div class="empty"><Icon name="check" /><p>{t("No hay actualizaciones pendientes.")}</p></div>
  {:else}
    <!-- Arriba: los paquetes del sistema pueden ser cientos. -->
    {#if store.ghUpdates.length}
      <section class="group card">
        <div class="ghead">
          <h2 class="gh"><span class="badge github">GitHub</span>AppImage <span class="muted dl">· {store.ghUpdates.length}</span></h2>
        </div>
        <div class="body">
          <p class="muted small note">{t("No llevan firma comprobable: cada una se revisa antes de instalarla.")}</p>
          <div class="apps">{#each store.ghUpdates as u (u.desktop_id)}{@render github(u)}{/each}</div>
        </div>
      </section>
    {/if}
    {#if itch.updates.length}<ItchSafe quiet><ItchUpdates /></ItchSafe>{/if}
    {#if cf.updates.length}<Safe name="CurseForge" quiet load={() => import("../../curseforge/ui/Updates.svelte")} />{/if}
    {#each groups as g (g.source)}
      {@const allOnly = !!report?.all_only.includes(g.source)}
      {@const dl = report?.download[g.source]}
      <section class="group card">
        <div class="ghead">
          <h2>
            <button class="fold" onclick={() => (folded[g.source] = !folded[g.source])} aria-expanded={!folded[g.source]} title={folded[g.source] ? t("Mostrar la lista") : t("Plegar la lista")}>
              <span class="chev" class:rot={!folded[g.source]}><Icon name="chevron" size={16} /></span>
              <span class="badge {g.source}">{SOURCE_SHORT[g.source]}</span>
              {tn(g.apps.length + g.system.length, "{n} paquete", "{n} paquetes")}{#if dl}<span class="muted dl">· {bytes(dl)}</span>{/if}
            </button>
          </h2>
          <button class="btn filled" disabled={!free(g.source, [...g.apps, ...g.system])} onclick={() => run(g.source, null, null)}><Icon name="download" />{t("Actualizar todo")}</button>
        </div>

        {#if !folded[g.source]}
        <div class="body" transition:slide={{ duration: 220 }}>
        {#if allOnly}<p class="muted small note">{t("En esta distro solo se admite actualizar todo el sistema a la vez (evita actualizaciones parciales que rompen dependencias).")}</p>{/if}
        {#if g.apps.length}
          <div class="apps">
            {#each g.apps as u (u.id + u.scope)}
              <div class="app">
                <button class="who" onclick={() => store.openDetail(u)} title={t("Ver la ficha de {name}", { name: u.name })}>
                  <AppIcon src={u.icon} name={u.name} size={36} />
                  <span class="name">{u.name}</span>
                </button>
                {@render versions(u)}
                <span class="muted small size">{u.size ? bytes(u.size) : ""}</span>
                {@render action(u, allOnly)}
              </div>
            {/each}
          </div>
        {/if}

        {#if g.system.length}
          <!-- Sin apps, el grupo ya se pliega entero: la lista va directa. -->
          {#if g.apps.length}
          <button class="toggle" onclick={() => (open[g.source] = !open[g.source])} aria-expanded={!!open[g.source]}>
            <span class="chev" class:rot={open[g.source]}><Icon name="chevron" size={14} /></span>
            {tn(g.system.length, "{n} paquete del sistema", "{n} paquetes del sistema")}
            {#if !open[g.source]}<span class="muted peek">{g.system.slice(0, 4).map((u) => u.name).join(", ")}{g.system.length > 4 ? "…" : ""}</span>{/if}
          </button>
          {/if}
          {#if open[g.source] || !g.apps.length}
            <div class="rows" transition:slide={{ duration: 220 }}>
              {#each g.system as u (u.id + u.scope)}
                <div class="row">
                  <span class="name pkg selectable">{u.name}</span>
                  {@render versions(u)}
                  <span class="muted small size">{u.size ? bytes(u.size) : ""}</span>
                  {@render action(u, allOnly)}
                </div>
              {/each}
            </div>
          {/if}
        {/if}
        </div>
        {/if}
      </section>
    {/each}
  {/if}
</div>

<style>
  .head {
    display: flex;
    justify-content: space-between;
    align-items: end;
    margin-bottom: 18px;
  }
  .spinning {
    display: inline-flex;
    animation: spin 0.9s linear infinite;
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
  .restart {
    display: flex;
    gap: 8px;
    align-items: center;
    padding: 10px 14px;
    margin-bottom: 14px;
    border-radius: var(--radius-s, 12px);
    background: color-mix(in srgb, var(--tertiary, var(--primary)) 14%, transparent);
    color: var(--on-surface);
    font-size: 13px;
  }
  .notes {
    display: grid;
    gap: 6px;
    margin-bottom: 14px;
  }
  .notes p {
    display: flex;
    gap: 8px;
    align-items: center;
    color: var(--on-surface-variant);
    font-size: 13px;
  }
  /* «backwards» y no «both»: con «both» la animación nunca termina del todo
     y WebKit deja toda la lista en una capa de GPU, donde los nombres podían
     quedarse sin pintar hasta seleccionarlos. */
  .group {
    padding: 18px 20px;
    margin-bottom: 14px;
    animation: rise 400ms var(--ease-emph) backwards;
  }
  @keyframes rise {
    from {
      opacity: 0;
      transform: translateY(10px);
    }
  }
  .ghead {
    display: flex;
    justify-content: space-between;
    gap: 16px;
    align-items: start;
  }
  .body {
    margin-top: 10px;
  }
  .note {
    margin: 0 0 10px;
  }
  .fold {
    display: flex;
    gap: 10px;
    align-items: center;
    font: inherit;
    min-width: 0;
    text-align: left;
    padding: 4px 8px 4px 2px;
    margin: -4px 0 -4px -2px;
    border-radius: 10px;
    color: var(--on-surface);
  }
  .fold .chev {
    color: var(--on-surface-variant);
  }
  :global(html.pi) .fold:hover {
    background: color-mix(in srgb, var(--on-surface) 6%, transparent);
  }
  .ghead h2 {
    font-size: 16px;
    display: flex;
    gap: 10px;
    align-items: center;
  }
  .dl {
    font-size: 14px;
    font-weight: 500;
  }
  .small {
    font-size: 12px;
    margin-top: 6px;
    max-width: 520px;
  }
  .apps {
    display: grid;
    margin-bottom: 6px;
  }
  .app,
  .row {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto 70px 90px;
    gap: 12px;
    align-items: center;
    border-top: 1px solid color-mix(in srgb, var(--outline-variant) 50%, transparent);
    font-size: 13px;
  }
  .app {
    padding: 6px 4px;
  }
  .row {
    padding: 6px 4px;
    /* Pueden ser cientos: las que no se ven no se pintan. */
    content-visibility: auto;
    contain-intrinsic-size: auto 32px;
  }
  .who {
    display: flex;
    align-items: center;
    gap: 12px;
    min-width: 0;
    text-align: left;
    border-radius: 10px;
  }
  .who .name {
    font-size: 14px;
  }
  .two {
    display: grid;
    min-width: 0;
  }
  .from {
    font-size: 12px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .badge.github {
    background: var(--surface-container-high);
    color: var(--on-surface-variant);
  }
  :global(html.pi) .who:hover .name {
    text-decoration: underline;
  }
  .name {
    /* Color propio (no heredado): ver la nota de .group. */
    color: var(--on-surface);
    font-weight: 500;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .ver {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .size {
    margin: 0;
    text-align: right;
  }
  .row .small,
  .app .small {
    margin: 0;
  }
  .mono {
    font-family: "JetBrains Mono", ui-monospace, monospace;
    font-size: 12px;
  }
  .new {
    color: var(--primary-text);
  }
  .toggle {
    display: flex;
    align-items: center;
    gap: 8px;
    width: 100%;
    min-width: 0;
    padding: 10px 4px;
    border-top: 1px solid color-mix(in srgb, var(--outline-variant) 50%, transparent);
    color: var(--on-surface);
    font-size: 13px;
    font-weight: 500;
    text-align: left;
  }
  .peek {
    font-weight: 400;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    min-width: 0;
  }
  .chev {
    display: inline-flex;
    transition: transform var(--t-fast) var(--ease);
  }
  .chev.rot {
    transform: rotate(90deg);
  }
</style>
