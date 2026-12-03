# How releases work

A release is a tag cut by release-please, then an image and a Helm chart published to ghcr by `release.yml`.

## The flow

Conventional Commits: `<type>[(scope)][!]: <description>`; they are the release notes. release-please opens the release pull
request and cuts the tag (its GitHub App secrets are organisation-wide on vaam-apps); `release.yml` then publishes the image and the
chart to ghcr. Never edit a version line carrying `x-release-please-version`, never tag by hand, never push `latest`.

| Artefact | Where |
|---|---|
| Image | `ghcr.io/vaam-apps/foundya-rs`: a static musl binary on distroless/static, built by `docker/foundya/Dockerfile` |
| Helm chart | `oci://ghcr.io/vaam-apps/charts/foundya`, from `deploy/foundya/` |
| Release notes | `CHANGELOG.md`, written by release-please from the commits |

## Limits and gotchas

- The tags never include `latest`: `release.yml` fails the job if they do.
- No crate is published to crates.io: the root `Cargo.toml` sets `publish = false`.

## Related

- arc42: [building block view](architecture/05-building-block-view.md) · ADR 0002 in [section 9](architecture/09-architecture-decisions.md).
