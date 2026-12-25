<script lang="ts">
  import { t } from "../../src/lib/i18n.svelte";
  import Icon from "../../src/components/Icon.svelte";
  import { store } from "../../src/lib/store.svelte";
  import { itch, itchApi, problem, type Problem } from "./itch.svelte";

  /** Un fallo, dicho según de quién es y con lo que se puede hacer. `soft`:
   *  hay algo que enseñar aunque sea de antes. */
  let { p, retry, soft = false, page = null }: { p: Problem; retry?: () => void; soft?: boolean; page?: string | null } = $props();
  let busy = $state<string | null>(null);
  let said = $state("");
  let resetting = $state(false);

  async function act(what: string, f: () => Promise<void>) {
    busy = what;
    said = "";
    try {
      await f();
    } catch (e) {
      said = problem(e).text;
    }
    busy = null;
  }
  const newer = () =>
    act("newer", async () => {
      const v = await itchApi.newer();
      if (!v) {
        said = t("No hay un butler más nuevo que sirva con esta versión de Linux Store.");
        return;
      }
      await itchApi.setup(v);
      await itch.loadStatus();
      store.showToast(t("butler {version} instalado.", { version: v }));
      retry?.();
    });
  const reset = () =>
    act("reset", async () => {
      await itchApi.reset();
      resetting = false;
      await itch.loadStatus();
      retry?.();
    });
  const title = $derived(
    p.kind === "net" ? t("Sin conexión con itch.io") : p.kind === "server" ? t("itch.io no funciona ahora") : p.kind === "format" ? t("itch.io ha cambiado") : p.kind === "butler" ? t("El instalador de itch.io falla") : p.kind === "login" ? t("Hace falta tu cuenta de itch.io") : t("No se ha podido hacer"),
  );
  const ours = $derived(p.kind === "format" || p.kind === "butler");
  /** Con esto, la página de itch.io seguramente sí funciona. */
  const web = $derived(ours || p.kind === "server" || p.kind === "login");

  // Si ha cambiado algo, primero se intenta arreglar solo.
  let tried = false;
  $effect(() => {
    if (!ours || tried) return;
    tried = true;
    busy = "heal";
    itch.heal(p.kind === "butler").then((ok) => {
      busy = null;
      if (!ok) return;
      store.showToast(t("La conexión con itch.io se ha actualizado sola."));
      retry?.();
    });
  });
  const openWeb = () => act("web", () => itchApi.web(page));
</script>

<div class="notice" class:soft class:bad={ours} role="alert">
  <Icon name={p.kind === "login" ? "user" : p.kind === "net" ? "globe" : "warn"} size={20} />
  <div>
    <h2>{title}</h2>
    <p>
      {p.text}
      {#if soft}{t("Lo que ves es de la última vez que funcionó.")}{/if}
      {#if ours}{t("El resto de la tienda no se ve afectado, y los juegos que ya tienes se siguen abriendo.")}{/if}
    </p>
    {#if p.detail}<details><summary>{t("Detalles")}</summary><pre class="selectable">{p.detail}</pre></details>{/if}
    {#if busy === "heal"}<p role="status">{t("Buscando un arreglo…")}</p>{/if}
    {#if said}<p role="status">{said}</p>{/if}
    {#if web && !resetting}<p>{t("Mientras tanto puedes usar la versión web: es la página de itch.io, dentro de Linux Store. Lo que descargues ahí también se puede instalar, sin cuenta si es gratis.")}</p>{/if}
    {#if resetting}
      <p>{t("Se borra la sesión y tendrás que volver a entrar. Los juegos instalados y sus partidas se quedan.")}</p>
      <div class="acts">
        <button class="btn small text" onclick={() => (resetting = false)}>{t("Cancelar")}</button>
        <button class="btn small tonal" disabled={!!busy} onclick={reset}>{t("Empezar de cero")}</button>
      </div>
    {:else}
      <div class="acts">
        {#if p.kind === "login"}<button class="btn small tonal" onclick={() => (itch.setup = { page: null })}>{t("Entrar en itch.io")}</button>{/if}
        {#if web}<button class="btn small tonal" disabled={busy === "web"} onclick={openWeb}><Icon name="globe" size={16} />{t("Abrir la versión web")}</button>{/if}
        {#if retry && p.kind !== "login"}<button class="btn small {web ? "text" : "tonal"}" disabled={!!busy} onclick={retry}>{t("Reintentar")}</button>{/if}
        {#if p.kind === "butler"}
          <button class="btn small text" disabled={!!busy} onclick={newer}>{busy === "newer" ? t("Buscando…") : t("Probar un butler más nuevo")}</button>
          <button class="btn small text" disabled={!!busy} onclick={() => (resetting = true)}>{t("Empezar de cero")}</button>
        {/if}
        {#if ours}<button class="btn small text" onclick={() => store.openLink("https://github.com/Amariless/Linux-Store/releases")}>{t("Buscar una versión nueva de Linux Store")}</button>{/if}
        {#if p.kind !== "login"}<button class="btn small text" onclick={() => store.openJournal()}><Icon name="folder" size={16} />{t("Abrir el registro")}</button>{/if}
      </div>
    {/if}
  </div>
</div>

<style>
  .notice {
    display: flex;
    gap: 14px;
    align-items: start;
    margin: 16px 0;
    padding: 14px 18px;
    border-radius: var(--radius-m);
    background: color-mix(in srgb, var(--tertiary) 16%, var(--surface-container-low));
    font-size: 13px;
    line-height: 1.45;
  }
  .notice.bad:not(.soft) {
    background: var(--error-container);
    color: var(--on-error-container);
  }
  .notice > :global(svg) {
    flex: none;
    margin-top: 1px;
  }
  .notice > div {
    display: grid;
    gap: 6px;
    min-width: 0;
  }
  h2 {
    font-size: 15px;
    font-weight: 600;
  }
  p {
    max-width: 80ch;
  }
  summary {
    width: fit-content;
    cursor: pointer;
  }
  pre {
    margin: 6px 0 0;
    max-height: 160px;
    overflow: auto;
    font-size: 11.5px;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  .acts {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    margin-top: 4px;
  }
  .bad:not(.soft) .btn.text {
    color: inherit;
  }
</style>
