<script lang="ts">
  import { t, tk } from "../lib/i18n.svelte";
  import { flip } from "svelte/animate";
  import { fly, slide } from "svelte/transition";
  import { api } from "../lib/api";
  import { bytes, isFlatpak, remaining, SOURCE_SHORT } from "../lib/format";
  import { store } from "../lib/store.svelte";
  import { play } from "../../itch/ui/actions";
  import Icon from "./Icon.svelte";

  let open = $state<Record<number, boolean>>({});
  /** Tarea en marcha cuyo «Parar» se está confirmando, y las que ya se han
   *  pedido parar. */
  let confirming = $state<number | null>(null);
  let stopping = $state<Record<number, boolean>>({});

  type J = (typeof store.jobs)[number];
  /** Velocidad y tiempo que queda, si se han podido medir. */
  const pace = (j: J) => [j.speed != null ? `${bytes(j.speed)}/s` : "", j.eta != null ? remaining(j.eta) : ""].filter(Boolean).join(" · ");
  function stopNote(j: J): string {
    if (j.source === "itch") return j.kind === "update" ? t("La actualización quedará a medias: para arreglarlo, vuelve a actualizar el juego.") : t("Se borra lo que se haya descargado y no se instala nada.");
    if (j.source === "curseforge") return t("Se borra lo que se haya descargado y no se instala nada.");
    if (isFlatpak(j.source)) return t("Las apps que ya se han actualizado se quedan así; la que estaba a medias no se aplica.");
    if (j.stage !== "install") return t("Todavía está descargando: si paras ahora, no se cambia ningún programa. Pedirá tu contraseña, porque pacman corre como administrador.");
    return t("Ya se están instalando paquetes: se terminará el que está en curso y se parará. Lo ya actualizado se queda y el resto sigue como estaba. Los pasos finales (como regenerar el initramfs si se actualizó el kernel) no se ejecutan, así que conviene terminar la actualización pronto. Pedirá tu contraseña.");
  }
  async function stop(id: number) {
    confirming = null;
    stopping[id] = true;
    await store.cancelJob(id);
    // Si no se pudo (contraseña cancelada...), se puede volver a intentar.
    setTimeout(() => (stopping[id] = false), 1500);
  }
  const jobs = $derived(Object.values(store.jobs).sort((a, b) => b.id - a.id));
  const verb = { install: tk("Instalando"), remove: tk("Desinstalando"), update: tk("Actualizando"), repair: tk("Reparando") } as const;
  const done = { install: tk("Instalado"), remove: tk("Desinstalado"), update: tk("Actualizado"), repair: tk("Reparado") } as const;

  /** Instalaciones terminadas que se pueden abrir ya. */
  let openable = $state<Record<number, boolean>>({});

  // Las tareas terminadas bien se recogen solas (un temporizador por tarea);
  // si se puede abrir la app recién instalada, el aviso dura más.
  const scheduled = new Set<number>();
  $effect(() => {
    for (const j of jobs) {
      if (j.state === "done" && !scheduled.has(j.id)) {
        scheduled.add(j.id);
        const close = (ms: number) => setTimeout(() => store.dismissJob(j.id), ms);
        if (j.kind === "install" && j.target) {
          (j.source === "itch" || j.source === "curseforge" ? Promise.resolve(j.source === "itch") : api.canLaunch(j.source, j.target)).then(
            (ok) => {
              openable[j.id] = ok;
              close(ok ? 15000 : 6000);
            },
            () => close(6000),
          );
        } else close(6000);
      }
    }
  });
  function openApp(j: J) {
    if (!j.target) return;
    if (j.source === "itch") play({ id: Number(j.target), title: j.name });
    else if (j.source !== "curseforge") store.launch({ source: j.source, id: j.target, name: j.name });
    store.dismissJob(j.id);
  }
</script>

