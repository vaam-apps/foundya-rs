# Contributing

1. Open an issue, or comment on one, before a large change.
2. Branch from `main`; open a pull request against `main`.
3. Before pushing, run what CI runs:

   ```sh
   cargo fmt --all --check
   cargo clippy --workspace --all-targets --locked -- -D warnings
   cargo test --workspace --locked
   cargo doc --workspace --no-deps --locked
   cargo deny check
   sh deploy/foundya/tests/check.sh        # needs helm and kubeconform
   ```

4. Commits and the pull request title are [Conventional Commits](https://www.conventionalcommits.org/):
   `<type>[(scope)]: <description>`. release-please reads them to choose the next version.
5. Read [AGENTS.md](AGENTS.md) for the rules; they apply to people too. Tests never reach the network: an engine is
   tested against `foundya-testkit`'s loopback stub.

By contributing you agree your work is licensed under the Apache License, Version 2.0.
