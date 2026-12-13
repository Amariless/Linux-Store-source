<script lang="ts">
  import { i18n, t, tn } from "../lib/i18n.svelte";
  import { keepInPlace } from "../lib/anchor";
  import { api, type ReviewsReport, type SourceKind } from "../lib/api";
  import { SOURCE_SHORT } from "../lib/format";
  import { store } from "../lib/store.svelte";
  import Icon from "./Icon.svelte";
  import Stars from "./Stars.svelte";

  let { source, id }: { source: SourceKind; id: string } = $props();
  let report = $state<ReviewsReport | null>(null);
  let failed = $state<string | null>(null);
  let showAll = $state(false);
  let reload = $state(0);

  // Escribir una reseña (solo del paquete instalado).
  let writing = $state(false);
  let stars = $state(0);
  let hover = $state(0);
  let title = $state("");
  let text = $state("");
  let name = $state("");
  let sending = $state(false);
  let formError = $state<string | null>(null);
  let confirmRemove = $state<number | null>(null);

  async function publish() {
    formError = null;
    if (!stars) return (formError = t("Elige de 1 a 5 estrellas."));
    if (title.trim().length < 2) return (formError = t("Escribe un título (2 caracteres como mínimo)."));
    if (text.trim().length < 2) return (formError = t("Escribe tu opinión (2 caracteres como mínimo)."));
    if ((title + text).includes("<")) return (formError = t("ODRS no acepta el carácter «<»."));
    sending = true;
    try {
      await api.reviewSubmit(source, id, stars, title, text, name);
      store.showToast(t("Reseña publicada en ODRS"));
      writing = false;
      stars = 0;
      title = text = "";
      report = null;
      reload++;
    } catch (e) {
      formError = String(e);
    } finally {
      sending = false;
    }
  }

  async function remove(reviewId: number) {
    if (confirmRemove !== reviewId) return (confirmRemove = reviewId);
    confirmRemove = null;
    try {
      await api.reviewRemove(reviewId);
      store.showToast(t("Reseña borrada"));
      report = null;
      reload++;
    } catch (e) {
      store.showToast(String(e), "error");
    }
  }

  $effect(() => {
    const s = source,
      i = id;
    reload;
    showAll = false;
    writing = false;
    formError = null;
    api
      .reviews(s, i)
      .then((r) => {
        if (s === source && i === id) report = r;
      })
      .catch((e) => (failed = String(e)));
  });

  // Orden fijo (el mismo que las insignias de arriba): los botones no se
  // intercambian al cambiar de paquete.
  const order: Record<string, number> = { pacman: 0, apt: 0, dnf: 0, flatpak: 1 };
  const packages = $derived(report ? [...report.packages].sort((a, b) => (order[a.source] ?? 2) - (order[b.source] ?? 2) || a.id.localeCompare(b.id)) : []);
  let pkgsEl = $state<HTMLElement>();
  function switchTo(p: { source: SourceKind; id: string }) {
    const scroller = pkgsEl?.closest<HTMLElement>(".scroll");
    if (pkgsEl && scroller) keepInPlace(pkgsEl, scroller);
    store.openDetail(p, true);
  }

  const current = $derived(report?.packages.find((p) => p.current)?.rating ?? null);
  const shown = $derived(report ? (showAll ? report.reviews : report.reviews.slice(0, 4)) : []);
  // Si dos paquetes usan el mismo id en ODRS, sus votos no se pueden separar.
  const shared = $derived(!!current && (report?.packages.filter((p) => p.rating?.key === current.key).length ?? 0) > 1);
  const max = $derived(current ? Math.max(...current.stars, 1) : 1);
  const dateFmt = $derived(new Intl.DateTimeFormat(i18n.locale, { year: "numeric", month: "short", day: "numeric" }));
</script>

