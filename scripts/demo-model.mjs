import { createServer } from 'node:http';

export const modelName = 'demo:latest';

const texts = {
  pt: {
    help: `Este é o **modo demo**: as respostas são prontas e nenhum modelo está rodando. Os projetos e tarefas são de mentira, mas as ferramentas funcionam de verdade dentro de uma pasta temporária. Experimente:

- "Quais são minhas tarefas?"
- "Como está o servidor?"
- "Cria um arquivo com ideias para o vídeo"
- "Desfaz"
- "Cria uma tarefa: revisar o README"`,
    ideasFile: 'notas/ideias-video.md',
    ideas: `# Ideias para o vídeo

- Abrir pela voz e pedir as tarefas do dia
- Delegar uma correção e revisar o diff
- Errar de propósito e pedir para desfazer
`,
    undoneCreated: 'Desfeito. Apaguei o arquivo que eu tinha criado.',
    undone: 'Desfeito. O arquivo voltou a ser como era antes.',
    fileCreated: 'Criei `notas/ideias-video.md` com três ideias. Se não gostar, diga "desfaz".',
    defaultTask: 'Revisar o README',
    taskReady: 'Deixei a tarefa pronta. Ela só é criada depois do seu GO.',
    noTasks: 'Nenhuma tarefa aberta.',
    tasks: count => `Você tem ${count} ${count === 1 ? 'tarefa aberta' : 'tarefas abertas'}:`,
    task: (title, priority) => `- **${title}** (prioridade ${{ high: 'alta', normal: 'normal', low: 'baixa' }[priority] ?? priority})`,
    infra: 'Consultei os containers. Os detalhes estão na página Infraestrutura. Posso reiniciar algum, mas só com o seu GO.',
    failed: 'Não consegui fazer isso.',
  },
  en: {
    help: `This is the **demo mode**: the answers are scripted and no model is running. The projects and tasks are made up, but the tools really run, inside a temporary folder. Try:

- "What are my tasks?"
- "How is the server?"
- "Create a file with ideas for the video"
- "Undo"
- "Create a task: review the README"`,
    ideasFile: 'notes/video-ideas.md',
    ideas: `# Ideas for the video

- Open it by voice and ask for today's tasks
- Delegate a fix and review the diff
- Make a mistake on purpose and ask to undo it
`,
    undoneCreated: 'Undone. I deleted the file I had created.',
    undone: 'Undone. The file is back to what it was.',
    fileCreated: 'I created `notes/video-ideas.md` with three ideas. If you do not like it, say "undo".',
    defaultTask: 'Review the README',
    taskReady: 'The task is ready. It is only created after your GO.',
    noTasks: 'No open tasks.',
    tasks: count => `You have ${count} open ${count === 1 ? 'task' : 'tasks'}:`,
    task: (title, priority) => `- **${title}** (${priority} priority)`,
    infra: 'I checked the containers. The details are on the Infra page. I can restart one, but only with your GO.',
    failed: 'I could not do that.',
  },
};

function taskSummary(data, text) {
  const tasks = (Array.isArray(data) ? data : data?.tasks ?? []).filter(task => task.status === 'open');
  if (!tasks.length) return text.noTasks;
  return `${text.tasks(tasks.length)}\n\n${tasks.map(task => text.task(task.title, task.priority)).join('\n')}`;
}

const scenes = [
  {
    pt: /\bdesfa[zç]/,
    en: /\bundo\b/,
    tool: 'undo.apply',
    input: () => ({}),
    done: (data, text) => data?.undone?.created ? text.undoneCreated : text.undone,
  },
  {
    pt: /\b(cria|crie|escreve|escreva|faz|faça)\b.*\b(arquivo|nota)\b/,
    en: /\b(create|write|make)\b.*\b(file|note)\b/,
    tool: 'filesystem.write_file',
    input: (_request, home, text) => ({ path: `${home}/${text.ideasFile}`, content: text.ideas }),
    done: (_data, text) => text.fileCreated,
  },
  {
    pt: /\b(cria|crie|adiciona|adicione|anota|anote)\b.*\btarefa\b/,
    en: /\b(create|add|make)\b.*\btask\b/,
    tool: 'task.create',
    input: (request, _home, text) => ({ title: request.split(':').slice(1).join(':').trim().slice(0, 120) || text.defaultTask, priority: 'normal' }),
    done: (_data, text) => text.taskReady,
  },
  { pt: /\btarefas?\b|\bpend[eê]n/, en: /\btasks?\b|\bpending\b/, tool: 'task.list', input: () => ({}), done: taskSummary },
  {
    pt: /\b(servidor|containers?|docker|infra)\b/,
    en: /\bservers?\b/,
    tool: 'infra.status',
    input: () => ({}),
    done: (_data, text) => text.infra,
  },
];

