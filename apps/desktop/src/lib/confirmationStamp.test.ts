import { describe, expect, it } from "vitest";
import type { Confirmation } from "@lumard/contracts";
import { confirmationForMessage } from "./confirmationStamp.js";

function confirmation(partial: Partial<Confirmation>): Confirmation {
  return { id: "c1", toolName: "task.create", description: "Criar tarefa", risk: "write", channel: "desktop", expiresAt: "2026-10-07T16:09:00.000Z", confirmedAt: null, rejectedAt: null, confirmedBy: null, status: "pending", ...partial };
}

describe("confirmationForMessage", () => {
  const note = "Preparei o registro. Nota: task.create ainda está aguardando sua confirmação antes de ser executada.";

  it("finds the confirmation created alongside the entry", () => {
    const found = confirmationForMessage(note, "2026-10-07T16:04:10.000Z", [confirmation({ status: "confirmed", confirmedAt: "2026-10-07T16:05:00.000Z" })]);
    expect(found?.status).toBe("confirmed");
  });

  it("recognizes the note written in English", () => {
    const english = "Note: task.create is still waiting for your confirmation before running.";
    expect(confirmationForMessage(english, "2026-10-07T16:04:10.000Z", [confirmation({})])?.id).toBe("c1");
  });

  it("ignores entries that announce nothing and confirmations from another time", () => {
    expect(confirmationForMessage("Tudo certo.", "2026-10-07T16:04:10.000Z", [confirmation({})])).toBeNull();
    expect(confirmationForMessage(note, "2026-10-07T18:00:00.000Z", [confirmation({})])).toBeNull();
  });
});
