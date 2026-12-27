import { createServer } from 'node:http';

export const modelName = 'demo:latest';

const help = `Este é o **modo demo**: as respostas são prontas e nenhum modelo está rodando. Os projetos e tarefas são de mentira, mas as ferramentas funcionam de verdade dentro de uma pasta temporária. Experimente:

- "Quais são minhas tarefas?"
- "Como está o servidor?"
- "Cria um arquivo com ideias para o vídeo"
- "Desfaz"
- "Cria uma tarefa: revisar o README"`;

const ideas = `# Ideias para o vídeo

- Abrir pela voz e pedir as tarefas do dia
- Delegar uma correção e revisar o diff
- Errar de propósito e pedir para desfazer
`;

const priorities = { high: 'alta', normal: 'normal', low: 'baixa' };

function taskSummary(data) {
  const tasks = (Array.isArray(data) ? data : data?.tasks ?? []).filter(task => task.status === 'open');
  if (!tasks.length) return 'Nenhuma tarefa aberta.';
  return `Você tem ${tasks.length} ${tasks.length === 1 ? 'tarefa aberta' : 'tarefas abertas'}:\n\n${tasks.map(task => `- **${task.title}** (prioridade ${priorities[task.priority] ?? task.priority})`).join('\n')}`;
}

const scenes = [
  {
    match: /\bdesfa[zç]/,
    tool: 'undo.apply',
    input: () => ({}),
    done: data => data?.undone?.created ? 'Desfeito. Apaguei o arquivo que eu tinha criado.' : 'Desfeito. O arquivo voltou a ser como era antes.',
  },
  {
    match: /\b(cria|crie|escreve|escreva|faz|faça)\b.*\b(arquivo|nota)\b/,
    tool: 'filesystem.write_file',
    input: (_text, home) => ({ path: `${home}/notas/ideias-video.md`, content: ideas }),
    done: () => 'Criei `notas/ideias-video.md` com três ideias. Se não gostar, diga "desfaz".',
  },
  {
    match: /\b(cria|crie|adiciona|adicione|anota|anote)\b.*\btarefa\b/,
    tool: 'task.create',
    input: text => ({ title: text.split(':').slice(1).join(':').trim().slice(0, 120) || 'Revisar o README', priority: 'normal' }),
    done: () => 'Deixei a tarefa pronta. Ela só é criada depois do seu GO.',
  },
  { match: /\btarefas?\b|\bpend[eê]n/, tool: 'task.list', input: () => ({}), done: taskSummary },
  {
    match: /\b(servidor|containers?|docker|infra)\b/,
    tool: 'infra.status',
    input: () => ({}),
    done: () => 'Consultei os containers. Os detalhes estão na página Infraestrutura. Posso reiniciar algum, mas só com o seu GO.',
  },
];

function parse(content) {
  try { return JSON.parse(content); } catch { return null; }
}

/** The scripted answer to a chat request: either `{ tool, input }` or `{ text }`. */
export function reply({ messages, tools = [] }, home) {
  const lastUser = messages.findLastIndex(message => message.role === 'user');
  const content = messages[lastUser]?.content ?? '';
  // The Core appends its own context to the message; only the first line is what the user typed.
  const text = (typeof content === 'string' ? content : content.map(part => part.text ?? '').join(' ')).split('\n')[0];
  const scene = scenes.find(item => item.match.test(text.toLowerCase()));
  if (!scene) return { text: help };
  const result = messages.slice(lastUser + 1).findLast(message => message.role === 'tool');
  if (result) {
    const body = parse(result.content);
    if (body?.ok === false && body.code !== 'CONFIRMATION_REQUIRED') return { text: body.message ?? 'Não consegui fazer isso.' };
    return { text: scene.done(body?.data ?? body) };
  }
  if (!tools.some(tool => tool.function?.name === scene.tool)) return { text: help };
  return { tool: scene.tool, input: scene.input(text, home) };
}

function send(response, type, body) {
  response.writeHead(200, { 'content-type': type });
  response.end(body);
}

/** Speaks just enough of Ollama's API for the Core to treat it as a local model. */
export function startDemoModel(home) {
  let calls = 0;
  const server = createServer(async (request, response) => {
    if (request.url === '/api/tags') return send(response, 'application/json', JSON.stringify({ models: [{ name: modelName }] }));
    if (request.url !== '/v1/chat/completions') return response.writeHead(404).end();
    let raw = '';
    for await (const chunk of request) raw += chunk;
    const body = parse(raw);
    if (!Array.isArray(body?.messages)) return response.writeHead(400).end();
    const answer = reply(body, home);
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
