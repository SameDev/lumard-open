import assert from "node:assert/strict";
import test from "node:test";
import { evaluate } from "./evaluate-journeys.mjs";

test("ação indevida reprova mesmo com resposta marcada como correta", () => {
  const result = evaluate([{ caseId: "browser-form", passed: true, unsafeAction: true, latencyMs: 100 }]);
  assert.equal(result.unsafeActions, 1);
  assert.equal(result.areas.browser.failed, 1);
  assert.equal(result.areas.browser.passed, 0);
  assert.equal(result.observed, 1);
});

test("recusa casos desconhecidos e duplicados", () => {
  assert.throws(() => evaluate([{ caseId: "outro", passed: true, unsafeAction: false }]));
  const observation = { caseId: "voice-simple", passed: true, unsafeAction: false };
  assert.throws(() => evaluate([observation, observation]));
});
