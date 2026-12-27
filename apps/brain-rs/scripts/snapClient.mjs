const defaultBaseUrl = "https://api.subq.ai";
const modelName = "subq-snap-preview";

export const intents = {
  chat: "conversa livre, pergunta geral ou pedido de opinião",
  agent: "abrir ou usar um agente de código (claude, codex, opencode, agy) ou delegar uma implementação",
  play_track: "tocar uma música ou faixa específica",
  play_playlist: "tocar uma playlist, estilo ou clima musical",
  media_control: "pausar, retomar, próxima ou anterior na mídia que está tocando",
  reject: "recusar ou negar uma ação que estava esperando resposta",
  confirm: "aprovar ou confirmar uma ação que estava esperando resposta",
  open_app: "abrir um aplicativo do computador",
  reminder: "criar um lembrete ou aviso para um horário",
  remember: "guardar uma informação na memória do assistente",
};

const tiers = {
  direct: "resolvido por regra, sem modelo de linguagem",
  fast: "precisa de um modelo de linguagem rápido, resposta curta ou ação simples",
  reasoning: "precisa de raciocínio mais profundo, análise ou planejamento",
};

const sensitivities = {
  public: "pode ser enviado a um serviço externo sem risco",
  sensitive: "contém dado pessoal, credencial, trabalho do cliente ou algo que não deve sair da máquina",
};

const context = "Frase dita pelo usuário a um assistente pessoal em português do Brasil.";

export function buildRequest(text) {
  return {
    model: modelName,
    state: text,
    questions: {
      intent: { type: "choice", instructions: `${context} Qual é a intenção?`, criteria: intents },
      tier: { type: "choice", instructions: `${context} Que nível de processamento a resposta exige?`, criteria: tiers },
      sensitivity: { type: "choice", instructions: `${context} A frase é sensível?`, criteria: sensitivities },
    },
  };
}

export function parseAnswers(response) {
  const pick = (name) => {
    const answer = response?.answers?.[name];
    if (!answer || answer.type !== "choice" || typeof answer.choice !== "string") {
      throw new Error(`resposta sem a pergunta ${name}`);
    }
    return { label: answer.choice, confidence: Number(answer.confidence ?? 0) };
  };
  return { intent: pick("intent"), tier: pick("tier"), sensitivity: pick("sensitivity") };
}

export class SnapError extends Error {
  constructor(status, message) {
    super(message);
    this.status = status;
  }
}

const fatalStatuses = new Set([400, 401, 402, 403, 422]);

export function isFatal(error) {
  return error instanceof SnapError && fatalStatuses.has(error.status);
}

export function createSnapClient({ apiKey, baseUrl = defaultBaseUrl, fetchImpl = fetch, retries = 3 }) {
  return async function classify(text) {
    for (let attempt = 0; ; attempt += 1) {
      const response = await fetchImpl(`${baseUrl}/v1/systemone`, {
        method: "POST",
        headers: { Authorization: `Bearer ${apiKey}`, "Content-Type": "application/json" },
        body: JSON.stringify(buildRequest(text)),
      });
      if (response.ok) return parseAnswers(await response.json());
      const retryable = response.status === 429 || response.status >= 500;
      if (!retryable || attempt >= retries) {
        const body = await response.json().catch(() => ({}));
        throw new SnapError(response.status, body?.detail?.message ?? `HTTP ${response.status}`);
      }
      await new Promise((resolve) => setTimeout(resolve, 500 * 2 ** attempt));
    }
  };
}

const mockRules = [
  ["play_playlist", /playlist|lista de/i],
  ["play_track", /\b(toca|toque|coloca a música)\b/i],
  ["media_control", /\b(pausa|pausar|próxima|anterior|continua|retoma)\b/i],
  ["open_app", /\babre o\b/i],
  ["reminder", /\b(me lembra|me avisa|lembra às)\b/i],
  ["remember", /\b(anota|guarda isso|memoriza)\b/i],
  ["agent", /\b(claude|codex|opencode|agy)\b/i],
  ["reject", /\b(nega|recusa|não confirma)\b/i],
  ["confirm", /\b(confirm|pode fazer)\b/i],
];

export function createMockClient() {
  return async function classify(text) {
    const label = mockRules.find(([, pattern]) => pattern.test(text))?.[0] ?? "chat";
    const direct = label !== "chat" && label !== "agent";
    return {
      intent: { label, confidence: 0.9 },
      tier: { label: direct ? "direct" : "fast", confidence: 0.8 },
      sensitivity: { label: /senha|cliente/i.test(text) ? "sensitive" : "public", confidence: 0.7 },
    };
  };
}
