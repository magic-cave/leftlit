#!/usr/bin/env bash
# Packs a universal release build into dist/: the zipped app, the Linux Agents, SHA256SUMS and the
# rendered Homebrew cask. Run after `tauri build --target universal-apple-darwin`.
# Usage: package-release.sh <version>
set -euo pipefail

version="$1"
root="$(cd "$(dirname "$0")/.." && pwd)"
bundle="$root/target/universal-apple-darwin/release/bundle/macos/Leftlit.app"
dist="$root/dist"
linux_triples=(x86_64-unknown-linux-musl aarch64-unknown-linux-musl)

test -d "$bundle" || { echo "package-release.sh: no app bundle at $bundle" >&2; exit 1; }
for linux_triple in "${linux_triples[@]}"; do
  test -x "$bundle/Contents/Resources/linux-agents/leftlit-agent-$linux_triple" \
    || { echo "package-release.sh: the app bundle lacks the $linux_triple Agent" >&2; exit 1; }
done

rm -rf "$dist" && mkdir -p "$dist"
app_zip="Leftlit-$version-universal.zip"
ditto -c -k --sequesterRsrc --keepParent "$bundle" "$dist/$app_zip"

for linux_triple in "${linux_triples[@]}"; do
  staging="$(mktemp -d)"
  cp "$root/target/$linux_triple/release/leftlit-agent" "$staging/leftlit-agent"
  tar -C "$staging" -czf "$dist/leftlit-agent-$version-$linux_triple.tar.gz" leftlit-agent
  rm -rf "$staging"
done

(cd "$dist" && shasum -a 256 ./*.zip ./*.tar.gz | sed 's# \./# #' > SHA256SUMS)
app_sha="$(awk -v name="$app_zip" '$2 == name { print $1 }' "$dist/SHA256SUMS")"
sed -e "s/@VERSION@/$version/" -e "s/@SHA256@/$app_sha/" \
  "$root/packaging/homebrew/leftlit.rb.template" > "$dist/leftlit.rb"
cat "$dist/SHA256SUMS"
