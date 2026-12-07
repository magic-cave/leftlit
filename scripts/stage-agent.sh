#!/usr/bin/env bash
# Builds the Agent and places it where Tauri expects it:
# - this Mac's Agent as the app's sidecar: app/src-tauri/binaries/leftlit-agent-<target triple>
# - the static Linux Agents the app installs on remote Hosts, bundled as resources:
#   app/src-tauri/binaries/linux/leftlit-agent-<linux target triple>
set -euo pipefail

profile="${1:-debug}"
root="$(cd "$(dirname "$0")/.." && pwd)"
triple="$(rustc --print host-tuple)"
linux_triples=(x86_64-unknown-linux-musl aarch64-unknown-linux-musl)

build_flags=()
if [[ "$profile" == "release" ]]; then
  build_flags+=(--release)
fi

cargo build --manifest-path "$root/Cargo.toml" -p leftlit-agent ${build_flags[@]+"${build_flags[@]}"}
mkdir -p "$root/app/src-tauri/binaries/linux"
cp "$root/target/$profile/leftlit-agent" "$root/app/src-tauri/binaries/leftlit-agent-$triple"

for linux_triple in "${linux_triples[@]}"; do
  cargo build --manifest-path "$root/Cargo.toml" -p leftlit-agent --target "$linux_triple" ${build_flags[@]+"${build_flags[@]}"}
  cp "$root/target/$linux_triple/$profile/leftlit-agent" "$root/app/src-tauri/binaries/linux/leftlit-agent-$linux_triple"
done
