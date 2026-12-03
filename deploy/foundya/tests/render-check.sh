#!/bin/sh
# render-check.sh RENDER.yaml [--require-digest]: what the chart guarantees about every render, whatever the values.
#
#   - the image is pinned to a tag that is not `latest`; with --require-digest, also by digest;
#   - no Secret is made, and no value looks like a secret (the chart takes secrets from existing Secrets);
#   - the pod runs as non-root with a read-only root filesystem, no added capabilities, no privilege escalation, no host
#     network, and no service account token;
#   - the configuration file is mounted where `--config` says, and refers to secrets only as ${NAME};
#   - every environment variable that comes from a Secret is a `secretKeyRef`, never a value.

set -eu

render=${1:?usage: render-check.sh RENDER.yaml [--require-digest]}
require_digest=no
[ "${2:-}" = "--require-digest" ] && require_digest=yes

fail() { printf 'render-check: %s\n' "$1" >&2; exit 1; }
has() { grep -Eq -- "$1" "$render"; }

images=$(grep -E '^\s+image:' "$render" | sed 's/.*image: *//' | sort -u)
[ -n "$images" ] || fail "no image in the render"
for image in $images; do
    case "$image" in *:latest|*:latest@*) fail "image $image is latest" ;; esac
    case "$image" in *:*) ;; *) fail "image $image has no tag" ;; esac
    if [ "$require_digest" = yes ]; then
        case "$image" in *@sha256:????????????????????????????????????????????????????????????????) ;; *) fail "image $image has no digest" ;; esac
    fi
done

has '^kind: Secret$' && fail "the chart makes a Secret"
has 'runAsNonRoot: true' || fail "the pod does not run as non-root"
has 'readOnlyRootFilesystem: true' || fail "the root filesystem is writable"
has 'allowPrivilegeEscalation: false' || fail "privilege escalation is allowed"
has 'drop: \["ALL"\]' || fail "capabilities are not dropped"
has 'seccompProfile' || fail "no seccomp profile"
has 'automountServiceAccountToken: false' || fail "the service account token is mounted"
has 'hostNetwork: true' && fail "the pod uses the host network"
has 'privileged: true' && fail "a container is privileged"
has 'mountPath: /etc/foundya' || fail "the configuration is not mounted at /etc/foundya"
has -- '--config' || fail "serve is not told where the configuration is"

# A secret value in the render: an api_key, or an export header under `headers:`, that is not a ${NAME} reference.
if grep -E '^\s+(- )?api_key:' "$render" | grep -Ev '\$\{[A-Z][A-Z0-9_]*\}' | grep -q .; then
    fail "an api_key in the configuration is not a \${NAME} reference"
fi
awk '
    /^ *headers:/ { match($0, /^ */); base = RLENGTH; in_headers = 1; next }
    in_headers {
        match($0, /^ */)
        if (RLENGTH <= base) { in_headers = 0; next }
        if ($0 !~ /\$\{[A-Z][A-Z0-9_]*\}/) print "literal"
    }' "$render" | grep -q literal && fail "an export header in the configuration is not a \${NAME} reference"
grep -Eq '^ +auth:' "$render" && fail "the configuration has an auth block, which foundya refuses"

# Environment variables: only secretKeyRef, never a value.
if grep -Eq '^\s+- name: [A-Z_]+$' "$render"; then
    awk '/^\s+env:/{e=1;next} e&&/^\s+(livenessProbe|readinessProbe|resources|securityContext):/{e=0} e&&/^\s+value:/{print "value"}' "$render" | grep -q value && fail "an environment variable has a literal value"
fi
printf 'render-check: ok\n'
