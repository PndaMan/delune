# Working rules for Claude sessions

## Usage (standing rule, set by Aidan 2026-12-20)
- Use Opus for the main session and for every agent it starts. Never pick Sonnet or Haiku.
- Run at most 3 agents at a time. Queue the rest until one finishes.
- Clear or compact context between rounds so each turn re-reads less. Hand agents short, self-contained briefs instead of long histories.
- At the end of every round, write `~/.local/share/delune-agents/handoffs/<session-or-area>.md`: current state, open PRs with head SHAs, next steps, and the standing rules that apply. A fresh session must be able to take over from that file alone, so a long session can be closed and replaced.
- Sessions on orca auto-compact at 200k tokens (`autoCompactWindow` in `~/.claude/settings.json`).

## Quality (standing rule, set by Aidan 2026-12-24)
- **Walk first.** A fix for something he reported starts with a walk (`ios/walks/README.md`) or test that fails on main for that reason, and ends with the same one passing. Link both runs in the pull request. Never loosen a walk to get it green.
- **No self-grading.** Before merging anything a person sees or taps, start a fresh agent as judge. Give it his own words and the pull request number, not your summary. It answers PASS or FAIL; one fault he would notice is a FAIL.
- **He picks designs.** New or reshaped screens: draw two or three options with the app's real views and demo data (`DemoScreen`, drawn by `StillsTests`), show him, and build only his pick. One round of critique, not twelve.
- **This repo is public.** No TestFlight comments, tester names, addresses, tokens or library titles in code, logs, commits, pull requests or artifacts.
- `.claude/rulebook.json` holds the same rules for the private rulebook plugin, which also restarts a session after a usage limit. Change both together.
