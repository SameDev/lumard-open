import { execFileSync, spawn } from 'node:child_process';
import { mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync, openSync } from 'node:fs';
import { createServer } from 'node:net';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { modelName, startDemoModel } from './demo-model.mjs';

const root = fileURLToPath(new URL('../', import.meta.url));
const desktop = join(root, 'apps/desktop');
const uiPort = Number(process.env.LUMARD_DEMO_PORT ?? 5199);
const base = realpathSync(mkdtempSync(join(tmpdir(), 'lumard-demo-')));
const home = join(base, 'ana');
const dataDir = join(base, 'data');
const tmuxSocket = `lumard-demo-${process.pid}`;

// Nothing from the real environment reaches the Core: no keys, no session bus
// (so no real Spotify, windows or notifications) and a home of its own.
const env = { HOME: home, PATH: process.env.PATH, LANG: 'C.UTF-8', GIT_CONFIG_NOSYSTEM: '1' };

let core;
let model;
let vite;
let closing = false;

async function close(code = 0) {
  if (closing) return;
  closing = true;
  await vite?.close().catch(() => {});
  model?.closeAllConnections();
  model?.close();
  if (core && core.exitCode === null) {
    const exited = new Promise(done => core.once('exit', done));
    core.kill('SIGTERM');
    await exited;
  }
  try { execFileSync('tmux', ['-L', tmuxSocket, 'kill-server'], { stdio: 'ignore' }); } catch { /* no agent terminal was opened */ }
  rmSync(base, { recursive: true, force: true });
  process.exit(code);
}

function write(path, content) {
  mkdirSync(dirname(path), { recursive: true });
  writeFileSync(path, content);
}

function freePort() {
  return new Promise((done, fail) => {
    const probe = createServer().once('error', fail);
    probe.listen(0, '127.0.0.1', () => {
      const { port } = probe.address();
      probe.close(() => done(port));
    });
  });
}

const projects = [
  { slug: 'cafeteria', name: 'Cafeteria', commits: ['Cria o cardápio', 'Adiciona pedidos para viagem', 'Corrige o total com desconto'], dirty: true },
  { slug: 'horta', name: 'Horta', commits: ['Registra os canteiros', 'Avisa quando falta água'], dirty: false },
  { slug: 'trilhas', name: 'Trilhas', commits: ['Importa arquivos GPX', 'Mostra o ganho de altitude'], dirty: true },
];

function createProject({ slug, name, commits, dirty }) {
  const path = join(home, 'projetos', slug);
  const git = (...args) => execFileSync('git', ['-C', path, '-c', 'user.name=Ana', '-c', 'user.email=ana@example.com', ...args], { env, stdio: 'ignore' });
  write(join(path, 'README.md'), `# ${name}\n`);
  git('init', '-q', '-b', 'main');
  commits.forEach((message, index) => {
    write(join(path, 'src', `parte-${index + 1}.ts`), `export const parte${index + 1} = "${message}";\n`);
    git('add', '-A');
    git('commit', '-q', '-m', message);
  });
  if (dirty) write(join(path, 'src/parte-1.ts'), `export const parte1 = "${commits[0]} (rascunho)";\n`);
  return path;
}

async function seed(api) {
  await api('PATCH', '/v1/settings', { defaultMode: 'auto', voiceReplies: false, localControl: true, systemNotifications: false });
  const ids = {};
  for (const project of projects) {
    const { id } = await api('POST', '/v1/projects', { slug: project.slug, name: project.name, path: createProject(project), defaultBranch: 'main' });
    ids[project.slug] = id;
  }
  const tasks = [
    ['Publicar o cardápio de verão', 'high', 'cafeteria'],
    ['Testar o cupom de desconto no celular', 'high', 'cafeteria'],
    ['Trocar o sensor do canteiro 2', 'normal', 'horta'],
    ['Escolher as fotos da trilha do Pico', 'low', 'trilhas'],
    ['Comprar filtro de café', 'low', null],
  ];
  for (const [title, priority, slug] of tasks) await api('POST', '/v1/tasks', { title, priority, ...(slug ? { projectId: ids[slug] } : {}) });
  const done = await api('POST', '/v1/tasks', { title: 'Responder o fornecedor', priority: 'normal' });
  await api('PATCH', `/v1/tasks/${done.id}`, { status: 'completed' });
  await api('POST', '/v1/memories', { category: 'preference', title: 'Respostas curtas', content: 'Ana prefere respostas curtas e diretas.' });
  await api('POST', '/v1/memories', { category: 'decision', title: 'Pagamento da Cafeteria', content: 'A Cafeteria aceita só Pix e cartão, sem boleto.' });
  await api('POST', '/v1/routine-alerts', { title: 'Encerrar o dia', message: 'Hora de fechar o computador.', timeOfDay: '18:30', weekdays: ['seg', 'ter', 'qua', 'qui', 'sex'] });
  for (const content of ['Como está o servidor?', 'Quais são minhas tarefas?', 'Cria uma tarefa: revisar o README']) {
    const session = await api('POST', '/v1/sessions', { title: content.split(':')[0], channel: 'desktop' });
    await api('POST', `/v1/conversations/${session.id}/messages`, { content });
  }
}

