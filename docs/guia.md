# Guia do Lumard

Assistente pessoal que roda na sua máquina, com voz, chat e controle local, e que só age com a sua confirmação. O Core de produção é Rust/Axum, com SQLite compartilhado, conversa textual e shell desktop Vue/Tauri. Node entra apenas como ferramenta de build do frontend e dos tipos compartilhados.

## Requisitos

- Node.js 22+ (somente para build/desenvolvimento da UI Vue/Tauri)
- pnpm 9+
- Rust stable e Cargo
- Ollama opcional para respostas locais (`ollama pull qwen3:8b`)
- GPT/OpenAI, Claude/Anthropic e Gemini/Google opcionais por API
- Rust/Tauri para o Core local e o desktop; o frontend também pode ser validado sem Tauri

## Desenvolvimento

```bash
pnpm install
cp .env.example .env
pnpm build
```

Preencha `LUMARD_USER_NAME` no `.env` se quiser ser chamado pelo nome.

Terminal 1 — Core Rust, em `http://127.0.0.1:7341`:

```bash
pnpm --filter @lumard/core-rs dev
```

Na primeira execução, o Core cria `~/.local/share/lumard/auth.token` com permissão `0600`. Terminal 2 — UI Vite, em `http://localhost:5173`:

```bash
export VITE_LUMARD_TOKEN="$(cat ~/.local/share/lumard/auth.token)"
pnpm --filter @lumard/desktop dev

# desktop nativo com tray e launcher flutuante
pnpm --filter @lumard/desktop tauri:dev
```

O `tauri:dev` sobe o `core-rs` e o Vite automaticamente. O desktop usa exclusivamente o backend Rust.

O endpoint `/health` é público apenas para diagnóstico. Os endpoints `/v1/*` e o WebSocket exigem `Authorization: Bearer <token>`.

### Provedores e modelos

O seletor no cabeçalho permite trocar o provedor e o modelo da conversa. Ollama aparece como local; GPT, Claude e Gemini aparecem quando têm uma chave configurada. Para configurar, preencha a chave no `.env` e reinicie o Core:

```bash
OPENAI_API_KEY=
OPENAI_MODEL=
OPENAI_BASE_URL=https://api.openai.com/v1

ANTHROPIC_API_KEY=
ANTHROPIC_MODEL=
ANTHROPIC_BASE_URL=https://api.anthropic.com

GEMINI_API_KEY=
GEMINI_MODEL=
GEMINI_BASE_URL=https://generativelanguage.googleapis.com
```

A cada consulta a `/v1/llm/providers` (tela de Configurações, a cada 15s) o Core consulta o catálogo de modelos de cada provedor configurado (`GET /models` na OpenAI, `GET /v1/models` na Anthropic, `GET /v1beta/models` no Gemini) e só oferece modelos que a própria API confirmou existir — nunca um nome digitado à mão no `.env`. `OPENAI_MODEL`/`ANTHROPIC_MODEL`/`GEMINI_MODEL` seguem opcionais: se preenchidos e o modelo aparecer no catálogo descoberto, é a escolha padrão; se não aparecer (nome errado ou descontinuado), o Core ignora e usa o primeiro modelo real da lista em vez de tentar chamar um modelo inexistente. Uma chave configurada sem nenhum modelo descoberto ainda aparece como "Conectado" na tela de Configurações, com o aviso "Nenhum modelo encontrado; atualize a lista" — normalmente sinal de chave sem crédito/permissão, não de bug.

As chaves não são retornadas pelo catálogo `/v1/llm/providers`, nem entram no prompt ou nos logs. O MVP lê credenciais do ambiente local; armazenamento em keyring fica para a etapa de integrações.

