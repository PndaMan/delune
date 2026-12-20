# Working rules for Claude sessions

## Usage (standing rule, set by Aidan 2026-12-20)
- Use Opus for the main session and for every agent it starts. Never pick Sonnet or Haiku.
- Run at most 3 agents at a time. Queue the rest until one finishes.
- Clear or compact context between rounds so each turn re-reads less. Hand agents short, self-contained briefs instead of long histories.
- At the end of every round, write `~/.local/share/delune-agents/handoffs/<session-or-area>.md`: current state, open PRs with head SHAs, next steps, and the standing rules that apply. A fresh session must be able to take over from that file alone, so a long session can be closed and replaced.
- Sessions on orca auto-compact at 200k tokens (`autoCompactWindow` in `~/.claude/settings.json`).
