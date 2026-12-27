# foundya

The service binary. It only composes: it reads the configuration, builds the engines it names, and serves
`foundya-server`'s router.

```sh
foundya serve --config /etc/foundya/config.yaml   # until SIGINT or SIGTERM
foundya check --config config.yaml                # validate and build the engines; no network, exit 0 when usable
foundya --version
```

The default `--config` is `/etc/foundya/config.yaml`. Everything is in that one file (see `config.example.yaml` and
`foundya-config`); `HOST` and `PORT` are the only variables read that the file does not name. Logs go to stderr, filtered by
the file's `log`. With `telemetry.endpoint` set, spans, metrics and logs also go to that collector
([foundya-telemetry](../../crates/foundya-telemetry/README.md)). `serve` flushes them for at most 5 seconds on the way out.
It warns at start that it authenticates no one. The process installs rustls's ring provider before any HTTP client exists.

`serve` starts the same binary as `foundya read-pdf` for each PDF that `web_fetch` reads
([foundya-pdf](../../crates/foundya-pdf/README.md)). That subcommand is hidden from the help.

Tests: `cargo test -p foundya`.
