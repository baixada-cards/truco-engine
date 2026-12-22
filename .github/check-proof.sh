#!/usr/bin/env bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.94.0
proof=$(cat .github/proof-revision)
spec=$(python3 -c 'import json; print(json.load(open("spec.lock.json"))["revision"])')
[[ "$proof" =~ ^[0-9a-f]{40}$ && "$spec" =~ ^[0-9a-f]{40}$ ]]
engine=$(git rev-parse HEAD)
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
git init --quiet "$work/truco-engine"
git -C "$work/truco-engine" fetch --quiet --depth=1 "$PWD" "$engine"
cd "$work"
git -C truco-engine checkout --quiet --detach "$engine"
fetch_input() {
  git init --quiet "$1"
  git -C "$1" fetch --quiet --depth=1 "https://github.com/baixada-cards/$1.git" "$2"
  git -C "$1" checkout --quiet --detach "$2"
}
fetch_input truco-spec "$spec"
fetch_input truco-engine-formal "$proof"
printf 'Engine %s, spec %s, verifier %s\n' "$engine" "$spec" "$proof"
(cd truco-engine && sfw cargo fetch --locked && python3 scripts/sync_spec.py --source ../truco-spec)
cd truco-engine-formal
if [[ "${GITHUB_ACTIONS:-}" == true ]]; then
  elan toolchain install "$(cat lean-toolchain)"
fi
lean --version
printf '{"engine":"%s","spec":"%s"}\n' "$engine" "$spec" > engine.lock.json
make check
