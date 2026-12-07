#!/usr/bin/env bash
# Builds the Agent and places it where Tauri expects the app's sidecar:
# app/src-tauri/binaries/leftlit-agent-<target triple>.
set -euo pipefail

profile="${1:-debug}"
root="$(cd "$(dirname "$0")/.." && pwd)"
triple="$(rustc --print host-tuple)"

build_flags=()
if [[ "$profile" == "release" ]]; then
  build_flags+=(--release)
fi

cargo build --manifest-path "$root/Cargo.toml" -p leftlit-agent ${build_flags[@]+"${build_flags[@]}"}
mkdir -p "$root/app/src-tauri/binaries"
cp "$root/target/$profile/leftlit-agent" "$root/app/src-tauri/binaries/leftlit-agent-$triple"
