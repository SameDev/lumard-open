import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { fileURLToPath, pathToFileURL } from "node:url";
import { createMockClient, createSnapClient, isFatal } from "./snapClient.mjs";

const concurrency = 4;

export async function mapLimited(items, limit, task) {
  const results = new Array(items.length);
  let next = 0;
  await Promise.all(
    Array.from({ length: Math.min(limit, items.length) }, async () => {
      while (next < items.length) {
        const index = next++;
        results[index] = await task(items[index]);
      }
    }),
  );
  return results;
}

export function readRows(paths) {
  return paths.flatMap((path) =>
    readFileSync(path, "utf8")
      .split("\n")
      .filter((line) => line.trim())
      .map((line) => JSON.parse(line)),
  );
}

export async function evaluate(rows, classify) {
  const heads = ["intent", "tier", "sensitivity"];
  const totals = Object.fromEntries(heads.map((head) => [head, { right: 0, total: 0 }]));
  const disagreements = [];
  const predictions = await mapLimited(rows, concurrency, (row) => classify(row.text));
  rows.forEach((row, index) => {
    const expected = { intent: row.label, tier: row.tier, sensitivity: row.sensitivity };
    for (const head of heads) {
      if (!expected[head]) continue;
      totals[head].total += 1;
      if (predictions[index][head].label === expected[head]) totals[head].right += 1;
      else
        disagreements.push({
          text: row.text,
          head,
          expected: expected[head],
          snap: predictions[index][head].label,
          confidence: predictions[index][head].confidence,
        });
    }
  });
  return { totals, disagreements };
}

export function deriveTierMap(rows) {
  const counts = {};
  for (const row of rows) {
    if (!row.tier) continue;
    counts[row.label] ??= {};
    counts[row.label][row.tier] = (counts[row.label][row.tier] ?? 0) + 1;
  }
  const fixed = {};
  for (const [intent, tiers] of Object.entries(counts)) {
    const names = Object.keys(tiers);
    if (names.length === 1) fixed[intent] = names[0];
  }
  return fixed;
}

export async function labelPhrases(phrases, classify, minConfidence, tierByIntent) {
  const unique = [...new Set(phrases.map((phrase) => phrase.trim()).filter(Boolean))];
  const predictions = await mapLimited(unique, concurrency, (text) => classify(text));
  return unique.map((text, index) => {
    const prediction = predictions[index];
    const intent = prediction.intent.label;
    const ruleTier = tierByIntent[intent];
    const confidence = ruleTier ? prediction.intent.confidence : Math.min(prediction.intent.confidence, prediction.tier.confidence);
    return {
      text,
      label: intent,
      tier: ruleTier ?? prediction.tier.label,
      tierSource: ruleTier ? "rule" : "snap",
      snapConfidence: confidence,
      lowConfidence: confidence < minConfidence,
      reviewStatus: "pending",
    };
  });
}

function parseArgs(argv) {
  const args = { data: [], mock: false, minConfidence: 0.7 };
  for (let index = 0; index < argv.length; index += 1) {
    const flag = argv[index];
    if (flag === "--mock") args.mock = true;
    else if (flag === "--data") args.data.push(argv[++index]);
    else if (flag === "--input") args.input = argv[++index];
    else if (flag === "--out") args.out = argv[++index];
    else if (flag === "--min-confidence") args.minConfidence = Number(argv[++index]);
    else throw new Error(`argumento desconhecido: ${flag}`);
  }
  return args;
}

const rootEnvPath = fileURLToPath(new URL("../../../.env", import.meta.url));

function loadRootEnv() {
  if (process.env.SUBQ_API_KEY || !existsSync(rootEnvPath)) return;
  process.loadEnvFile(rootEnvPath);
}

function buildClient(mock) {
  if (mock) return createMockClient();
  loadRootEnv();
  const apiKey = process.env.SUBQ_API_KEY;
  if (!apiKey) throw new Error("Defina SUBQ_API_KEY (ou use --mock).");
  return createSnapClient({ apiKey, baseUrl: process.env.SUBQ_BASE_URL || undefined });
}

async function main() {
  const mode = process.argv[2];
  const args = parseArgs(process.argv.slice(3));
  const classify = buildClient(args.mock);
  if (mode === "eval" && args.data.length) {
    const { totals, disagreements } = await evaluate(readRows(args.data), classify);
    for (const [head, { right, total }] of Object.entries(totals)) {
      console.log(`${head}: ${right}/${total}${total ? ` (${((100 * right) / total).toFixed(1)}%)` : ""}`);
    }
    for (const item of disagreements) {
      console.log(`  [${item.head}] "${item.text}" esperado=${item.expected} snap=${item.snap} conf=${item.confidence}`);
    }
    return;
  }
  if (mode === "label" && args.input && args.out) {
    const phrases = readFileSync(args.input, "utf8").split("\n");
    if (!args.data.length) throw new Error("label precisa de --data com os dados rotulados para deduzir o tier pela intent.");
    const rows = await labelPhrases(phrases, classify, args.minConfidence, deriveTierMap(readRows(args.data)));
    writeFileSync(args.out, rows.map((row) => JSON.stringify(row)).join("\n") + "\n");
    console.log(`${rows.length} frases rotuladas como pending em ${args.out}; ${rows.filter((row) => row.lowConfidence).length} com baixa confiança.`);
    return;
  }
  console.error("uso:\n  snapLabel.mjs eval --data F [--data F…] [--mock]\n  snapLabel.mjs label --data F [--data F…] --input frases.txt --out saida.jsonl [--min-confidence 0.7] [--mock]");
  process.exit(2);
}

if (import.meta.url === pathToFileURL(process.argv[1]).href) {
  main().catch((error) => {
    console.error(isFatal(error) ? `A API recusou o pedido (${error.status}): ${error.message}` : error.message);
    process.exit(1);
  });
}
