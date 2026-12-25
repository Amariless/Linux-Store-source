<script lang="ts">
  import { t } from "../lib/i18n.svelte";
  import { api, on, type GhLook, type GhReport } from "../lib/api";
  import { bytes, date } from "../lib/format";
  import { store } from "../lib/store.svelte";
  import AppIcon from "./AppIcon.svelte";
  import Icon from "./Icon.svelte";
  import Modal from "./Modal.svelte";

  let { url }: { url: string } = $props();
  let look = $state.raw<GhLook | null>(null);
  let report = $state.raw<GhReport | null>(null);
  let error = $state<string | null>(null);
  let loading = $state(false);
  let busy = $state(false);
  let got = $state<{ done: number; total: number | null } | null>(null);
  let trust = $state(false);
  let replace = $state(true);
  /** Lanzador creado (AppImage ya instalado). */
  let launcher = $state<string | null>(null);
  /** El archivo aún hace falta (tarea en cola): no se borra al cerrar. */
  let keep = false;

  $effect(() => {
    const un = on<{ url: string; done: number; total: number | null }>("gh-download", (p) => p.url === url && (got = p));
    start();
    return () => {
      un.then((f) => f());
      // Instalándose no se borra lo descargado: hace falta.
      if (!keep && !busy) api.ghDiscard(url).catch(() => {});
    };
  });

  async function start() {
    try {
      const l = await api.ghLook(url);
      if (l.page) {
        // No era un archivo: es la página de descargas del autor.
        store.openLink(url);
        store.showToast(t("Es una página web: se abre en el navegador."));
        close();
        return;
      }
      look = l;
      // Lo de una versión y que vale aquí no necesita otra pregunta: descargar no instala.
      if (l.release && !l.why) await download();
    } catch (e) {
      error = String(e);
    }
  }
  async function download() {
    loading = true;
    error = null;
    got = null;
    try {
      report = await api.ghDownload(url);
    } catch (e) {
      error = String(e);
    } finally {
      loading = false;
    }
  }

  const close = () => (store.ghFile = null);
  const info = $derived(report ?? look);
  const ready = $derived(!!report && !report.why);
  const pkg = $derived(report?.package);
  const app = $derived(report?.appimage);
  const name = $derived(app?.name || pkg?.name || info?.name || "");
  const version = $derived(app?.version || pkg?.version);
  const owner = $derived(info?.repo.split("/")[0] ?? "");
  /** rpm: firmado con una clave que el sistema ya conoce. */
  const signedOk = $derived(!!pkg && !pkg.problem && pkg.keys.length > 0);
  const home = (p: string) => p.replace(/^\/home\/[^/]+/, "~");

  async function run(f: () => Promise<void>) {
    busy = true;
    error = null;
    try {
      await f();
    } catch (e) {
      error = String(e);
    } finally {
      busy = false;
    }
  }
  const install = () =>
    run(async () => {
      if (!report) return;
      const l = await api.ghInstall(url, report.sha256, replace);
      if (l) {
        launcher = l;
        store.installedTick++;
        store.showToast(t("{name}: instalada", { name }));
      } else {
        keep = true;
        close();
      }
    });
  const save = () =>
    run(async () => {
      if (!report) return;
      const p = await api.ghSave(url, report.sha256);
      store.showToast(t("Guardado en {path}", { path: home(p) }));
      close();
    });
  const open = () =>
    run(async () => {
      if (launcher) await api.launchLocal(launcher);
      close();
    });
</script>

