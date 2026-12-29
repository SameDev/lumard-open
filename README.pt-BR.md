# Lumard

[English](README.md)

O Lumard é um agente pessoal para devs que roda na sua própria máquina Linux.

Ele acompanha seus agentes de código, repositórios, tarefas e containers, e avisa quando algo precisa de você. Dá para falar ou digitar, e ele pode passar trabalho para Claude Code, Codex, OpenCode ou Antigravity e depois mostrar o diff. Fora algumas ações locais que você mesmo libera, ele pede o seu GO antes de mudar qualquer coisa.

> O Lumard fala português do Brasil e inglês: interface, respostas, avisos, linha de comando e voz. Ele começa em inglês; para trocar, abra Settings → Preferences → Language.

![A página Agentes: um agente esperando permissão com os botões Permitir e Negar, dois trabalhando, um pronto e os limites dos planos ao lado](docs/images/agents-page.png)

## Todos os agentes de código em um lugar

Quem usa vários agentes de código ao mesmo tempo conhece a cena: um deles para, faz uma pergunta e você só percebe bem depois. O Lumard acha toda sessão de Claude Code, Codex, OpenCode e Antigravity aberta na máquina, inclusive as que você mesmo abriu. A página Agentes mostra quais precisam de você e quais ainda estão trabalhando ou já terminaram.

<p align="center">
  <img src="docs/images/agents-pill.png" width="420" alt="A pílula flutuante: fechada enquanto os agentes trabalham, com borda laranja quando um precisa de você, e aberta com um pedido de permissão, a lista de agentes e os limites dos planos">
</p>

O mesmo resumo fica em uma pílula pequena por cima das janelas, que ganha uma borda laranja quando um agente precisa de você. Clique em um agente para ir até a janela dele (só no KDE Plasma 6).

A pílula e a página também mostram quanto você já usou dos limites de 5 horas e 7 dias, no Claude Code (planos por assinatura) e no Codex.

O Lumard sabe o que cada sessão está fazendo por meio de hooks na configuração daquele agente. Você instala e remove pela página Agentes, e os seus hooks ficam como estão. Os do Lumard gravam arquivos pequenos em memória, na sua máquina, e não enviam nada pela rede.

Se dois agentes mudam o mesmo arquivo enquanto os dois ainda trabalham, o Lumard avisa e mostra qual é o arquivo. Ele vê as edições feitas pelas ferramentas de edição do Claude Code, do Codex e do OpenCode, não os arquivos mudados por comandos do terminal. Worktrees separados nunca contam como conflito.

A mesma página pode acompanhar os seus PRs abertos no GitHub: CI, revisão e conflitos, com o número do PR ao lado do agente que está naquela branch. O Lumard avisa quando um CI termina. Vem desligado, só lê, e usa o `GITHUB_TOKEN` ou o seu login do `gh`.

Quando um agente termina, a página mostra o que mudou desde o seu último pedido: a mensagem final dele (Claude Code e Codex), commits, arquivos e diffs. No Claude Code ela também lista os testes que o Lumard viu rodar, e só diz que passaram quando o código de saída prova isso.

<p align="center">
  <img src="docs/images/agents-report.png" width="720" alt="Uma sessão pronta: a mensagem final, os testes que passaram, um commit e os arquivos mudados com um diff aberto">
</p>

Ligue o histórico para guardar por 30 dias o que cada agente fez: o pedido, a duração, commits, arquivos mudados e testes. Dá para voltar dia a dia e copiar um resumo para a daily. Vem desligado, fica no banco local e pode ser apagado quando quiser.

<p align="center">
  <img src="docs/images/agents-day.png" width="720" alt="PRs abertos com o CI de cada um e, abaixo, os pedidos feitos aos agentes hoje">
</p>

Também dá para responder aos pedidos de permissão do Claude Code pela pílula ou pela página. Isso vem desligado. O comando aparece inteiro, com Permitir e Negar, cada resposta vale só para aquele pedido, e comandos que apagam ou publicam algo pedem um segundo clique. O pedido continua aberto no terminal, e vale quem responder primeiro.

