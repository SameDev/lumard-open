import { afterEach, describe, expect, it, vi } from "vitest";
import type { Confirmation, InfraContainer, InfraSource } from "@lumard/contracts";
import { actionDescription, actionsFor, formatBytes, formatPercent, formatRate, nextSample, pendingFor, usagePercent, killDescription, removeDescription, elapsedLabel } from "./useInfra.js";
import { useLanguage } from "../i18n/index.js";

vi.stubGlobal("localStorage", { getItem: () => null, setItem: () => undefined });

const container = (overrides: Partial<InfraContainer>): InfraContainer => ({
  id: "abc",
  name: "db",
  image: "postgres",
  state: "running",
  status: "Up",
  cpuPercent: null,
  memoryBytes: null,
  ports: [],
  controllable: true,
  ...overrides
});

const source = (rx: number | null, tx: number | null, cpu: number | null): InfraSource => ({
  id: "docker",
  label: "Docker local",
  online: true,
  error: null,
  containers: [],
  host: { cpuPercent: cpu, temperatureCelsius: null, memoryUsedBytes: 1, memoryTotalBytes: 2, diskUsedBytes: null, diskTotalBytes: null, netRxBytes: rx, netTxBytes: tx, uptimeSeconds: null }
});

describe("useInfra helpers", () => {
  it("formats bytes and rates in pt-BR", () => {
    expect(formatBytes(512)).toBe("512 B");
    expect(formatBytes(1536)).toBe("1,5 KB");
    expect(formatBytes(5 * 1024 ** 3)).toBe("5,0 GB");
    expect(formatPercent(23.04)).toBe("23,0%");
    expect(formatRate(null)).toBe("—");
    expect(formatRate(2048)).toBe("2,0 KB/s");
  });

  it("computes usage percent within bounds", () => {
    expect(usagePercent(25, 100)).toBe(25);
    expect(usagePercent(5, 0)).toBeNull();
    expect(usagePercent(null, 10)).toBeNull();
    expect(usagePercent(500, 100)).toBe(100);
  });

  it("derives network rates from consecutive counters", () => {
    const first = nextSample(null, 1_000, source(1_000, 500, 10));
    expect(first.rxRate).toBeNull();
    const second = nextSample({ at: 1_000, rx: 1_000, tx: 500 }, 3_000, source(5_000, 1_500, 20));
    expect(second.rxRate).toBe(2_000);
    expect(second.txRate).toBe(500);
    expect(second.cpu).toBe(20);
    expect(nextSample({ at: 1_000, rx: 9_000, tx: 0 }, 2_000, source(1_000, 0, null)).rxRate).toBe(0);
  });

  it("offers actions by container state and control", () => {
    expect(actionsFor(container({ state: "running" }))).toEqual(["restart", "stop"]);
    expect(actionsFor(container({ state: "stopped" }))).toEqual(["start"]);
    expect(actionsFor(container({ controllable: false }))).toEqual([]);
  });

  it("finds the pending confirmation of a container by its description", () => {
    const pending: Confirmation = {
      id: "c1", toolName: "infra.container_action", description: actionDescription("stop", "db", "Docker local"), risk: "write",
      channel: "desktop", expiresAt: "2099-01-01T00:00:00Z", confirmedAt: null, rejectedAt: null, confirmedBy: null, status: "pending"
    };
    expect(pendingFor([pending], container({}), "Docker local")?.id).toBe("c1");
    expect(pendingFor([pending], container({ name: "other" }), "Docker local")).toBeUndefined();
    expect(pendingFor([{ ...pending, status: "rejected" }], container({}), "Docker local")).toBeUndefined();
  });
});

describe("process and removal helpers", () => {
  afterEach(() => useLanguage().setLanguage("pt-BR"));

  it("asks for the action in the language of the app", () => {
    useLanguage().setLanguage("en");
    expect(actionDescription("restart", "db", "Docker local")).toBe("Restart the container db (Docker local)");
    expect(killDescription("node", 4242)).toBe("End the process node (PID 4242)");
  });

  it("describes the dangerous actions the way the pending cards are matched", () => {
    expect(removeDescription("redis", "Docker local")).toBe("Excluir o container redis (Docker local)");
    expect(killDescription("node", 4242)).toBe("Encerrar o processo node (PID 4242)");
  });

  it("formats elapsed time compactly", () => {
    expect(elapsedLabel(42)).toBe("42s");
    expect(elapsedLabel(300)).toBe("5min");
    expect(elapsedLabel(7_500)).toBe("2h 5min");
    expect(elapsedLabel(200_000)).toBe("2d");
  });
});
