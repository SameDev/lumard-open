import { spawn } from "node:child_process";
import { mkdtemp, readFile, rm } from "node:fs/promises";
import { createServer } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createInterface } from "node:readline/promises";
import { pathToFileURL } from "node:url";

export function githubPullUrl(raw) {
  let url;
  try { url = new URL(raw); } catch { return null; }
  if (url.protocol !== "https:" || url.hostname !== "github.com" || url.username || url.password || url.port) return null;
  if (!/^\/[A-Za-z0-9_.-]+\/[A-Za-z0-9_.-]+\/pull\/[1-9]\d*\/?$/.test(url.pathname)) return null;
  url.search = "";
  url.hash = "";
  return url.toString();
}

async function freePort() {
  const server = createServer();
  await new Promise((resolve, reject) => { server.once("error", reject); server.listen(0, "127.0.0.1", resolve); });
  const port = server.address().port;
  await new Promise((resolve) => server.close(resolve));
  return port;
}

async function driverRequest(base, path, method = "GET", body) {
  const timeoutMs = method === "POST" && path.endsWith("/url") ? 60_000 : 15_000;
  const response = await fetch(`${base}${path}`, {
    method,
    headers: { "content-type": "application/json" },
    body: body === undefined ? undefined : JSON.stringify(body),
    signal: AbortSignal.timeout(timeoutMs)
  });
  const json = await response.json();
  if (!response.ok || json.value?.error) throw new Error(json.value?.message ?? `ChromeDriver respondeu ${response.status}`);
  return json.value;
}

async function waitForDriver(base, child, getSpawnError) {
  for (let attempt = 0; attempt < 60; attempt += 1) {
    if (getSpawnError()) throw new Error(`ChromeDriver não iniciou: ${getSpawnError().message}`);
    if (child.exitCode !== null) throw new Error(`ChromeDriver encerrou com código ${child.exitCode}`);
    try { await driverRequest(base, "/status"); return; } catch { await new Promise((resolve) => setTimeout(resolve, 100)); }
  }
  throw new Error("ChromeDriver não iniciou em seis segundos.");
}

const SNAPSHOT = `const title = document.querySelector('h1[data-component="Heading"]')?.innerText?.replace(/\\s+- #\\d+\\s*$/, '').trim() || document.title;
const description = document.querySelector('[data-testid="pull-request-body"], .js-comment-body')?.innerText?.trim() || '';
return {url: location.href, title: title.slice(0, 300), description: description.slice(0, 5000)};`;

const FILES = `if (![arguments[0] + '/changes', arguments[0] + '/files'].includes(location.origin + location.pathname)) return {ok:false, reason:'A página de alterações mudou para ' + location.origin + location.pathname};
const modern = [...document.querySelectorAll('[data-testid="diff-content"] h3 code')].map(el => el.textContent.replace(/[\\u200e\\u200f]/g, '').trim());
const classic = [...document.querySelectorAll('[data-path]')].map(el => el.getAttribute('data-path'));
const files = [...new Set((modern.length ? modern : classic).filter(path => path && !path.includes('{{')))].slice(0, 80);
return {ok:true, files};`;

const PREPARE = `const buttons = [...document.querySelectorAll('button')].filter(el => /^(review changes|revisar alterações)$/i.test(el.innerText.trim()));
if (buttons.length !== 1) return {ok:false, reason:'Não encontrei um único botão de revisão.'};
buttons[0].click();
return {ok:true};`;

const FILL = `if (location.origin + location.pathname.replace(/\\/$/, '') !== arguments[1]) return {ok:false, reason:'A página mudou antes do preenchimento.'};
const candidates = [...document.querySelectorAll('textarea')].filter(el => el.offsetParent !== null && !el.disabled && !el.readOnly);
const exact = candidates.filter(el => el.name === 'pull_request_review[body]');
const labeled = candidates.filter(el => /review|revis/i.test([el.id, el.placeholder, el.getAttribute('aria-label')].join(' ')));
const matches = exact.length ? exact : labeled;
if (matches.length !== 1) return {ok:false, reason:'Campo de revisão não encontrado de forma inequívoca.'};
const field = matches[0];
const setter = Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value').set;
setter.call(field, arguments[0]);
field.dispatchEvent(new Event('input', {bubbles:true}));
field.dispatchEvent(new Event('change', {bubbles:true}));
return {ok:true, length:field.value.length};`;

