import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Memory } from "@lumard/contracts";
import { pageError } from "../lib/pageError.js";
import { activity } from "../lib/activity.js";
import { useMemories } from "./useMemories.js";

function memory(overrides: Partial<Memory> = {}): Memory {
  return {
    id: "m1",
    category: "identity",
    title: "Nome",
    content: "O usuário",
    sourceSessionId: null,
    sourceSessionTitle: null,
    createdAt: new Date().toISOString(),
    updatedAt: new Date().toISOString(),
    ...overrides
  };
}

function jsonResponse(body: unknown, ok = true) {
  return { ok, json: () => Promise.resolve(body) } as Response;
}

describe("useMemories", () => {
  beforeEach(() => {
    pageError.value = "";
    activity.value = [];
  });

  it("includes the active session as sourceSessionId when one is open", async () => {
    const fetchMock = vi.fn().mockResolvedValue(jsonResponse(memory({ sourceSessionId: "s1", sourceSessionTitle: "Papo" })));
    vi.stubGlobal("fetch", fetchMock);

    const { memoryForm, saveMemory } = useMemories({ activeSessionId: () => "s1" });
    memoryForm.title = "Nome";
    memoryForm.content = "O usuário";
    await saveMemory();

    const [, init] = fetchMock.mock.calls[0] as [string, RequestInit];
    expect(JSON.parse(init.body as string)).toEqual({ category: "identity", title: "Nome", content: "O usuário", sourceSessionId: "s1" });
    vi.unstubAllGlobals();
  });

  it("omits sourceSessionId when no session is active", async () => {
    const fetchMock = vi.fn().mockResolvedValue(jsonResponse(memory()));
    vi.stubGlobal("fetch", fetchMock);

    const { memoryForm, saveMemory } = useMemories({ activeSessionId: () => undefined });
    memoryForm.title = "Nome";
    memoryForm.content = "O usuário";
    await saveMemory();

    const [, init] = fetchMock.mock.calls[0] as [string, RequestInit];
    expect(JSON.parse(init.body as string)).toEqual({ category: "identity", title: "Nome", content: "O usuário" });
    vi.unstubAllGlobals();
  });
});
