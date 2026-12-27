import { ref } from "vue";

// "AO VIVO" activity log, written by nearly every domain (Sessions, Settings,
// Tasks, Memories, Routines, WS handler, ...) and rendered once in App.vue.
// Same module-singleton pattern as lib/confirm.ts's confirmState and
// lib/pageError.ts's pageError.
export const activity = ref<string[]>([]);