{#if report?.enabled || (!report && !failed && store.env?.settings.reviews !== false)}
  <section class="reviews">
    <h2>{t("Valoraciones")}</h2>

    {#if !report}
      <div class="skeleton" style="height:84px;border-radius:16px"></div>
    {:else}
      {#if report.packages.length > 1}
        <!-- Cada paquete tiene sus propios votos: así se ve cuál gusta más. -->
        <div class="pkgs" bind:this={pkgsEl}>
          {#each packages as p (p.source + p.id)}
            <button class="pkg" class:current={p.current} disabled={p.current} onclick={() => switchTo(p)} title={p.current ? t("Este paquete") : t("Ver este paquete")}>
              <span class="badge {p.source}">{SOURCE_SHORT[p.source]}</span>
              {#if p.rating}
                <Stars value={p.rating.average} />
                <strong>{p.rating.average.toFixed(1)}</strong>
                <span class="muted">{tn(p.rating.total, "{n} voto", "{n} votos", { n: p.rating.total.toLocaleString(i18n.locale) })}</span>
              {:else}
                <span class="muted">{t("sin votos")}</span>
              {/if}
              {#if p.current}<span class="this">{t("este")}</span>{/if}
            </button>
          {/each}
        </div>
        {#if shared}
          <p class="shared small"><Icon name="info" size={16} />{t("Estos paquetes usan el mismo identificador en ODRS, así que comparten los votos y las reseñas: no se puede saber cuál gusta más.")}</p>
        {/if}
      {/if}

      {#if current}
        <div class="summary">
          <div class="big">
            <strong>{current.average.toFixed(1)}</strong>
            <Stars value={current.average} size={16} />
            <span class="muted small">{tn(current.total, "{n} voto en este paquete", "{n} votos en este paquete", { n: current.total.toLocaleString(i18n.locale) })}</span>
          </div>
          <div class="bars">
            {#each [5, 4, 3, 2, 1] as n}
              <span class="muted small">{n}</span>
              <span class="bar"><span style="width:{(current.stars[n - 1] / max) * 100}%"></span></span>
            {/each}
          </div>
        </div>
      {:else}
        <p class="muted">{t("Este paquete todavía no tiene valoraciones.")}</p>
      {/if}

      {#if report.can_review && !writing}
        <button class="btn tonal write" onclick={() => (writing = true)}><Icon name="doc" />{t("Escribir una reseña")}</button>
      {/if}

      {#if writing}
        <form
          class="form"
          onsubmit={(e) => {
            e.preventDefault();
            publish();
          }}
        >
          <div class="pick" role="radiogroup" aria-label={t("Estrellas")}>
            {#each [1, 2, 3, 4, 5] as n}
              <button
                type="button"
                role="radio"
                aria-checked={stars === n}
                aria-label={tn(n, "{n} estrella", "{n} estrellas")}
                class:lit={(hover || stars) >= n}
                onclick={() => (stars = n)}
                onmouseenter={() => (hover = n)}
                onmouseleave={() => (hover = 0)}>★</button
              >
            {/each}
          </div>
          <label>
            <span>{t("Título")}</span>
            <input bind:value={title} maxlength="70" placeholder={t("Resume tu opinión")} spellcheck="true" />
            <span class="count muted">{title.length}/70</span>
          </label>
          <label>
            <span>{t("Tu opinión")}</span>
            <textarea bind:value={text} maxlength="3000" rows="5" placeholder={t("¿Qué te gusta? ¿Qué falla?")} spellcheck="true"></textarea>
            <span class="count muted">{text.length}/3000</span>
          </label>
          <label>
            <span>{t("Nombre (opcional)")}</span>
            <input bind:value={name} maxlength="60" placeholder={t("Anónimo")} spellcheck="false" />
          </label>
          <p class="muted small note">
            {t("Se publicará en ODRS y la podrá leer cualquiera, también desde GNOME Software y KDE Discover, junto con la versión instalada ({version}) y tu distro ({distro}). Se firma con un identificador aleatorio guardado solo en este equipo, para que puedas borrarla después.", { version: report.installed_version, distro: store.env?.distro.name })}
          </p>
          {#if formError}<p class="err small">{formError}</p>{/if}
          <div class="actions">
            <button type="button" class="btn text" onclick={() => (writing = false)} disabled={sending}>{t("Cancelar")}</button>
            <button type="submit" class="btn filled" disabled={sending}>{sending ? t("Publicando…") : t("Publicar reseña")}</button>
          </div>
        </form>
      {/if}

      {#if report.error}
        <p class="muted small">{t("No se pudieron cargar las reseñas: {error}", { error: report.error })}</p>
      {:else if report.reviews.length}
        <div class="list selectable">
          {#each shown as r}
            <article class="review" class:mine={r.mine}>
              <header>
                <Stars value={r.stars} size={13} />
                <strong>{r.summary}</strong>
                {#if r.mine}
                  <span class="badge ok">{t("Tu reseña")}</span>
                  <button class="btn text small del" onclick={() => remove(r.id)}>{confirmRemove === r.id ? t("Pulsa otra vez para borrarla") : t("Borrar")}</button>
                {/if}
              </header>
              {#if r.description}<p>{r.description}</p>{/if}
              <p class="muted small">{r.user} · {r.distro || t("distro desconocida")}{r.version && r.version !== "unknown" ? ` · ${t("versión {version}", { version: r.version })}` : ""} · {dateFmt.format(new Date(r.date * 1000))}</p>
            </article>
          {/each}
        </div>
        {#if report.reviews.length > 4}
          <button class="btn text" onclick={() => (showAll = !showAll)}>
            <Icon name="chevron" size={16} />{showAll ? t("Ver menos") : t("Ver las {n} reseñas", { n: report.reviews.length })}
          </button>
        {/if}
      {/if}
      <p class="muted small src">{t("Datos de ODRS, el servicio abierto de reseñas de GNOME Software y KDE Discover.")}</p>
    {/if}
  </section>
{/if}

<style>
  .reviews {
    display: grid;
    gap: 14px;
    margin-top: 30px;
    max-width: 760px;
  }
  h2 {
    font-size: 18px;
    font-weight: 600;
  }
  .small {
    font-size: 12px;
  }
  .pkgs {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }
  .pkg {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    padding: 8px 12px;
    border-radius: 12px;
    background: var(--surface-container-low);
    border: 1px solid var(--outline-variant);
    font-size: 13px;
    transition: background-color var(--t-fast) var(--ease);
  }
  .pkg.current {
    border-color: var(--primary);
    background: var(--surface-container);
    opacity: 1;
  }
  :global(html.pi) .pkg:not(.current):hover {
    background: var(--surface-container);
  }
  .this {
    font-size: 11px;
    color: var(--primary-text);
    font-weight: 600;
  }
  .summary {
    display: flex;
    gap: 28px;
    align-items: center;
    flex-wrap: wrap;
  }
  .big {
    display: grid;
    justify-items: start;
    gap: 4px;
  }
  .big strong {
    font-size: 40px;
    line-height: 1;
    font-weight: 600;
  }
  .bars {
    flex: 1;
    min-width: 200px;
    max-width: 360px;
    display: grid;
    grid-template-columns: auto 1fr;
    gap: 4px 10px;
    align-items: center;
  }
  .bar {
    height: 6px;
    border-radius: 3px;
    background: var(--surface-container-high);
    overflow: hidden;
  }
  .bar span {
    display: block;
    height: 100%;
    border-radius: 3px;
    background: var(--tertiary, var(--primary));
  }
  .list {
    display: grid;
    gap: 10px;
  }
  .review {
    display: grid;
    gap: 6px;
    padding: 14px 16px;
    border-radius: var(--radius-m);
    background: var(--surface-container-low);
    box-shadow: var(--shadow-card);
    font-size: 14px;
    line-height: 1.5;
  }
  .review header {
    display: flex;
    gap: 10px;
    align-items: center;
    flex-wrap: wrap;
  }
  .review p {
    margin: 0;
    white-space: pre-line;
    overflow-wrap: anywhere;
  }
  .src {
    margin-top: -4px;
  }
  .review.mine {
    outline: 1px solid var(--primary);
  }
  .del {
    margin-left: auto;
    color: var(--error);
  }
  .write {
    justify-self: start;
  }
  .form {
    display: grid;
    gap: 12px;
    padding: 16px;
    border-radius: var(--radius-m);
    background: var(--surface-container-low);
  }
  .form label {
    display: grid;
    gap: 4px;
    font-size: 13px;
    position: relative;
  }
  .form input,
  .form textarea {
    font: inherit;
    font-size: 14px;
    padding: 9px 12px;
    border-radius: 10px;
    border: 1px solid var(--outline-variant);
    background: var(--surface-container);
    color: var(--on-surface);
    resize: vertical;
  }
  .form input:focus,
  .form textarea:focus {
    outline: 2px solid var(--primary);
    outline-offset: -1px;
  }
  .count {
    justify-self: end;
    font-size: 11px;
  }
  .pick {
    display: flex;
    gap: 2px;
  }
  .pick button {
    font-size: 28px;
    line-height: 1;
    padding: 2px;
    color: color-mix(in srgb, var(--on-surface) 22%, transparent);
    transition:
      color var(--t-fast) var(--ease),
      transform var(--t-fast) var(--ease);
  }
  .pick button.lit {
    color: var(--tertiary, var(--primary));
  }
  :global(html.pi) .pick button:hover {
    transform: scale(1.12);
  }
  .note {
    line-height: 1.5;
  }
  .shared {
    display: flex;
    gap: 8px;
    align-items: start;
    padding: 10px 12px;
    border-radius: 12px;
    background: var(--surface-container);
    color: var(--on-surface-variant);
    line-height: 1.45;
  }
  .shared :global(svg) {
    flex: none;
    margin-top: 1px;
    color: var(--primary-text);
  }
  .err {
    color: var(--error);
  }
  .actions {
    display: flex;
    justify-content: end;
    gap: 8px;
  }
</style>
