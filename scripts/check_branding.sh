#!/usr/bin/env bash
# Hard rule: this is the PUBLIC GhostBox tree. The private personal build must
# never be referenced here (code, docs, scripts, workflows, file names).
# Runs in CI and in the Release workflow, and by hand before tagging.
set -euo pipefail
cd "$(dirname "$0")/.."
self="scripts/check_branding.sh"
hits="$(git grep -In -i 'goon'$'\x62ox' -- . ":!${self}" ":!Cargo.lock" || true)"
if [ -n "${hits}" ]; then
  echo "ERROR: private-build references found in the public GhostBox tree:" >&2
  echo "${hits}" >&2
  exit 1
fi
bad="$(git ls-files | grep -i 'goon'$'\x62ox' | grep -v "^${self}$" || true)"
if [ -n "${bad}" ]; then
  echo "ERROR: file paths mentioning the private build:" >&2
  echo "${bad}" >&2
  exit 1
fi
echo "branding guard ok: no private-build references"
