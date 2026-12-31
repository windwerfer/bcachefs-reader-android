# Grok

A Grok agent reads this folder. The other documents were written for Claude. Where this folder and those documents disagree about the agent itself, this folder wins. The product rules stay in [rules](../rules.md) and [AGENTS.md](../../../AGENTS.md).

What is true only for Grok is written here. It is not added to a shared document as if it held for every agent. A shared document gets a pointer, not the Grok-only rule.

## The turn

`scripts/manager-turn.sh` stays as it is. `status`, `take` and `release` work from this session. `hold` and `wait` look for a process named `claude` and then read Claude's usage, so they stop at once here.

Take the turn with `CLAUDE_CONFIG_DIR` set to a directory whose base name is `grok`, so this session is not recorded as the account `.claude`. On this computer that directory is `/var/tmp/abfs/turn-identity/grok`.

With only this session running, no heartbeat is needed. The turn stays until `release`.

## Context

The five-minute cache in [worker.md](../worker.md) and the quota section of [rules.md](../rules.md) is Claude's. A Grok subagent keeps its conversation for the whole job.

Grok Build unloads a local session that has sat quiet for five minutes and opens it again from its saved log. That unload is not a token price.

The public guide [Prompt caching](https://docs.grok.com/developers/advanced-api-usage/prompt-caching) says a repeated prefix can be billed as cached tokens. Read on 2026-12-31, it does not say how long that entry stays. Do not invent a time.
