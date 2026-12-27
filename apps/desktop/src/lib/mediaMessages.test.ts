import { describe, expect, it } from "vitest";
import type { GeneratedMedia, Message } from "@lumard/contracts";
import { mediaSourceMessageId } from "./mediaMessages.js";

const messages: Message[] = [
  { id: "first", sessionId: "s", role: "user", content: "Uma árvore", createdAt: "2026-10-22T20:01:00Z", provider: null, model: null },
  { id: "go", sessionId: "s", role: "assistant", content: "media.generate está aguardando sua confirmação", createdAt: "2026-10-22T20:01:01Z", provider: null, model: null },
  { id: "second", sessionId: "s", role: "user", content: "Uma bola", createdAt: "2026-10-22T20:02:00Z", provider: null, model: null }
];
const item: GeneratedMedia = { id: "media", sessionId: "s", providerId: "openai", model: "gpt-image-1", kind: "image", status: "failed", createdAt: "2026-10-22T20:03:00Z", mimeType: null, error: "Falhou", sourceMessageId: "first" };
describe("media message placement", () => {
  it("keeps a late result or error with its original request", () => {
    expect(mediaSourceMessageId(item, messages)).toBe("first");
    expect(mediaSourceMessageId({ ...item, status: "pending" }, messages)).toBe("first");
  });
  it("does not attach a deleted request to a newer message", () => {
    expect(mediaSourceMessageId({ ...item, sourceMessageId: "deleted" }, messages)).toBeUndefined();
  });
  it("places legacy media below the request preceding its confirmation", () => {
    expect(mediaSourceMessageId({ ...item, sourceMessageId: undefined }, messages)).toBe("first");
  });
});
