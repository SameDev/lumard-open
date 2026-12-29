type Arguments = Record<string, unknown>;

const headlineMax = 60;

/** Only short single-line text fits a headline. Anything else stays out of it and is read in the fields. */
function short(args: Arguments, name: string): string {
  const value = args[name];
  if (typeof value === "number") return String(value);
  return typeof value === "string" && value.trim() && value.length <= headlineMax && !/[\n\r]/.test(value) ? value.trim() : "";
}

function quoted(args: Arguments, name: string, before: string, fallback: string): string {
  const value = short(args, name);
  return value ? `${before} "${value}"?` : fallback;
}

function choice(args: Arguments, name: string, options: Record<string, string>, fallback: string): string {
  const value = args[name];
  return typeof value === "string" && Object.hasOwn(options, value) ? options[value]! : fallback;
}

const agents: Record<string, string> = { claude: "Claude Code", codex: "Codex", opencode: "OpenCode", agy: "Antigravity" };
const agentName = (args: Arguments) => choice(args, "agent", agents, "um agente");

const headlines: Record<string, (args: Arguments) => string> = {
  "agent.delegate": (args) => `Delegar uma tarefa para ${agentName(args)}?`,
  "agent.handoff": (args) => `Passar a sessão para ${agentName(args)}?`,
  "agent.open_diagnostics": (args) => `Abrir ${agentName(args)} para investigar um problema?`,
  "agent.open_project": (args) => `Abrir ${agentName(args)}?`,
  "agent.read_terminal": () => "Ler a saída de um terminal?",
  "agent.run_merge": () => "Juntar o trabalho do agente ao projeto?",
  "agent.run_report": () => "Ler o relatório de um agente?",
  "agent.run_stop": () => "Parar um agente?",
  "agent.send_terminal_input": () => "Enviar texto para um terminal?",
  "clickup.create_task": (args) => quoted(args, "name", "Criar no ClickUp a tarefa", "Criar uma tarefa no ClickUp?"),
  "clickup.update_task_status": (args) => quoted(args, "status", "Mudar a tarefa do ClickUp para", "Mudar o status de uma tarefa do ClickUp?"),
  "code.edit": (args) => quoted(args, "path", "Editar o arquivo", "Editar um arquivo de código?"),
  "code.run": () => "Rodar um comando no projeto?",
  "desktop.focus_window": (args) => quoted(args, "app", "Trazer para a frente a janela", "Trazer uma janela para a frente?"),
  "desktop.open_app": (args) => quoted(args, "app", "Abrir o aplicativo", "Abrir um aplicativo?"),
  "desktop.open_url": () => "Abrir um endereço no navegador?",
  "desktop.set_workspace": (args) => (short(args, "number") ? `Ir para a área de trabalho ${short(args, "number")}?` : "Trocar de área de trabalho?"),
  "filesystem.read_file": (args) => quoted(args, "path", "Ler o arquivo", "Ler um arquivo?"),
  "filesystem.write_file": (args) => quoted(args, "path", "Gravar o arquivo", "Gravar um arquivo?"),
  "focus.cancel": () => "Cancelar a sessão de foco?",
  "focus.finish": () => "Encerrar a sessão de foco?",
  "focus.pause": () => "Pausar a sessão de foco?",
  "focus.resume": () => "Retomar a sessão de foco?",
  "focus.start": (args) => quoted(args, "goal", "Iniciar foco em", "Iniciar uma sessão de foco?"),
  "infra.container_action": (args) => quoted(args, "container", choice(args, "action", { start: "Iniciar o container", stop: "Parar o container", restart: "Reiniciar o container" }, "Mudar o estado do container"), "Mudar o estado de um container?"),
  "infra.container_remove": (args) => quoted(args, "container", "Excluir o container", "Excluir um container?"),
  "knowledge.add_source": () => "Adicionar uma fonte de conhecimento?",
  "knowledge.index": () => "Atualizar o índice de conhecimento?",
  "knowledge.remove_source": () => "Remover uma fonte de conhecimento?",
  "knowledge.set_embedding_model": () => "Trocar o modelo do índice de conhecimento?",
  "media.control": (args) => choice(args, "action", { pause: "Pausar a música?", resume: "Continuar a música?", next: "Pular para a próxima faixa?", previous: "Voltar para a faixa anterior?" }, "Controlar o Spotify?"),
  "media.generate": () => "Gerar mídia em um serviço externo?",
  "media.play_playlist": (args) => quoted(args, "playlist", "Tocar a playlist", "Tocar uma playlist?"),
  "media.play_track": (args) => quoted(args, "track", "Tocar", "Tocar uma música?"),
  "memory.forget": () => "Esquecer uma memória?",
  "memory.save": (args) => quoted(args, "title", "Guardar na memória", "Guardar uma memória?"),
  "obsidian.write_note": (args) => quoted(args, "path", "Gravar a nota", "Gravar uma nota no Obsidian?"),
  "power.action": (args) => choice(args, "action", { poweroff: "Desligar este computador?", reboot: "Reiniciar este computador?", suspend: "Suspender este computador?" }, "Mudar a energia deste computador?"),
  "power.cancel": () => "Cancelar o desligamento agendado?",
  "power.wake_device": (args) => quoted(args, "device", "Ligar o computador", "Ligar outro computador da rede?"),
  "process.kill": (args) => quoted(args, "name", "Encerrar o processo", "Encerrar um processo?"),
  "project.update_path": () => "Mudar a pasta de um projeto?",
  "protocol.delete_custom": () => "Apagar um protocolo?",
  "protocol.save_custom": (args) => quoted(args, "name", "Salvar o protocolo", "Salvar um protocolo?"),
  "routine_alert.save": (args) => quoted(args, "title", "Salvar o aviso", "Salvar um aviso de rotina?"),
  "routine_alert.skip_today": (args) => (args.skip === false ? "Voltar a avisar hoje?" : "Pular um aviso só hoje?"),
  "system.protocol": (args) => quoted(args, "protocol", "Rodar o protocolo", "Rodar um protocolo?"),
  "task.create": (args) => quoted(args, "title", "Criar a tarefa", "Criar uma tarefa?"),
  "task.update": (args) => choice(args, "status", { completed: "Concluir uma tarefa?", open: "Reabrir uma tarefa?" }, "Alterar uma tarefa?"),
  "telegram.send_message": () => "Enviar uma mensagem no Telegram?",
  "undo.apply": () => "Desfazer uma alteração de arquivo?"
};

