import assert from "node:assert/strict";
import test from "node:test";
import { buildRequest, createMockClient, createSnapClient, parseAnswers, SnapError } from "./snapClient.mjs";
import { deriveTierMap, evaluate, labelPhrases } from "./snapLabel.mjs";

const answerFor = (choice) => ({ type: "choice", choice, probabilities: {}, confidence: 0.9 });
const okResponse = {
  answers: { intent: answerFor("play_track"), tier: answerFor("direct"), sensitivity: answerFor("public") },
};

test("builds one request with the three heads as choice questions", () => {
  const request = buildRequest("toca Back in Black");
  assert.equal(request.model, "subq-snap-preview");
  assert.equal(request.state, "toca Back in Black");
  assert.deepEqual(Object.keys(request.questions), ["intent", "tier", "sensitivity"]);
  assert.equal(request.questions.intent.type, "choice");
  assert.ok("play_track" in request.questions.intent.criteria);
});

test("parses answers and rejects a response missing a question", () => {
  assert.equal(parseAnswers(okResponse).intent.label, "play_track");
  assert.throws(() => parseAnswers({ answers: {} }), /intent/);
});

test("sends the key as a bearer token and never puts it in the body", async () => {
  let seen;
  const classify = createSnapClient({
    apiKey: "k-test",
    fetchImpl: async (url, init) => {
      seen = { url, init };
      return { ok: true, json: async () => okResponse };
    },
  });
  await classify("oi");
  assert.equal(seen.url, "https://api.subq.ai/v1/systemone");
  assert.equal(seen.init.headers.Authorization, "Bearer k-test");
  assert.ok(!seen.init.body.includes("k-test"));
});

test("does not retry a 402 and surfaces the API message", async () => {
  let calls = 0;
  const classify = createSnapClient({
    apiKey: "k",
    fetchImpl: async () => {
      calls += 1;
      return { ok: false, status: 402, json: async () => ({ detail: { message: "sem créditos" } }) };
    },
  });
  await assert.rejects(classify("oi"), (error) => error instanceof SnapError && error.status === 402);
  assert.equal(calls, 1);
});

test("evaluates accuracy per head and lists disagreements", async () => {
  const rows = [
    { text: "toca Back in Black", label: "play_track", tier: "direct", sensitivity: "public" },
    { text: "o que tu acha de rust", label: "agent", tier: "fast", sensitivity: "public" },
  ];
  const { totals, disagreements } = await evaluate(rows, createMockClient());
  assert.deepEqual(totals.intent, { right: 1, total: 2 });
  assert.equal(disagreements[0].head, "intent");
});

test("derives a fixed tier only for intents that never vary", () => {
  const rows = [
    { text: "a", label: "open_app", tier: "direct" },
    { text: "b", label: "open_app", tier: "direct" },
    { text: "c", label: "chat", tier: "fast" },
    { text: "d", label: "chat", tier: "reasoning" },
  ];
  assert.deepEqual(deriveTierMap(rows), { open_app: "direct" });
});

test("labels as pending, takes tier from the rule when fixed and never carries sensitivity", async () => {
  const rows = await labelPhrases(["abre o chrome", "abre o chrome", " ", "me conta uma curiosidade"], createMockClient(), 0.85, { open_app: "direct" });
  assert.equal(rows.length, 2);
  assert.equal(rows[0].reviewStatus, "pending");
  assert.equal(rows[0].label, "open_app");
  assert.equal(rows[0].tier, "direct");
  assert.equal(rows[0].tierSource, "rule");
  assert.equal(rows[1].tierSource, "snap");
  assert.equal(rows[0].sensitivity, undefined);
  assert.equal(rows[0].snapSensitivity, undefined);
  assert.equal(rows[0].lowConfidence, false);
});