function parse(content) {
  try { return JSON.parse(content); } catch { return null; }
}

/** The scripted answer to a chat request: either `{ tool, input }` or `{ text }`. It answers in the language of the request; `language` is for the rest. */
export function reply({ messages, tools = [] }, home, language = 'en') {
  const lastUser = messages.findLastIndex(message => message.role === 'user');
  const content = messages[lastUser]?.content ?? '';
  // The Core appends its own context to the message; only the first line is what the user typed.
  const text = (typeof content === 'string' ? content : content.map(part => part.text ?? '').join(' ')).split('\n')[0];
  const request = text.toLowerCase();
  const other = language === 'en' ? 'pt' : 'en';
  const scene = scenes.find(item => item.pt.test(request) || item.en.test(request));
  const said = texts[!scene || scene[language].test(request) ? language : other];
  if (!scene) return { text: said.help };
  const result = messages.slice(lastUser + 1).findLast(message => message.role === 'tool');
  if (result) {
    const body = parse(result.content);
    if (body?.ok === false && body.code !== 'CONFIRMATION_REQUIRED') return { text: body.message ?? said.failed };
    return { text: scene.done(body?.data ?? body, said) };
  }
  if (!tools.some(tool => tool.function?.name === scene.tool)) return { text: said.help };
  return { tool: scene.tool, input: scene.input(text, home, said) };
}

function send(response, type, body) {
  response.writeHead(200, { 'content-type': type });
  response.end(body);
}

/** Speaks just enough of Ollama's API for the Core to treat it as a local model. */
export function startDemoModel(home, language) {
  let calls = 0;
  const server = createServer(async (request, response) => {
    if (request.url === '/api/tags') return send(response, 'application/json', JSON.stringify({ models: [{ name: modelName }] }));
    if (request.url !== '/v1/chat/completions') return response.writeHead(404).end();
    let raw = '';
    for await (const chunk of request) raw += chunk;
    const body = parse(raw);
    if (!Array.isArray(body?.messages)) return response.writeHead(400).end();
    const answer = reply(body, home, language);
    const toolCalls = answer.tool && [{ index: 0, id: `demo-${++calls}`, type: 'function', function: { name: answer.tool, arguments: JSON.stringify(answer.input) } }];
    const message = toolCalls ? { role: 'assistant', content: '', tool_calls: toolCalls } : { role: 'assistant', content: answer.text };
    const finish = toolCalls ? 'tool_calls' : 'stop';
    if (!body.stream) return send(response, 'application/json', JSON.stringify({ choices: [{ index: 0, message, finish_reason: finish }] }));
    response.writeHead(200, { 'content-type': 'text/event-stream' });
    const deltas = toolCalls ? [message] : answer.text.match(/\S+\s*|\s+/g).map(word => ({ content: word }));
    for (const delta of deltas) {
      response.write(`data: ${JSON.stringify({ choices: [{ index: 0, delta }] })}\n\n`);
      if (!toolCalls) await new Promise(done => setTimeout(done, 15));
    }
    response.end(`data: ${JSON.stringify({ choices: [{ index: 0, delta: {}, finish_reason: finish }] })}\n\ndata: [DONE]\n\n`);
  });
  return new Promise((done, fail) => {
    server.once('error', fail);
    server.listen(0, '127.0.0.1', () => done(server));
  });
}
