# Tauri 2 app and Rust Agent in one Cargo workspace

The Agent must run on headless Linux Hosts, so it cannot be Swift; we write it in Rust and build the app with Tauri 2 so the app's backend and the Agent share one core crate (observation, Preset model, protocol types) and one language. SwiftUI would give the best macOS menu bar feel and memory use, but would mean two languages and no Linux or Windows UI later. Electron's memory use contradicts a product that points out wasted memory, and Wails v3 was too new when we chose (2026-12-07).

## Consequences

- v1 ships the UI for macOS only; Linux gets the Agent only. A Linux or Windows UI later is a build target, not a rewrite.
- Tauri 3 is in alpha; we pin exact 2.x versions and move after 3 is stable.
- UI types are generated from the core crate, never written twice.
