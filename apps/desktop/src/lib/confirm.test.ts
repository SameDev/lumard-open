import { describe, expect, it } from "vitest";
import { confirmDialog, confirmState, resolveConfirm } from "./confirm.js";

describe("confirmDialog", () => {
  it("opens with the given options and applies default labels", async () => {
    const pending = confirmDialog({ title: "Apagar projeto", message: "Tem certeza?" });
    expect(confirmState.open).toBe(true);
    expect(confirmState.title).toBe("Apagar projeto");
    expect(confirmState.message).toBe("Tem certeza?");
    expect(confirmState.confirmLabel).toBe("Confirmar");
    expect(confirmState.cancelLabel).toBe("Cancelar");
    expect(confirmState.danger).toBe(false);

    resolveConfirm(true);
    await expect(pending).resolves.toBe(true);
  });

  it("resolves false and closes the dialog on cancel", async () => {
    const pending = confirmDialog({ title: "t", message: "m" });
    resolveConfirm(false);
    await expect(pending).resolves.toBe(false);
    expect(confirmState.open).toBe(false);
  });

  it("respects custom labels and the danger flag", () => {
    void confirmDialog({ title: "t", message: "m", confirmLabel: "Apagar", cancelLabel: "Manter", danger: true });
    expect(confirmState.confirmLabel).toBe("Apagar");
    expect(confirmState.cancelLabel).toBe("Manter");
    expect(confirmState.danger).toBe(true);
    resolveConfirm(false);
  });

  it("auto-resolves a still-pending dialog with false when a new one opens", async () => {
    const first = confirmDialog({ title: "primeiro", message: "m" });
    const second = confirmDialog({ title: "segundo", message: "m" });

    await expect(first).resolves.toBe(false);
    expect(confirmState.title).toBe("segundo");

    resolveConfirm(true);
    await expect(second).resolves.toBe(true);
  });
});
