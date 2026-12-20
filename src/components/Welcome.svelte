<script lang="ts">
  import { setLocale, t } from "../lib/i18n.svelte";
  import { api, type Settings } from "../lib/api";
  import { store } from "../lib/store.svelte";
  import Icon from "./Icon.svelte";
  import Modal from "./Modal.svelte";

  // Solo sale lo que tiene algo que decidir en este equipo.
  const native = $derived(store.env?.sources.filter((s) => s.available && s.kind !== "flatpak").map((s) => s.label) ?? []);
  const flathub = $derived(store.env?.flathub);
  let appimage = $state<string | null>(null);
  api.ownAppImage().then(
    (p) => (appimage = p),
    () => {},
  );

  async function save(change: Partial<Settings>) {
    if (!store.env) return;
    const before = $state.snapshot(store.env.settings);
    store.env.settings = { ...before, ...change };
    try {
      const r = await api.setSettings($state.snapshot(store.env.settings));
      store.env.language = r.language;
      store.env.light = r.light;
      document.documentElement.classList.toggle("lite", r.light);
      if (change.language !== undefined) await setLocale(r.language);
    } catch (e) {
      // La bienvenida se cierra aunque no se pueda guardar: saldría otra vez.
      if (!change.welcomed) store.env.settings = before;
      store.showToast(String(e), "error");
    }
  }
  const done = () => save({ welcomed: true });
</script>

<Modal onclose={done} width={580}>
  <h2>{t("Te damos la bienvenida a Linux Store")}</h2>
  <p class="muted">{t("Busca, instala y actualiza apps desde un solo sitio. Antes de instalar verás de dónde sale cada una, quién la firma y cuánto ocupa.")}</p>

  <div class="rows">
    <div class="row">
      <Icon name="shield" size={20} />
      <div class="text">
        <span class="label">{t("De dónde salen las apps")}</span>
        <span class="muted small">
          {#if flathub === "ready"}{t("{sources} y Flathub. Ya está todo listo.", { sources: native.join(", ") })}
          {:else if flathub === "blocked"}{t("{sources}. El Flathub de este equipo no comprueba las firmas y no se usa: los detalles están en Ajustes.", { sources: native.join(", ") })}
          {:else}{t("{sources}. Flathub añade miles de apps más y no está activado en este equipo.", { sources: native.join(", ") })}{/if}
        </span>
      </div>
      {#if flathub === "no-flatpak" || flathub === "no-remote"}<button class="btn small tonal" onclick={() => (store.flathubOpen = true)}>{t("Activar Flathub")}</button>{/if}
    </div>

    {#if appimage}
      <div class="row">
        <Icon name="download" size={20} />
        <div class="text">
          <span class="label">{t("Ten Linux Store en el menú")}</span>
          <span class="muted small">{t("Se guarda en tu carpeta de programas y se actualiza sola desde ahí.")}</span>
        </div>
        <button class="btn small tonal" onclick={() => (store.localFile = appimage)}>{t("Añadir al menú")}</button>
      </div>
    {/if}

    {#if store.env?.light}
      <div class="row">
        <Icon name="cpu" size={20} />
        <div class="text">
          <span class="label">{t("Modo ligero activado")}</span>
          <span class="muted small">{t("Este equipo tiene poca memoria o pocos núcleos: se quitan las animaciones y se cargan menos cosas. Se cambia en Ajustes.")}</span>
        </div>
      </div>
    {/if}

    <div class="row">
      <Icon name="globe" size={20} />
      <label class="text" for="wlang">
        <span class="label">{t("Idioma")}</span>
      </label>
      <select id="wlang" value={store.env?.settings.language ?? "auto"} onchange={(e) => save({ language: e.currentTarget.value === "auto" ? null : e.currentTarget.value })}>
        <option value="auto">{t("El del sistema")}</option>
        {#each store.env?.languages ?? [] as l (l.code)}<option value={l.code}>{l.name}</option>{/each}
      </select>
    </div>

    <label class="row">
      <Icon name="sparkle" size={20} />
      <span class="text">
        <span class="label">{t("Valoraciones y reseñas")}</span>
        <span class="muted small">{t("Se leen de ODRS, el servicio que usan GNOME Software y KDE Discover, sin enviar ningún dato que te identifique.")}</span>
      </span>
      <input type="checkbox" checked={store.env?.settings.reviews} onchange={(e) => save({ reviews: e.currentTarget.checked })} />
    </label>
  </div>

  <div class="buttons">
    <button class="btn filled" onclick={done}>{t("Empezar")}</button>
  </div>
</Modal>

<style>
  h2 {
    font-size: 22px;
    margin-bottom: 6px;
  }
  .rows {
    margin-top: 12px;
  }
  .row {
    display: grid;
    grid-template-columns: 20px minmax(0, 1fr) auto;
    gap: 14px;
    align-items: center;
    padding: 14px 0;
  }
  .row + .row {
    border-top: 1px solid var(--outline-variant);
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
  select {
    height: 36px;
    padding: 0 12px;
    border-radius: 12px;
    border: 1px solid var(--outline-variant);
    background: var(--surface-container);
    color: var(--on-surface);
    font: inherit;
  }
  input {
    width: 20px;
    height: 20px;
    accent-color: var(--primary);
  }
  .buttons {
    display: flex;
    justify-content: end;
    margin-top: 12px;
  }
</style>
