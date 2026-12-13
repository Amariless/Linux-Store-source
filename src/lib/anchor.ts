/**
 * Mantiene un elemento en el mismo sitio de la pantalla mientras el contenido
 * de alrededor cambia de tamaño (al cambiar de paquete, la descripción, las
 * capturas y las reseñas cambian y empujarían lo que tienes bajo el ratón).
 * WebKitGTK no tiene `overflow-anchor`, así que se corrige el scroll a mano
 * durante un rato, hasta que el usuario hace scroll por su cuenta.
 */
export function keepInPlace(el: HTMLElement, scroller: HTMLElement, ms = 1500) {
  const top = el.getBoundingClientRect().top;
  const end = performance.now() + ms;
  let stop = false;
  const cancel = () => (stop = true);
  scroller.addEventListener("wheel", cancel, { once: true, passive: true });
  scroller.addEventListener("pointerdown", cancel, { once: true });
  const tick = () => {
    if (stop || !el.isConnected || performance.now() > end) {
      scroller.removeEventListener("wheel", cancel);
      scroller.removeEventListener("pointerdown", cancel);
      return;
    }
    const d = el.getBoundingClientRect().top - top;
    if (Math.abs(d) >= 1) scroller.scrollTop += d;
    requestAnimationFrame(tick);
  };
  requestAnimationFrame(tick);
}
