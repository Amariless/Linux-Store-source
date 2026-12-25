<script lang="ts">
  import { t } from "../../src/lib/i18n.svelte";
  import { on } from "../../src/lib/api";
  import { bytes } from "../../src/lib/format";
  import { store } from "../../src/lib/store.svelte";
  import Icon from "../../src/components/Icon.svelte";
  import Modal from "../../src/components/Modal.svelte";
  import Notice from "./Notice.svelte";
  import { itch, itchApi, problem, type Offer, type Page, type Problem } from "./itch.svelte";

  /** Todo lo que hace falta para instalar, por pasos: butler, la cuenta y el
   *  archivo. Los que ya están hechos no salen. */
  let { page }: { page: Page | null } = $props();
  const s = $derived(itch.status);
  const step = $derived(!s ? "wait" : !s.butler ? "butler" : !s.user ? "login" : page ? "offer" : "done");

  let error = $state.raw<Problem | null>(null);
  let busy = $state(false);
  let got = $state<{ done: number; total: number | null } | null>(null);
  let key = $state("");
  let waiting = $state(false);
  let offer = $state.raw<Offer | null>(null);
  let pick = $state(0);
  const up = $derived(offer?.uploads.find((u) => u.id === pick));
  const tight = $derived(!!up && offer?.free_space != null && offer.free_space < up.size * 2.5);

  $effect(() => {
    const un = on<{ done: number; total: number | null }>("itch-setup", (p) => (got = p));
    return () => {
      un.then((f) => f());
      itchApi.loginCancel();
    };
  });
  function close() {
    itch.setup = null;
  }
  async function run(f: () => Promise<void>) {
    busy = true;
    error = null;
    try {
      await f();
    } catch (e) {
      const p = problem(e);
      error = p.kind === "cancelled" && !p.text ? null : p;
    }
    busy = waiting = false;
  }
  if (!itch.status) run(() => itch.loadStatus());

  const setup = () =>
    run(async () => {
      got = null;
      await itchApi.setup(null);
      await itch.loadStatus();
    });
  const withKey = () =>
    run(async () => {
      const k = key;
      key = "";
      await itchApi.loginKey(k);
      await itch.loadStatus();
    });
  const withBrowser = () =>
    run(async () => {
      waiting = true;
      await itchApi.loginBrowser();
      await itch.loadStatus();
    });
  const ask = () =>
    run(async () => {
      if (!page) return;
      offer = null;
      const o = await itchApi.offer(page.id);
      offer = o;
      pick = o.uploads[0]?.id ?? 0;
    });
  let asked = false;
  $effect(() => {
    if (step === "offer" && !asked) {
      asked = true;
      ask();
    }
    if (step === "done") {
      close();
      if (itch.status?.user) store.showToast(t("Has entrado en itch.io como {name}.", { name: itch.status.user.name }));
    }
  });
  const openWeb = () =>
    run(async () => {
      if (!page) return;
      await itchApi.web(page.url);
      close();
    });
  const install = () =>
    run(async () => {
      if (!page || !up) return;
      await itchApi.install(page.id, up.id, page.title, page.cover);
      close();
    });
</script>

