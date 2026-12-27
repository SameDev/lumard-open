import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Confirmation } from "@lumard/contracts";
import { pageError } from "../lib/pageError.js";
import { useConfirmations } from "./useConfirmations.js";

function confirmation(overrides: Partial<Confirmation> = {}): Confirmation {
  return {
    id: "c1",
    toolName: "infra.container_remove",
    description: "Arquivar conversa",
    risk: "write",
    channel: "desktop",
    expiresAt: new Date().toISOString(),
    confirmedAt: null,
    rejectedAt: null,
    confirmedBy: null,
    status: "pending",
    ...overrides
  };
}

function jsonResponse(body: unknown, ok = true) {
  return { ok, json: () => Promise.resolve(body) } as Response;
}

describe("useConfirmations", () => {
  beforeEach(() => {
    pageError.value = "";
  });

  it("filters pendingConfirmations from the full list", async () => {
    const fetchMock = vi.fn().mockResolvedValue(
      jsonResponse([confirmation({ id: "c1", status: "pending" }), confirmation({ id: "c2", status: "confirmed" })])
    );
    vi.stubGlobal("fetch", fetchMock);

    const { confirmations, pendingConfirmations, loadConfirmations } = useConfirmations({ notify: vi.fn() });
    await loadConfirmations();

    expect(confirmations.value).toHaveLength(2);
    expect(pendingConfirmations.value.map((item) => item.id)).toEqual(["c1"]);
    vi.unstubAllGlobals();
  });

  it("confirms a pending action, reloads the list and notifies onResolved with its toolName", async () => {
    const fetchMock = vi
      .fn()
      .mockResolvedValueOnce(jsonResponse([confirmation({ id: "c1", status: "pending" })]))
      .mockResolvedValueOnce(jsonResponse({}))
      .mockResolvedValueOnce(jsonResponse([confirmation({ id: "c1", status: "confirmed" })]));
    vi.stubGlobal("fetch", fetchMock);

    const onResolved = vi.fn();
    const { loadConfirmations, confirmPendingAction, confirmationsOpen } = useConfirmations({ notify: vi.fn(), onResolved });
    await loadConfirmations();
    confirmationsOpen.value = true;

    await confirmPendingAction("c1");

    expect(fetchMock).toHaveBeenNthCalledWith(2, expect.stringContaining("/v1/confirmations/c1/confirm"), expect.objectContaining({ method: "POST" }));
    expect(onResolved).toHaveBeenCalledWith("infra.container_remove");
    expect(confirmationsOpen.value).toBe(false);
    expect(pageError.value).toBe("");
    vi.unstubAllGlobals();
  });

  it("sets pageError and leaves the modal open when confirming fails", async () => {
    const fetchMock = vi
      .fn()
      .mockResolvedValueOnce(jsonResponse([confirmation({ id: "c1" })]))
      .mockResolvedValueOnce(jsonResponse({ message: "expirou" }, false));
    vi.stubGlobal("fetch", fetchMock);

    const { loadConfirmations, confirmPendingAction, confirmationsOpen } = useConfirmations({ notify: vi.fn() });
    await loadConfirmations();
    confirmationsOpen.value = true;

    await confirmPendingAction("c1");

    expect(pageError.value).toBe("expirou");
    expect(confirmationsOpen.value).toBe(true);
    vi.unstubAllGlobals();
  });

  it("sends confirmText in the body when confirming a dangerous action", async () => {
    const fetchMock = vi
      .fn()
      .mockResolvedValueOnce(jsonResponse([confirmation({ id: "c1", risk: "dangerous" })]))
      .mockResolvedValueOnce(jsonResponse({}))
      .mockResolvedValueOnce(jsonResponse([confirmation({ id: "c1", risk: "dangerous", status: "confirmed" })]));
    vi.stubGlobal("fetch", fetchMock);

    const { loadConfirmations, confirmPendingAction } = useConfirmations({ notify: vi.fn() });
    await loadConfirmations();

    await confirmPendingAction("c1", "infra.container_remove");

    expect(fetchMock).toHaveBeenNthCalledWith(
      2,
      expect.stringContaining("/v1/confirmations/c1/confirm"),
      expect.objectContaining({ method: "POST", body: JSON.stringify({ confirmText: "infra.container_remove" }) })
    );
    vi.unstubAllGlobals();
  });

  it("rejects a pending action and reloads the list", async () => {
    const fetchMock = vi
      .fn()
      .mockResolvedValueOnce(jsonResponse([confirmation({ id: "c1" })]))
      .mockResolvedValueOnce(jsonResponse({}))
      .mockResolvedValueOnce(jsonResponse([confirmation({ id: "c1", status: "rejected" })]));
    vi.stubGlobal("fetch", fetchMock);

    const { loadConfirmations, rejectPendingAction, confirmations } = useConfirmations({ notify: vi.fn() });
    await loadConfirmations();

    await rejectPendingAction("c1");

    expect(fetchMock).toHaveBeenNthCalledWith(2, expect.stringContaining("/v1/confirmations/c1/reject"), expect.objectContaining({ method: "POST" }));
    expect(confirmations.value[0]?.status).toBe("rejected");
    vi.unstubAllGlobals();
  });
});
