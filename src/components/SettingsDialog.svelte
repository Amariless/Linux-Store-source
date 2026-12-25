<script lang="ts">
  import { slide } from "svelte/transition";
  import { api, type Settings, type StoreId, type VerifyReport } from "../lib/api";
  import { SOURCE_SHORT } from "../lib/format";
  import { store } from "../lib/store.svelte";
  import { num, t } from "../lib/i18n.svelte";
  import AdultOptions from "../../itch/ui/AdultOptions.svelte";
  import ItchSafe from "../../itch/ui/Safe.svelte";
  import Icon from "./Icon.svelte";
  import LanguageSelect from "./LanguageSelect.svelte";
  import Modal from "./Modal.svelte";
  import Safe from "./Safe.svelte";
  import ThemePicker from "./ThemePicker.svelte";

  let reports = $state<Record<string, VerifyReport> | null>(null);
  $effect(() => {
    api.verify().then(
      (r) => (reports = r),
      (e) => store.showToast(String(e), "error"),
    );
  });
  const close = () => (store.settingsOpen = false);

  const save = (change: Partial<Settings>) => store.saveSettings(change);

  async function reload() {
    try {
      await store.reloadCatalog();
      store.showToast(t("Recargando el catálogo… Las listas se actualizan solas al terminar."));
    } catch (e) {
      store.showToast(String(e), "error");
    }
  }

  // ---------- Tiendas que se enseñan ----------
  /** Tienda que se va a quitar: antes se dice qué pasa con lo instalado. */
  let hiding = $state<StoreId | null>(null);
  const OTHERS: { id: StoreId; label: string; about: string }[] = $derived([
    { id: "github", label: t("Proyectos de GitHub"), about: t("Sin revisar y casi siempre sin firma: se avisa antes de instalar.") },
    { id: "appimagehub", label: "AppImageHub", about: t("Lista de AppImage de la comunidad. Sale dentro de la pestaña GitHub.") },
    { id: "itch", label: "itch.io", about: t("Juegos independientes. Sin firma: se abren aislados del resto del equipo.") },
  ]);
  const visible = $derived([...(store.env?.sources ?? []).filter((s) => s.available).map((s) => s.kind as StoreId), ...OTHERS.map((o) => o.id)].filter((s) => !store.isHidden(s)));
  function toggle(s: StoreId) {
    if (store.isHidden(s)) store.setHidden(s, false);
    else hiding = hiding === s ? null : s;
  }
  const kept = (s: StoreId) =>
    s === "github" || s === "appimagehub"
      ? t("No se borra nada: los programas que instalaste desde ahí siguen en tu menú y en Instaladas, y se siguen avisando sus versiones nuevas.")
      : s === "itch"
        ? t("No se borra nada: tus juegos siguen en Instaladas, y desde ahí se abren y se desinstalan. No se buscan versiones nuevas mientras no la vuelvas a activar.")
        : t("No se borra nada: los programas que instalaste desde ahí siguen en Instaladas, y se siguen abriendo, actualizando y desinstalando igual.");

  // Los avisos de cada fuente vienen en el idioma anterior.
  const relabel = async () => (reports = await api.verify());
  const MODES = $derived<{ id: Settings["performance"]; label: string }[]>([
    { id: "auto", label: t("Automático") },
    { id: "light", label: t("Ligero") },
    { id: "full", label: t("Completo") },
  ]);
</script>

