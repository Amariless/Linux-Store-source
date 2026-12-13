<script lang="ts">
  import { t, tk } from "../lib/i18n.svelte";
  import { api, type LocalPackage } from "../lib/api";
  import { bytes, SOURCE_SHORT } from "../lib/format";
  import { store } from "../lib/store.svelte";
  import AppIcon from "./AppIcon.svelte";
  import Icon from "./Icon.svelte";
  import Modal from "./Modal.svelte";

  let { path }: { path: string } = $props();
  let pkg = $state<LocalPackage | null>(null);
  let error = $state<string | null>(null);
  let busy = $state(false);
  const close = () => (store.localFile = null);

  $effect(() => {
    const p = path;
    pkg = null;
    error = null;
    api.inspectPackage(p).then(
      (r) => p === path && (pkg = r),
      (e) => (error = String(e)),
    );
  });

  const KIND: Record<LocalPackage["kind"], string> = {
    flatpakref: tk("Referencia de Flatpak"),
    pacman: tk("Paquete de pacman"),
    rpm: tk("Paquete RPM"),
    deb: tk("Paquete .deb"),
    "flatpak-bundle": tk("Paquete .flatpak suelto"),
  };
  const home = (p: string) => p.replace(/^\/home\/[^/]+/, "~");
  const scope = $derived(store.env?.settings.flatpak_scope === "user" ? t("solo para tu usuario") : t("para todo el sistema"));

  async function install() {
    if (!pkg) return;
    busy = true;
    error = null;
    try {
      await api.installPackage(pkg.path, null);
      close();
    } catch (e) {
      error = String(e);
    } finally {
      busy = false;
    }
  }

  function openFlathub() {
    if (!pkg?.flathub_id) return;
    const id = pkg.flathub_id;
    close();
    store.openDetail({ source: "flatpak", id });
  }
</script>

<Modal onclose={close} width={560}>
  {#if !pkg && !error}
    <div class="skeleton" style="height:64px;border-radius:16px"></div>
    <p class="muted small">{t("Leyendo el paquete…")}</p>
  {:else if pkg}
    <div class="head">
      <AppIcon src={null} name={pkg.name} size={64} />
      <div class="title">
        <h2>{pkg.problem ? pkg.name : t("¿Instalar {name}?", { name: pkg.name })}</h2>
        <p class="muted">{pkg.summary || t(KIND[pkg.kind])}</p>
      </div>
    </div>

    {#if pkg.flathub_id}
      <p class="hint"><Icon name="info" size={16} />{t("Esta app está en Flathub: instálala desde su ficha para ver capturas, reseñas y permisos.")}</p>
    {/if}

    <dl>
      <dt>{t("Archivo")}</dt>
      <dd><span class="selectable" title={pkg.path}>{home(pkg.path)}</span><span class="muted">{t(KIND[pkg.kind])}</span></dd>
      {#if pkg.version}<dt>{t("Versión")}</dt><dd class="selectable">{pkg.version}</dd>{/if}
      {#if pkg.origin}<dt>{t("Origen")}</dt><dd class="selectable">{pkg.origin}</dd>{/if}
      <dt>{t("Tamaño")}</dt>
      <dd>{bytes(pkg.size)}{#if pkg.installed_size}<span class="muted">{t("Instalado ocupará {size}", { size: bytes(pkg.installed_size) })}</span>{/if}</dd>
      {#if !pkg.problem || pkg.keys.length}
        <dt>{t("Firma")}</dt>
        <dd>
          {#each pkg.keys as k}<code class="selectable">{k}</code>{/each}
          {#if pkg.signing}<span class="muted">{pkg.signing}</span>{/if}
        </dd>
      {/if}
      {#if pkg.source && !pkg.problem}
        <dt>{t("Se instala con")}</dt>
        {#if pkg.kind === "flatpakref"}
          <dd>
            {t("Flatpak, {scope}", { scope })}
            {#if pkg.origin !== "dl.flathub.org"}<span class="note">{t("Añade el repositorio {origin} a Flatpak, con la clave de arriba. Sus actualizaciones llegarán desde allí.", { origin: pkg.origin })}</span>{/if}
            <span class="muted">{t("Después aparece en Instaladas y se desinstala desde allí, como cualquier otra.")}</span>
          </dd>
        {:else}
          <dd>{SOURCE_SHORT[pkg.source]}<span class="muted">{t("Después aparece en Instaladas y se desinstala desde allí, como cualquier otra.")}</span></dd>
        {/if}
      {/if}
    </dl>

    {#if pkg.problem}
      <p class="problem"><Icon name="shield" size={18} /><span>{pkg.problem}</span></p>
    {/if}
  {/if}

  {#if error}<p class="err selectable"><Icon name="warn" size={16} />{error}</p>{/if}

  <div class="buttons">
    <button class="btn text" onclick={close}>{pkg?.problem ? t("Cerrar") : t("Cancelar")}</button>
    {#if pkg?.flathub_id}
      <button class="btn filled" onclick={openFlathub}><Icon name="external" size={18} />{t("Ver en Flathub")}</button>
    {:else if pkg && !pkg.problem}
      <button class="btn filled" disabled={busy} onclick={install}><Icon name="download" size={18} />{t("Instalar")}</button>
    {/if}
  </div>
</Modal>

<style>
  .head {
    display: flex;
    gap: 16px;
    align-items: center;
    margin-bottom: 16px;
  }
  .title {
    min-width: 0;
  }
  h2 {
    font-size: 20px;
    margin-bottom: 4px;
    overflow-wrap: anywhere;
  }
  .hint {
    display: flex;
    gap: 8px;
    align-items: center;
    margin-bottom: 12px;
    font-size: 13px;
    color: var(--on-surface-variant);
  }
  dl {
    display: grid;
    grid-template-columns: 110px minmax(0, 1fr);
    gap: 10px 14px;
    padding: 14px 16px;
    border-radius: 14px;
    background: var(--surface-container);
    font-size: 13px;
  }
  dt {
    color: var(--on-surface-variant);
  }
  dd {
    display: grid;
    gap: 2px;
    min-width: 0;
    overflow-wrap: anywhere;
  }
  dd .muted {
    font-size: 12px;
  }
  .note {
    font-size: 12px;
    color: var(--tertiary, var(--primary));
  }
  code {
    font-family: "JetBrains Mono", ui-monospace, monospace;
    font-size: 12px;
  }
  .problem {
    display: flex;
    gap: 10px;
    align-items: start;
    margin-top: 12px;
    padding: 12px 14px;
    border-radius: 14px;
    background: var(--error-container);
    color: var(--on-error-container);
    font-size: 13px;
    line-height: 1.45;
  }
  .small {
    font-size: 13px;
    margin-top: 10px;
  }
  .err {
    display: flex;
    gap: 8px;
    align-items: start;
    margin-top: 12px;
    color: var(--error);
    white-space: pre-wrap;
    font-size: 13px;
  }
  .buttons {
    display: flex;
    justify-content: end;
    gap: 8px;
    margin-top: 20px;
  }
</style>
