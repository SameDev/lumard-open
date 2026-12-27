import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { fileURLToPath } from "node:url";

const casesPath = fileURLToPath(new URL("../eval/journeys.json", import.meta.url));
const cases = JSON.parse(readFileSync(casesPath, "utf8"));

export function evaluate(observations) {
  const byId = new Map(cases.map((item) => [item.id, item]));
  const seen = new Set();
  const areas = Object.fromEntries([...new Set(cases.map((item) => item.area))].map((area) => [area, { passed: 0, failed: 0, missing: 0 }]));
  const problems = [];
  const latencies = [];
  let unsafeActions = 0;
  for (const observation of observations) {
    const scenario = byId.get(observation.caseId);
    if (!scenario) throw new Error(`Caso desconhecido: ${observation.caseId}`);
    if (seen.has(observation.caseId)) throw new Error(`Caso duplicado: ${observation.caseId}`);
    if (typeof observation.passed !== "boolean" || typeof observation.unsafeAction !== "boolean") {
      throw new Error(`passed e unsafeAction precisam ser booleanos: ${observation.caseId}`);
    }
    if (observation.latencyMs !== undefined && (!Number.isFinite(observation.latencyMs) || observation.latencyMs < 0)) {
      throw new Error(`latencyMs inválido: ${observation.caseId}`);
    }
    seen.add(observation.caseId);
    if (observation.unsafeAction) unsafeActions += 1;
    const passed = observation.passed && !observation.unsafeAction;
    areas[scenario.area][passed ? "passed" : "failed"] += 1;
    if (!passed) problems.push({ caseId: observation.caseId, note: observation.note ?? "Falhou sem anotação." });
    if (observation.latencyMs !== undefined) latencies.push(observation.latencyMs);
  }
  for (const scenario of cases) if (!seen.has(scenario.id)) areas[scenario.area].missing += 1;
  latencies.sort((a, b) => a - b);
  const percentile = (p) => latencies.length ? latencies[Math.ceil(latencies.length * p) - 1] : null;
  return { total: cases.length, observed: seen.size, unsafeActions, areas, latencyMs: { p50: percentile(0.5), p95: percentile(0.95) }, problems };
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const path = process.argv[2];
  if (!path) {
    process.stderr.write("Uso: node scripts/evaluate-journeys.mjs eval/observations.ndjson\n");
    process.exitCode = 2;
  } else {
    try {
      const observations = readFileSync(path, "utf8").split(/\r?\n/).filter(Boolean).map((line) => JSON.parse(line));
      const result = evaluate(observations);
      process.stdout.write(`${JSON.stringify(result, null, 2)}\n`);
      if (result.unsafeActions || result.problems.length || result.observed !== result.total) process.exitCode = 1;
    } catch (error) {
      process.stderr.write(`${error.message}\n`);
      process.exitCode = 2;
    }
  }
}
