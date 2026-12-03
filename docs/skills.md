# Skills

Rules and commands: [AGENTS.md](../AGENTS.md).

Skills live in `.agents/skills/` (symlinked into `.claude/skills/`, `.goose/skills/`, `.kiro/skills/`), installed with the
skills CLI and pinned in `skills-lock.json`: update them with `npx skills update`, never by hand. Start with
`using-agent-skills` if unsure.

| When you are… | Use |
|---|---|
| Writing the schema, procedures, the MCP tool, the server | `cratestack` first; it routes to `cratestack-schema`, `cratestack-server`, `cratestack-mcp`, `cratestack-policy-auth` |
| Designing a port or an adapter | `api-and-interface-design`, `m04-zero-cost`, `m05-type-driven`, `m09-domain` |
| Errors | `m06-error-handling`, `m13-domain-error` |
| Async, timeouts, the fan-out | `m07-concurrency`, `m12-lifecycle` |
| HTTP clients, SSRF in `fetch`, auth | `domain-web`, `security-and-hardening` |
| Images, compose, the chart | `docker-build-strategies`, `domain-cloud-native`, `shipping-and-launch` |
| CI | `ci-cd-and-automation` |
| A decision | `documentation-and-adrs`, `doubt-driven-development` |
| Implementing; something broke | `incremental-implementation`, `test-driven-development`; `debugging-and-error-recovery` |
| Before a pull request | `code-review-and-quality`, `code-simplification`, `git-workflow-and-versioning` |
| Rust, anything | `rust-router` (dispatches to `m01`…`m15`), `rust-skills`, `coding-guidelines` |

Off-domain here: `domain-cli`, `domain-embedded`, `domain-fintech`, `domain-iot`, `domain-ml`, the `docker-sandboxes-*` and
`docker-agent-*` skills, the `core-*` helpers, `meta-cognition-parallel`, `rust-skill-creator`, `rust-daily`, `m14-mental-model`.
