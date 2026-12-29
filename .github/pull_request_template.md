<!-- Title: Conventional Commits, e.g. feat(agents): warn when two agents edit the same file -->

<!-- What changes for the person using Lumard, and why. One or two sentences. -->

- **Main change:** what it does now.

<!-- Closes #123 -->

<!-- Keep this section only if people must do something after updating: a new variable, a migration, a hook to reinstall. -->
## After updating

## Testing

<!-- What you ran and what you saw. Say what you did not test. For interface changes, add a screenshot with made-up data. -->

- [ ] `pnpm lint`, `pnpm typecheck`, `pnpm test` and `pnpm build`
- [ ] If the Tauri shell changed, in `apps/desktop/src-tauri`: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` and `cargo test`
- Not tested:

## Safety

<!-- Delete the lines that do not apply. The rules are in AGENTS.md. -->

- [ ] No secrets or personal data in the code, tests, screenshots or logs
- [ ] New tools declare an honest `risk`, and `write` or `dangerous` ones go through confirmation
- [ ] New migrations are listed in `MIGRATIONS`, with the SQL explained above
- [ ] Tests use fakes for external services, never the real ones

## Limits

<!-- What this does not cover. Delete the section if there is nothing to say. -->
