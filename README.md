# Lumard

[Português](README.pt-BR.md)

A personal assistant that runs on your own Linux machine. You talk or type, it reads the state of your projects, tasks and containers, and it asks for your GO before it changes anything outside a few local actions you opt into.

> Lumard speaks Brazilian Portuguese. The interface, the voice commands and the replies are in PT-BR; there is no English version of the app yet.

## What it does

- **Voice and chat.** A wake word ("Lumard"), local transcription with whisper.cpp and local speech with Piper, Kokoro or Supertonic.
- **Your choice of model.** Ollama on your machine, or OpenAI, Anthropic and Gemini with your own keys. Private mode uses only Ollama and turns web access off.
- **Local control, off by default.** Opens apps and projects, plays music on Spotify, reads and writes files inside the folders you allow.
- **Coding agents.** Hands a task to Claude Code, Codex, OpenCode or Antigravity in a terminal, then shows you the Git diff to review.
- **Integrations.** Telegram, GitHub (read only), ClickUp (creating or moving a task needs your confirmation), Obsidian, Docker and CasaOS.
- **Daily tools.** Tasks, reminders, focus sessions, routines and memory that is only saved when you say so.

## How it keeps you in control

- The server listens on `127.0.0.1` and every route except `/health` needs a token created on first run.
- Every tool is marked `read`, `write` or `dangerous`. Writes wait for your confirmation; dangerous ones also ask you to type the tool's name.
- Local control is the exception: once you turn it on, actions you ask for directly, such as opening an app or writing a file, run without a second confirmation.
- After Lumard reads outside content (web, GitHub, ClickUp, Telegram), local control stays blocked until your next message.
- Every tool call is recorded and visible in the app.

## Requirements

- Linux. It is developed on Arch with KDE Plasma 6 and PipeWire; window control and screen capture depend on KDE.
- Rust stable, Node.js 22+ and pnpm 9+. Node is only used to build the interface.
- [Tauri's system packages](https://v2.tauri.app/start/prerequisites/) for the desktop app.
- At least one model: [Ollama](https://ollama.com) or an API key.

## Try the demo

```bash
pnpm install
pnpm demo
```

It opens Lumard in the browser at `http://127.0.0.1:5199` with made-up projects and tasks. No API key or model is needed: the chat answers are scripted, but the tools really run, inside a temporary folder that is deleted when you press Ctrl+C. It needs the Rust, Node.js and pnpm versions listed above.

## Getting started

```bash
pnpm install
cp .env.example .env
ollama pull qwen3:8b   # or put an API key in .env
pnpm --filter @lumard/desktop tauri:dev
```

This starts the core, the interface and the desktop app. Set `LUMARD_USER_NAME` in `.env` if you want to be called by name. Every integration is off until you fill in its keys; `.env.example` explains each one.

To run it in the background with voice:

```bash
cargo build --release --manifest-path apps/ear-rs/Cargo.toml
apps/ear-rs/target/release/lumard-ear train   # records you saying "Lumard"
infra/systemd/install.sh --routines
```

The [full guide](docs/guia.md) (in Portuguese) covers voice setup, Telegram, routines and troubleshooting.

## Limits

- Built for one person on one machine. There are no accounts and no multi-user support.
- Hosted models receive your conversation and the context Lumard attaches to it. Use private mode to keep that on your machine.
- With local control on, the assistant can overwrite files in the allowed folders. Its own file changes can be undone for 7 days (last 100, up to 200 MB of copies), unless the file changed afterwards. What coding agents, terminals and project commands do is not covered.
- Remote access uses plain HTTP. Use it only inside a VPN such as Tailscale.
- Antigravity runs with its permission prompts disabled. Review its work before you accept it.

## Development

```bash
pnpm lint
pnpm typecheck
pnpm test
pnpm build
```

| Folder | What it is |
| --- | --- |
| `apps/core-rs` | Rust/Axum server: agent, tools, database |
| `apps/desktop` | Vue interface and Tauri app |
| `apps/ear-rs` | Microphone, wake word and playback |
| `apps/cli` | `lumard`, the remote command line |
| `apps/brain-rs` | Small local intent classifier |
| `packages/contracts` | Types shared by the interface and the core |
| `packages/database` | SQL migrations |

[`AGENTS.md`](AGENTS.md) describes the architecture and the security model.

## Credits

Lumard's mascot and the pixel art in the CLI are based on **ENA**, a character created by **[Joel G](https://www.youtube.com/@JoelG)**. ENA belongs to Joel G. Lumard is an unofficial project, not affiliated with or endorsed by Joel G or the ENA Team, and the project's license does not cover the character. See [CREDITS.md](CREDITS.md).

## License

The code is under the [MIT License](LICENSE). The ENA character is not covered by it.
