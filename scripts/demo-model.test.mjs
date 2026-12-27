import assert from 'node:assert/strict';
import { test } from 'node:test';
import { reply } from './demo-model.mjs';

const tools = ['undo.apply', 'filesystem.write_file', 'task.create', 'task.list', 'infra.status'].map(name => ({ function: { name } }));
const ask = (content, ...rest) => reply({ messages: [{ role: 'user', content }, ...rest], tools }, '/tmp/demo');

test('calls the tool that fits the request', () => {
  assert.equal(ask('Lumard, desfaz').tool, 'undo.apply');
  assert.equal(ask('Quais são minhas tarefas?').tool, 'task.list');
  assert.equal(ask('Como está o servidor?').tool, 'infra.status');
  assert.equal(ask('Cria um arquivo com ideias').input.path, '/tmp/demo/notas/ideias-video.md');
  assert.equal(ask('Cria uma tarefa: revisar o README\n\n(Contexto do sistema: domingo)').input.title, 'revisar o README');
});

test('answers with the tool result instead of calling it again', () => {
  const result = { role: 'tool', content: JSON.stringify({ ok: true, data: { tasks: [{ title: 'A', status: 'open', priority: 'high' }, { title: 'B', status: 'completed', priority: 'low' }] } }) };
  assert.match(ask('minhas tarefas', result).text, /1 tarefa aberta[\s\S]*\*\*A\*\* \(prioridade alta\)/);
});

test('repeats the reason when a tool fails', () => {
  assert.equal(ask('desfaz', { role: 'tool', content: '{"ok":false,"message":"O arquivo mudou"}' }).text, 'O arquivo mudou');
});

test('explains the demo for anything else', () => {
  assert.match(ask('oi').text, /modo demo/);
  assert.match(reply({ messages: [{ role: 'user', content: 'desfaz' }] }, '/x').text, /modo demo/);
});
