import { describe, expect, it } from "vitest";
import { decisionSize, expiryText, readDecision } from "./decision.js";

describe("decisionSize", () => {
  it("shrinks the headline as the description grows", () => {
    expect(decisionSize("Enviar frete-regional para o GitHub")).toBe("short");
    expect(decisionSize("a".repeat(100))).toBe("medium");
    expect(decisionSize("a".repeat(200))).toBe("long");
    expect(decisionSize(`${"a".repeat(60)}\nsegunda linha`)).toBe("long");
  });
});

describe("expiryText", () => {
  const now = Date.parse("2026-12-29T14:00:00Z");
  it("counts minutes, then hours, and admits when it is over", () => {
    expect(expiryText("2026-12-29T14:04:10Z", now)).toBe("Expira em 5 min");
    expect(expiryText("2026-12-29T17:00:00Z", now)).toBe("Expira em 3 h");
    expect(expiryText("2026-12-29T13:59:00Z", now)).toBe("O prazo para decidir acabou");
    expect(expiryText("", now)).toBe("");
  });
});

describe("readDecision", () => {
  it("lists every argument the Core sent", () => {
    expect(readDecision('Confirmar task.create: {"title":"revisar","tags":["a"],"priority":1}', "task.create")).toEqual({
      title: "Executar task.create?", warning: "",
      fields: [{ name: "title", value: "revisar" }, { name: "tags", value: '["a"]' }, { name: "priority", value: "1" }]
    });
  });

  it("keeps the external content warning", () => {
    expect(readDecision("⚠️ Pedido após ler conteúdo externo nesta resposta. Confirmar git.push", "git.push")).toEqual({ title: "Executar git.push?", warning: "Pedido após ler conteúdo externo nesta resposta.", fields: [] });
  });

  it("shows a clipped or unknown description raw instead of guessing", () => {
    expect(readDecision('Confirmar file.write: {"path":"/a…', "file.write").title).toBe('Confirmar file.write: {"path":"/a…');
    expect(readDecision("Encerrar o processo 42", "process.kill").title).toBe("Encerrar o processo 42");
  });
});
