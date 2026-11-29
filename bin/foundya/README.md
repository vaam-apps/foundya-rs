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
the file's `log`. The process installs rustls's ring provider before any HTTP client exists.

Tests: `cargo test -p foundya`.
