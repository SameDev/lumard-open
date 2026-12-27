import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { FileChange } from "@lumard/contracts";
import { confirmState, resolveConfirm } from "../lib/confirm.js";
import { useFileChanges } from "./useFileChanges.js";

const edited: FileChange = { id: "1", path: "/home/ana/a.txt", tool: "code.edit", createdAt: "2026-10-07T12:00:00Z", created: false };
const created: FileChange = { ...edited, id: "2", created: true };
const fetchMock = vi.fn<typeof fetch>();
const reply = (body: unknown, status = 200) => new Response(JSON.stringify(body), { status });

describe("useFileChanges", () => {
  beforeEach(() => { fetchMock.mockReset(); vi.stubGlobal("fetch", fetchMock); });
  afterEach(() => vi.unstubAllGlobals());

  it("undoes an edit and reloads the list", async () => {
    fetchMock.mockResolvedValueOnce(reply(edited)).mockResolvedValueOnce(reply([]));
    const { undo, changes, error } = useFileChanges();
    await undo(edited);
    expect(fetchMock.mock.calls.map(([url]) => String(url).replace(/^.*\/v1/, "/v1"))).toEqual(["/v1/undo/1", "/v1/undo"]);
    expect(changes.value).toEqual([]);
    expect(error.value).toBe("");
  });

  it("keeps the reason visible when the Core refuses", async () => {
    fetchMock.mockResolvedValueOnce(reply({ code: "UNDO_FILE_CHANGED", message: "O arquivo mudou" }, 409)).mockResolvedValueOnce(reply([edited]));
    const { undo, changes, error } = useFileChanges();
    await undo(edited);
    expect(error.value).toBe("O arquivo mudou");
    expect(changes.value).toEqual([edited]);
  });

  it("asks before deleting a file Lumard created", async () => {
    const { undo } = useFileChanges();
    const pending = undo(created);
    expect(confirmState.open).toBe(true);
    resolveConfirm(false);
    await pending;
    expect(fetchMock).not.toHaveBeenCalled();
  });
});
