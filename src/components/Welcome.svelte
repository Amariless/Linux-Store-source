<script lang="ts">
  import { tick } from "svelte";
  import { fade } from "svelte/transition";
  import logo from "../assets/logo.svg";
  import { api, type AppEntry } from "../lib/api";
  import { SOURCE_SHORT } from "../lib/format";
  import { i18n, t, tk, tn } from "../lib/i18n.svelte";
  import { store } from "../lib/store.svelte";
  import AppIcon from "./AppIcon.svelte";
  import Icon from "./Icon.svelte";
  import LanguageSelect from "./LanguageSelect.svelte";
  import ThemePicker from "./ThemePicker.svelte";

  const STEPS = [
    { label: tk("Aspecto"), title: tk("Te damos la bienvenida a Linux Store") },
    { label: tk("Fuentes"), title: tk("De dónde salen las apps") },
    { label: tk("Preferencias"), title: tk("A tu gusto") },
    { label: tk("Listo"), title: tk("Ya está todo") },
  ];
  let step = $state(0);
  let heading: HTMLElement | undefined = $state();
  const last = $derived(step === STEPS.length - 1);

  async function go(to: number) {
    step = to;
    await tick();
    // El lector de pantalla lee el paso nuevo; el teclado sigue desde ahí.
    heading?.focus();
  }
  const done = () => store.saveSettings({ welcomed: true });

  const env = $derived(store.env);
  const missing = $derived(env?.flathub === "no-flatpak" || env?.flathub === "no-remote");

  let appimage = $state<string | null>(null);
  api.ownAppImage().then(
    (p) => (appimage = p),
    () => {},
  );

  // La muestra de la izquierda y el final enseñan apps de verdad en cuanto
  // llega el catálogo.
  let apps = $state.raw<AppEntry[]>([]);
  $effect(() => {
    store.catalogTick;
    api.browse(null, [], 0, 24).then(
      (l) => (apps = l.filter((a) => a.icon).slice(0, 8)),
      () => {},
    );
  });
</script>

