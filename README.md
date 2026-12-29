# Lumard

[Português](README.pt-BR.md)

Lumard is a personal agent for developers that runs on your own Linux machine.

It watches your coding agents, repositories, tasks and containers, and tells you when something needs you. You can talk or type to it, and it can hand work to Claude Code, Codex, OpenCode or Antigravity and show you the diff afterwards. Apart from a few local actions that you turn on yourself, it asks for your GO before changing anything.

> Lumard speaks English and Brazilian Portuguese: interface, answers, alerts, command line and voice. It starts in English; change it in Settings → Preferences → Language.

![The Agentes page: one agent waiting for a permission with allow and deny buttons, two working, one finished, and the plan limits on the side](docs/images/agents-page.png)

## Every coding agent in one place

If you run several coding agents at once, sooner or later one of them stops to ask you something and you don't notice. Lumard finds every Claude Code, Codex, OpenCode and Antigravity session open on the machine, including the ones you started yourself. The Agentes page shows which ones need you and which are still working or already done.

<p align="center">
  <img src="docs/images/agents-pill.png" width="420" alt="The floating pill: closed while agents work, outlined in orange when one needs you, and open with a permission request, the list of agents and the plan limits">
</p>

The same summary sits in a small pill on top of your windows, with an orange outline when an agent needs you. Click an agent to jump to its window (this needs KDE Plasma 6).

The pill and the page also show how much of your 5-hour and 7-day limits you have used, for Claude Code (subscription plans) and Codex.

Lumard learns what a session is doing from hooks in that agent's configuration. You install and remove them on the Agentes page, and your own hooks stay as they are. The hooks write small files in memory on your machine and send nothing over the network.

If two agents edit the same file while both are still working, Lumard warns you and shows which file. It sees edits made with the editing tools of Claude Code, Codex and OpenCode, not files changed by shell commands. Separate worktrees never count as a conflict.

The same page can follow your open pull requests on GitHub: CI, reviews and merge conflicts, with the PR number next to the agent working on that branch. Lumard tells you when a CI run ends. It is off by default, only reads, and uses `GITHUB_TOKEN` or your `gh` login.

When an agent finishes, the page shows what changed since your last request: its final message (Claude Code and Codex), commits, files and diffs. For Claude Code it also lists the tests Lumard saw running, and says they passed only when the exit code proves it.

<p align="center">
  <img src="docs/images/agents-report.png" width="720" alt="A finished session: the final message, the checks that passed, a commit and the changed files with one diff open">
</p>

Turn on the history to keep what each agent did for 30 days: the request, how long it took, commits, changed files and checks. You can go back day by day and copy a summary for your daily. It is off by default, stays in the local database, and can be erased at any time.

<p align="center">
  <img src="docs/images/agents-day.png" width="720" alt="Open pull requests with their CI, followed by the requests made to agents today">
</p>

You can also answer Claude Code's permission prompts from the pill or the page. This is off by default. The full command is shown with allow and deny buttons, each answer counts for that one request, and commands that delete or publish something take a second click. The prompt stays open in the terminal too, and the first answer wins.

If an agent waits for you for 3 minutes, Lumard tells you by voice and on Telegram, when you have them set up. The alert names the project, the agent and the time, never the question. Change the time with `LUMARD_AGENT_WAIT_MINUTES` (0 turns it off).

| Agent | Working / done | Permission prompts | Questions |
| --- | --- | --- | --- |
| Claude Code | yes | yes | yes |
| Codex (trust the hooks once in `/hooks`) | yes | yes | no |
| OpenCode 1.x | yes | yes | yes |
| Antigravity | yes | no | yes |

The screenshots show the real interface with made-up projects.

## What else it does

You can talk to Lumard by saying its name. Speech is transcribed on your machine with whisper.cpp, and it answers with Piper, Kokoro or Supertonic, which also run locally. Typing in the chat works too.

It runs on the model you pick: Ollama on your machine, or OpenAI, Anthropic and Gemini with your own keys. Private mode uses only Ollama and turns web access off.

- Give a task to a coding agent in a terminal and review its Git diff when it finishes. Lumard never types into the agents you opened yourself, and never stops them.
- Let it open apps and projects, play music on Spotify, and read and write files in the folders you allow. This is called local control, and it is off by default.
- Connect Telegram, GitHub (read only), ClickUp, Obsidian, Docker and CasaOS. Creating or moving a ClickUp task needs your confirmation.
- Keep tasks, reminders, focus sessions and routines in it. It only saves something to memory when you say so.

## How it keeps you in control

The server listens on `127.0.0.1`, and every route except `/health` needs a token created on the first run.

Each tool is marked `read`, `write` or `dangerous`. Writes wait for your confirmation, and dangerous tools also ask you to type the tool's name. Local control is the exception: once it is on, things you ask for directly, such as opening an app or writing a file, run without a second confirmation.

After Lumard reads content from outside (web, GitHub, ClickUp, Telegram), local control stays blocked until your next message. Every tool call is recorded, and you can see the record in the app.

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

This opens Lumard in the browser at `http://127.0.0.1:5199` with made-up projects and tasks. You need the Rust, Node.js and pnpm versions listed above, but no API key or model. The chat answers are scripted. The tools do run, inside a temporary folder that is deleted when you press Ctrl+C. `pnpm demo pt` opens it in Portuguese.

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

- It is built for one person on one machine, without accounts or multi-user support.
- Hosted models receive your conversation and the context Lumard attaches to it. Use private mode to keep that on your machine.
- With local control on, the assistant can overwrite files in the allowed folders. Its own file changes can be undone for 7 days (last 100, up to 200 MB of copies), unless the file changed afterwards. What coding agents, terminals and project commands do is not covered.
- Remote access uses plain HTTP. Use it only inside a VPN such as Tailscale.
- When Lumard starts Antigravity, it runs with its permission prompts disabled. Review its work before you accept it.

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
| `apps/language-rs` | English and Portuguese text helpers for the Rust side |
| `packages/contracts` | Types shared by the interface and the core |
| `packages/database` | SQL migrations |

[`AGENTS.md`](AGENTS.md) describes the architecture and the security model.

## Credits

The pixel art in the CLI is based on **ENA**, a character created by **[Joel G](https://www.youtube.com/@JoelG)**. ENA belongs to Joel G. Lumard is an unofficial project, not affiliated with or endorsed by Joel G or the ENA Team, and the project's license does not cover the character. The desktop mascot, Éle, is an original character of this project. See [CREDITS.md](CREDITS.md).

## License

The code is under the [MIT License](LICENSE). The ENA character is not covered by it.
