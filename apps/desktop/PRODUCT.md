# Product

<!-- impeccable:product-schema 1 -->

## Platform

web
[Tauri desktop shell around a Vue/Vite web app — design language is not OS-native, so this counts as `web`.]

## Stack

delegated: existing codebase — Vue 3 + Vite + Tauri 2, Tailwind (utilities and icons only; the look comes from the tokens in `src/theme.css`), Pinia for state.

## Users

[Inferred from AGENTS.md and the runtime system prompt, not yet confirmed by interview.]

Single user: the person who runs Lumard on their own machine, typically a builder/engineer working across several projects, who uses it daily as a personal command center.

## Product Purpose

[From AGENTS.md `## What Lumard is`.]

Lumard is the user's local-first personal assistant / cognitive alter ego. It centralizes tasks, projects, memory, and (planned) delegation to other coding agents. Everything runs on the user's own machine; nothing external is trusted by default. Success = the user can see and act on his real state (tasks, projects, memory, connections, active usage) faster and with more clarity than scattered tools would give him, without the interface pretending to be more capable or more "alive" than it is.

## Positioning

Not a generic AI chat product. Two things a cloud AI-assistant SaaS could not truthfully copy:

1. **Local-first, loopback-only backend** — Core binds to `127.0.0.1`, holds the only copy of provider API keys, and nothing leaves the machine except explicit, audited external calls (web search, configured integrations). The desktop UI is a thin authenticated client, never a keyholder.
2. **An explicit, honest capability boundary** — every tool has a `read`/`write`/`dangerous` risk tier; `write`/`dangerous` actions require a confirmation round-trip (not yet fully wired) and are visible in an activity/audit trail. The system prompt forbids Lumard from claiming an action happened when it didn't. The UI's job is to make this boundary and audit trail *visible*, not to hide it behind a friendly chat bubble.

## Operating Context

The user runs this as a native desktop app (Tauri) on Linux, likely alongside a terminal and other dev tools, often while actively working other projects. Core surfaces already in the app: chat conversations, a floating widget/launcher (quick-access mini chat outside the main window), projects (with file uploads), memory (categorized: identity/projects/decisions/people/ideas/pending/knowledge per the system prompt), routines, tasks, connections/providers (LLM provider + model config), usage (per-provider usage bars), capabilities (tool list with risk tags), activity (audit timeline), settings, and a voice interaction overlay (mic-driven, orb-based, listening/thinking/responding/speaking states).

## Capabilities and Constraints

- Every `/v1/*` route and the events WebSocket requires a bearer token; `/health` is the only open route. The UI never touches provider API keys directly.
- Tool risk tiers (`read`/`write`/`dangerous`) are a real security model, not decoration — the UI must be able to show risk level per tool/action and distinguish "happened" from "pending confirmation" from "rejected/expired."
- Voice is push/toggle-driven browser STT/TTS, not a continuous real-time audio channel — the UI must not visually imply an always-listening presence.
- PT-BR is the default user-facing language (chat, system-prompt-driven copy); UI chrome/labels currently follow whatever the file already uses, mixed EN/PT-BR is acceptable for chrome, but assistant-facing copy defaults PT-BR.
- No test runner/lint/build shortcuts: `pnpm lint`, `pnpm typecheck`, `pnpm test`, `pnpm build` (via Turborepo) must pass before any redesign work is considered done.

## Brand Commitments

- Name: **Lumard**. Mark: `src/components/BrandMark.vue`, an L followed by an orange slash (`#db582a`). App icon in `src-tauri/icons/`. Spec in DESIGN.md.
- Voice/personality (from `LUMARD_SYSTEM_PROMPT.md`, runtime persona — informs UI tone, not copy to imitate literally): direct, precise, a counterpoint rather than an echo, no generic AI-product aesthetic, no purple/blue auto-gradients, no corporate filler language, no gratuitous emoji; the only desktop mascot is Éle, a small pixel-art animal (see DESIGN.md). The CLI has its own pixel art, which is intentional and separate. Explicit stated aesthetic affinities: instruments, terminals, files, archives/libraries, observatories, architecture, modernism, elegant brutalism, analog science fiction. Symbols must be explicable in one sentence or they're decoration.

## Evidence on Hand

- Full current implementation exists (`apps/desktop/src/App.vue`, `style.css`, `components/`) — treated as anti-reference/evidence for the redesign per the user's explicit "don't stick to anything current" instruction, not as a preserved baseline.
- No user research, testimonials, or metrics exist beyond the user's own daily use. Do not fabricate any.

## Product Principles

1. Legibility and density beat spectacle — this is a daily-driver operate tool for one demanding user, not a marketing surface; atmosphere must never cost scan speed on tasks/memory/activity lists.
2. Make the security/capability model visible, not decorative — risk tiers, confirmation state, and audit trail are real product truth and deserve real visual weight.
3. One mark and one mascot. The L/ identifies the product; Éle shows state. New motifs must be explicable in a sentence.
4. Reversible over risky where the two tie — this app has no confirmation engine yet for write/dangerous actions; the UI should never visually imply an action completed that didn't.

## Accessibility & Inclusion

No product-specific requirement established yet beyond ordinary desktop-app keyboard/contrast expectations; not yet confirmed by interview.