<section class="welcome" aria-labelledby="wtitle" out:fade={{ duration: 200 }}>
  <aside>
    <ol aria-label={t("Pasos")}>
      {#each STEPS as s, i}
        <li>
          <button class="step" class:on={i === step} class:past={i < step} aria-current={i === step ? "step" : undefined} onclick={() => go(i)}>
            <span class="num">{#if i < step}<Icon name="check" size={14} stroke={2.4} />{:else}{i + 1}{/if}</span>
            <span class="step-name">{t(s.label)}</span>
          </button>
        </li>
      {/each}
    </ol>
    <div class="shop" aria-hidden="true">
      <div class="shop-bar"><img src={logo} width="14" height="14" alt="" /><i></i></div>
      <div class="shop-grid">
        {#each { length: 6 } as _, i}
          <div class="shop-card">
            {#if apps[i]}<AppIcon src={apps[i].icon} name={apps[i].name} size={30} />{:else}<b></b>{/if}
            <u></u>
          </div>
        {/each}
      </div>
    </div>
  </aside>

  <div class="stage">
    <div class="scroll">
      {#key step}
        <div class="body">
          <h1 id="wtitle" tabindex="-1" bind:this={heading}>{t(STEPS[step].title)}</h1>
          {#if step === 0}
            <p class="lead">{t("Busca, instala y actualiza apps desde un solo sitio.")}</p>
            <div class="field">
              <label for="wlang">{t("Idioma")}</label>
              <LanguageSelect id="wlang" />
            </div>
            <div class="field">
              <span id="wtheme">{t("Tema")}</span>
              <ThemePicker labelledby="wtheme" />
            </div>
          {:else if step === 1}
            <p class="lead">{t("Esto es lo que hay en {distro}. Antes de instalar verás quién firma cada app.", { distro: env?.distro.name ?? "Linux" })}</p>
            <ul class="list">
              {#each env?.sources.filter((s) => s.available || s.kind === "flatpak") ?? [] as s (s.kind)}
                {@const off = s.kind === "flatpak" && missing}
                <li class="item">
                  <span class="badge {s.kind}">{SOURCE_SHORT[s.kind]}</span>
                  <span class="text">
                    <span class="label">{s.label}</span>
                    <span class="muted small">
                      {#if off}{t("Miles de apps más. No está activado en este equipo.")}
                      {:else if s.kind === "flatpak" && env?.flathub === "blocked"}{t("No comprueba las firmas en este equipo, así que no se usa. Los detalles están en Ajustes.")}
                      {:else if s.status.error}{s.status.error}
                      {:else if s.status.count}{tn(s.status.count, "{n} paquete", "{n} paquetes", { n: s.status.count.toLocaleString(i18n.locale) })}
                      {:else}{t("Cargando el catálogo…")}{/if}
                    </span>
                  </span>
                  {#if off}<button class="btn small filled" onclick={() => (store.flathubOpen = true)}>{t("Activar")}</button>
                  {:else if !s.status.error && env?.flathub !== "blocked"}<span class="tick"><Icon name="check" size={18} stroke={2.2} /></span>{/if}
                </li>
              {/each}
              <li class="item">
                <span class="badge">GitHub</span>
                <span class="text">
                  <span class="label">{t("Proyectos de GitHub")}</span>
                  <span class="muted small">{t("Para lo que no está en ninguna tienda. Sin revisar: se avisa antes de instalar.")}</span>
                </span>
                <span class="tick"><Icon name="check" size={18} stroke={2.2} /></span>
              </li>
            </ul>
            {#if env?.distro.immutable}<p class="muted small note">{t("El sistema de {distro} es de solo lectura: aquí las apps se instalan con Flatpak, no con el gestor de la distro.", { distro: env.distro.name })}</p>{/if}
          {:else if step === 2}
            <p class="lead">{t("Todo esto se puede cambiar después en Ajustes.")}</p>
            <div class="list">
              <label class="item">
                <Icon name="sparkle" size={20} />
                <span class="text">
                  <span class="label">{t("Valoraciones y reseñas")}</span>
                  <span class="muted small">{t("De ODRS, el mismo servicio que usan GNOME y KDE. Sin cuentas.")}</span>
                </span>
                <input type="checkbox" checked={env?.settings.reviews} onchange={(e) => store.saveSettings({ reviews: e.currentTarget.checked })} />
              </label>
              <label class="item">
                <Icon name="cpu" size={20} />
                <span class="text">
                  <span class="label">{t("Modo ligero")}</span>
                  <span class="muted small">{t("Sin animaciones y con menos memoria, para equipos modestos.")}</span>
                </span>
                <input type="checkbox" checked={env?.light} onchange={(e) => store.saveSettings({ performance: e.currentTarget.checked ? "light" : "full" })} />
              </label>
              {#if appimage}
                <div class="item">
                  <Icon name="download" size={20} />
                  <span class="text">
                    <span class="label">{t("Ten Linux Store en el menú")}</span>
                    <span class="muted small">{t("Se guarda en tu carpeta de programas y se actualiza sola desde ahí.")}</span>
                  </span>
                  <button class="btn small tonal" onclick={() => (store.localFile = appimage)}>{t("Añadir")}</button>
                </div>
              {/if}
            </div>
          {:else}
            <p class="lead">{t("Unas pocas cosas que ayudan a empezar.")}</p>
            <ul class="list">
              <li class="item">
                <Icon name="search" size={20} />
                <span class="text"><span class="label">{t("Busca desde cualquier sitio")}</span><span class="muted small">{t("Pulsa / o Ctrl + F y escribe.")}</span></span>
              </li>
              <li class="item">
                <Icon name="download" size={20} />
                <span class="text"><span class="label">{t("Arrastra lo que descargues")}</span><span class="muted small">{t("Un AppImage o un paquete, a esta ventana: se revisa y se instala.")}</span></span>
              </li>
              <li class="item">
                <Icon name="refresh" size={20} />
                <span class="text"><span class="label">{t("Actualiza todo junto")}</span><span class="muted small">{t("La pestaña Actualizaciones reúne todas las fuentes.")}</span></span>
              </li>
            </ul>
            {#if apps.length > 3}
              <div class="picks">
                {#each apps as a (a.source + a.id)}
                  <button class="pick" title={a.name} aria-label={a.name} onclick={() => (done(), store.openDetail(a))}><AppIcon src={a.icon} name={a.name} size={44} /></button>
                {/each}
              </div>
            {/if}
          {/if}
        </div>
      {/key}
    </div>

    <footer>
      {#if step > 0}<button class="btn text" onclick={() => go(step - 1)}>{t("Atrás")}</button>{/if}
      <span class="grow"></span>
      {#if !last}<button class="btn text" onclick={done}>{t("Omitir")}</button>{/if}
      <button class="btn filled" onclick={() => (last ? done() : go(step + 1))}>{last ? t("Empezar") : t("Siguiente")}</button>
    </footer>
  </div>
</section>

<style>
  .welcome {
    position: absolute;
    inset: 0;
    z-index: 10;
    display: grid;
    grid-template-columns: 264px minmax(0, 1fr);
    background: var(--background);
  }
  aside {
    display: flex;
    flex-direction: column;
    justify-content: space-between;
    gap: 24px;
    padding: 28px 20px 24px;
    background: var(--surface-container-low);
    overflow: hidden;
  }
  ol,
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  .step {
    display: flex;
    align-items: center;
    gap: 12px;
    width: 100%;
    padding: 9px 12px;
    border-radius: 12px;
    color: var(--on-surface-variant);
    font-weight: 500;
    text-align: left;
    transition: background-color var(--t-fast) var(--ease);
  }
  :global(html.pi) .step:not(.on):hover {
    background: color-mix(in srgb, var(--on-surface) 6%, transparent);
  }
  .step.on {
    background: var(--selected);
    color: var(--on-selected);
  }
  .num {
    flex: none;
    display: grid;
    place-items: center;
    width: 24px;
    height: 24px;
    border-radius: 50%;
    box-shadow: inset 0 0 0 1.5px currentColor;
    font-size: 12px;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
  }
  .past .num {
    background: var(--primary);
    color: var(--on-primary);
    box-shadow: none;
  }

  /* La tienda en pequeño: cambia con el tema y se llena con el catálogo. */
  .shop {
    border-radius: 14px;
    overflow: hidden;
    background: var(--background);
    box-shadow:
      inset 0 0 0 1px var(--outline-variant),
      var(--shadow-card);
  }
  .shop-bar {
    display: flex;
    align-items: center;
    gap: 8px;
    height: 26px;
    padding: 0 9px;
    background: var(--surface-container-lowest);
    border-bottom: 1px solid var(--outline-variant);
  }
  .shop-bar i {
    width: 76px;
    height: 10px;
    margin: 0 auto;
    border-radius: 5px;
    background: var(--selected);
  }
  .shop-grid {
    display: grid;
    grid-template-columns: repeat(3, 1fr);
    gap: 8px;
    padding: 10px;
  }
  .shop-card {
    display: grid;
    justify-items: center;
    gap: 7px;
    padding: 9px 4px;
    border-radius: 9px;
    background: var(--surface-container);
  }
  .shop-card b {
    width: 30px;
    height: 30px;
    border-radius: 9px;
    background: color-mix(in srgb, var(--primary) 38%, transparent);
  }
  .shop-card u {
    width: 70%;
    height: 4px;
    border-radius: 2px;
    background: var(--outline);
    opacity: 0.6;
  }

  .stage {
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
  }
  .scroll {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    /* El título no salta de sitio entre un paso y otro. */
    padding: clamp(28px, 11vh, 96px) 40px 32px;
  }
  .body {
    width: 100%;
    max-width: 620px;
    margin: 0 auto;
    animation: in 260ms var(--ease-emph) backwards;
  }
  @keyframes in {
    from {
      opacity: 0;
      transform: translateY(8px);
    }
  }
  h1 {
    font-size: 28px;
    font-weight: 600;
    letter-spacing: -0.01em;
    line-height: 1.2;
    text-wrap: balance;
  }
  h1:focus {
    outline: none;
  }
  .lead {
    margin-top: 8px;
    color: var(--on-surface-variant);
    font-size: 15px;
    line-height: 1.5;
    text-wrap: pretty;
  }
  .field {
    display: grid;
    justify-items: start;
    gap: 8px;
    margin-top: 24px;
  }
  .field > :global(.themes) {
    width: 100%;
  }
  .field > label,
  .field > span {
    font-weight: 600;
  }
  .list {
    margin-top: 20px;
  }
  .item {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto;
    gap: 14px;
    align-items: center;
    min-height: 60px;
    padding: 11px 0;
  }
  .item + .item {
    border-top: 1px solid var(--outline-variant);
  }
  .item > .badge {
    justify-content: center;
    min-width: 68px;
  }
  .text {
    display: grid;
    gap: 2px;
  }
  .label {
    font-weight: 500;
  }
  .small {
    font-size: 13px;
    line-height: 1.45;
  }
  .note {
    margin-top: 12px;
  }
  .tick {
    display: grid;
    color: var(--secondary-text);
  }
  input {
    width: 20px;
    height: 20px;
    accent-color: var(--primary);
  }
  .picks {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    margin: 18px -8px 0;
  }
  .pick {
    padding: 8px;
    border-radius: 14px;
    transition: background-color var(--t-fast) var(--ease);
  }
  :global(html.pi) .pick:hover {
    background: color-mix(in srgb, var(--on-surface) 8%, transparent);
  }
  footer {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 14px 40px;
    border-top: 1px solid var(--outline-variant);
  }
  .grow {
    flex: 1;
  }

  @media (max-width: 860px) {
    .welcome {
      grid-template-columns: minmax(0, 1fr);
      grid-template-rows: auto minmax(0, 1fr);
    }
    aside {
      padding: 10px 24px;
    }
    .shop {
      display: none;
    }
    ol {
      display: flex;
      gap: 4px;
    }
    li {
      min-width: 0;
    }
    .scroll {
      padding: 24px;
    }
    footer {
      padding: 12px 24px;
    }
  }
  @media (max-height: 620px) {
    .shop {
      display: none;
    }
  }
</style>
