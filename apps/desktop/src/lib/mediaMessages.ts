import type { GeneratedMedia, Message } from "@lumard/contracts";

export function mediaSourceMessageId(item: GeneratedMedia, messages: Message[]): string | undefined {
  if (item.sourceMessageId) return messages.find(message => message.id === item.sourceMessageId)?.id;
  const chronological = [...messages].sort((a, b) => Date.parse(a.createdAt) - Date.parse(b.createdAt));
  const confirmation = chronological.map((message, index) => ({ message, index })).reverse().find(({ message }) => message.role === "assistant"
    && message.content.includes("media.generate está aguardando sua confirmação")
    && Date.parse(message.createdAt) <= Date.parse(item.createdAt))?.index ?? -1;
  return chronological.slice(0, confirmation < 0 ? 0 : confirmation).reverse()
    .find(message => message.role === "user")?.id;
}