{#snippet show(s: StoreId, label: string)}
  {@const on = !store.isHidden(s)}
  {@const last = on && visible.length === 1}
  <input type="checkbox" checked={on} disabled={last} title={last ? t("Tiene que quedar al menos una.") : t("Mostrar {name}", { name: label })} aria-label={t("Mostrar {name}", { name: label })} onclick={(e) => (e.preventDefault(), toggle(s))} />
{/snippet}
{#snippet confirm(s: StoreId)}
  {#if hiding === s}
    <div class="hide" transition:slide={{ duration: 180 }}>
      <p>{t("Dejará de salir en la tienda y en las búsquedas.")} {kept(s)}</p>
      <div class="two">
        <button class="btn small text" onclick={() => (hiding = null)}>{t("Cancelar")}</button>
        <button class="btn small tonal" onclick={() => (store.setHidden(s, true), (hiding = null))}>{t("Quitar de la tienda")}</button>
      </div>
    </div>
  {/if}
{/snippet}

<Modal onclose={close} width={560}>
  <h2 class="selectable">Linux Store <span class="ver">{store.env?.version}</span></h2>
  <p class="muted">{store.env?.distro.name}{store.env?.distro.family === "other" ? "" : ` · ${t("familia {family}", { family: store.env?.distro.family })}`} · {store.env?.distro.desktop || t("escritorio desconocido")}</p>

  <h3><label for="lang">{t("Idioma")}</label></h3>
  <LanguageSelect id="lang" onchange={relabel} />

  <h3 id="theme-h">{t("Tema")}</h3>
  <ThemePicker labelledby="theme-h" />

  <h3>{t("Tiendas")}</h3>
  <p class="muted small gap">{t("Desmarca las que no quieras ver. De las que se instalan con firma se comprueba aquí que se exija.")}</p>
  {#if store.env?.distro.immutable}<p class="muted small gap">{t("El sistema de {distro} es de solo lectura: aquí las apps se instalan con Flatpak, no con el gestor de la distro.", { distro: store.env.distro.name })}</p>{/if}
  <div class="sources">
    {#each store.env?.sources ?? [] as s}
      {@const r = reports?.[s.kind]}
      <div class="src card">
        <div class="shead">
          {#if s.available}{@render show(s.kind, s.label)}{/if}
          <span class="badge {s.kind}">{SOURCE_SHORT[s.kind]}</span>
          <span class="label">{s.label}</span>
          {#if !s.available}<span class="muted small">{t("no instalado")}</span>
          {:else if !r}<span class="skeleton" style="width:80px;height:12px"></span>
          {:else if r.ok}<span class="ok"><Icon name="shield" size={16} />{t("Firmas exigidas")}</span>
          {:else}<span class="bad"><Icon name="warn" size={16} />{t("Bloqueado")}</span>{/if}
        </div>
        {#if s.available}
          <p class="muted small">{s.status.count ? t("{n} entradas en el índice", { n: num(s.status.count) }) : t("Comprobando el catálogo…")}{s.status.count && s.status.state === "loading" ? ` · ${t("actualizando…")}` : ""}{s.status.error ? ` · ${s.status.error}` : ""}</p>
        {/if}
        {#if s.kind === "flatpak" && (store.env?.flathub === "no-flatpak" || store.env?.flathub === "no-remote")}
          <button class="btn small tonal" onclick={() => ((store.flathubOpen = true), close())}>{t("Activar Flathub")}</button>
        {/if}
        {#if r}
          {#each r.problems as p}<p class="bad small">{p}</p>{/each}
          {#each r.notes as n}<p class="muted small">{n}</p>{/each}
        {/if}
        {@render confirm(s.kind)}
      </div>
    {/each}
    {#each OTHERS as o (o.id)}
      <div class="src card">
        <div class="shead">
          {@render show(o.id, o.label)}
          <span class="label">{o.label}</span>
          <span class="muted small">{t("Sin firma")}</span>
        </div>
        <p class="muted small">{o.about}</p>
        {@render confirm(o.id)}
      </div>
    {/each}
    <Safe name="CurseForge" quiet load={() => import("../../curseforge/ui/Options.svelte")} />
  </div>

  {#if store.env?.sources.some((s) => s.kind === "flatpak" && s.available)}
    <h3>{t("Flatpak: instalación predeterminada")}</h3>
    <div class="chips">
      <button class="chip" class:on={store.env?.settings.flatpak_scope === "system"} aria-pressed={store.env?.settings.flatpak_scope === "system"} onclick={() => save({ flatpak_scope: "system" })}><Icon name="monitor" size={16} />{t("Todo el sistema")}</button>
      <button class="chip" class:on={store.env?.settings.flatpak_scope === "user"} aria-pressed={store.env?.settings.flatpak_scope === "user"} onclick={() => save({ flatpak_scope: "user" })}><Icon name="user" size={16} />{t("Solo mi usuario")}</button>
    </div>
    <p class="muted small">{t("Se puede cambiar en cada instalación.")}</p>
  {/if}

  {#if !store.isHidden("itch")}<ItchSafe quiet><AdultOptions /></ItchSafe>{/if}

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
  <p class="muted small">{t("Sin telemetría y sin cookies. Solo se contacta con flathub.org y flatpak.elementaryos.org (metadatos), odrs.gnome.org (valoraciones, si están activadas), github.com (su pestaña y las versiones nuevas de Linux Store), itch.io (solo al abrir su pestaña o si tienes juegos suyos), curseforge.com (solo si la activas) y los servidores de imágenes del catálogo, siempre por HTTPS y a través del backend. La única cuenta que se puede usar es la de itch.io, y solo si entras en ella.")}</p>

  <h3>{t("Acerca de")}</h3>
  <p class="muted small selectable">{t("Icono: emoji «package» de Twemoji (github.com/jdecked/twemoji), © Twitter, Inc. y otros colaboradores, con licencia CC BY 4.0. Cambio: ensanchado un 11 %.")}</p>

  <h3>{t("Registro de fallos")}</h3>
  <p class="muted small">{t("Si algo falla, aquí queda apuntado qué fue y cuándo. No sale de este equipo ni guarda claves.")}</p>
  <button class="btn small tonal log" onclick={() => store.openJournal()}><Icon name="folder" size={16} />{t("Abrir la carpeta del registro")}</button>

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
  .log {
    margin-top: 8px;
  }
  h3 {
    font-size: 14px;
    margin: 20px 0 10px;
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
  .shead input {
    width: 18px;
    height: 18px;
    margin: 0;
    accent-color: var(--primary);
  }
  .hide {
    margin-top: 6px;
    padding: 10px 12px;
    border-radius: 10px;
    background: var(--surface-container-high);
    font-size: 13px;
    line-height: 1.45;
  }
  .two {
    display: flex;
    justify-content: end;
    gap: 6px;
    margin-top: 8px;
  }
  .label {
    flex: 1;
    font-weight: 500;
  }
  .small {
    font-size: 12px;
  }
  .gap {
    margin-bottom: 10px;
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
