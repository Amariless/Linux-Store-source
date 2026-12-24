<script lang="ts">
  import { t } from "../lib/i18n.svelte";
  import { slide } from "svelte/transition";
  import { api, type AppEntry, type InstallPlan, type Scope } from "../lib/api";
  import { bytes } from "../lib/format";
  import { store } from "../lib/store.svelte";
  import AppIcon from "./AppIcon.svelte";
  import Icon from "./Icon.svelte";
  import Modal from "./Modal.svelte";

  let { app }: { app: AppEntry } = $props();
  const isFlatpak = $derived(app.source === "flatpak");
  let scope = $state<Scope>(store.env?.settings.flatpak_scope ?? "system");
  let remember = $state(false);
  let plan = $state<InstallPlan | null>(null);
  let error = $state<string | null>(null);
  let showPkgs = $state(false);
  let showCmd = $state(false);
  let starting = $state(false);
  /** Se está pidiendo un plan nuevo; el anterior sigue a la vista, atenuado,
   *  para que el diálogo no cambie de tamaño al cambiar de ámbito. */
  let loading = $state(true);

  $effect(() => {
    const s = isFlatpak ? scope : null;
    let stale = false;
    loading = true;
    api
      .plan(app.source, app.id, s)
      .then((p) => {
        if (stale) return;
        plan = p;
        error = null;
      })
      .catch((e) => {
        if (!stale) error = String(e);
      })
      .finally(() => {
        if (!stale) loading = false;
      });
    return () => (stale = true);
  });

  const close = () => (store.installTarget = null);

  async function confirm() {
    starting = true;
    try {
      if (isFlatpak && remember && store.env) {
        store.env.settings.flatpak_scope = scope;
        await api.setSettings($state.snapshot(store.env.settings));
      }
      await api.install(app.source, app.id, isFlatpak ? scope : null);
      close();
    } catch (e) {
      error = String(e);
    } finally {
      starting = false;
    }
  }
</script>

