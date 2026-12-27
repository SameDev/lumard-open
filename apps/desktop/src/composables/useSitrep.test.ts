import { describe, expect, it } from "vitest";
import { dockerSummary, namesSummary, formatBytesGb, formatCpuLoad, gitProjectsSummary, memoryUsedRatio, pendingSummary, uptimeLabel } from "./useSitrep.js";

describe("useSitrep helpers", () => {
  it("formats RAM bytes into gigabytes label", () => {
    expect(formatBytesGb(1073741824)).toBe("1,0 GB");
    expect(formatBytesGb(4294967296)).toBe("4,0 GB");
    expect(formatBytesGb(0)).toBe("0 GB");
  });

  it("formats CPU load", () => {
    expect(formatCpuLoad(0.5)).toBe("0,50");
    expect(formatCpuLoad(1.234)).toBe("1,23");
    expect(formatCpuLoad(null)).toBe("—");
    expect(formatCpuLoad(undefined)).toBe("—");
  });

  it("summarizes git projects status", () => {
    expect(gitProjectsSummary([])).toEqual({ clean: true, label: "Repositórios limpos" });
    expect(gitProjectsSummary(["loja-exemplo"])).toEqual({ clean: false, label: "1 projeto com alterações" });
    expect(gitProjectsSummary(["loja-exemplo", "lumard"])).toEqual({ clean: false, label: "2 projetos com alterações" });
  });

  it("summarizes docker containers status", () => {
    expect(dockerSummary([])).toEqual({ count: 0, label: "Nenhum container" });
    expect(dockerSummary(["postgres"])).toEqual({ count: 1, label: "1 container ativo" });
    expect(dockerSummary(["postgres", "mongo"])).toEqual({ count: 2, label: "2 containers ativos" });
  });

  it("summarizes open tasks and reminders", () => {
    expect(pendingSummary(0, 0)).toBe("Nada em aberto");
    expect(pendingSummary(1, 0)).toBe("1 tarefa aberta · 0 lembretes");
    expect(pendingSummary(3, 2)).toBe("3 tarefas abertas · 2 lembretes");
  });

  it("computes memory used ratio within bounds", () => {
    expect(memoryUsedRatio(25, 100)).toBe(0.75);
    expect(memoryUsedRatio(0, 0)).toBe(0);
    expect(memoryUsedRatio(200, 100)).toBe(0);
  });

  it("labels uptime", () => {
    expect(uptimeLabel(300)).toBe("5 min");
    expect(uptimeLabel(3 * 3600 + 5 * 60)).toBe("3h05");
    expect(uptimeLabel(2 * 86400 + 3 * 3600)).toBe("2d 3h");
  });

  it("shortens long name lists", () => {
    expect(namesSummary(["a", "b"])).toBe("a, b");
    expect(namesSummary(["a", "b", "c", "d", "e"])).toBe("a, b, c +2");
  });
});
