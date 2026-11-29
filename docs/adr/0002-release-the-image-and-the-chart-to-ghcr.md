# 0002. Release the image and the chart to ghcr

Status: **Accepted** (2026-11-29)

## Context

foundya-rs follows the pattern of vaam-apps/openbilling-rs ([its ADR 0005] and [ADR 0006]): versions chosen from Conventional
Commits by release-please, an image that is a static musl binary on `distroless/static`, a Helm chart, all published to ghcr,
signed, and never `latest`.

## Decision

* **release-please** (`release-please-config.json`, `.release-please-manifest.json`, `release-please.yml`) opens the release
  pull request and cuts `vX.Y.Z`. It writes the lines that carry `x-release-please-version`: the workspace version in
  `Cargo.toml`, and `version` and `appVersion` in `deploy/foundya/Chart.yaml`. It authenticates as the vaam-apps GitHub App
  (`RELEASE_PLEASE_APP_CLIENT_ID`, `RELEASE_PLEASE_APP_PRIVATE_KEY`; organisation-wide secrets: nothing to set per repository),
  because events raised by the default `GITHUB_TOKEN` do not start `release.yml`.
* **`release.yml`** builds the image once per architecture on a native runner, pushes by digest, assembles the multi-arch index,
  tags it and signs it with cosign (keyless): `X.Y.Z` and `X.Y` on a tag, `sha-<7>` and `edge` on `main`, **never `latest`**
  (the job refuses it). On a tag it then publishes the chart as `oci://ghcr.io/vaam-apps/charts/foundya`, pinned to the image's
  digest, and signs it.
* **The image** (`docker/foundya/Dockerfile`) is a static musl binary on `gcr.io/distroless/static-debian12:nonroot`, built
  `--locked`, with a build step that fails when the binary is not static and a `smoke` stage that runs `--version`, `--help` and
  `check` on the runtime base. Bases are pinned by tag and digest.
* **The chart** (`deploy/foundya`) is plain templates: a Deployment, a Service, a ConfigMap holding the YAML configuration file,
  a ServiceAccount, optionally a PodDisruptionBudget. It holds no secret: secrets come from an existing Secret the deployer
  names, as environment variables the file references with `${NAME}`. It deliberately does not use the bjw-s common library
  openbilling-rs uses: a stateless service with one container needs no library, and the render checks run offline.
* Actions are pinned by commit SHA.

## Consequences

* The chart's checks (`deploy/foundya/tests/check.sh`) run in CI without a cluster. The published chart and image have **not**
  been installed in a cluster at the time of this ADR.
* The release workflow has never run on this repository: it is copied from one that has (openbilling-rs v0.1.1 to v0.4.0) and
  adapted. The first tag is its first test.
* The SDK-to-crates.io job of openbilling-rs is not carried over; a published crate and CLI are on the roadmap.

[its ADR 0005]: https://github.com/vaam-apps/openbilling-rs/blob/main/docs/adr/0005-release-fixed-versions-image-and-chart.md
[ADR 0006]: https://github.com/vaam-apps/openbilling-rs/blob/main/docs/adr/0006-a-static-musl-binary-on-distroless-static.md
