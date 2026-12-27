import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Routine } from "@lumard/contracts";
import { pageError } from "../lib/pageError.js";
import { activity } from "../lib/activity.js";
import { useRoutines } from "./useRoutines.js";

function routine(overrides: Partial<Routine> = {}): Routine {
  return {
    id: "r1",
    name: "Briefing matinã",
    prompt: "Veja minhas tarefas",
    enabled: true,
    dailyAt: null,
    eventTrigger: null,
    lastRunAt: null,
    createdAt: new Date().toISOString(),
    updatedAt: new Date().toISOString(),
    ...overrides
  };
}

function jsonResponse(body: unknown, ok = true) {
  return { ok, json: () => Promise.resolve(body) } as Response;
}

describe("useRoutines", () => {
  beforeEach(() => {
    pageError.value = "";
    activity.value = [];
  });

  it("creates a routine without dailyAt when the field is left blank", async () => {
    const fetchMock = vi.fn().mockResolvedValue(jsonResponse(routine()));
    vi.stubGlobal("fetch", fetchMock);

    const { routineForm, saveRoutine } = useRoutines({ newConversation: vi.fn() });
    routineForm.name = "Briefing matinã";
    routineForm.prompt = "Veja minhas tarefas";
    routineForm.dailyAt = "";
    await saveRoutine();

    const [, init] = fetchMock.mock.calls[0] as [string, RequestInit];
    expect(JSON.parse(init.body as string)).toEqual({ name: "Briefing matinã", prompt: "Veja minhas tarefas" });
    vi.unstubAllGlobals();
  });

  it("includes dailyAt when a schedule is set", async () => {
    const fetchMock = vi.fn().mockResolvedValue(jsonResponse(routine({ dailyAt: "08:00" })));
    vi.stubGlobal("fetch", fetchMock);

    const { routineForm, saveRoutine } = useRoutines({ newConversation: vi.fn() });
    routineForm.name = "Briefing matinã";
    routineForm.prompt = "Veja minhas tarefas";
    routineForm.dailyAt = "08:00";
    await saveRoutine();

    const [, init] = fetchMock.mock.calls[0] as [string, RequestInit];
    expect(JSON.parse(init.body as string)).toEqual({ name: "Briefing matinã", prompt: "Veja minhas tarefas", dailyAt: "08:00" });
    vi.unstubAllGlobals();
  });

  it("toggles enabled and replaces the routine with the server's response", async () => {
    const current = routine({ enabled: true, dailyAt: "08:00" });
    const updated = routine({ enabled: false, dailyAt: "08:00" });
    const fetchMock = vi.fn().mockResolvedValue(jsonResponse(updated));
    vi.stubGlobal("fetch", fetchMock);

    const { routines, toggleRoutineEnabled } = useRoutines({ newConversation: vi.fn() });
    routines.value = [current];
    await toggleRoutineEnabled(current);

    expect(fetchMock).toHaveBeenCalledWith(
      expect.stringContaining("/v1/routines/r1"),
      expect.objectContaining({ method: "PATCH", body: JSON.stringify({ enabled: false }) })
    );
    expect(routines.value[0]).toEqual(updated);
    vi.unstubAllGlobals();
  });

  it("clears the schedule by sending dailyAt: null", async () => {
    const current = routine({ dailyAt: "08:00" });
    const updated = routine({ dailyAt: null });
    const fetchMock = vi.fn().mockResolvedValue(jsonResponse(updated));
    vi.stubGlobal("fetch", fetchMock);

    const { routines, setRoutineSchedule } = useRoutines({ newConversation: vi.fn() });
    routines.value = [current];
    await setRoutineSchedule(current, "");

    expect(fetchMock).toHaveBeenCalledWith(
      expect.stringContaining("/v1/routines/r1"),
      expect.objectContaining({ method: "PATCH", body: JSON.stringify({ dailyAt: null }) })
    );
    expect(routines.value[0]).toEqual(updated);
    vi.unstubAllGlobals();
  });

  it("includes eventTrigger when one is set", async () => {
    const fetchMock = vi.fn().mockResolvedValue(jsonResponse(routine({ eventTrigger: "tool.failed" })));
    vi.stubGlobal("fetch", fetchMock);

    const { routineForm, saveRoutine } = useRoutines({ newConversation: vi.fn() });
    routineForm.name = "Vigia";
    routineForm.prompt = "Avise se algo falhar";
    routineForm.eventTrigger = "tool.failed";
    await saveRoutine();

    const [, init] = fetchMock.mock.calls[0] as [string, RequestInit];
    expect(JSON.parse(init.body as string)).toEqual({ name: "Vigia", prompt: "Avise se algo falhar", eventTrigger: "tool.failed" });
    vi.unstubAllGlobals();
  });

  it("clears the event trigger by sending eventTrigger: null", async () => {
    const current = routine({ eventTrigger: "tool.failed" });
    const updated = routine({ eventTrigger: null });
    const fetchMock = vi.fn().mockResolvedValue(jsonResponse(updated));
    vi.stubGlobal("fetch", fetchMock);

    const { routines, setRoutineEventTrigger } = useRoutines({ newConversation: vi.fn() });
    routines.value = [current];
    await setRoutineEventTrigger(current, "");

    expect(fetchMock).toHaveBeenCalledWith(
      expect.stringContaining("/v1/routines/r1"),
      expect.objectContaining({ method: "PATCH", body: JSON.stringify({ eventTrigger: null }) })
    );
    expect(routines.value[0]).toEqual(updated);
    vi.unstubAllGlobals();
  });
});