<Modal onclose={close} width={600}>
  <div class="top">
    <AppIcon src={app.icon} name={app.name} size={52} />
    <div>
      <h2>{t("Instalar {name}", { name: app.name })}</h2>
      <p class="muted">{t("Revisa el origen y la firma antes de continuar.")}</p>
    </div>
  </div>

  {#if isFlatpak}
    <div class="scope">
      <span class="label">{t("Instalar para")}</span>
      <div class="seg">
        <button class:on={scope === "system"} aria-pressed={scope === "system"} onclick={() => (scope = "system")}><Icon name="monitor" size={16} />{t("Todo el sistema")}</button>
        <button class:on={scope === "user"} aria-pressed={scope === "user"} onclick={() => (scope = "user")}><Icon name="user" size={16} />{t("Solo mi usuario")}</button>
      </div>
      <!-- Siempre ocupa su sitio (oculta si no hace falta): así la fila no
           cambia de alto al cambiar de ámbito. -->
      <label class="remember" class:off={scope === store.env?.settings.flatpak_scope}>
        <input type="checkbox" bind:checked={remember} disabled={scope === store.env?.settings.flatpak_scope} />{t("Usar como predeterminado")}
      </label>
    </div>
  {/if}

  {#if error}
    <div class="error selectable" transition:slide><Icon name="shield" size={20} /><pre>{error}</pre></div>
    {#if isFlatpak && store.env?.flathub === "no-remote"}
      <button class="btn tonal" style="margin-top:12px" onclick={() => ((store.flathubOpen = true), close())}><Icon name="globe" size={18} />{t("Activar Flathub")}</button>
    {/if}
  {:else if !plan}
    <div class="facts">
      {#each Array(4) as _}<div class="skeleton" style="height:42px;border-radius:12px"></div>{/each}
    </div>
  {:else}
    <div class="facts" class:stale={loading}>
      <div class="fact"><Icon name="globe" size={18} /><div><span class="k">{t("Origen")}</span><span class="v selectable">{plan.origin}</span>{#if plan.origin_url}<span class="mono muted selectable">{plan.origin_url}</span>{/if}</div></div>
      <div class="fact"><Icon name="box" size={18} /><div><span class="k">{t("Versión")}</span><span class="v selectable">{plan.version || "—"}</span></div></div>
      <div class="fact wide">
        <Icon name="key" size={18} />
        <div>
          <span class="k">{t("Firma")}</span><span class="v selectable">{plan.signing.method}</span>
          {#each plan.signing.keys as k}<span class="mono key selectable">{k}</span>{/each}
          {#if plan.signing.detail}<span class="muted small selectable">{plan.signing.detail}</span>{/if}
        </div>
      </div>
      <div class="fact"><Icon name="download" size={18} /><div><span class="k">{t("Descarga")}</span><span class="v selectable">{bytes(plan.download_size)}</span></div></div>
      <div class="fact"><Icon name="cpu" size={18} /><div><span class="k">{t("En disco")}</span><span class="v selectable">{bytes(plan.installed_size)}</span></div></div>
    </div>

    {#if plan.warnings.length}
      <div class="warns">
        {#each plan.warnings as w}<p><Icon name="warn" size={16} />{w}</p>{/each}
      </div>
    {/if}

    {#if plan.permissions.length}
      <details class="block">
        <summary>{t("Permisos que pide la app ({n})", { n: plan.permissions.length })}</summary>
        <ul>{#each plan.permissions as p}<li>{p}</li>{/each}</ul>
      </details>
    {/if}

    {#if plan.packages.length > 1}
      <button class="toggle" onclick={() => (showPkgs = !showPkgs)}>
        <span class:rot={showPkgs}><Icon name="chevron" size={14} /></span>{t("{n} paquetes en total (con dependencias)", { n: plan.packages.length })}
      </button>
      {#if showPkgs}
        <div class="pkgs selectable" transition:slide={{ duration: 220 }}>
          {#each plan.packages as p}
            <div><span>{p.name}</span><span class="muted mono">{p.version}</span><span class="muted">{bytes(p.size)}</span></div>
          {/each}
        </div>
      {/if}
    {/if}

    <button class="toggle" onclick={() => (showCmd = !showCmd)}>
      <span class:rot={showCmd}><Icon name="chevron" size={14} /></span>{t("Comando que se ejecutará")}
    </button>
    {#if showCmd}
      <pre class="cmd selectable" transition:slide={{ duration: 220 }}>{plan.commands.map((c) => c.join(" ")).join("\n")}</pre>
    {/if}

    {#if plan.needs_root}
      <p class="muted small polkit"><Icon name="shield" size={14} />{t("Se pedirá autorización de administrador con polkit. Linux Store nunca ve ni guarda tu contraseña.")}</p>
    {/if}
  {/if}

  <div class="buttons">
    <button class="btn text" onclick={close}>{t("Cancelar")}</button>
    <button class="btn filled" disabled={!plan || !!error || starting || loading} onclick={confirm}><Icon name="download" />{t("Instalar")}</button>
  </div>
</Modal>

<style>
  .top {
    display: flex;
    gap: 14px;
    align-items: center;
    margin-bottom: 18px;
  }
  h2 {
    font-size: 20px;
    font-weight: 600;
  }
  .scope {
    display: flex;
    align-items: center;
    gap: 12px;
    flex-wrap: wrap;
    margin-bottom: 16px;
  }
  .label {
    font-size: 13px;
    color: var(--on-surface-variant);
  }
  .seg {
    display: flex;
    border: 1px solid var(--outline);
    border-radius: 999px;
    overflow: hidden;
  }
  .seg button {
    display: flex;
    align-items: center;
    gap: 6px;
    height: 34px;
    padding: 0 14px;
    font-size: 13px;
    transition: background-color var(--t-fast) var(--ease);
  }
  .seg button + button {
    border-left: 1px solid var(--outline);
  }
  .seg button.on {
    background: var(--selected);
    color: var(--on-selected);
  }
  .remember {
    display: flex;
    gap: 6px;
    align-items: center;
    font-size: 13px;
  }
  .remember {
    transition:
      opacity var(--t-med) var(--ease),
      visibility var(--t-med);
  }
  .remember.off {
    opacity: 0;
    visibility: hidden;
  }
  .remember input {
    accent-color: var(--primary);
  }
  .facts {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 8px;
  }
  .facts {
    transition: opacity var(--t-med) var(--ease);
  }
  .facts.stale {
    opacity: 0.5;
  }
  .fact {
    display: flex;
    gap: 10px;
    padding: 10px 12px;
    border-radius: 14px;
    background: var(--surface-container);
    color: var(--on-surface-variant);
    animation: in 300ms var(--ease-emph) both;
  }
  @keyframes in {
    from {
      opacity: 0;
      transform: translateY(6px);
    }
  }
  .fact > div {
    display: grid;
    align-content: start;
    gap: 2px;
    min-width: 0;
  }
  .fact.wide {
    grid-column: 1 / -1;
  }
  .k {
    font-size: 11px;
    text-transform: uppercase;
    letter-spacing: 0.06em;
  }
  .v {
    color: var(--on-surface);
    font-weight: 500;
  }
  .mono {
    font-family: "JetBrains Mono", ui-monospace, monospace;
    font-size: 12px;
    overflow-wrap: anywhere;
  }
  .key {
    color: var(--primary-text);
  }
  .small {
    font-size: 12px;
  }
  .warns {
    margin-top: 12px;
    display: grid;
    gap: 6px;
  }
  .warns p {
    display: flex;
    gap: 8px;
    align-items: start;
    font-size: 13px;
    color: var(--tertiary-text);
  }
  .error {
    display: flex;
    gap: 10px;
    padding: 14px;
    border-radius: 14px;
    background: var(--error-container);
    color: var(--on-error-container);
  }
  .error pre {
    margin: 0;
    white-space: pre-wrap;
    font: inherit;
  }
  .block {
    margin-top: 12px;
    font-size: 13px;
  }
  .block summary {
    cursor: pointer;
    color: var(--on-surface-variant);
  }
  .block ul {
    margin: 8px 0 0;
    padding-left: 20px;
    columns: 2;
  }
  .toggle {
    display: flex;
    align-items: center;
    gap: 6px;
    margin-top: 12px;
    font-size: 13px;
    color: var(--on-surface-variant);
  }
  .toggle span {
    display: inline-flex;
    transition: transform var(--t-med) var(--ease);
  }
  .toggle .rot {
    transform: rotate(90deg);
  }
  .pkgs {
    margin-top: 8px;
    max-height: 180px;
    overflow-y: auto;
    font-size: 12px;
    display: grid;
    gap: 2px;
  }
  .pkgs div {
    display: grid;
    grid-template-columns: 1fr auto 70px;
    gap: 10px;
  }
  .pkgs div span:last-child {
    text-align: right;
  }
  .cmd {
    margin: 8px 0 0;
    padding: 10px 12px;
    border-radius: 12px;
    background: var(--surface-container-lowest);
    font-family: "JetBrains Mono", ui-monospace, monospace;
    font-size: 12px;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  .polkit {
    display: flex;
    gap: 6px;
    align-items: center;
    margin-top: 14px;
  }
  .buttons {
    display: flex;
    justify-content: end;
    gap: 8px;
    margin-top: 20px;
  }
</style>
