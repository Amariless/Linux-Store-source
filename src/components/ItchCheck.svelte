<script lang="ts">
  // El comprobador de itch.io. No usa nada de itch/ui: tiene que abrirse y
  // decir qué pasa aunque toda esa parte esté rota.
  import { invoke } from "@tauri-apps/api/core";
  import { on } from "../lib/api";
  import { t } from "../lib/i18n.svelte";
  import { store } from "../lib/store.svelte";
  import Icon from "./Icon.svelte";
  import Modal from "./Modal.svelte";

  interface Report {
    state: "ok" | "warn" | "bad";
    head: string;
    parts: { name: string; state: "ok" | "warn" | "bad"; effect: string; todo: string; details: string[] }[];
    text: string;
  }
  let { onclose }: { onclose: () => void } = $props();

  let report = $state.raw<Report | null>(null);
  let failed = $state<string | null>(null);
  let step = $state.raw<[number, number]>([0, 1]);
  let copied = $state(false);
  let open = true;

  async function run() {
    report = failed = null;
    copied = false;
    step = [0, 1];
    try {
      const r = await invoke<Report | null>("itch_check");
      if (open && r) report = r;
    } catch (e) {
      failed = String(e);
    }
  }
  $effect(() => {
    const un = on<[number, number]>("itch-check", (v) => (step = v));
    run();
    return () => {
      open = false;
      un.then((f) => f());
      invoke("itch_check_stop").catch(() => {});
    };
  });
  async function copy() {
    try {
      await navigator.clipboard.writeText(report?.text ?? failed ?? "");
      copied = true;
    } catch (e) {
      store.showToast(String(e), "error");
    }
  }
  const ICON = { ok: "check", warn: "info", bad: "warn" } as const;
  const verdict = $derived(failed ? "bad" : report?.state);
</script>

<Modal {onclose} width={600}>
  <h2>{t("Comprobador de itch.io")}</h2>
  {#if verdict}
    <p class="verdict {verdict}" role="status"><Icon name={ICON[verdict]} size={22} /><strong>{failed ? t("El comprobador ha fallado.") : report?.head}</strong></p>
    {#if failed}<p class="muted selectable">{failed}</p>{/if}
    {#if report?.parts.length}
      <ul>
        {#each report.parts as p (p.name)}
          <li class={p.state}>
            <Icon name={ICON[p.state]} size={18} />
            <div>
              <h3>{p.name} <span class="muted">{p.state === "ok" ? t("Va bien") : p.state === "warn" ? t("Ha cambiado, pero no se nota") : t("Falla")}</span></h3>
              {#if p.state !== "ok"}
                <p><b>{t("Qué se nota:")}</b> {p.effect}</p>
                <p><b>{t("Qué hacer:")}</b> {p.todo}</p>
                <details><summary>{t("Detalles técnicos")}</summary><pre class="selectable">{p.details.join("\n")}</pre></details>
              {/if}
            </div>
          </li>
        {/each}
      </ul>
    {/if}
    {#if verdict === "bad"}<p class="muted small">{t("Los juegos que ya tienes instalados se siguen abriendo, y el resto de la app funciona igual.")}</p>{/if}
    <p class="muted small">{t("No se puede mirar desde aquí si tu cuenta o tu clave siguen valiendo: eso lo dice la pestaña de itch.io.")}</p>
    <div class="buttons">
      {#if verdict === "bad"}<button class="btn text" onclick={() => store.openLink("https://itch.io")}><Icon name="external" />{t("Abrir itch.io en el navegador")}</button>{/if}
      <button class="btn text" onclick={run}><Icon name="refresh" />{t("Volver a comprobar")}</button>
      <button class="btn tonal" onclick={copy}><Icon name={copied ? "check" : "doc"} />{copied ? t("Copiado") : t("Copiar el informe")}</button>
      <button class="btn filled" onclick={onclose}>{t("Cerrar")}</button>
    </div>
  {:else}
    <p class="muted">{t("Mirando si itch.io funciona con Linux Store. Tarda menos de un minuto y descarga unos 20 MB, que se borran al terminar. No usa tu cuenta ni toca tus juegos.")}</p>
    <div class="bar" role="progressbar" aria-label={t("Comprobando…")} aria-valuemin="0" aria-valuemax={step[1]} aria-valuenow={step[0]}><i style="transform:scaleX({step[0] / step[1]})"></i></div>
    <div class="buttons"><button class="btn tonal" onclick={onclose}>{t("Cancelar")}</button></div>
  {/if}
</Modal>

<style>
  h2 {
    font-size: 22px;
    margin-bottom: 10px;
  }
  .verdict {
    display: flex;
    gap: 12px;
    align-items: center;
    margin: 6px 0 14px;
    padding: 14px 16px;
    border-radius: var(--radius-m);
    background: var(--surface-container);
    font-size: 15px;
    line-height: 1.4;
  }
  .verdict strong {
    font-weight: 600;
  }
  .verdict.bad {
    background: var(--error-container);
    color: var(--on-error-container);
  }
  .verdict > :global(svg),
  li > :global(svg) {
    flex: none;
  }
  .ok > :global(svg) {
    color: var(--secondary-text);
  }
  .warn > :global(svg) {
    color: var(--tertiary);
  }
  li.bad > :global(svg) {
    color: var(--error);
  }
  ul {
    display: grid;
    gap: 14px;
    margin: 0 0 16px;
    padding: 0 4px;
    list-style: none;
  }
  li {
    display: flex;
    gap: 12px;
    align-items: start;
  }
  li > div {
    display: grid;
    gap: 4px;
    min-width: 0;
    font-size: 13px;
    line-height: 1.45;
  }
  h3 {
    font-size: 14px;
    font-weight: 600;
  }
  h3 span {
    margin-left: 6px;
    font-size: 12.5px;
    font-weight: 400;
  }
  b {
    font-weight: 600;
  }
  summary {
    width: fit-content;
    cursor: pointer;
    color: var(--on-surface-variant);
  }
  pre {
    margin: 6px 0 0;
    max-height: 140px;
    overflow: auto;
    font-size: 11.5px;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  .small {
    margin-top: 6px;
    font-size: 12px;
  }
  .bar {
    height: 6px;
    margin-top: 18px;
    border-radius: 3px;
    background: var(--surface-container-highest);
    overflow: hidden;
  }
  .bar i {
    display: block;
    height: 100%;
    border-radius: 3px;
    background: var(--primary);
    transform-origin: left;
    transition: transform 300ms var(--ease);
  }
  .buttons {
    display: flex;
    flex-wrap: wrap;
    justify-content: end;
    gap: 8px;
    margin-top: 20px;
  }
</style>
