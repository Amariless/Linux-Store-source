<script lang="ts">
  import { api, type Settings, type VerifyReport } from "../lib/api";
  import { SOURCE_SHORT } from "../lib/format";
  import { store } from "../lib/store.svelte";
  import { setLocale, t } from "../lib/i18n.svelte";
  import Icon from "./Icon.svelte";
  import Modal from "./Modal.svelte";

  let reports = $state<Record<string, VerifyReport> | null>(null);
  $effect(() => {
    api.verify().then(
      (r) => (reports = r),
      (e) => store.showToast(String(e), "error"),
    );
  });
  const close = () => (store.settingsOpen = false);

  /** Guarda los ajustes. Si no se puede, se dice y se vuelve a lo anterior. */
  async function save(change: Partial<Settings>) {
    if (!store.env) return;
    const before = $state.snapshot(store.env.settings);
    store.env.settings = { ...before, ...change };
    try {
      const r = await api.setSettings($state.snapshot(store.env.settings));
      store.env.language = r.language;
      store.env.light = r.light;
      document.documentElement.classList.toggle("lite", r.light);
      return r;
    } catch (e) {
      store.env.settings = before;
      store.showToast(String(e), "error");
    }
  }

  async function reload() {
    try {
      await store.reloadCatalog();
      store.showToast(t("Recargando el catálogo… Las listas se actualizan solas al terminar."));
    } catch (e) {
      store.showToast(String(e), "error");
    }
  }

  async function setLanguage(code: string) {
    const r = await save({ language: code === "auto" ? null : code });
    if (!r) return;
    await setLocale(r.language);
    reports = await api.verify();
  }
  const MODES = $derived<{ id: Settings["performance"]; label: string }[]>([
    { id: "auto", label: t("Automático") },
    { id: "light", label: t("Ligero") },
    { id: "full", label: t("Completo") },
  ]);
</script>

