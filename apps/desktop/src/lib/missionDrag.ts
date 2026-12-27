import { ref } from "vue";
import type { MissionDragSource } from "./missionTree.js";

export const missionDrag = ref<MissionDragSource | null>(null);
