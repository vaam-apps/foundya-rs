#!/bin/sh
# check.sh: every check of the chart, run by CI (ci.yml, job `chart`) and runnable as is on a laptop.
#
#   sh deploy/foundya/tests/check.sh
#
# Needs helm (v4; CI pins the version) and kubeconform on PATH; kubeconform reads the Kubernetes schemas from GitHub.
#
#   1. the versions agree: Cargo.toml's workspace version, Chart.yaml's version and appVersion;
#   2. helm lint, defaults and every accepted values file;
#   3. helm template of each, then render-check.sh and kubeconform (strict) on the render;
#   4. every refused values file is refused, with the message its `# expect:` line names.
#
# With FOUNDYA_BIN naming a built `foundya`, the configuration file of each render is also handed to `foundya check`
# (with dummy secrets), which must accept it: the chart's file and the binary's schema agree.

set -eu

here=$(cd "$(dirname "$0")" && pwd)
chart=$(cd "$here/.." && pwd)
root=$(cd "$chart/../.." && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT INT TERM

KUBERNETES_VERSION=${KUBERNETES_VERSION:-1.35.0}

step() { printf '\n== %s\n' "$1"; }
die() { printf 'check.sh: %s\n' "$1" >&2; exit 1; }

for tool in helm kubeconform; do
    command -v "$tool" > /dev/null 2>&1 || die "$tool is not on PATH"
done

step "versions agree"
# `[^ #"]*`, never `.*$`: each line ends in the release-please marker, and a pattern anchored to the end of the line
# would match nothing and pass.
cargo_version=$(sed -n 's/^version = "\([^"]*\)" # x-release-please-version$/\1/p' "$root/Cargo.toml" | head -1)
chart_version=$(sed -n 's/^version: *\([^ #"]*\) # x-release-please-version$/\1/p' "$chart/Chart.yaml" | head -1)
app_version=$(sed -n 's/^appVersion: *"\([^"]*\)" # x-release-please-version$/\1/p' "$chart/Chart.yaml" | head -1)
printf 'Cargo.toml %s, Chart.yaml version %s, appVersion %s\n' "$cargo_version" "$chart_version" "$app_version"
[ -n "$cargo_version" ] || die "Cargo.toml has no workspace version line with its x-release-please-version marker"
[ -n "$chart_version" ] || die "Chart.yaml has no version line with its x-release-please-version marker"
[ -n "$app_version" ] || die "Chart.yaml has no appVersion line with its x-release-please-version marker"
[ "$cargo_version" = "$chart_version" ] || die "Chart.yaml version $chart_version is not Cargo.toml's $cargo_version"
[ "$cargo_version" = "$app_version" ] || die "Chart.yaml appVersion $app_version is not Cargo.toml's $cargo_version"

# name|values file (empty: the defaults)|render-check flags
accepted="defaults|$here/values/callers.yaml|
full|$here/values/full.yaml|--require-digest
catalog|$here/values/catalog.yaml|
netpol|$here/values/netpol.yaml|
telemetry|$here/values/telemetry.yaml|"

printf '%s\n' "$accepted" | while IFS='|' read -r name values flags; do
    step "accepted: $name"
    if [ -n "$values" ]; then
        helm lint --strict "$chart" -f "$values"
        helm template foundya "$chart" -f "$values" > "$work/$name.yaml"
    else
        helm lint --strict "$chart"
        helm template foundya "$chart" > "$work/$name.yaml"
    fi
    # shellcheck disable=SC2086
    sh "$here/render-check.sh" "$work/$name.yaml" $flags
    kubeconform -strict -summary -kubernetes-version "$KUBERNETES_VERSION" "$work/$name.yaml"
    if [ -n "${FOUNDYA_BIN:-}" ]; then
        awk '/^  config.yaml: \|$/{c=1;next} c&&/^    /{sub(/^    /,"");print;next} c{exit}' "$work/$name.yaml" > "$work/$name.config.yaml"
        BRAVE_API_KEY=dummy OTLP_AUTH=dummy "$FOUNDYA_BIN" check --config "$work/$name.config.yaml"
    fi
done

step "refused values"
for f in "$here"/values/refused-*.yaml; do
    expect=$(sed -n 's/^# expect: *//p' "$f" | head -1)
    [ -n "$expect" ] || die "$f has no '# expect:' line"
    if out=$(helm template foundya "$chart" -f "$f" 2>&1); then
        die "$(basename "$f") was accepted"
    fi
    printf '%s' "$out" | grep -qF -- "$expect" || die "$(basename "$f") was refused, but not with '$expect': $out"
    printf 'refused: %s\n' "$(basename "$f")"
done

printf '\ncheck.sh: ok\n'
