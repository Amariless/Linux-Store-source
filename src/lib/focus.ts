// Foco dentro de un diálogo: al abrir pasa al diálogo, Tab no se escapa de él
// y al cerrar vuelve a donde estaba (normalmente, el botón que lo abrió).

const FOCUSABLE = 'a[href], button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), summary, [tabindex]:not([tabindex="-1"])';

// Solo atrapa el diálogo de encima si hay varios abiertos.
const stack: HTMLElement[] = [];

function focusables(node: HTMLElement): HTMLElement[] {
  return [...node.querySelectorAll<HTMLElement>(FOCUSABLE)].filter((el) => el.offsetParent !== null || el === document.activeElement);
}

function onKey(e: KeyboardEvent) {
  const node = stack[stack.length - 1];
  if (!node || e.key !== "Tab") return;
  const items = focusables(node);
  if (!items.length) {
    e.preventDefault();
    node.focus();
    return;
  }
  const first = items[0];
  const last = items[items.length - 1];
  const active = document.activeElement as HTMLElement | null;
  const inside = !!active && node.contains(active);
  if (e.shiftKey && (!inside || active === first || active === node)) {
    e.preventDefault();
    last.focus();
  } else if (!e.shiftKey && (!inside || active === last)) {
    e.preventDefault();
    first.focus();
  }
}

/** ¿Es el de encima? Con dos abiertos, Escape solo cierra ese. */
export const onTop = (node: HTMLElement) => stack[stack.length - 1] === node;

/** Acción de Svelte: `<div use:trapFocus>`. El primer h2 del diálogo le da nombre. */
export function trapFocus(node: HTMLElement) {
  const before = document.activeElement as HTMLElement | null;
  if (!node.hasAttribute("tabindex")) node.tabIndex = -1;
  if (!stack.length) document.addEventListener("keydown", onKey, true);
  stack.push(node);

  const name = () => {
    if (node.hasAttribute("aria-label") || node.hasAttribute("aria-labelledby")) return;
    const h = node.querySelector<HTMLElement>("h2, h1, h3");
    if (!h) return;
    if (!h.id) h.id = `dlg-${Math.random().toString(36).slice(2, 9)}`;
    node.setAttribute("aria-labelledby", h.id);
  };
  name();
  // El contenido puede llegar un instante después (datos que cargan).
  const late = setTimeout(name, 300);
  node.focus({ preventScroll: true });

  return {
    destroy() {
      clearTimeout(late);
      const i = stack.indexOf(node);
      if (i >= 0) stack.splice(i, 1);
      if (!stack.length) document.removeEventListener("keydown", onKey, true);
      if (before && before.isConnected && before !== document.body) before.focus({ preventScroll: true });
    },
  };
}