<Modal onclose={close} width={560}>
  <h2>Linux Store <span class="ver">{store.env?.version}</span></h2>
  <p class="muted">{store.env?.distro.name} · {t("familia {family}", { family: store.env?.distro.family })} · {store.env?.distro.desktop || t("escritorio desconocido")}</p>

  <h3><label for="lang">{t("Idioma")}</label></h3>
  <select id="lang" class="select" value={store.env?.settings.language ?? "auto"} onchange={(e) => setLanguage(e.currentTarget.value)}>
    <option value="auto">{t("El del sistema")}</option>
    {#each store.env?.languages ?? [] as l (l.code)}<option value={l.code}>{l.name}</option>{/each}
  </select>

  <h3>{t("Fuentes y verificación de firmas")}</h3>
  <div class="sources">
    {#each store.env?.sources ?? [] as s}
      {@const r = reports?.[s.kind]}
      <div class="src card">
        <div class="shead">
          <span class="badge {s.kind}">{SOURCE_SHORT[s.kind]}</span>
          <span class="label">{s.label}</span>
          {#if !s.available}<span class="muted small">{t("no instalado")}</span>
          {:else if !r}<span class="skeleton" style="width:80px;height:12px"></span>
          {:else if r.ok}<span class="ok"><Icon name="shield" size={16} />{t("Firmas exigidas")}</span>
          {:else}<span class="bad"><Icon name="warn" size={16} />{t("Bloqueado")}</span>{/if}
        </div>
        {#if s.available}
          <p class="muted small">{s.status.count ? t("{n} entradas en el índice", { n: s.status.count.toLocaleString() }) : t("Comprobando el catálogo…")}{s.status.count && s.status.state === "loading" ? ` · ${t("actualizando…")}` : ""}{s.status.error ? ` · ${s.status.error}` : ""}</p>
        {/if}
        {#if s.kind === "flatpak" && (store.env?.flathub === "no-flatpak" || store.env?.flathub === "no-remote")}
          <button class="btn small tonal" onclick={() => ((store.flathubOpen = true), close())}>{t("Activar Flathub")}</button>
        {/if}
        {#if r}
          {#each r.problems as p}<p class="bad small">{p}</p>{/each}
          {#each r.notes as n}<p class="muted small">{n}</p>{/each}
        {/if}
      </div>
    {/each}
  </div>

  {#if store.env?.sources.some((s) => s.kind === "flatpak" && s.available)}
    <h3>{t("Flatpak: instalación predeterminada")}</h3>
    <div class="chips">
      <button class="chip" class:on={store.env?.settings.flatpak_scope === "system"} aria-pressed={store.env?.settings.flatpak_scope === "system"} onclick={() => save({ flatpak_scope: "system" })}><Icon name="monitor" size={16} />{t("Todo el sistema")}</button>
      <button class="chip" class:on={store.env?.settings.flatpak_scope === "user"} aria-pressed={store.env?.settings.flatpak_scope === "user"} onclick={() => save({ flatpak_scope: "user" })}><Icon name="user" size={16} />{t("Solo mi usuario")}</button>
    </div>
    <p class="muted small">{t("Se puede cambiar en cada instalación.")}</p>
  {/if}

  <h3>{t("Valoraciones y reseñas")}</h3>
  <div class="chips">
    <button class="chip" class:on={store.env?.settings.reviews} aria-pressed={store.env?.settings.reviews} onclick={() => save({ reviews: !store.env?.settings.reviews })}>
      <Icon name={store.env?.settings.reviews ? "check" : "close"} size={16} />{store.env?.settings.reviews ? t("Activadas") : t("Desactivadas")}
    </button>
  </div>
  <p class="muted small">{t("De ODRS (odrs.gnome.org), el servicio de GNOME Software y KDE Discover. Cada paquete tiene sus propios votos. Para leerlas no se envía ningún identificador tuyo, solo el id de la app, tu idioma y el nombre de la distro. Si publicas una reseña, se firma con un identificador aleatorio que solo se guarda en este equipo y te permite borrarla.")}</p>

  <h3>{t("Rendimiento")}</h3>
  <div class="chips" role="group" aria-label={t("Rendimiento")}>
    {#each MODES as m (m.id)}
      <button class="chip" class:on={store.env?.settings.performance === m.id} aria-pressed={store.env?.settings.performance === m.id} onclick={() => save({ performance: m.id })}>{m.label}</button>
    {/each}
  </div>
  <p class="muted small">{store.env?.light ? t("Modo ligero activo: sin animaciones y con menos apps en la portada, para equipos modestos.") : t("El modo ligero quita las animaciones y reduce la memoria. En automático se activa con dos núcleos o menos de 4 GB. La memoria baja al volver a abrir la app.")}</p>

  <h3>{t("Privacidad")}</h3>
  <p class="muted small">{t("Sin telemetría, sin cuentas y sin cookies. Solo se contacta con flathub.org (metadatos), odrs.gnome.org (valoraciones, si están activadas), github.com (versiones nuevas de Linux Store) y los servidores de imágenes del catálogo, siempre por HTTPS y a través del backend.")}</p>

  <h3>{t("Acerca de")}</h3>
  <p class="muted small selectable">{t("Icono: emoji «package» de Twemoji (github.com/jdecked/twemoji), © Twitter, Inc. y otros colaboradores, con licencia CC BY 4.0. Cambio: ensanchado un 11 %.")}</p>

  <div class="buttons">
    <button class="btn tonal" onclick={reload}><Icon name="refresh" />{t("Recargar catálogo")}</button>
    <button class="btn filled" onclick={close}>{t("Listo")}</button>
  </div>
</Modal>

<style>
  h2 {
    font-size: 22px;
  }
  .ver {
    font-size: 13px;
    font-weight: 500;
    color: var(--on-surface-variant);
  }
  h3 {
    font-size: 14px;
    margin: 20px 0 10px;
  }
  .select {
    height: 40px;
    min-width: 240px;
    padding: 0 14px;
    border-radius: 12px;
    border: 1px solid var(--outline-variant);
    background: var(--surface-container);
    color: var(--on-surface);
    font: inherit;
  }
  .sources {
    display: grid;
    gap: 8px;
  }
  .src {
    padding: 12px 14px;
    background: var(--surface-container);
    display: grid;
    gap: 4px;
  }
  .shead {
    display: flex;
    gap: 10px;
    align-items: center;
  }
  .label {
    flex: 1;
    font-weight: 500;
  }
  .small {
    font-size: 12px;
  }
  .ok,
  .bad {
    display: inline-flex;
    gap: 6px;
    align-items: center;
    font-size: 13px;
  }
  .ok {
    color: var(--secondary-text);
  }
  .bad {
    color: var(--error);
  }
  .buttons {
    display: flex;
    justify-content: end;
    gap: 8px;
    margin-top: 22px;
  }
</style>
