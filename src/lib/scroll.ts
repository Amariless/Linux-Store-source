// Desplazamiento propio: rueda del ratón y arrastre con inercia.
//
// WebKitGTK anima cada muesca de la rueda por separado: al girarla seguido, la
// página frena casi del todo entre una y otra (medido: 24, 22, 1, 25, 24, 1…
// px por fotograma). Aquí todas las muescas empujan un mismo destino y la
// posición lo persigue sin pararse. El touchpad sigue con el scroll nativo.

type Axis = "scrollTop" | "scrollLeft";
interface Glide {
  axis: Axis;
  pos: number;
  /** Velocidad actual, px/ms. */
  v: number;
  target: number;
  tau: number;
  last: number;
  wrote: number;
  raf: number;
}
const glides = new Map<HTMLElement, Glide>();
const reduced = matchMedia("(prefers-reduced-motion: reduce)");
/** Sin movimiento: lo pide el sistema o el modo ligero. */
const still = () => reduced.matches || document.documentElement.classList.contains("lite");

const limit = (el: HTMLElement, axis: Axis) => (axis === "scrollTop" ? el.scrollHeight - el.clientHeight : el.scrollWidth - el.clientWidth);

export function stopGlide(el: HTMLElement) {
  const g = glides.get(el);
  if (g) cancelAnimationFrame(g.raf);
  glides.delete(el);
}

/** Lleva el scroll hasta `target` como un muelle sin rebote (`tau`: ms de
 *  frenada). Si ya iba en marcha conserva la velocidad: no da tirones. */
export function glideTo(el: HTMLElement, axis: Axis, target: number, tau = 55, v = 0) {
  target = Math.max(0, Math.min(limit(el, axis), target));
  if (still()) {
    el[axis] = target;
    return;
  }
  const old = glides.get(el);
  if (old && old.axis === axis) {
    old.target = target;
    old.tau = tau;
    return;
  }
  stopGlide(el);
  const g: Glide = { axis, pos: el[axis], v, target, tau, last: performance.now(), wrote: el[axis], raf: 0 };
  const step = (t: number) => {
    // Algo más ha movido el scroll (barra, teclado, touchpad): manda él.
    if (Math.abs(el[axis] - g.wrote) > 2) return void glides.delete(el);
    const dt = Math.min(40, Math.max(0, t - g.last));
    g.last = t;
    // Solución exacta del amortiguamiento crítico: igual a 60 que a 165 Hz.
    const w = 1 / g.tau;
    const x = g.pos - g.target;
    const b = g.v + w * x;
    const k = Math.exp(-w * dt);
    g.pos = g.target + (x + b * dt) * k;
    g.v = (g.v - w * b * dt) * k;
    const end = Math.abs(g.target - g.pos) < 0.5 && Math.abs(g.v) < 0.02;
    el[axis] = end ? g.target : g.pos;
    g.wrote = el[axis];
    if (end) glides.delete(el);
    else g.raf = requestAnimationFrame(step);
  };
  glides.set(el, g);
  g.raf = requestAnimationFrame(step);
}

function scroller(from: Element | null, dy: number): HTMLElement | null {
  for (let el = from as HTMLElement | null; el && el !== document.documentElement; el = el.parentElement) {
    if (el.scrollHeight <= el.clientHeight + 1) continue;
    const o = getComputedStyle(el).overflowY;
    if (o !== "auto" && o !== "scroll") continue;
    const at = glides.get(el)?.target ?? el.scrollTop;
    if (dy > 0 ? at < limit(el, "scrollTop") - 1 : at > 1) return el;
  }
  return null;
}

/** Rueda del ratón para toda la app. */
export function smoothWheel() {
  let lastEvent = 0;
  let mouse = false;
  window.addEventListener(
    "wheel",
    (e) => {
      if (e.defaultPrevented || e.ctrlKey || e.shiftKey || still()) return;
      // Una muesca llega entera (120 o más); un touchpad empieza con valores
      // pequeños. Se decide al empezar el gesto y no cambia a la mitad.
      const now = performance.now();
      if (now - lastEvent > 200) mouse = e.deltaX === 0 && Math.abs((e as unknown as { wheelDeltaY: number }).wheelDeltaY) >= 120;
      lastEvent = now;
      if (!mouse || !e.deltaY) return;
      const el = scroller(e.target as Element, e.deltaY);
      if (!el) return;
      e.preventDefault();
      glideTo(el, "scrollTop", (glides.get(el)?.target ?? el.scrollTop) + e.deltaY);
    },
    { passive: false },
  );
}