Se um agente fica 3 minutos esperando você, o Lumard avisa por voz e no Telegram, se estiverem configurados. O aviso diz o projeto, o agente e o tempo, nunca a pergunta. Mude o tempo com `LUMARD_AGENT_WAIT_MINUTES` (0 desliga).

| Agente | Trabalhando / pronto | Pedidos de permissão | Perguntas |
| --- | --- | --- | --- |
| Claude Code | sim | sim | sim |
| Codex (confie nos hooks uma vez em `/hooks`) | sim | sim | não |
| OpenCode 1.x | sim | sim | sim |
| Antigravity | sim | não | sim |

As imagens mostram a interface real com projetos de mentira.

## O que mais ele faz

Para falar com o Lumard, é só chamar pelo nome. A sua fala é transcrita na própria máquina com whisper.cpp, e ele responde com Piper, Kokoro ou Supertonic, que também rodam localmente. Se preferir, digite no chat.

O modelo é você que escolhe: Ollama na sua máquina, ou OpenAI, Anthropic e Gemini com as suas chaves. O modo Privado usa só o Ollama e desliga o acesso à web.

- Passe uma tarefa para um agente de código em um terminal e revise o diff do Git quando ele terminar. O Lumard nunca digita nos agentes que você mesmo abriu, nem os encerra.
- Deixe ele abrir aplicativos e projetos, tocar música no Spotify, ler e escrever arquivos nas pastas que você permitir. Isso se chama controle local e vem desligado.
- Conecte Telegram, GitHub (só leitura), ClickUp, Obsidian, Docker e CasaOS. Criar ou mover tarefa no ClickUp pede a sua confirmação.
- Guarde nele tarefas, lembretes, sessões de foco e rotinas. Na memória, ele só salva o que você mandar.

## Como você continua no controle

O servidor escuta em `127.0.0.1`, e toda rota, menos `/health`, exige um token criado na primeira execução.

Cada ferramenta é marcada como `read`, `write` ou `dangerous`. As de escrita esperam a sua confirmação, e as perigosas também pedem que você digite o nome da ferramenta. O controle local é a exceção: depois de ligado, o que você pede diretamente, como abrir um aplicativo ou escrever um arquivo, roda sem uma segunda confirmação.

Depois que o Lumard lê conteúdo de fora (web, GitHub, ClickUp, Telegram), o controle local fica bloqueado até a sua próxima mensagem. Toda chamada de ferramenta fica registrada, e dá para ver o registro no app.

## Requisitos

- Linux. O desenvolvimento é feito em Arch com KDE Plasma 6 e PipeWire; o controle de janelas e a captura de tela dependem do KDE.
- Rust stable, Node.js 22+ e pnpm 9+. O Node só serve para compilar a interface.
- [Pacotes de sistema do Tauri](https://v2.tauri.app/start/prerequisites/) para o app desktop.
- Pelo menos um modelo: [Ollama](https://ollama.com) ou uma chave de API.

## Teste o demo

```bash
pnpm install
pnpm demo pt
```

O Lumard abre no navegador em `http://127.0.0.1:5199`, com projetos e tarefas de mentira. Você precisa das versões de Rust, Node.js e pnpm listadas acima, mas não de chave de API nem de modelo. As respostas do chat já vêm prontas. As ferramentas rodam de verdade, em uma pasta temporária que é apagada quando você aperta Ctrl+C.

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
- Quando é o Lumard que abre o Antigravity, ele roda sem os pedidos de permissão. Revise o trabalho antes de aceitar.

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
| `apps/language-rs` | Textos em inglês e português do lado Rust |
| `packages/contracts` | Tipos compartilhados entre interface e Core |
| `packages/database` | Migrations SQL |

O [`AGENTS.md`](AGENTS.md) descreve a arquitetura e o modelo de segurança.

## Créditos

A pixel art do CLI é baseada na **ENA**, personagem criada por **[Joel G](https://www.youtube.com/@JoelG)**. A ENA pertence ao Joel G. O Lumard é um projeto não oficial, sem vínculo com o Joel G ou a ENA Team nem endosso deles, e a licença do projeto não cobre a personagem. O mascote do desktop, Éle, é um personagem original deste projeto. Veja [CREDITS.md](CREDITS.md).

## Licença

O código está sob a [licença MIT](LICENSE). A personagem ENA não é coberta por ela.
