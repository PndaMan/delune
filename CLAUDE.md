# Working on delune with Claude

## Usage limits (standing rule, 2026-12-20)
- Use Opus for the main session and every agent. Never Sonnet.
- Run at most 3 agents in parallel. Queue the rest.
- Clear or compact the context between UI rounds and other large batches, so each turn re-reads less.
