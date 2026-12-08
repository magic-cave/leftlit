#!/usr/bin/env bash
# Builds the Agent and places it where Tauri expects it:
# - this Mac's Agent as the app's sidecar: app/src-tauri/binaries/leftlit-agent-<target triple>
# - the static Linux Agents the app installs on remote Hosts, bundled as resources:
#   app/src-tauri/binaries/linux/leftlit-agent-<linux target triple>
# Usage: stage-agent.sh [debug|release] [host|universal]
#   universal: both macOS architectures, each under its own triple and merged as
#   universal-apple-darwin, for `tauri build --target universal-apple-darwin`.
set -euo pipefail

profile="${1:-debug}"
mac_mode="${2:-host}"
root="$(cd "$(dirname "$0")/.." && pwd)"
binaries="$root/app/src-tauri/binaries"
linux_triples=(x86_64-unknown-linux-musl aarch64-unknown-linux-musl)
mac_triples=(aarch64-apple-darwin x86_64-apple-darwin)

build_flags=()
if [[ "$profile" == "release" ]]; then
  build_flags+=(--release)
fi

build_for() {
  cargo build --manifest-path "$root/Cargo.toml" -p leftlit-agent --target "$1" ${build_flags[@]+"${build_flags[@]}"}
}

mkdir -p "$binaries/linux"

case "$mac_mode" in
  host)
    triple="$(rustc --print host-tuple)"
    cargo build --manifest-path "$root/Cargo.toml" -p leftlit-agent ${build_flags[@]+"${build_flags[@]}"}
    cp "$root/target/$profile/leftlit-agent" "$binaries/leftlit-agent-$triple"
    ;;
  universal)
    for mac_triple in "${mac_triples[@]}"; do
      build_for "$mac_triple"
      cp "$root/target/$mac_triple/$profile/leftlit-agent" "$binaries/leftlit-agent-$mac_triple"
    done
    lipo -create -output "$binaries/leftlit-agent-universal-apple-darwin" \
      "${mac_triples[@]/#/$binaries/leftlit-agent-}"
    ;;
  *)
    echo "stage-agent.sh: unknown mode $mac_mode (host or universal)" >&2
    exit 2
    ;;
esac

for linux_triple in "${linux_triples[@]}"; do
  build_for "$linux_triple"
  cp "$root/target/$linux_triple/$profile/leftlit-agent" "$binaries/linux/leftlit-agent-$linux_triple"
done
