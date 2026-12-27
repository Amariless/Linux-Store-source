<script lang="ts">
  import { t } from "../../src/lib/i18n.svelte";
  import Icon from "../../src/components/Icon.svelte";
  import { store } from "../../src/lib/store.svelte";
  import { cf, type Problem } from "./curseforge.svelte";

  /** Un fallo, dicho según de quién es y con lo que se puede hacer. */
  let { p, retry }: { p: Problem; retry?: () => void } = $props();
  let healing = $state(false);
  const ours = $derived(p.kind === "format");
  const title = $derived(
    p.kind === "net" ? t("Sin conexión con CurseForge") : p.kind === "server" ? t("CurseForge no funciona ahora") : ours ? t("CurseForge ha cambiado") : p.kind === "key" ? t("La clave de CurseForge no vale") : p.kind === "gone" ? t("Ya no está") : t("No se ha podido hacer"),
  );
  // Si ha cambiado algo, primero se busca un arreglo publicado.
  let tried = false;
  $effect(() => {
    if (!ours || tried) return;
    tried = healing = true;
    cf.heal().then((ok) => {
      healing = false;
      if (!ok) return;
      store.showToast(t("La conexión con CurseForge se ha actualizado sola."));
      retry?.();
    });
  });
</script>

<div class="notice" class:bad={ours || p.kind === "key"} role="alert">
  <Icon name={p.kind === "key" ? "key" : p.kind === "net" ? "globe" : "warn"} size={20} />
  <div>
    <h2>{title}</h2>
    <p>{p.text} {#if ours}{t("El resto de la tienda no se ve afectado, y lo que ya descargaste sigue en su sitio.")}{/if}</p>
    {#if p.detail}<details><summary>{t("Detalles")}</summary><pre class="selectable">{p.detail}</pre></details>{/if}
    {#if healing}<p role="status">{t("Buscando un arreglo…")}</p>{/if}
    <div class="acts">
      {#if p.kind === "key" || p.kind === "off"}<button class="btn small tonal" onclick={() => store.openSettings("stores")}>{t("Abrir Ajustes")}</button>{/if}
      {#if retry}<button class="btn small tonal" disabled={healing} onclick={retry}>{t("Reintentar")}</button>{/if}
      {#if ours}<button class="btn small text" onclick={() => store.openLink("https://github.com/Amariless/Linux-Store/releases")}>{t("Buscar una versión nueva de Linux Store")}</button>{/if}
      <button class="btn small text" onclick={() => store.openLink(cf.status?.site ?? "https://www.curseforge.com")}>{t("Abrir CurseForge en el navegador")}</button>
      {#if p.kind !== "key" && p.kind !== "off"}<button class="btn small text" onclick={() => store.openJournal()}><Icon name="folder" size={16} />{t("Abrir el registro")}</button>{/if}
    </div>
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
  .notice.bad {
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
  .bad .btn.text {
    color: inherit;
  }
</style>