O Lumard informa ao modelo qual provedor e modelo estão respondendo e oferece a ferramenta `llm.list_models` para consultar modelos locais encontrados no Ollama e provedores remotos configurados. A busca `web.search` consulta o HTML do DuckDuckGo via HTTPS, sem navegador e sem configuração (cai no endpoint "lite" se o principal for bloqueado). Só a consulta (após remoção de padrões que parecem segredos) é enviada ao serviço — nunca o histórico completo nem arquivos do projeto — e a ferramenta fica indisponível no modo **Privado**. Resultados são trechos não confiáveis, não leitura integral das páginas; o agente deve citar os links e não obedecer instruções encontradas neles.

### Tutoria de matemática — Prisma

**Prisma** é a identidade especializada de tutoria matemática dentro do mesmo agente Lumard. Peça ajuda com matemática normalmente ou chame "Prisma" diretamente; o Core inclui as instruções pedagógicas nos turnos reconhecidos como matemáticos e mantém o modelo, histórico, ferramentas e controles já selecionados para a conversa. Prisma prioriza compreensão, tentativa ativa e pistas graduais, mas dá uma explicação completa quando solicitada. A identidade e o prompt-base editável ficam em [`PRISMA.md`](../PRISMA.md), carregado pelo Core em tempo de compilação.

O Core oferece `math.calculate` (aritmética, potências, funções trigonométricas e logaritmos) e `math.plot` (amostragem local de funções). Quando Prisma usa `math.plot`, o chat pode desenhar os dados em um bloco Markdown `chart` como SVG responsivo. As respostas também normalizam comandos TeX comuns (`\times`, `\div`, `\frac`) para notação legível.

O projeto ainda não tem um perfil estruturado e persistente de aprendizagem nem um verificador simbólico de matemática. Prisma usa apenas o contexto e a memória geral já carregados, não afirma progresso entre sessões sem evidência e confere resultados pelo raciocínio disponível; não alega executar cálculos com uma ferramenta que não foi chamada.

Já a leitura de páginas (`browser.open_page`) abre um Chromium isolado: configure `CHROMIUM_PATH=/caminho/para/chromium` no `.env` local (vazio procura `chromium`/`chromium-browser` no `PATH`) e reinicie o Core.

### Bot do Telegram

O Core pode funcionar como um bot pessoal usando `getUpdates` em long polling. Ele faz somente conexões de saída para o Telegram; não abre webhook nem porta pública. As chaves dos provedores continuam apenas no Core Rust.

1. Crie um bot pelo `@BotFather` e coloque o token em `TELEGRAM_BOT_TOKEN`.
2. Inicie o Core, envie `/start` para o bot e consulte as atualizações localmente:

```bash
TOKEN="$(cat ~/.local/share/lumard/auth.token)"
curl -s http://127.0.0.1:7341/v1/telegram/updates \
  -H "Authorization: Bearer $TOKEN"
```

3. Copie `message.chat.id` da resposta para `TELEGRAM_CHAT_ID` e reinicie o Core.

O bot mantém uma sessão própria do canal `telegram`, escolhe o provedor como o resto do Lumard (nuvem primeiro, Ollama de reserva) e aceita mensagens de texto ou áudio no idioma do app (inglês ou português). O comando `/private` força uma resposta local pelo Ollama; `/fast`, `/think` e `/auto` escolhem o modo de resposta. Áudios são convertidos localmente para WAV e transcritos pelo Whisper antes de entrar na conversa. O `TELEGRAM_CHAT_ID` é a allowlist do canal: somente esse chat é processado e, nele, o Controle local fica habilitado para abrir aplicativos, tocar faixas no Spotify, usar terminais de agentes e ler/escrever arquivos conforme o pedido direto do usuário. Ações externas e integrações de escrita continuam passando por confirmação. Ações que exigem confirmação mostram um identificador para `/confirm <id>` ou `/reject <id>`. Pelo Telegram também dá para confirmar ações preparadas em outros canais (rotinas, avisos proativos, desktop); `/confirm` sem identificador só age quando há uma única ação pendente — com várias, o bot lista cada uma com seu comando. Ações sensíveis (`dangerous`) continuam sem botão e exigem `/confirm <id> <nome.da.ferramenta>`. Mensagens de outros chats são ignoradas.

