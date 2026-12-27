import { ref } from "vue";

// Chat composer text — shared across Sessions (send/cancel), Routines
// ("Usar" prepares a draft), Chat attachments (buildMessageContent reads it).
// Same module-singleton pattern as lib/activity.ts / lib/pageError.ts.
export const draft = ref("");
