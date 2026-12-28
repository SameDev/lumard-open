// Tells Lumard what this OpenCode (1.x) is doing: one small file per event in
// $XDG_RUNTIME_DIR/lumard-agents, only on this machine. Installed and removed
// from Lumard's "Agentes" page.
import { existsSync, writeFileSync } from "node:fs";

const folder = `${process.env.XDG_RUNTIME_DIR ?? ""}/lumard-agents`;

function signal(event, payload) {
  try {
    if (!process.env.XDG_RUNTIME_DIR || !existsSync(folder)) return;
    writeFileSync(`${folder}/${process.pid}.${event}`, payload ? JSON.stringify(payload) : "", { mode: 0o600 });
  } catch {
    // OpenCode must never notice that Lumard is not there.
  }
}

export const LumardAgents = async () => {
  const subagents = new Set();
  const questions = new Set();
  signal("start");

  return {
    "chat.message": async (input, output) => {
      if (subagents.has(input.sessionID)) return;
      const prompt = output.parts.filter((part) => part.type === "text" && !part.synthetic).map((part) => part.text).join(" ");
      signal("prompt", { prompt });
    },
    "tool.execute.after": async () => {
      if (questions.size === 0) signal("tool");
    },
    event: async ({ event }) => {
      const data = event.properties ?? {};
      if (event.type === "session.created" && data.info?.parentID) subagents.add(data.info.id);
      if (event.type === "permission.asked") {
        questions.add(data.id);
        signal("ask", { tool_name: data.permission });
      }
      if (event.type === "question.asked") {
        questions.add(data.id);
        signal("ask", { message: data.questions?.[0]?.question });
      }
      if (["permission.replied", "question.replied", "question.rejected"].includes(event.type)) {
        questions.delete(data.requestID);
        if (questions.size === 0) signal("tool");
      }
      if (event.type === "session.idle" && !subagents.has(data.sessionID)) {
        questions.clear();
        signal("done");
      }
    },
  };
};
