import { ref } from "vue";

// Shared error surface written by most domains (Sessions, Projects, Tasks,
// Memories, Routines, Confirmations, Settings, Capabilities,
// ...) and rendered once in App.vue. Same module-singleton pattern as
// lib/confirm.ts's confirmState.
export const pageError = ref("");
