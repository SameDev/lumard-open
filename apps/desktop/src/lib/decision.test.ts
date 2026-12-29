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
  it("says what will happen and still lists every argument untouched", () => {
    expect(readDecision('Confirmar task.create: {"title":"revisar","tags":["a"],"priority":"high"}', "task.create")).toEqual({
      title: 'Criar a tarefa "revisar"?', warning: "",
      fields: [{ name: "Título", value: "revisar" }, { name: "tags", value: '["a"]' }, { name: "Prioridade", value: "high" }]
    });
  });

  it("reads the description the Core writes in English", () => {
    expect(readDecision('⚠️ Requested after reading external content. Confirm git.push: {"branch":"main"}', "git.push")).toEqual({
      title: readDecision('Confirmar git.push: {"branch":"main"}', "git.push").title,
      warning: "Requested after reading external content.",
      fields: [{ name: "branch", value: "main" }]
    });
  });

  it("keeps long or multi-line values out of the headline", () => {
    const title = "a".repeat(61);
    expect(readDecision(`Confirmar task.create: ${JSON.stringify({ title })}`, "task.create")).toEqual({ title: "Criar uma tarefa?", warning: "", fields: [{ name: "Título", value: title }] });
    expect(readDecision(`Confirmar task.create: ${JSON.stringify({ title: "a\nb" })}`, "task.create").title).toBe("Criar uma tarefa?");
  });

  it("names the real tool when it does not know it, and keeps the external content warning", () => {
    expect(readDecision("⚠️ Pedido após ler conteúdo externo nesta resposta. Confirmar git.push", "git.push")).toEqual({ title: "Executar git.push?", warning: "Pedido após ler conteúdo externo nesta resposta.", fields: [] });
    expect(readDecision("Confirmar constructor", "constructor").title).toBe("Executar constructor?");
  });

  it("separates actions that share a tool", () => {
    expect(readDecision('Confirmar power.action: {"action":"poweroff"}', "power.action").title).toBe("Desligar este computador?");
    expect(readDecision('Confirmar power.action: {"action":"reboot"}', "power.action").title).toBe("Reiniciar este computador?");
    expect(readDecision('Confirmar power.action: {"action":"toString"}', "power.action").title).toBe("Mudar a energia deste computador?");
  });

  it("shows a clipped payload raw instead of guessing, and other descriptions as they came", () => {
    expect(readDecision('Confirmar filesystem.write_file: {"path":"/a…', "filesystem.write_file")).toEqual({ title: "Gravar um arquivo?", warning: "", fields: [{ name: "Pedido (pode estar cortado)", value: '{"path":"/a…' }] });
    expect(readDecision("Encerrar o processo 42", "process.kill").title).toBe("Encerrar o processo 42");
  });
});
