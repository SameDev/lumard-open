import { onMounted, onUnmounted, ref } from "vue";

export function useVisibleTicker(intervalMs: number) {
  const tick = ref(0);
  let timer: number | undefined;

  function stop() {
    if (timer !== undefined) window.clearInterval(timer);
    timer = undefined;
  }

  function start() {
    stop();
    if (document.hidden || window.matchMedia("(prefers-reduced-motion: reduce)").matches) return;
    timer = window.setInterval(() => { tick.value += 1; }, intervalMs);
  }

  onMounted(() => {
    start();
    document.addEventListener("visibilitychange", start);
  });
  onUnmounted(() => {
    stop();
    document.removeEventListener("visibilitychange", start);
  });

  return tick;
}
