// Trabajo que puede esperar: de uno en uno y dejando pintar entre medias, para
// que la tienda responda mientras se termina de montar una página.
const queue: (() => void)[] = [];
let timer: ReturnType<typeof setTimeout> | undefined;

function step() {
  queue.shift()?.();
  timer = queue.length ? setTimeout(step, 24) : undefined;
}

/** Lo hace cuando le toque. Devuelve cómo cancelarlo. */
export function later(fn: () => void): () => void {
  queue.push(fn);
  timer ??= setTimeout(step, 120);
  return () => {
    const i = queue.indexOf(fn);
    if (i >= 0) queue.splice(i, 1);
  };
}
