// Las transiciones de Svelte no hacen caso del CSS que quita las animaciones
// (modo ligero y «reducir movimiento»): su duración pasa por aquí.
const reduced = matchMedia("(prefers-reduced-motion: reduce)");

/** Lo que dura una transición: nada, si no se quiere que se mueva. */
export const ms = (n: number) => (reduced.matches || document.documentElement.classList.contains("lite") ? 0 : n);
