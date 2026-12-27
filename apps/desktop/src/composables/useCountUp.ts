import { onUnmounted, ref, watch, type Ref } from "vue";

export function easeOutCubic(progress: number): number {
  return 1 - (1 - progress) ** 3;
}

export function useCountUp(target: () => number, durationMs = 900): Ref<number> {
  const shown = ref(0);
  let frame = 0;

  function run(to: number) {
    cancelAnimationFrame(frame);
    const from = shown.value;
    const started = performance.now();
    const step = (now: number) => {
      const progress = Math.min(1, (now - started) / durationMs);
      shown.value = from + (to - from) * easeOutCubic(progress);
      if (progress < 1) frame = requestAnimationFrame(step);
    };
    frame = requestAnimationFrame(step);
  }

  watch(target, run, { immediate: true });
  onUnmounted(() => cancelAnimationFrame(frame));
  return shown;
}
