import { onMounted, onUnmounted, readonly, ref } from "vue";
import type { Gaze } from "../lib/ele.js";

const tick = ref(0);
const pointer = ref<Gaze | null>(null);
const still = ref(false);
let mounted = 0;
let timer: number | undefined;
let motion: MediaQueryList | undefined;

function onMotionChange() { still.value = motion?.matches ?? false; }
function onPointer(event: PointerEvent) { pointer.value = { x: event.clientX, y: event.clientY }; }

export function useEleClock() {
  onMounted(() => {
    mounted++;
    if (mounted > 1) return;
    motion = window.matchMedia("(prefers-reduced-motion: reduce)");
    onMotionChange();
    motion.addEventListener("change", onMotionChange);
    window.addEventListener("pointermove", onPointer, { passive: true });
    timer = window.setInterval(() => { if (!document.hidden && !still.value) tick.value++; }, 190);
  });
  onUnmounted(() => {
    mounted--;
    if (mounted > 0) return;
    motion?.removeEventListener("change", onMotionChange);
    window.removeEventListener("pointermove", onPointer);
    window.clearInterval(timer);
  });
  return { tick: readonly(tick), pointer: readonly(pointer), still: readonly(still) };
}
