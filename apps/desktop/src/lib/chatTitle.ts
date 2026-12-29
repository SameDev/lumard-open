import { t } from "../i18n/index.js";

/** The Core renames only chats that still carry this exact title, so it is never translated on the wire. */
export const untitledChat = "Nova conversa";

export const chatTitle = (title: string) => (title === untitledChat ? t("chat.newChat") : title);