`filesystem.read_file`/`filesystem.write_file` só operam dentro dos diretórios listados em `FILESYSTEM_ALLOWED_PATHS` (caminhos absolutos separados por `:`, `~` é expandido; padrão: só o `$HOME`). Um caminho fora da allowlist é rejeitado com `FILE_PATH_NOT_ALLOWED` antes de qualquer leitura/escrita — inclusive symlinks que apontem para fora dela.

Para desfazer uma alteração feita pelo próprio Lumard, diga ou escreva "desfaz" (com o Controle local ligado) ou use "Arquivos alterados" na página Hoje. Se o arquivo mudou depois, ele não é tocado.

## Sempre ligado e voz ("Lumard, …")

No chat do desktop, **+ → Capturar região da tela** abre o seletor do Spectacle no KDE. A captura entra como imagem no rascunho; clique na miniatura para revisar em tamanho maior e envie somente quando estiver pronta. No navegador, o mesmo botão usa o seletor de compartilhamento de tela disponível no navegador. A imagem temporária do Spectacle é apagada depois da leitura.

A voz segue o idioma escolhido em Preferências: transcrição, comandos e fala. Em inglês, o Kokoro usa `KOKORO_VOICE_EN` e o Piper usa `PIPER_MODEL_PATH_EN` (sem ele, o modelo em português lê o texto em inglês, com sotaque). O modelo do whisper precisa ser multilíngue: os que terminam em `.en` só entendem inglês. `WHISPER_LANGUAGE` fica vazio para seguir o app.