const labels: Record<string, string> = {
  acceptance: "Critérios de aceite", action: "Ação", agent: "Agente", app: "Aplicativo", args: "Argumentos", autoChecks: "Verificar ao terminar", autonomy: "Autonomia",
  category: "Categoria", chatId: "Conversa", container: "Container", content: "Conteúdo", context: "Contexto", cycles: "Ciclos", deadline: "Limite", delaySeconds: "Espera (segundos)",
  description: "Descrição", details: "Detalhes", device: "Computador", enabled: "Ligado", evidence: "Evidência", goal: "Objetivo", id: "Identificador", isolated: "Pasta isolada",
  message: "Mensagem", model: "Modelo", name: "Nome", newString: "Texto novo", nextStep: "Próximo passo", note: "Nota", number: "Número", objective: "Objetivo", oldString: "Texto atual", outcome: "Resultado", path: "Caminho", phrases: "Frases",
  playlist: "Playlist", priority: "Prioridade", program: "Programa", project: "Projeto", projectId: "Projeto (id)", projectName: "Projeto", prompt: "Pedido", protocol: "Protocolo", query: "Busca",
  replaceAll: "Trocar todas", signal: "Sinal", site: "Site", source: "Origem", status: "Status", steps: "Passos", text: "Texto", timeOfDay: "Horário", title: "Título", track: "Música",
  url: "Endereço", weekdays: "Dias da semana"
};

/** A tool this list does not know keeps its real name, so nothing is described by guesswork. */
export function decisionHeadline(toolName: string, args: Arguments): string {
  return Object.hasOwn(headlines, toolName) ? headlines[toolName]!(args) : `Executar ${toolName}?`;
}

export function fieldLabel(name: string): string {
  return Object.hasOwn(labels, name) ? labels[name]! : name;
}
