# Lumard

[English](README.md)

Um assistente pessoal que roda na sua própria máquina Linux. Você fala ou digita, ele lê o estado dos seus projetos, tarefas e containers, e pede o seu GO antes de mudar qualquer coisa fora de algumas ações locais que você escolhe liberar.

> O Lumard fala português do Brasil: interface, comandos de voz e respostas.

## O que ele faz

- **Voz e chat.** Palavra de ativação ("Lumard"), transcrição local com whisper.cpp e fala local com Piper, Kokoro ou Supertonic.
- **O modelo que você quiser.** Ollama na sua máquina, ou OpenAI, Anthropic e Gemini com as suas chaves. O modo Privado usa só o Ollama e desliga o acesso à web.
- **Controle local, desligado por padrão.** Abre aplicativos e projetos, toca música no Spotify, lê e escreve arquivos nas pastas que você permitir.
- **Agentes de código.** Passa uma tarefa para Claude Code, Codex, OpenCode ou Antigravity em um terminal e depois mostra o diff do Git para você revisar.
- **Integrações.** Telegram, GitHub (só leitura), ClickUp (criar ou mover tarefa pede a sua confirmação), Obsidian, Docker e CasaOS.
- **Dia a dia.** Tarefas, lembretes, sessões de foco, rotinas e memória que só é salva quando você manda.

## Como você continua no controle

- O servidor escuta em `127.0.0.1`, e toda rota, menos `/health`, exige um token criado na primeira execução.
- Toda ferramenta é marcada como `read`, `write` ou `dangerous`. Escritas esperam a sua confirmação; as perigosas também pedem que você digite o nome da ferramenta.
- O controle local é a exceção: depois de ligado, o que você pede diretamente, como abrir um aplicativo ou escrever um arquivo, roda sem uma segunda confirmação.
- Depois que o Lumard lê conteúdo de fora (web, GitHub, ClickUp, Telegram), o controle local fica bloqueado até a sua próxima mensagem.
- Toda chamada de ferramenta fica registrada e visível no app.

## Requisitos

- Linux. O desenvolvimento é feito em Arch com KDE Plasma 6 e PipeWire; o controle de janelas e a captura de tela dependem do KDE.
- Rust stable, Node.js 22+ e pnpm 9+. O Node só serve para compilar a interface.
- [Pacotes de sistema do Tauri](https://v2.tauri.app/start/prerequisites/) para o app desktop.
- Pelo menos um modelo: [Ollama](https://ollama.com) ou uma chave de API.

## Teste o demo

```bash
pnpm install
pnpm demo
```

O Lumard abre no navegador em `http://127.0.0.1:5199`, com projetos e tarefas de mentira. Não precisa de chave de API nem de modelo: as respostas do chat são prontas, mas as ferramentas rodam de verdade, dentro de uma pasta temporária apagada quando você aperta Ctrl+C. Precisa das versões de Rust, Node.js e pnpm listadas acima.

## Primeiros passos

```bash
pnpm install
cp .env.example .env
ollama pull qwen3:8b   # ou coloque uma chave de API no .env
pnpm --filter @lumard/desktop tauri:dev
```

Isso sobe o Core, a interface e o app desktop. Preencha `LUMARD_USER_NAME` no `.env` se quiser ser chamado pelo nome. Toda integração fica desligada até você preencher as chaves dela; o `.env.example` explica cada uma.

Para deixar rodando em segundo plano, com voz:

```bash
cargo build --release --manifest-path apps/ear-rs/Cargo.toml
apps/ear-rs/target/release/lumard-ear train   # grava você dizendo "Lumard"
infra/systemd/install.sh --routines
```

O [guia completo](docs/guia.md) cobre voz, Telegram, rotinas e solução de problemas.

## Limites

- Feito para uma pessoa em uma máquina. Não tem contas nem suporte a vários usuários.
- Modelos na nuvem recebem a sua conversa e o contexto que o Lumard anexa a ela. Use o modo Privado para manter isso na sua máquina.
- Com o controle local ligado, o assistente pode sobrescrever arquivos nas pastas permitidas. As alterações que ele mesmo faz podem ser desfeitas por 7 dias (últimas 100, até 200 MB de cópias), a menos que o arquivo mude depois. O que agentes de código, terminais e comandos do projeto fazem não entra.
- O acesso remoto usa HTTP puro. Use só dentro de uma VPN, como o Tailscale.
- O Antigravity roda sem os pedidos de permissão dele. Revise o trabalho antes de aceitar.

## Desenvolvimento

```bash
pnpm lint
pnpm typecheck
pnpm test
pnpm build
```

| Pasta | O que é |
| --- | --- |
| `apps/core-rs` | Servidor Rust/Axum: agente, ferramentas, banco |
| `apps/desktop` | Interface Vue e app Tauri |
| `apps/ear-rs` | Microfone, palavra de ativação e reprodução |
| `apps/cli` | `lumard`, a linha de comando remota |
| `apps/brain-rs` | Pequeno classificador local de intenções |
| `packages/contracts` | Tipos compartilhados entre interface e Core |
| `packages/database` | Migrations SQL |

O [`AGENTS.md`](AGENTS.md) descreve a arquitetura e o modelo de segurança.

## Créditos

O mascote do Lumard e a pixel art do CLI são baseados na **ENA**, personagem criada por **[Joel G](https://www.youtube.com/@JoelG)**. A ENA pertence ao Joel G. O Lumard é um projeto não oficial, sem vínculo com o Joel G ou a ENA Team nem endosso deles, e a licença do projeto não cobre a personagem. Veja [CREDITS.md](CREDITS.md).

## Licença

O código está sob a [licença MIT](LICENSE). A personagem ENA não é coberta por ela.