<Modal onclose={close} width={560}>
  <h2>{!page ? t("Entrar en itch.io") : offer?.buy ? page.title : t("Instalar {name}", { name: page.title })}</h2>

  {#if step === "wait"}
    <div class="skeleton" style="height:120px"></div>
  {:else if step === "butler"}
    <p class="muted">{t("Para instalar desde itch.io se usa butler, su instalador oficial. Hay que descargarlo una vez.")}</p>
    <dl>
      <dt>{t("Origen")}</dt><dd>broth.itch.zone ({t("servidor de itch.io")})</dd>
      <dt>{t("Versión")}</dt><dd>{s?.tested}</dd>
      <dt>{t("Firma")}</dt><dd>{t("No lleva. Se comprueba que es exactamente el archivo que se probó con esta versión de Linux Store (SHA-256).")}</dd>
      <dt>{t("Descarga")}</dt><dd>{t("unos 10 MB")}</dd>
      <dt>{t("Dónde")}</dt><dd>~/.local/share/linux-store/itch</dd>
    </dl>
    {#if busy}
      <div class="bar"><div style="transform:scaleX({got?.total ? got.done / got.total : 0.05})"></div></div>
      <p class="muted small" role="status">{got ? bytes(got.done) : t("Descargando…")}</p>
    {/if}
  {:else if step === "login"}
    <p class="muted">{t("itch.io pide una cuenta para instalar, también los juegos gratis. Es gratuita. Linux Store no ve tu contraseña.")}</p>
    {#if s?.browser}
      <button class="btn filled wide" disabled={busy} onclick={withBrowser}><Icon name="external" />{waiting ? t("Esperando a que aceptes en el navegador…") : t("Entrar con el navegador")}</button>
      {#if waiting}<button class="btn text" onclick={() => itchApi.loginCancel()}>{t("Cancelar")}</button>{/if}
    {/if}
    <form onsubmit={(e) => (e.preventDefault(), key.trim() && withKey())}>
      <h3>{s?.browser ? t("O con una clave de API") : t("Entrar con una clave de API")}</h3>
      <ol>
        <li>{t("Abre la página de claves de tu cuenta y pulsa «Generate new API key».")} <button type="button" class="link" onclick={() => s && store.openLink(s.keys_page)}>{t("Abrir la página")}</button></li>
        <li>{t("Copia la clave y pégala aquí. Puedes anularla en esa misma página cuando quieras.")}</li>
      </ol>
      <div class="keyrow">
        <input type="password" bind:value={key} autocomplete="off" spellcheck="false" placeholder={t("Clave de API")} aria-label={t("Clave de API")} />
        <button class="btn tonal" disabled={busy || !key.trim()}>{busy && !waiting ? t("Entrando…") : t("Entrar")}</button>
      </div>
    </form>
    <p class="muted small">{t("La sesión se guarda solo en este equipo, en una carpeta que solo puede leer tu usuario.")} <button class="link" onclick={() => s && store.openLink(s.register_page)}>{t("Crear una cuenta")}</button></p>
    {#if page}<p class="muted small">{t("¿Prefieres no crear una cuenta? Descárgalo desde la versión web e instálalo ahí mismo. No se actualizará solo.")} <button class="link" onclick={openWeb}>{t("Abrir la versión web")}</button></p>{/if}
  {:else if step === "offer"}
    {#if !offer && !error}
      <div class="skeleton" style="height:140px"></div>
    {:else if offer}
      {#if offer.buy}
        <p class="note"><Icon name="info" size={18} /><span>{t("Este juego cuesta {price} y no está en la cuenta de {name}. Se compra en itch.io, en tu navegador; después vuelve aquí.", { price: page?.price ?? "", name: s?.user?.name ?? "itch.io" })}{offer.uploads.length ? ` ${t("Mientras tanto puedes probar la demo.")}` : ""}</span></p>
      {/if}
      {#if !offer.uploads.length}
        {#if !offer.buy}<p class="note"><Icon name="info" size={18} />{t("Este juego no tiene ningún archivo que se pueda instalar en este equipo.")}</p>{/if}
      {:else}
        {#if offer.uploads.length > 1}
          <div class="files" role="radiogroup" aria-label={t("Archivo")}>
            {#each offer.uploads as u (u.id)}
              <label class="file"><input type="radio" name="up" value={u.id} bind:group={pick} /><span>{u.name}{#if u.demo}{" "}<span class="badge">{t("Demo")}</span>{/if}</span><span class="muted">{[u.arch, u.date, u.size ? bytes(u.size) : ""].filter(Boolean).join(" · ")}</span></label>
            {/each}
          </div>
        {/if}
        <dl>
          <dt>{t("Origen")}</dt><dd>itch.io · {page?.author}</dd>
          <dt>{t("Archivo")}</dt><dd>{up?.file}</dd>
          <dt>{t("Versión")}</dt><dd>{up?.version || "—"}</dd>
          <dt>{t("Descarga")}</dt><dd>{up?.size ? bytes(up.size) : t("No se sabe")}</dd>
          <dt>{t("Firma")}</dt><dd>{t("Sin firma")}</dd>
        </dl>
        <p class="note warn"><Icon name="warn" size={18} /><span>{s?.isolate ? t("Nadie ha comprobado este archivo. Se abrirá aislado, sin ver tus archivos, pero con internet. Lo puedes cambiar en sus opciones.") : t("Nadie ha comprobado este archivo y este equipo no permite aislarlo: podrá ver y cambiar tus archivos.")}</span></p>
        {#if tight}<p class="note warn"><Icon name="warn" size={18} />{t("Queda poco espacio: {size} libres.", { size: bytes(offer.free_space) })}</p>{/if}
      {/if}
    {/if}
  {/if}

  {#if error}<Notice p={error} page={page?.url} retry={step === "offer" && !offer ? ask : step === "wait" ? () => run(() => itch.loadStatus()) : undefined} />{/if}

  <div class="buttons">
    <button class="btn text" onclick={close}>{t("Cancelar")}</button>
    {#if step === "butler"}<button class="btn filled" disabled={busy} onclick={setup}><Icon name="download" />{t("Descargar y seguir")}</button>
    {:else if step === "offer"}
      {#if offer?.buy}<button class="btn {up ? 'tonal' : 'filled'}" onclick={() => page && (store.openLink(page.buy), close())}><Icon name="cart" />{t("Comprar por {price}", { price: page?.price ?? "" })}</button>{/if}
      {#if !offer?.buy || up}<button class="btn filled" disabled={busy || !up} onclick={install}><Icon name="download" />{offer?.buy ? t("Instalar la demo") : t("Instalar")}</button>{/if}
    {/if}
  </div>
</Modal>

<style>
  h2 {
    margin-bottom: 8px;
    font-size: 20px;
    font-weight: 600;
    overflow-wrap: anywhere;
  }
  h3 {
    margin: 18px 0 6px;
    font-size: 14px;
    font-weight: 600;
  }
  dl {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr);
    gap: 8px 16px;
    margin: 16px 0;
    font-size: 13px;
    line-height: 1.4;
  }
  dt {
    color: var(--on-surface-variant);
  }
  dd {
    margin: 0;
    overflow-wrap: anywhere;
  }
  .bar {
    height: 6px;
    border-radius: 3px;
    background: var(--surface-container-highest);
    overflow: hidden;
  }
  .bar div {
    height: 100%;
    background: var(--primary);
    transform-origin: left;
    transition: transform 200ms var(--ease);
  }
  .small {
    margin-top: 8px;
    font-size: 12px;
  }
  .wide {
    width: 100%;
    margin-top: 16px;
  }
  ol {
    display: grid;
    gap: 6px;
    margin: 0 0 12px;
    padding-left: 20px;
    font-size: 13px;
    line-height: 1.45;
  }
  .keyrow {
    display: flex;
    gap: 8px;
  }
  .keyrow input {
    flex: 1;
    min-width: 0;
    height: 40px;
    padding: 0 14px;
    border: 1px solid var(--outline);
    border-radius: 12px;
    background: var(--surface-container);
  }
  .link {
    display: inline;
    padding: 0;
    color: var(--primary-text);
    text-decoration: underline;
  }
  .files {
    display: grid;
    gap: 4px;
    max-height: 220px;
    margin-top: 12px;
    overflow-y: auto;
  }
  .file {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto;
    gap: 10px;
    align-items: center;
    padding: 8px 10px;
    border-radius: 10px;
    background: var(--surface-container);
    font-size: 13px;
    overflow-wrap: anywhere;
    cursor: pointer;
  }
  .file input {
    accent-color: var(--primary);
  }
  .note {
    display: flex;
    gap: 10px;
    align-items: start;
    margin-top: 10px;
    padding: 10px 12px;
    border-radius: var(--radius-s);
    background: var(--surface-container);
    font-size: 13px;
    line-height: 1.45;
  }
  .note.warn {
    background: color-mix(in srgb, var(--tertiary) 18%, transparent);
  }
  .note :global(svg) {
    flex: none;
    margin-top: 1px;
  }
  .buttons {
    display: flex;
    justify-content: end;
    gap: 8px;
    margin-top: 20px;
  }
</style>