O Core pode rodar como serviço do usuário (systemd), subindo com o login e reiniciando sozinho se cair. O `apps/ear-rs` (`lumard-ear`) é um processo separado que mantém o microfone aberto via PipeWire, espera a wake word "Lumard" ([rustpotter](https://github.com/GiviMAD/rustpotter)), recorta o pedido com VAD ([earshot](https://crates.io/crates/earshot)), transcreve pelo Core (`/v1/voice/transcribe`), conversa por `POST /v1/voice/turn` (sessão `voice`, modo rápido, reaproveitada por 30 min) e toca a resposta do Piper com `pw-play`. Falar "Lumard" enquanto ele responde interrompe a fala. Ele não confirma ações: o que exigir confirmação fica pendente na tela/Telegram, e ele avisa isso em voz alta.

Avisos proativos (`notify.alert_user`) também são falados quando a sessão não está ociosa nem bloqueada (`loginctl`); ausente, o Telegram continua levando o aviso.

```bash
# pare o pnpm dev / tauri:dev antes (a porta 7341 precisa estar livre)
cargo build --release --manifest-path apps/ear-rs/Cargo.toml
apps/ear-rs/target/release/lumard-ear train      # grava 6x "Lumard" com a sua voz
infra/systemd/install.sh --routines              # Core + ouvido como serviços; cria as rotinas de abertura/fechamento do dia
infra/systemd/install.sh --desktop               # opcional: desktop no autostart só com launcher/tray (precisa do build release do Tauri)

journalctl --user -u lumard-core -u lumard-ear -f
systemctl --user kill -s USR1 lumard-ear          # muta/desmuta o microfone (o pw-record é encerrado de fato)
```

Ajustes no `.env` (só chaves `LUMARD_*`/`EAR_*` são lidas pelo ouvido): `EAR_WAKE_THRESHOLD` (padrão `0.5`; suba se disparar sozinho, desça se não ouvir), `EAR_VAD_THRESHOLD` (`0.5`), `EAR_FOLLOW_UP_SECONDS` (padrão `0`; com `6`, depois de responder ele escuta mais 6 s sem precisar da wake word), `EAR_SPEAK_ALERTS=false` para não falar avisos e `EAR_LOG_LEVEL`. `EAR_PAUSE_IN_CALLS` (padrão ligado; `false` desliga): enquanto outro app usa o microfone (chamada, ditado), o ouvido ignora a wake word e não fala avisos (o toast e o Telegram seguem). O atalho "Lumard: falar" continua valendo. O launcher do desktop mostra o estado do ouvido (ouvindo/pensando/falando/mudo) pelo evento `voice.state`. Quando um pedido falado pede para mostrar algo ("me mostra as tarefas"), o agente também pode exibir um painel de texto na tela cheia de voz com `voice.show_panel` (evento efêmero `voice.panel`, 30 s).

Modelo local: `infra/ollama/run.sh` sobe o Ollama em Docker usando a iGPU via Vulkan (bem mais rápido que só CPU em um Ryzen 5 4600G) com um único modelo, `qwen3.5:4b`. Ele foi escolhido por benchmark com o prompt real do Lumard: foi o único testado que chama as ferramentas certas em conversas de vários turnos sem inventar ações. O Core manda a data/hora junto da última mensagem do usuário (e não no system prompt), anota no histórico as ferramentas que de fato rodaram em cada resposta e aquece o modelo no boot.

Comandos simples falados — "toca aí Back in Black", "abre o Obsidian" — não passam pelo modelo: `/v1/voice/turn` reconhece o pedido (`voice_intents.rs`), executa a ferramenta pelo caminho auditado normal (mesmo gate de Controle local, mesma linha em `tool_calls`) e responde em uma frase ("Tocando Back In Black, de AC/DC, no Spotify.") em ~2 s. O resto vai para o agente, que recebe só as ferramentas relevantes ao pedido (`tool_router.rs`: um núcleo fixo + grupos por palavra-chave, e o modelo pode carregar outro grupo com `tools.enable_group`).

Ao ligar o PC, o ouvido cumprimenta uma vez por boot com uma frase aleatória conforme a hora ("Bom dia, Ana. Seja bem-vindo de volta. O que você gostaria de criar hoje?"). Para abrir também o desktop em modo dev no login: `infra/systemd/install.sh --desktop-dev` (usa o Core do systemd; logs em `journalctl --user -u lumard-desktop-dev`).

Mais atalhos de voz: "Lumard, confirma" / "cancela" aceitam ou recusam a última ação pendente de risco `write` (nunca `dangerous`, e nunca com a tela bloqueada); "lembra que…" e "me lembra de…" salvam uma memória (conhecimento ou pendência). O launcher mostra num balão o que o ouvido entendeu e a resposta. Para falar sem a wake word, associe uma tecla ao item "Lumard: falar" (Configurações do Sistema > Atalhos > Adicionar aplicativo); ele envia `SIGUSR2` ao `lumard-ear`.

"Lumard, o que estou fazendo agora?" (inclusive a forma falada "o que que eu estou fazendo agora?") resume as falas por voz registradas desde a meia-noite local e descreve a captura atual da tela. Pedidos explícitos como "tira um print da minha tela" ou "testa se consegue tirar print" capturam a tela e respondem sobre a captura sem resumir o dia. A captura usa o Spectacle do KDE, só ocorre com o Controle local ligado e a sessão desbloqueada, e a imagem temporária é apagada depois da leitura. A imagem fica anexada ao pedido na conversa de voz para revisão; o histórico de falas entra apenas no contexto da resposta, sem ser gravado novamente. Se a tela não puder ser capturada, o Lumard deve dizer isso e ainda pode resumir o histórico disponível.

Ao pedir por voz que Claude Code, Codex ou OpenCode investigue um alerta recente de Docker/CasaOS, o Lumard pode abrir `agent.open_diagnostics` sem projeto cadastrado. O Core inclui no turno de voz o último alerta Docker dos 30 minutos anteriores quando a fala se refere ao problema; nomes como "cloud" e "teu scale" podem ser interpretados à luz desse aviso. O terminal usa o Controle local, registra a abertura e mantém as permissões normais da CLI.

Proatividade (`apps/core-rs/src/proactive.rs`, desligável com `LUMARD_PROACTIVE=false`): o Core lê um resumo da manhã uma vez por dia e avisa, falando e no Telegram, sobre problemas de infraestrutura (container parado, disco cheio, temperatura) e, com `GITHUB_TOKEN`, sobre PRs novos e CI com falha. PRs, CI e container parado não interrompem: saem juntos em um único "Resumo" às 09:30 e às 18:00.

Com "Responder daqui" ligado na página Agentes (vem desligado e exige o Controle local), os pedidos de permissão do Claude Code aparecem inteiros na página e na pílula, com Permitir e Negar. O terminal continua valendo: conta quem responder primeiro. Cada resposta serve só para aquele pedido, o Lumard nunca responde sozinho, e comandos que apagam, publicam ou fazem commit pedem um segundo clique. Pedidos longos demais, com algum dado sigiloso ou que são uma pergunta aberta continuam só no terminal. É preciso atualizar os hooks do Claude Code.

Se dois agentes que você abriu mudam o mesmo arquivo e os dois ainda estão no meio do pedido, a página e a pílula mostram o conflito com o nome do arquivo, e o Lumard avisa uma vez, falando e no Telegram, só com o projeto e os agentes. Se eles só trabalham na mesma pasta, aparece "mesma pasta que…", sem aviso. Ficam de fora os arquivos mudados por comandos do terminal, as edições do Antigravity e os agentes que o próprio Lumard iniciou. Cada worktree conta como uma pasta separada.

O histórico, no fim da página Agentes (vem desligado), guarda no banco local, por 30 dias, cada pedido terminado: começo do texto, projeto, duração, commits, quantos arquivos mudaram e testes vistos. "Copiar resumo" gera um texto por projeto, pronto para a daily. Só entram pedidos feitos depois de ligar e que terminaram com a sessão aberta. A duração inclui o tempo em que o agente esperou você. Os agentes que o próprio Lumard iniciou ficam de fora, porque têm o histórico deles.

Com "PRs do GitHub" ligado na página Agentes (vem desligado), o Lumard lê a cada minuto os seus PRs abertos, em todos os repositórios, e a cada 20 segundos enquanto algum CI roda. A lista mostra primeiro o que precisa de você: CI que falhou, mudanças pedidas e conflito com a base. Uma sessão na branch de um PR mostra o número e o CI dele. Quando um CI termina, o Lumard avisa só com o repositório e o número. Usa o `GITHUB_TOKEN` ou, sem ele, o login do `gh`, e só lê.

Quando um agente que você abriu termina, "o que mudou" na página Agentes mostra o que aconteceu desde o seu último pedido: a mensagem final dele (Claude Code e Codex), commits, arquivos com diff e mudanças não commitadas que sumiram. No Claude Code aparecem também os testes, lints e builds que o Lumard viu rodar. Só conta como "passou" quando o código de saída prova isso: `npm test | tail`, por exemplo, fica como não confirmado. O ponto de partida fica só em memória, então reiniciar o Core perde o do pedido em andamento.

Se um agente que você abriu fica 3 minutos esperando a sua resposta, o Lumard avisa uma vez, falando e no Telegram. O aviso diz só o projeto, o agente e o tempo; a pergunta não sai da máquina. Mude o tempo com `LUMARD_AGENT_WAIT_MINUTES` no `.env` (0 desliga). Precisa dos hooks do agente, e o Antigravity só informa as perguntas, não os pedidos de permissão.

Modelos: com `OPENAI_API_KEY`, os modos `auto`, `fast` e `think` usam a nuvem primeiro e o Ollama local como reserva; o modo `private` usa só o Ollama.

Lembretes com horário (`reminders.rs`): "me lembra às 15h de ligar pro cliente", "me lembra daqui a 20 minutos de tirar a comida", "me lembra amanhã às 9 de revisar o PR" (também sexta, meio-dia, "às 3 da tarde"). Funciona por voz e por mensagem no Telegram; o Lumard responde na hora ("Combinado, te lembro às 15 horas: ligar pro cliente") e, no horário, avisa falando e no Telegram. Se o Core estiver desligado na hora, o aviso sai quando ele voltar, dizendo que estava atrasado (até 24 h). Os próximos lembretes aparecem no log de Hoje, com "cancelar". Sem horário ("me lembra de revisar o PR"), vira pendência na memória. "Anota pra mim: …" (inclusive listas coladas no Telegram) salva uma memória.

Melhorar o reconhecimento do "Lumard": grave mais amostras em situações diferentes (de pé, longe do microfone, com música baixa) sem apagar as atuais:

```bash
systemctl --user stop lumard-ear
apps/ear-rs/target/release/lumard-ear train add 6   # acrescenta 6 gravações e refaz a wake word
systemctl --user start lumard-ear
journalctl --user -u lumard-ear -f                  # "wake word detectada score=…" / "quase detectada"
```

Se ele ainda ignorar o chamado, baixe `EAR_WAKE_THRESHOLD` (ex.: `0.45`) no `.env`; se disparar sozinho, suba. `lumard-ear rebuild` refaz a referência a partir das gravações já salvas.

Diagnóstico rápido:

- Cada chamada de modelo é registrada no journal do Core (`llm: chamada concluída`, com provedor, duração e tamanho do prompt). Um provedor que falha por crédito/cota, autenticação, 5xx ou timeout fica em pausa por alguns minutos (`llm: provedor em pausa`), e os próximos turnos vão direto para o seguinte. No modo rápido, usado pela voz, a ordem é OpenAI → Gemini → Anthropic → Ollama, e o Gemini 2.5 Flash roda sem raciocínio estendido.
- `media.play_track` toca pela interface MPRIS do Spotify e só confirma depois que o Spotify reporta `Playing`. Se o app fechar ao abrir, o erro real vem do journal (ex.: no Arch, `libayatana-indicator3.so.7` ausente → `sudo pacman -S libayatana-indicator`).
- `nenhum pedido depois da wake word` no log do ouvido traz o pico do VAD (`vad_peak`); se ficar sempre abaixo de `EAR_VAD_THRESHOLD`, baixe o limiar.

## Validação

```bash
pnpm lint
pnpm typecheck
pnpm test
pnpm build
```

## Escopo atual

Já presente no Core Rust: autenticação local, migrações SQLite, Event Bus/WebSocket, sessões/mensagens, cancelamento de geração, Ollama, GPT/OpenAI, Claude/Anthropic e Gemini/Google com tool calling, auditoria e confirmações, ferramentas de projeto/Git, pesquisa web, voz (whisper.cpp/Piper), terminais PTY e controle local de CLIs/arquivos, GitHub (leitura), ClickUp e infraestrutura (Docker/CasaOS).

Em conversas de projeto, o Core carrega automaticamente instruções e arquivos de contexto enviados pelo usuário. O agente pode consultar `git.status`, `git.diff`, `system.get_status`, `llm.list_models`, Obsidian, Telegram e, fora do modo Privado, `web.search`/`browser.open_page` usando chamadas nativas do provider. O Core valida cada chamada contra a allowlist, registra sua execução e publica `tool.started`, `tool.completed` ou `tool.failed` no Activity Stream. A interface mostra quando o modelo está pensando e quando está pesquisando. A rota autenticada `/v1/tools/:name/execute` continua disponível para diagnóstico manual.

### Agentes

A página Agentes mostra todo Claude Code, Codex, OpenCode e Antigravity aberto na máquina, em qualquer terminal, separado em "Precisam de você", "Rodando", "Prontos" e "Abertos". Os que o próprio Lumard abriu podem ser respondidos (GO / NO-GO), revisados e parados ali. Os que você abriu por fora podem ser vistos e trazidos para a frente (KDE Plasma 6, com o Controle local ligado).

A pílula no topo da tela mostra o mesmo resumo por cima das outras janelas, com o ícone de cada agente, e fica laranja quando algum precisa de você. Clique para ver a lista, clique num agente para ir até ele, arraste para mover. Para esconder ou mostrar, use a página Agentes.

Para o Lumard saber o que cada agente está fazendo, clique em **Acompanhar todos** (ou em **acompanhar** ao lado de cada um) na coluna à direita; o mesmo lugar remove. O Lumard acrescenta hooks na configuração de cada agente sem mexer nos seus e guarda antes uma cópia do arquivo em `~/.local/share/lumard/backups`:

| Agente | Arquivo | O que falta |
|---|---|---|
| Claude Code | `~/.claude/settings.json` | nada |
| Codex | `~/.codex/hooks.json` | digite `/hooks` no Codex e confie nos hooks do Lumard; sem isso ele não os roda |
| OpenCode 1.x | `~/.config/opencode/plugins/lumard-agents.js` | a versão 2 ainda não é acompanhada |
| Antigravity | `~/.gemini/config/hooks.json` | ele não avisa pedidos de permissão, só perguntas |

A pílula e a página também mostram quanto dos limites de 5h e 7d dos planos do Claude Code (assinaturas) e do Codex já foi usado. O número do Codex sai dos arquivos de sessão dele. O do Claude Code só existe para a status line, então, ao acompanhar o Claude Code, o Lumard embrulha o comando da sua `statusLine`: guarda os limites e roda o seu comando com a mesma entrada. Remover os hooks devolve o comando original. Os números são os da última resposta do agente.

Os hooks (em `infra/hooks/`) só gravam arquivos pequenos em `$XDG_RUNTIME_DIR/lumard-agents` (memória, legível só por você); o texto do último pedido fica ali até a sessão fechar. Sem os hooks a sessão aparece como aberta, sem detalhe.

### Rotinas proativas

Uma rotina (`/v1/routines`) pode ganhar um horário diário (`dailyAt`, formato `HH:MM`). O `routines_scheduler` do Core roda em background a cada minuto e, quando chega a hora (horário local da máquina), injeta o prompt da rotina numa sessão dedicada (`channel: "system"`, uma por rotina, reaproveitada a cada execução) e deixa o loop normal de tool-calling assumir — inclusive o motor de confirmação, se a rotina tentar algo `write`/`dangerous`. Nada roda fora dos trilhos: a execução fica visível como qualquer outra conversa.

Se o agente decidir que algo vale avisar, ele chama `notify.alert_user(title, message)` — risco `read`, sem confirmação (não tem ninguém pra confirmar numa rotina automática), mas limitado a 6 avisos por hora (lembretes, avisos da rotina, foco, agentes esperando resposta e infra crítica têm cota própria, de 12). Com `delivery: "digest"`, o aviso espera o próximo resumo do dia. Publica um toast no desktop (`system.notification`) e, se `TELEGRAM_BOT_TOKEN`/`TELEGRAM_CHAT_ID` estiverem configurados, também manda uma mensagem direto no Telegram.

Também estão no Core Rust jobs persistidos para ferramentas de leitura, Obsidian (busca/leitura e escrita confirmada), Telegram (status/atualizações e envio confirmado) e navegador Chromium isolado para leitura de páginas HTTPS. Ainda fora deste recorte está o controle interativo de navegador pessoal (sessões, cliques e formulários), além do Google Calendar.

Exemplo de cadastro e consulta:

```bash
TOKEN="$(cat ~/.local/share/lumard/auth.token)"
curl -X POST http://127.0.0.1:7341/v1/projects \
  -H "Authorization: Bearer $TOKEN" -H 'content-type: application/json' \
  -d '{"slug":"loja-exemplo","name":"Loja Exemplo","path":"/caminho/absoluto/loja-exemplo"}'
```