/** Velocidad (px/ms) de los últimos instantes de un arrastre: si se para antes
 *  de soltar, es cero. */
export class Velocity {
  #s: { t: number; x: number }[] = [];
  reset(x: number) {
    this.#s = [{ t: performance.now(), x }];
  }
  add(x: number) {
    const t = performance.now();
    this.#s.push({ t, x });
    while (this.#s.length > 2 && t - this.#s[0].t > 90) this.#s.shift();
  }
  get value(): number {
    const a = this.#s[0];
    const b = this.#s[this.#s.length - 1];
    if (!a || b.t - a.t < 8 || performance.now() - b.t > 60) return 0;
    return (b.x - a.x) / (b.t - a.t);
  }
}

/** Carrusel: se mueve arrastrando (ratón o dedo), con el panel táctil o con
 *  Mayús + rueda; al soltar, sigue con inercia. Un arrastre no cuenta como
 *  clic en lo que haya debajo.
 *
 *  El elemento debe llevar `overflow: hidden`. Con `auto`, WebKitGTK deja un
 *  bucle de repintado en marcha aunque nada se mueva (un 4 % de CPU en reposo,
 *  y a ratos la ventana entera). */
export function dragScroll(el: HTMLElement) {
  let id = -1;
  let x0 = 0;
  let s0 = 0;
  let x = 0;
  let moved = false;
  let raf = 0;
  const v = new Velocity();
  const paint = () => {
    raf = 0;
    el.scrollLeft = s0 - (x - x0);
  };
  function down(e: PointerEvent) {
    moved = false;
    if (e.button !== 0) return;
    // Parar lo que se estaba deslizando no es un clic.
    if (glides.has(el)) moved = true;
    stopGlide(el);
    id = e.pointerId;
    x0 = x = e.clientX;
    s0 = el.scrollLeft;
    v.reset(x);
  }
  function move(e: PointerEvent) {
    if (e.pointerId !== id) return;
    x = e.clientX;
    v.add(x);
    if (!el.classList.contains("dragging")) {
      if (Math.abs(x - x0) < 5) return;
      moved = true;
      // Sin salto de 5 px al empezar.
      x0 = x;
      el.setPointerCapture(id);
      el.classList.add("dragging");
    }
    raf ||= requestAnimationFrame(paint);
  }
  function up(e: PointerEvent) {
    if (e.pointerId !== id) return;
    id = -1;
    if (!el.classList.contains("dragging")) return;
    el.classList.remove("dragging");
    if (raf) {
      cancelAnimationFrame(raf);
      paint();
    }
    const speed = v.value;
    if (Math.abs(speed) > 0.05) glideTo(el, "scrollLeft", el.scrollLeft - speed * 325, 325, -speed);
  }
  function click(e: MouseEvent) {
    if (!moved) return;
    moved = false;
    e.preventDefault();
    e.stopPropagation();
  }
  function wheel(e: WheelEvent) {
    const side = e.shiftKey && !e.deltaX ? e.deltaY : e.deltaX;
    if (e.ctrlKey || Math.abs(side) <= Math.abs(e.shiftKey ? 0 : e.deltaY)) return;
    e.preventDefault();
    if (e.shiftKey) glideTo(el, "scrollLeft", (glides.get(el)?.target ?? el.scrollLeft) + side);
    else {
      stopGlide(el);
      el.scrollLeft += side;
    }
  }
  // Los gestos verticales siguen siendo de la página.
  el.style.touchAction = "pan-y";
  el.addEventListener("wheel", wheel, { passive: false });
  el.addEventListener("pointerdown", down);
  el.addEventListener("pointermove", move);
  el.addEventListener("pointerup", up);
  el.addEventListener("pointercancel", up);
  el.addEventListener("click", click, true);
  return { destroy: () => stopGlide(el) };
}
