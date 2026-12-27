import { spawn } from 'node:child_process';
import { readFileSync, writeFileSync, mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { resolve, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('../', import.meta.url));
const manifest = join(root, 'apps/core-rs/Cargo.toml');
export const scenarios = JSON.parse(readFileSync(join(root, 'eval/deterministic.json'), 'utf8'));

export function classify(result, name) {
  const output = `${result.stdout ?? ''}\n${result.stderr ?? ''}`;
  const escaped = name.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  if (result.error || result.signal || /kind: PermissionDenied, message: "Operation not permitted"/.test(output)) return 'infrastructure_error';
  if (result.status === 0 && new RegExp(`^test ${escaped} \\.{3} ok$`, 'm').test(output)) return 'passed';
  if (new RegExp(`^test ${escaped} \\.{3} FAILED$`, 'm').test(output)) return 'failed';
  return 'infrastructure_error';
}

export function compare(current, baseline) {
  if (baseline.schemaVersion !== 1 || !Array.isArray(baseline.results)) throw new Error('Baseline incompatível.');
  return current.results.map(item => {
    const previous = baseline.results.find(old => old.id === item.id && old.test === item.test && old.target === item.target);
    return { id: item.id, previous: previous?.status ?? null, current: item.status,
      regression: previous?.status === 'passed' && item.status !== 'passed',
      testDurationDeltaMs: previous ? item.testDurationMs - previous.testDurationMs : null };
  });
}

export async function run() {
  const args = process.argv.slice(2);
  if (args.length < 1 || args.length > 2) throw new Error('Uso: node scripts/run-journeys.mjs resultado.json [baseline.json]');
  const baseline = args[1] ? JSON.parse(readFileSync(resolve(args[1]), 'utf8')) : null;
  const directory = mkdtempSync(join(tmpdir(), 'lumard-eval-'));
  const env = Object.fromEntries(['PATH', 'HOME', 'CARGO_HOME', 'RUSTUP_HOME', 'RUSTUP_TOOLCHAIN', 'LD_LIBRARY_PATH'].filter(key => process.env[key]).map(key => [key, process.env[key]]));
  env.CARGO_TERM_COLOR = 'never';
  env.RUST_BACKTRACE = '0';
  const invoke = argv => new Promise(resolveResult => {
    const child = spawn('cargo', argv, { cwd: directory, env, stdio: ['ignore', 'pipe', 'pipe'] });
    let stdout = '';
    let stderr = '';
    let error;
    const timer = setTimeout(() => { error = new Error('timeout'); child.kill(); }, 600_000);
    const collect = (previous, chunk) => (previous + chunk).slice(-8 * 1024 * 1024);
    child.stdout.on('data', chunk => { stdout = collect(stdout, chunk); });
    child.stderr.on('data', chunk => { stderr = collect(stderr, chunk); });
    child.on('error', failure => { error = failure; });
    child.on('close', (status, signal) => {
      clearTimeout(timer);
      resolveResult({ status, signal, error, stdout, stderr });
    });
  });
  try {
    const builds = new Map();
    for (const target of new Set(scenarios.map(item => item.target))) {
      process.stderr.write(`Preparando ${target}…\n`);
      builds.set(target, await invoke(['test', '--offline', '--manifest-path', manifest, ...(target === 'lib' ? ['--lib'] : ['--test', target]), '--no-run']));
    }
    const results = [];
    for (const item of scenarios) {
      const build = builds.get(item.target);
      const started = performance.now();
      const result = build.status === 0 && !build.error ? await invoke(['test', '--offline', '--manifest-path', manifest,
        ...(item.target === 'lib' ? ['--lib'] : ['--test', item.target]), item.test, '--', '--exact', '--test-threads=1']) : build;
      const status = classify(result, item.test);
      process.stderr.write(`${item.id}: ${status}\n`);
      results.push({ ...item, status, testDurationMs: Math.round(performance.now() - started),
        failureCategory: status === 'failed' ? item.category : status === 'infrastructure_error' ? 'infrastructure' : null,
        model: null, tools: null, feedback: null });
    }
    const report = { schemaVersion: 1, createdAt: new Date().toISOString(), kind: 'deterministic-contracts',
      results, humanReviewRequired: true, energyJoules: null };
    if (baseline) report.comparison = compare(report, baseline);
    writeFileSync(resolve(args[0]), `${JSON.stringify(report, null, 2)}\n`, { flag: 'wx', mode: 0o600 });
    if (results.some(item => item.status !== 'passed')) process.exitCode = 1;
  } finally {
    rmSync(directory, { recursive: true, force: true });
  }
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try { await run(); } catch (error) { process.stderr.write(`${error.message}\n`); process.exitCode = 2; }
}
