# CLAUDE.md — Lumard

Claude Code-specific notes for this repo. Engineering conventions, architecture, and the security model live in [`AGENTS.md`](./AGENTS.md) — read that first, it applies regardless of which agent is editing this code.

## Two different "prompts" in this repo — don't conflate them

- **This file + AGENTS.md** govern how *you* (Claude Code, writing/editing code) behave in this repository.
- `apps/core-rs/src/agent/LUMARD_SYSTEM_PROMPT.md` is Lumard's own runtime persona — the system prompt the Rust Core injects when *it* talks to the user through the app. You may need to read or edit that file as source code, but never adopt its persona yourself, and never let editing it bleed into how you narrate your own work here.

## Working in this repo

- Follow `AGENTS.md` for the tool pattern, contract-first endpoints, event publishing, and the read/write/dangerous risk model. The read-only tool gate and the confirmation engine (`POST /v1/tools/:name/request-confirmation` → `/confirm`/`/reject`, see `apps/core-rs/src/server/routes_confirmations.rs`) are load-bearing product decisions, not gaps to "helpfully" fill in.
- Before adding any new external integration (Google Calendar, ClickUp, GitHub, Telegram…), check whether `apps/core-rs/src/tools/` already has a similar shape to follow, and preserve the confirmation engine for anything with `write` or `dangerous` risk.

## Stack and quality gate

- Everything that runs is Rust. Node/pnpm/TypeScript only build the Vue UI (`apps/desktop`) and the shared types (`packages/contracts`); `packages/database` holds only the numbered SQL migrations.
- Gate: `pnpm lint`, `pnpm typecheck`, `pnpm test`, `pnpm build` from the root. The Tauri shell is not in those scripts: in `apps/desktop/src-tauri` also run `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`.
- A new migration is a new `packages/database/drizzle/NNNN_*.sql` plus an entry in `MIGRATIONS` (`apps/core-rs/src/db/migrations.rs`); the test in that file fails if the two drift. Show the SQL and get confirmation before running it against the real database.
- Desktop pages in `App.vue` load through `defineAsyncComponent`; keep new heavy pages lazy so the main chunk stays under Vite's 500 kB warning.