<div class="panel">
  {#each jobs as j (j.id)}
    <div class="job card elevated state-{j.state}" animate:flip={{ duration: 260 }} in:fly={{ y: 24, duration: 320 }} out:fly={{ x: 40, duration: 220 }}>
      <div class="row">
        <div class="status">
          {#if j.state === "done"}<Icon name="check" size={18} />
          {:else if j.state === "failed"}<Icon name="warn" size={18} />
          {:else if j.state === "cancelled"}<Icon name="close" size={18} />
          {:else}<span class="spinner"></span>{/if}
        </div>
        <div class="text selectable">
          <div class="title">
            {j.state === "done" ? t(done[j.kind]) : j.state === "failed" ? t("Error") : j.state === "cancelled" ? t("Cancelado") : t(verb[j.kind])}: {j.name}
          </div>
          <div class="sub muted">
            <span class="badge {j.source}">{SOURCE_SHORT[j.source]}</span>
            {#if j.state === "failed" || (j.state === "cancelled" && j.error)}{j.error?.split("\n")[0]}{:else if j.state === "queued"}{t("En cola")}{:else if stopping[j.id] && j.state === "running"}{t("Parando…")}{:else}{j.phase ?? ""}{/if}
          </div>
          {#if j.state === "running" && !stopping[j.id] && pace(j)}<div class="sub muted pace">{pace(j)}</div>{/if}
        </div>
        {#if j.state === "done" && openable[j.id]}
          <button class="btn small tonal" in:fly={{ x: 8, duration: 200 }} onclick={() => openApp(j)}><Icon name="external" size={16} />{t("Abrir")}</button>
        {/if}
        {#if j.state === "running"}<span class="pct">{Math.round((j.progress ?? 0) * 100)}%</span>{/if}
        <button class="icon-btn sm" title={t("Registro")} aria-label={t("Ver registro de {name}", { name: j.name })} aria-expanded={!!open[j.id]} onclick={() => (open[j.id] = !open[j.id])}><Icon name="terminal" size={16} /></button>
        {#if j.state === "queued"}
          <button class="icon-btn sm" title={t("Quitar de la cola")} aria-label={t("Quitar {name} de la cola", { name: j.name })} onclick={() => store.cancelJob(j.id)}><Icon name="close" size={16} /></button>
        {:else if j.state === "running" && j.cancellable}
          <button class="icon-btn sm" title={t("Parar")} aria-label={t("Parar {name}", { name: j.name })} disabled={stopping[j.id]} onclick={() => (confirming = confirming === j.id ? null : j.id)}><Icon name="stop" size={16} /></button>
        {:else if j.state === "done" || j.state === "failed" || j.state === "cancelled"}
          <button class="icon-btn sm" title={t("Cerrar")} aria-label={t("Cerrar {name}", { name: j.name })} onclick={() => store.dismissJob(j.id)}><Icon name="close" size={16} /></button>
        {/if}
      </div>
      {#if confirming === j.id && j.state === "running"}
        <div class="confirm" transition:slide={{ duration: 200 }}>
          <p>{stopNote(j)}</p>
          <div class="actions">
            <button class="btn text" onclick={() => (confirming = null)}>{t("Seguir")}</button>
            <button class="btn tonal danger" onclick={() => stop(j.id)}><Icon name="stop" size={16} />{t("Parar")}</button>
          </div>
        </div>
      {/if}
      {#if j.state === "running" || j.state === "queued"}
        <div class="bar" class:indeterminate={j.progress == null || j.progress === 0}>
          <div style="transform:scaleX({j.progress ?? 0})"></div>
        </div>
      {/if}
      {#if open[j.id]}
        <pre class="log selectable" transition:slide={{ duration: 200 }}>{[...store.log(j.id), ...(j.error ? [j.error] : [])].slice(-80).join("\n") || t("Sin salida todavía.")}</pre>
      {/if}
    </div>
  {/each}
</div>

<style>
  .confirm {
    margin-top: 10px;
    font-size: 13px;
    line-height: 1.45;
    color: var(--on-surface-variant);
  }
  .confirm p {
    margin: 0 0 8px;
  }
  .confirm .actions {
    display: flex;
    justify-content: end;
    gap: 6px;
  }
  .danger {
    color: var(--error);
  }
  .panel {
    position: fixed;
    right: 18px;
    bottom: 18px;
    width: min(400px, calc(100vw - 36px));
    display: flex;
    flex-direction: column-reverse;
    gap: 10px;
    z-index: 25;
    pointer-events: none;
  }
  .job {
    pointer-events: auto;
    background: var(--surface-container-highest);
    box-shadow: 0 14px 32px -12px rgb(0 0 0 / 0.55);
    padding: 12px 12px 12px 14px;
    overflow: hidden;
  }
  .row {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .status {
    width: 28px;
    height: 28px;
    display: grid;
    place-items: center;
    border-radius: 50%;
    flex: none;
    color: var(--primary-text);
  }
  .state-done .status {
    background: color-mix(in srgb, var(--secondary) 22%, transparent);
    color: var(--secondary-text);
    animation: pop 420ms var(--ease-emph);
  }
  .state-failed .status {
    background: var(--error-container);
    color: var(--on-error-container);
  }
  @keyframes pop {
    from {
      transform: scale(0.4);
    }
  }
  .spinner {
    width: 18px;
    height: 18px;
    border-radius: 50%;
    border: 2.5px solid var(--primary);
    border-right-color: transparent;
    animation: spin 0.8s linear infinite;
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
  .text {
    flex: 1;
    min-width: 0;
  }
  .title {
    font-weight: 600;
    font-size: 13px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .sub {
    font-size: 12px;
    display: flex;
    gap: 6px;
    align-items: center;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .pct {
    font-variant-numeric: tabular-nums;
    font-size: 12px;
    font-weight: 600;
    color: var(--primary-text);
  }
  .icon-btn.sm {
    width: 30px;
    height: 30px;
  }
  .bar {
    margin-top: 10px;
    height: 4px;
    border-radius: 2px;
    background: var(--surface-container);
    overflow: hidden;
  }
  .bar div {
    height: 100%;
    background: var(--primary);
    transform-origin: left;
    transition: transform 350ms var(--ease);
  }
  .bar.indeterminate div {
    width: 35%;
    transform: none !important;
    animation: indet 1.3s var(--ease) infinite;
  }
  @keyframes indet {
    from {
      margin-left: -35%;
    }
    to {
      margin-left: 100%;
    }
  }
  .log {
    margin: 10px 0 0;
    max-height: 200px;
    overflow: auto;
    padding: 8px 10px;
    border-radius: 10px;
    background: var(--surface-container-lowest);
    font-family: "JetBrains Mono", ui-monospace, monospace;
    font-size: 11px;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
</style>