async function main() {
  console.log('Preparando o demo (a primeira vez compila o Core e demora alguns minutos)…');
  const build = (command, args) => execFileSync(command, args, { cwd: root, stdio: ['ignore', 'ignore', 'inherit'] });
  build('cargo', ['build', '--release', '--quiet', '--manifest-path', 'apps/core-rs/Cargo.toml']);
  build('pnpm', ['--filter', '@lumard/contracts', 'build']);

  write(join(home, 'notas', 'receitas.md'), '# Receitas\n\n- Pão de queijo\n');
  mkdirSync(dataDir, { mode: 0o700 });
  model = await startDemoModel(home);
  const port = await freePort();
  const log = openSync(join(base, 'core.log'), 'w');
  core = spawn(join(root, 'apps/core-rs/target/release/lumard-core'), {
    cwd: base,
    stdio: ['ignore', log, log],
    env: {
      ...env,
      LUMARD_PORT: String(port),
      LUMARD_DATA_DIR: dataDir,
      DATABASE_URL: `file:${join(dataDir, 'lumard.db')}`,
      LUMARD_USER_NAME: 'Ana',
      LUMARD_INFRA_MOCK: 'true',
      LUMARD_PROACTIVE: 'false',
      LUMARD_TMUX_SOCKET: tmuxSocket,
      FILESYSTEM_ALLOWED_PATHS: home,
      OBSIDIAN_VAULT_PATH: join(home, 'notas'),
      OLLAMA_BASE_URL: `http://127.0.0.1:${model.address().port}`,
      OLLAMA_MODEL: modelName,
    },
  });
  core.once('exit', code => {
    if (closing) return;
    console.error(`O Core parou (código ${code}).\n${readFileSync(join(base, 'core.log'), 'utf8').slice(-2000)}`);
    void close(1);
  });

  const target = `http://127.0.0.1:${port}`;
  const deadline = Date.now() + 20_000;
  while (!(await fetch(`${target}/health`).then(response => response.ok, () => false))) {
    if (Date.now() > deadline) throw new Error('O Core não respondeu em 20 segundos.');
    await new Promise(done => setTimeout(done, 100));
  }
  const token = readFileSync(join(dataDir, 'auth.token'), 'utf8').trim();
  await seed(async (method, path, body) => {
    const response = await fetch(target + path, { method, headers: { authorization: `Bearer ${token}`, 'content-type': 'application/json' }, body: JSON.stringify(body) });
    if (!response.ok) throw new Error(`${method} ${path}: ${response.status} ${await response.text()}`);
    return response.json().catch(() => null);
  });

  const url = `http://127.0.0.1:${uiPort}`;
  process.env.VITE_LUMARD_CORE_URL = url;
  process.env.VITE_LUMARD_TOKEN = token;
  const { createServer: createVite } = await import(pathToFileURL(join(desktop, 'node_modules/vite/dist/node/index.js')).href);
  vite = await createVite({
    root: desktop,
    configFile: join(desktop, 'vite.config.ts'),
    cacheDir: join(base, 'vite'),
    logLevel: 'error',
    server: { port: uiPort, strictPort: true, proxy: { '/v1': { target, ws: true }, '/health': target } },
  });
  await vite.listen();
  console.log(`\nDemo pronto: ${url}\n\nDados de mentira em ${base}, apagados ao sair. Ctrl+C encerra.\nAntes de gravar a tela: CPU, memória e a lista de processos são os da sua máquina.`);
}

for (const signal of ['SIGINT', 'SIGTERM', 'SIGHUP']) process.on(signal, () => void close());
main().catch(error => {
  console.error(error.message);
  void close(1);
});
