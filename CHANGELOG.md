# Changelog

## [0.6.0](https://github.com/vaam-apps/foundya-rs/compare/v0.5.0...v0.6.0) (2026-12-27)


### Features

* **fetch:** read a PDF page by page ([#23](https://github.com/vaam-apps/foundya-rs/issues/23)) ([0b96811](https://github.com/vaam-apps/foundya-rs/commit/0b96811279578bea9a862b988b6c54358594c69e))


### Bug Fixes

* **pdf:** read a long tagged PDF within the child's memory ([#25](https://github.com/vaam-apps/foundya-rs/issues/25)) ([8858836](https://github.com/vaam-apps/foundya-rs/commit/8858836a07698024c040c277b6f7f6ac07c7ee4c))

## [0.5.0](https://github.com/vaam-apps/foundya-rs/compare/v0.4.3...v0.5.0) (2026-12-26)


### Features

* **server:** tell a model when to search by itself ([#21](https://github.com/vaam-apps/foundya-rs/issues/21)) ([bc088ad](https://github.com/vaam-apps/foundya-rs/commit/bc088ad76f47febf1b667e1ee1b2a2bcf18336e3))

## [0.4.3](https://github.com/vaam-apps/foundya-rs/compare/v0.4.2...v0.4.3) (2026-12-26)


### Bug Fixes

* the search tool takes plain arguments and fails when no engine answered ([#19](https://github.com/vaam-apps/foundya-rs/issues/19)) ([db8154b](https://github.com/vaam-apps/foundya-rs/commit/db8154bae77d8b3ae3cf6668cf2c78bce2fc159e))

## [0.4.2](https://github.com/vaam-apps/foundya-rs/compare/v0.4.1...v0.4.2) (2026-12-11)


### Bug Fixes

* **build:** Cargo.lock names the workspace at 0.4.1, so the image builds with --locked ([#17](https://github.com/vaam-apps/foundya-rs/issues/17)) ([dd78dea](https://github.com/vaam-apps/foundya-rs/commit/dd78deaa9c898a2f8662869998d0c041be14e81e))

## [0.4.1](https://github.com/vaam-apps/foundya-rs/compare/v0.4.0...v0.4.1) (2026-12-11)


### Bug Fixes

* **ci:** the release's chart check names a caller, as the chart now requires ([#15](https://github.com/vaam-apps/foundya-rs/issues/15)) ([c5894c9](https://github.com/vaam-apps/foundya-rs/commit/c5894c93651a53d1b55059aa89eb9d35a7cfcda2))

## [0.4.0](https://github.com/vaam-apps/foundya-rs/compare/v0.3.0...v0.4.0) (2026-12-11)


### Features

* web_fetch, one page as text, with the address rules of a service inside a cluster ([#13](https://github.com/vaam-apps/foundya-rs/issues/13)) ([f8d4cfc](https://github.com/vaam-apps/foundya-rs/commit/f8d4cfc0fcf8558b470646f58993c89340247c74))

## [0.3.0](https://github.com/vaam-apps/foundya-rs/compare/v0.2.0...v0.3.0) (2026-12-03)


### ⚠ BREAKING CHANGES

* the `auth` block of the configuration file is removed. A file that still holds it is refused as an unknown key, and the chart refuses `config.auth` and `allowAnonymous`. Delete the block, drop FOUNDYA_TOKEN from `secretEnv`, and admit only trusted callers to the Service (for example with `networkPolicy`), since foundya now serves every caller that reaches it.

### Features

* drop authentication and export OpenTelemetry with caller headers ([#12](https://github.com/vaam-apps/foundya-rs/issues/12)) ([881d3d9](https://github.com/vaam-apps/foundya-rs/commit/881d3d9765f5c8cb4f6996146ad9a368e0f45471))


### Documentation

* bring the roadmap back to the repository ([#11](https://github.com/vaam-apps/foundya-rs/issues/11)) ([4a5d41c](https://github.com/vaam-apps/foundya-rs/commit/4a5d41c9ae9a6dda3c60568903912998ef88e382))
* revamp to a short README, a small arc42 and tiny pages ([#9](https://github.com/vaam-apps/foundya-rs/issues/9)) ([590726a](https://github.com/vaam-apps/foundya-rs/commit/590726aba8d553baef7ecdbeb7f7a757faeab4c0))

## [0.2.0](https://github.com/vaam-apps/foundya-rs/compare/v0.1.1...v0.2.0) (2026-12-02)


### ⚠ BREAKING CHANGES

* **config:** the keys of the `catalog` block of the configuration file change from snake_case to camelCase. The old names are refused as unknown keys.

### Features

* **config:** use cratestack-catalog 0.21.1 for the API catalogue ([#8](https://github.com/vaam-apps/foundya-rs/issues/8)) ([a3168f0](https://github.com/vaam-apps/foundya-rs/commit/a3168f0449518cfdc7252a930f65204e74def1f0))
* **server:** serve a public API catalogue at /.well-known/api-catalog ([#6](https://github.com/vaam-apps/foundya-rs/issues/6)) ([63cafec](https://github.com/vaam-apps/foundya-rs/commit/63cafec0eb2c28d6ea3d5619beda3a3e4a15e9cc))

## [0.1.1](https://github.com/vaam-apps/foundya-rs/compare/v0.1.0...v0.1.1) (2026-11-29)


### Performance

* thin LTO, one codegen unit and stripped symbols in the release profile ([#3](https://github.com/vaam-apps/foundya-rs/issues/3)) ([36b180f](https://github.com/vaam-apps/foundya-rs/commit/36b180f82397b0ac64008c23a46e157febcb90a7))


### Refactoring

* **testkit:** only tokio::sync, no std lock anywhere ([#5](https://github.com/vaam-apps/foundya-rs/issues/5)) ([3c71be4](https://github.com/vaam-apps/foundya-rs/commit/3c71be4199967a8a0bf1eb51991fdf33e2735765))

## [0.1.0](https://github.com/vaam-apps/foundya-rs/compare/v0.0.1...v0.1.0) (2026-11-29)


### Features

* initial scaffold, engine and rerank ports, merge, two engines and the MCP server ([15cd9c6](https://github.com/vaam-apps/foundya-rs/commit/15cd9c61c0bea8ee8e306da0eaef4e01206877a3))


### Chores

* initial commit ([8678d81](https://github.com/vaam-apps/foundya-rs/commit/8678d81d19b7e3604972bdc0a77df934e3412e9a))