<Modal onclose={() => busy || close()} width={580}>
  <div class="head">
    <AppIcon src={app?.icon ?? null} name={name || "?"} size={60} />
    <div class="title">
      <h2>{launcher ? t("{name} está instalada", { name }) : ready ? t("¿Instalar {name}?", { name }) : name || t("Mirando qué es…")}</h2>
      {#if info}<p class="muted">{app?.summary || pkg?.summary || t("de {owner}", { owner: info.repo })}</p>{/if}
    </div>
  </div>

  {#if loading}
    {@const part = got?.total ? got.done / got.total : null}
    <div class="bar" role="progressbar" aria-valuenow={part === null ? undefined : Math.round(part * 100)} aria-label={t("Descargando")}><span style="transform:scaleX({part ?? 0})"></span></div>
    <p class="muted small">
      {#if got?.total && got.done >= got.total}{t("Revisando el archivo…")}
      {:else if got}{t("{done} de {total}", { done: bytes(got.done), total: bytes(got.total) })}
      {:else}{t("Conectando…")}{/if}
    </p>
  {:else if info && !launcher}
    {#if info.why}<p class="note"><Icon name="info" size={18} /><span>{info.why} {t("Puedes guardar el archivo sin instalarlo.")}</span></p>{/if}
    <dl>
      {#if name !== info.name}<dt>{t("Archivo")}</dt><dd class="selectable">{info.name}</dd>{/if}
      <dt>{t("Origen")}</dt>
      <dd>
        <span class="selectable">github.com/{info.repo}</span>
        {#if info.host !== "github.com"}<span class="alert">{t("Se descarga desde {host}, fuera de GitHub.", { host: info.host })}</span>{/if}
      </dd>
      {#if pkg?.origin}<dt>{t("Empaquetado por")}</dt><dd class="selectable">{pkg.origin}</dd>{/if}
      {#if version}<dt>{t("Versión")}</dt><dd class="selectable">{version}</dd>{/if}
      <dt>{t("Tamaño")}</dt>
      <dd>{bytes(info.size)}{#if pkg?.installed_size}<span class="muted">{t("Instalado ocupará {size}", { size: bytes(pkg.installed_size) })}</span>{/if}</dd>
      {#if date(info.modified)}<dt>{t("Último cambio")}</dt><dd>{date(info.modified)}</dd>{/if}
      {#if report}
        <dt>{t("Firma")}</dt>
        <dd>
          {#if signedOk}{t("Firmado con una clave que tu sistema conoce.")}
          {:else if report.signature}{t("El proyecto publica una firma aparte, pero no hay una clave de confianza con la que comprobarla.")}
          {:else if app?.signed}{t("Trae una firma incrustada, pero no hay una clave de confianza con la que comprobarla.")}
          {:else}{t("Sin firma.")}{/if}
          {#if report.attested}<span class="muted">{t("GitHub guarda un certificado de origen de este archivo. Linux Store no lo comprueba.")}</span>{/if}
        </dd>
        <dt>SHA-256</dt>
        <dd>
          <code class="selectable">{report.sha256}</code>
          <span class="muted">{report.matched ? t("Coincide con el que publica GitHub: ha llegado intacto.") : t("No hay uno publicado con el que compararlo.")}</span>
        </dd>
        <dt>{t("Listas de malware")}</dt>
        <dd>
          {report.asked ? t("CIRCL no lo tiene señalado. Eso no prueba que sea seguro.") : t("No se ha podido preguntar a CIRCL.")}
          <button class="link" onclick={() => report && store.openLink(`https://www.virustotal.com/gui/file/${report.sha256}`)}>{t("Buscarlo en VirusTotal")}</button>
        </dd>
        {#if ready && app}<dt>{t("Quedará en")}</dt><dd class="selectable">{home(app.dest)}</dd>{/if}
      {/if}
    </dl>

    {#each report?.warnings ?? [] as w}<p class="note bad"><Icon name="warn" size={18} /><span>{w}</span></p>{/each}
    {#if ready && app?.fuse2}
      <p class="note bad"><Icon name="warn" size={18} /><span>{t("Este AppImage necesita FUSE 2 para abrirse y no lo tienes instalado.")}</span><button class="btn small tonal" onclick={() => store.installFuse2()}>{t("Instalar FUSE 2")}</button></p>
    {/if}
    {#if ready && app?.replaces}
      <label class="check"><input type="checkbox" bind:checked={replace} /><span>{t("Reemplazar la versión que ya tienes")}</span></label>
    {/if}
    {#if ready}
      <label class="check strong">
        <input type="checkbox" bind:checked={trust} />
        <span>
          {t("Confío en {owner} y quiero instalarlo", { owner })}
          <span class="muted">{report?.root ? t("Nadie lo ha revisado. Se instala como administrador, así que podrá cambiar cualquier cosa de tu sistema.") : t("Nadie lo ha revisado. Podrá leer y cambiar los archivos de tu carpeta personal.")}</span>
        </span>
      </label>
    {/if}
  {:else if !info && !error}
    <div class="skeleton" style="height:120px;border-radius:14px"></div>
  {/if}

  {#if error}<p class="err selectable" role="alert"><Icon name="warn" size={16} />{error}</p>{/if}

  <div class="buttons">
    {#if launcher}
      <button class="btn text" onclick={close}>{t("Cerrar")}</button>
      <button class="btn filled" disabled={busy} onclick={open}><Icon name="external" size={18} />{t("Abrir")}</button>
    {:else}
      <button class="btn text" onclick={close}>{t("Cancelar")}</button>
      {#if report}
        <button class="btn {ready ? 'outlined' : 'filled'}" disabled={busy} onclick={save}>{t("Solo guardar")}</button>
        {#if ready}<button class="btn filled" disabled={busy || !trust} onclick={install}><Icon name="download" size={18} />{t("Instalar")}</button>{/if}
      {:else if look && !loading}
        <button class="btn filled" onclick={download}><Icon name="download" size={18} />{error ? t("Reintentar") : look.why ? t("Descargar") : t("Descargar y revisar")}</button>
      {/if}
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
    margin-bottom: 4px;
    font-size: 20px;
    overflow-wrap: anywhere;
  }
  .bar {
    height: 6px;
    border-radius: 3px;
    overflow: hidden;
    background: var(--surface-container-highest);
  }
  .bar span {
    display: block;
    height: 100%;
    background: var(--primary);
    transform-origin: left;
    transition: transform 150ms linear;
  }
  .small {
    margin-top: 8px;
    font-size: 13px;
  }
  dl {
    display: grid;
    grid-template-columns: 120px minmax(0, 1fr);
    gap: 7px 14px;
    margin: 0;
    padding: 12px 16px;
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
    margin: 0;
    min-width: 0;
    overflow-wrap: anywhere;
  }
  dd .muted {
    font-size: 12px;
  }
  .alert {
    font-weight: 600;
    color: var(--error);
  }
  code {
    font-family: "JetBrains Mono", ui-monospace, monospace;
    font-size: 11.5px;
  }
  .link {
    justify-self: start;
    padding: 0;
    color: var(--primary-text);
    text-decoration: underline;
    text-underline-offset: 3px;
  }
  .note,
  .check {
    display: flex;
    gap: 10px;
    align-items: start;
    margin: 8px 0;
    padding: 10px 14px;
    border-radius: 14px;
    background: var(--surface-container);
    font-size: 13px;
    line-height: 1.45;
  }
  .note > :global(svg) {
    flex: none;
  }
  .note span {
    flex: 1;
  }
  .bad {
    background: var(--error-container);
    color: var(--on-error-container);
  }
  .check {
    font-weight: 500;
    cursor: pointer;
  }
  .check > span {
    display: grid;
    gap: 2px;
  }
  .check .muted {
    font-size: 12px;
    font-weight: 400;
  }
  .check input {
    width: 18px;
    height: 18px;
    margin: 1px 0 0;
    flex: none;
    accent-color: var(--primary);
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
    flex-wrap: wrap;
    justify-content: end;
    gap: 8px;
    margin-top: 16px;
  }
</style>
