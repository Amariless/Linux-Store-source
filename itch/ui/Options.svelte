<script lang="ts">
  import { t } from "../../src/lib/i18n.svelte";
  import { store } from "../../src/lib/store.svelte";
  import Icon from "../../src/components/Icon.svelte";
  import Modal from "../../src/components/Modal.svelte";
  import { itch, itchApi, problem, type Game } from "./itch.svelte";

  let { game }: { game: Game } = $props();
  // svelte-ignore state_referenced_locally
  let isolated = $state(game.isolated);
  // svelte-ignore state_referenced_locally
  let network = $state(game.network);
  // svelte-ignore state_referenced_locally
  let target = $state(game.target);
  let error = $state("");
  const close = () => (itch.options = null);
  const can = $derived(itch.status?.isolate !== false);
  if (!itch.status) itch.loadStatus().catch(() => {});

  async function save() {
    try {
      await itchApi.options(game.id, isolated, network, target);
      close();
    } catch (e) {
      error = problem(e).text;
    }
  }
  async function folder() {
    try {
      await itchApi.folder(game.id);
    } catch (e) {
      store.showToast(problem(e).text, "error");
    }
  }
</script>

<Modal onclose={close} width={500}>
  <h2>{t("Opciones de {name}", { name: game.title })}</h2>
  <label class="opt">
    <input type="checkbox" bind:checked={isolated} disabled={!can && !isolated} />
    <span><strong>{t("Abrir aislado")}</strong><span class="muted">{can ? t("No ve tus archivos: solo su carpeta y una carpeta personal suya, donde guarda las partidas.") : t("Este equipo no lo permite: hace falta bubblewrap.")}</span></span>
  </label>
  {#if !isolated}<p class="bad"><Icon name="warn" size={16} />{t("Sin aislar puede leer, cambiar y borrar tus archivos. Hazlo solo si confías en el autor. No encontrará las partidas que guardó aislado, ni al revés.")}</p>{/if}
  <label class="opt" class:off={!isolated}>
    <input type="checkbox" bind:checked={network} disabled={!isolated} />
    <span><strong>{t("Con internet")}</strong><span class="muted">{t("Quítalo si es un juego para una persona y prefieres que no se conecte a nada.")}</span></span>
  </label>
  {#if game.targets.length > 1}
    <label class="which"><strong>{t("Programa que se abre")}</strong>
      <select bind:value={target}>{#each game.targets as x, i}<option value={i}>{x.name}</option>{/each}</select>
    </label>
  {:else if !game.targets.length}
    <p class="muted small">{t("No se ha encontrado qué programa abrir. Mira en su carpeta: puede traer instrucciones.")}</p>
  {/if}
  <button class="btn text folder" onclick={folder}><Icon name="external" size={18} />{t("Abrir su carpeta")}</button>
  {#if error}<p class="bad">{error}</p>{/if}
  <div class="buttons">
    <button class="btn text" onclick={close}>{t("Cancelar")}</button>
    <button class="btn filled" onclick={save}>{t("Guardar")}</button>
  </div>
</Modal>

<style>
  h2 {
    margin-bottom: 14px;
    font-size: 20px;
    overflow-wrap: anywhere;
  }
  .opt {
    display: flex;
    gap: 12px;
    align-items: start;
    padding: 10px 0;
    font-size: 13.5px;
    line-height: 1.45;
    cursor: pointer;
  }
  .opt.off {
    opacity: 0.55;
  }
  .opt input {
    flex: none;
    width: 18px;
    height: 18px;
    margin: 1px 0 0;
    accent-color: var(--primary);
  }
  .opt span {
    display: grid;
    gap: 2px;
  }
  .opt .muted,
  .small {
    font-size: 12.5px;
  }
  strong {
    font-weight: 600;
  }
  .which {
    display: grid;
    gap: 6px;
    padding: 10px 0;
    font-size: 13.5px;
  }
  select {
    height: 36px;
    padding: 0 10px;
    border: 1px solid var(--outline-variant);
    border-radius: 10px;
    background: var(--surface-container);
    color: var(--on-surface);
    font: inherit;
    font-size: 13px;
  }
  .bad {
    display: flex;
    gap: 8px;
    padding: 10px 12px;
    border-radius: var(--radius-s);
    background: var(--error-container);
    color: var(--on-error-container);
    font-size: 13px;
    line-height: 1.45;
  }
  .bad :global(svg) {
    flex: none;
    margin-top: 1px;
  }
  .folder {
    margin: 6px 0 0 -12px;
  }
  .buttons {
    display: flex;
    justify-content: end;
    gap: 8px;
    margin-top: 16px;
  }
</style>