export async function run(url, draftFile) {
  const target = githubPullUrl(url);
  if (!target) throw new Error("Use uma URL HTTPS de pull request em github.com/owner/repo/pull/número.");
  const draft = draftFile ? (await readFile(draftFile, "utf8")).trim() : "";
  if (draftFile && (!draft || draft.length > 20_000)) throw new Error("O rascunho deve ter entre 1 e 20.000 caracteres.");
  const directory = await mkdtemp(join(tmpdir(), "lumard-github-review-"));
  const port = await freePort();
  const base = `http://127.0.0.1:${port}`;
  const child = spawn("chromedriver", [`--port=${port}`, "--allowed-ips=127.0.0.1"], { stdio: "ignore" });
  let spawnError;
  child.on("error", (error) => { spawnError = error; });
  const input = createInterface({ input: process.stdin, output: process.stdout });
  let sessionId;
  try {
    await waitForDriver(base, child, () => spawnError);
    const session = await driverRequest(base, "/session", "POST", { capabilities: { alwaysMatch: { browserName: "chrome", pageLoadStrategy: "eager", "goog:chromeOptions": { args: [`--user-data-dir=${directory}`, "--no-first-run", "--no-default-browser-check"] } } } });
    sessionId = session.sessionId;
    if (!sessionId) throw new Error("ChromeDriver não devolveu uma sessão.");
    const path = `/session/${encodeURIComponent(sessionId)}`;
    await driverRequest(base, `${path}/url`, "POST", { url: target });
    await input.question("Faça login no GitHub na janela, se necessário, e pressione Enter para ler o PR. ");
    const snapshot = await driverRequest(base, `${path}/execute/sync`, "POST", { script: SNAPSHOT, args: [] });
    if (githubPullUrl(snapshot.url) !== target) throw new Error(`A página saiu do PR solicitado para ${new URL(snapshot.url).origin}${new URL(snapshot.url).pathname}; operação interrompida.`);
    await driverRequest(base, `${path}/url`, "POST", { url: `${target.replace(/\/$/, "")}/files` });
    let fileSnapshot;
    for (let attempt = 0; attempt < 25; attempt += 1) {
      fileSnapshot = await driverRequest(base, `${path}/execute/sync`, "POST", { script: FILES, args: [target.replace(/\/$/, "")] });
      if (!fileSnapshot.ok) throw new Error(fileSnapshot.reason);
      if (fileSnapshot.files.length) break;
      await new Promise((resolve) => setTimeout(resolve, 200));
    }
    if (!fileSnapshot.files.length) throw new Error("A lista de arquivos alterados não apareceu.");
    snapshot.files = fileSnapshot.files;
    await driverRequest(base, `${path}/url`, "POST", { url: target });
    process.stdout.write(`${JSON.stringify(snapshot, null, 2)}\n`);
    if (draft) {
      await input.question("Confira o PR. Pressione Enter para preencher o rascunho sem enviar. ");
      const current = await driverRequest(base, `${path}/url`);
      if (githubPullUrl(current) !== target) throw new Error("A página mudou; rascunho não preenchido.");
      const opened = await driverRequest(base, `${path}/execute/sync`, "POST", { script: PREPARE, args: [] });
      if (!opened.ok) throw new Error(opened.reason);
      let filled;
      for (let attempt = 0; attempt < 25; attempt += 1) {
        filled = await driverRequest(base, `${path}/execute/sync`, "POST", { script: FILL, args: [draft, target.replace(/\/$/, "")] });
        if (filled.ok || !filled.reason.startsWith("Campo de revisão não encontrado")) break;
        await new Promise((resolve) => setTimeout(resolve, 200));
      }
      if (!filled.ok) throw new Error(filled.reason);
      process.stdout.write(`Rascunho preenchido (${filled.length} caracteres). Nenhuma revisão foi enviada.\n`);
    }
    await input.question("Inspecione a janela. Pressione Enter para fechar esta sessão temporária. ");
  } finally {
    input.close();
    if (sessionId) {
      try { await driverRequest(base, `/session/${encodeURIComponent(sessionId)}`, "DELETE"); } catch { /* driver may already be gone */ }
    }
    if (!spawnError && child.exitCode === null) child.kill("SIGTERM");
    await rm(directory, { recursive: true, force: true });
  }
}

if (process.argv[1] && pathToFileURL(process.argv[1]).href === import.meta.url) {
  run(process.argv[2], process.argv[3]).catch((error) => { process.stderr.write(`${error.message}\n`); process.exitCode = 1; });
}
