#!/bin/sh
# The docs checks CI runs (the `docs` job) and anyone can run before pushing.
#   sh tools/check-docs.sh [BASE]    BASE defaults to origin/main.
# 1. The agent guide stays within its context budget.
# 2. No Markdown page is longer than 2,400 words, a ten-minute read (`wc -w`, code blocks included).
# 3. The Markdown pages this change touches pass the plain-language check, in the paragraphs it touched.
# The scripts are copies of the aa-ssdlc skills' own (tools/docs/README.md).
set -eu
base=${1:-origin/main}
scripts=tools/docs
node "$scripts/aa-context-budget/scripts/context-budget.mjs" --strict
long=$(git ls-files -- '*.md' ':!.agents' ':!.claude' ':!.goose' ':!.kiro' ':!.opencode' ':!CHANGELOG.md' \
  | while read -r f; do [ -f "$f" ] && w=$(wc -w <"$f") && [ "$w" -gt 2400 ] && echo "$f: $w words" || true; done)
if [ -n "$long" ]; then
  printf 'pages over 2,400 words (split them):\n%s\n' "$long" >&2
  exit 1
fi
files=$(git diff --name-only --diff-filter=AM "$base" -- '*.md' \
  ':!.agents' ':!.claude' ':!.goose' ':!.kiro' ':!.opencode' ':!CHANGELOG.md' ':!tools/docs' || true)
if [ -z "$files" ]; then
  echo "no Markdown page changed since $base"
  exit 0
fi
# shellcheck disable=SC2086
node "$scripts/aa-plain-language/scripts/prose-check.mjs" --strict --diff "$base" $files
