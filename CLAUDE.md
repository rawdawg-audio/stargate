# Stargate — Claude Code instructions

The repository's instructions for coding agents live in `AGENTS.md`, shared with other tools so there is one copy
to keep current. Edit the rules there, not here.

@AGENTS.md

## Claude Code specifics

- Keep the session's task list current and end multi-step turns with the wrap-up, as the app expects.
- For broad reviews, independent reviewer agents that get the code rather than your conclusions find more; verify
  each finding yourself before reporting it.
- Commits end with the attribution trailer the harness specifies.
