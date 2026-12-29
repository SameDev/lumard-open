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

const language = process.argv[2] === 'pt' ? 'pt' : 'en';
const say = (pt, en) => (language === 'pt' ? pt : en);
const notes = say('notas', 'notes');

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
  { slug: say('cafeteria', 'coffee-shop'), name: say('Cafeteria', 'Coffee shop'), commits: [say('Cria o cardápio', 'Create the menu'), say('Adiciona pedidos para viagem', 'Add takeaway orders'), say('Corrige o total com desconto', 'Fix the total with a discount')], dirty: true },
  { slug: say('horta', 'garden'), name: say('Horta', 'Garden'), commits: [say('Registra os canteiros', 'Register the beds'), say('Avisa quando falta água', 'Warn when water is low')], dirty: false },
  { slug: say('trilhas', 'trails'), name: say('Trilhas', 'Trails'), commits: [say('Importa arquivos GPX', 'Import GPX files'), say('Mostra o ganho de altitude', 'Show the elevation gain')], dirty: true },
];

function createProject({ slug, name, commits, dirty }) {
  const path = join(home, say('projetos', 'projects'), slug);
  const git = (...args) => execFileSync('git', ['-C', path, '-c', 'user.name=Ana', '-c', 'user.email=ana@example.com', ...args], { env, stdio: 'ignore' });
  write(join(path, 'README.md'), `# ${name}\n`);
  git('init', '-q', '-b', 'main');
  commits.forEach((message, index) => {
    write(join(path, 'src', `${say('parte', 'part')}-${index + 1}.ts`), `export const part${index + 1} = "${message}";\n`);
    git('add', '-A');
    git('commit', '-q', '-m', message);
  });
  if (dirty) write(join(path, 'src', `${say('parte', 'part')}-1.ts`), `export const part1 = "${commits[0]} (${say('rascunho', 'draft')})";\n`);
  return path;
}

async function seed(api) {
  await api('PATCH', '/v1/settings', { defaultMode: 'auto', voiceReplies: false, localControl: true, systemNotifications: false, language: say('pt-BR', 'en') });
  const ids = {};
  for (const project of projects) {
    const { id } = await api('POST', '/v1/projects', { slug: project.slug, name: project.name, path: createProject(project), defaultBranch: 'main' });
    ids[project.slug] = id;
  }
  const tasks = [
    [say('Publicar o cardápio de verão', 'Publish the summer menu'), 'high', projects[0].slug],
    [say('Testar o cupom de desconto no celular', 'Test the discount coupon on a phone'), 'high', projects[0].slug],
    [say('Trocar o sensor do canteiro 2', 'Replace the sensor in bed 2'), 'normal', projects[1].slug],
    [say('Escolher as fotos da trilha do Pico', 'Choose the photos of the peak trail'), 'low', projects[2].slug],
    [say('Comprar filtro de café', 'Buy coffee filters'), 'low', null],
  ];
  for (const [title, priority, slug] of tasks) await api('POST', '/v1/tasks', { title, priority, ...(slug ? { projectId: ids[slug] } : {}) });
  const done = await api('POST', '/v1/tasks', { title: say('Responder o fornecedor', 'Reply to the supplier'), priority: 'normal' });
  await api('PATCH', `/v1/tasks/${done.id}`, { status: 'completed' });
  await api('POST', '/v1/memories', { category: 'preference', title: say('Respostas curtas', 'Short answers'), content: say('Ana prefere respostas curtas e diretas.', 'Ana prefers short, direct answers.') });
  await api('POST', '/v1/memories', { category: 'decision', title: say('Pagamento da Cafeteria', 'Coffee shop payments'), content: say('A Cafeteria aceita só Pix e cartão, sem boleto.', 'The coffee shop only takes cards and cash.') });
  await api('POST', '/v1/routine-alerts', { title: say('Encerrar o dia', 'End the day'), message: say('Hora de fechar o computador.', 'Time to close the computer.'), timeOfDay: '18:30', weekdays: ['seg', 'ter', 'qua', 'qui', 'sex'] });
  for (const content of [say('Como está o servidor?', 'How is the server?'), say('Quais são minhas tarefas?', 'What are my tasks?'), say('Cria uma tarefa: revisar o README', 'Create a task: review the README')]) {
    const session = await api('POST', '/v1/sessions', { title: content.split(':')[0], channel: 'desktop' });
    await api('POST', `/v1/conversations/${session.id}/messages`, { content });
  }
}

async function main() {
  console.log(say('Preparando o demo (a primeira vez compila o Core e demora alguns minutos)…', 'Preparing the demo (the first time it compiles the Core and takes a few minutes)…'));
  const build = (command, args) => execFileSync(command, args, { cwd: root, stdio: ['ignore', 'ignore', 'inherit'] });
  build('cargo', ['build', '--release', '--quiet', '--manifest-path', 'apps/core-rs/Cargo.toml']);
  build('pnpm', ['--filter', '@lumard/contracts', 'build']);

  write(join(home, notes, say('receitas.md', 'recipes.md')), say('# Receitas\n\n- Pão de queijo\n', '# Recipes\n\n- Cheese bread\n'));
  mkdirSync(dataDir, { mode: 0o700 });
  model = await startDemoModel(home, language);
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
      OBSIDIAN_VAULT_PATH: join(home, notes),
      OLLAMA_BASE_URL: `http://127.0.0.1:${model.address().port}`,
      OLLAMA_MODEL: modelName,
    },
  });
  core.once('exit', code => {
    if (closing) return;
    console.error(`${say('O Core parou, código', 'The Core stopped, code')} ${code}.\n${readFileSync(join(base, 'core.log'), 'utf8').slice(-2000)}`);
    void close(1);
  });

  const target = `http://127.0.0.1:${port}`;
  const deadline = Date.now() + 20_000;
  while (!(await fetch(`${target}/health`).then(response => response.ok, () => false))) {
    if (Date.now() > deadline) throw new Error(say('O Core não respondeu em 20 segundos.', 'The Core did not answer in 20 seconds.'));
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
  console.log(say(
    `\nDemo pronto: ${url}\n\nDados de mentira em ${base}, apagados ao sair. Ctrl+C encerra.\nAntes de gravar a tela: CPU, memória e a lista de processos são os da sua máquina.`,
    `\nDemo ready: ${url}\n\nMade-up data in ${base}, deleted on exit. Ctrl+C stops it.\nBefore recording the screen: CPU, memory and the process list are those of your machine.`,
  ));
}

for (const signal of ['SIGINT', 'SIGTERM', 'SIGHUP']) process.on(signal, () => void close());
main().catch(error => {
  console.error(error.message);
  void close(1);
});
