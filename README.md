# Leftlit

A macOS menu bar app for the dev servers you left running — on this Mac and on your other machines.

> **Status: early releases (0.x).** Expect rough edges.

## How Leftlit differs

Port tools such as LeftOpen, strayport, Portreaper, PortKiller and Port Pilot show what listens on the Mac in front of you and let you kill it. Leftlit is built for a different day:

- **Every machine, one menu.** Add a remote host by its SSH alias (for example a headless Linux box) and its servers appear next to this Mac's. Leftlit installs and upgrades its Agent there for you.
- **Start servers, not just stop them.** Define Presets (command, folder, expected ports, environment) in the app or by hand in `~/.config/leftlit/presets.toml`, switch them on and off, and follow their logs live. They keep running when the app quits.
- **See what is wasted.** Servers started from the same folder by the same command are grouped as duplicates, with memory counted for each server and its child processes, so a Vite pushed to 5174 and forgotten stands out. Clean them up one by one or in one confirmed sweep.
- **Tell checkouts apart.** Servers are listed by repository and folder, such as `leftlit / app`, with the branch beside them for worktrees and branches other than the default.
- **Light and dark.** The popover follows the system appearance and language (English, Korean).

## Install

Requires macOS 13 or later (Apple silicon or Intel) and [Homebrew](https://brew.sh):

```sh
brew install --cask magic-cave/tap/leftlit
```

Leftlit is not signed or notarized by Apple, so macOS blocks the first launch. Either clear the download flag once:

```sh
xattr -dr com.apple.quarantine /Applications/Leftlit.app
open /Applications/Leftlit.app
```

or open Leftlit, close the warning, and choose **Open Anyway** under System Settings → Privacy & Security.

To watch another machine, open Settings → Hosts → Add Host and enter the alias you use with `ssh` (for example `n97`). Leftlit uploads its Linux Agent (x86_64 or aarch64) there and runs it as a systemd user service. Remote hosts need Linux with systemd; turn on lingering (`sudo loginctl enable-linger $USER`) so the Agent keeps running after you log out.

## How it works

Each machine (a **Host**) runs one Leftlit **Agent** as a user service: a LaunchAgent on macOS, a systemd user unit on Linux. The Agent watches TCP listeners, owns the processes of your Presets, and answers only on a Unix socket readable by you alone (`~/.local/state/leftlit/agent.sock`). The app reaches this Mac's Agent through that socket and a remote Agent through `ssh <alias> leftlit-agent bridge`, so authentication is your existing SSH setup. The Agent opens no network port.

A remote server that listens only inside its own machine (on `localhost`, the default of Vite and others) opens on this Mac's `localhost`: the app holds an ssh connection that forwards the port to `127.0.0.1` here, under the same number when it is free, until you disconnect, the server stops or the app quits.

Design decisions live in [`docs/adr/`](docs/adr/) and the vocabulary in [`GLOSSARY.md`](GLOSSARY.md).

## Build from source

Requirements: macOS, [rustup](https://rustup.rs) (the toolchain version is pinned in `rust-toolchain.toml`), Node.js 24, pnpm 11, and [just](https://github.com/casey/just).

```sh
cd app && pnpm install && cd ..
just check          # core and Agent: fmt, clippy, tests; UI typecheck and tests
just check-app      # menu bar app crate
just bundle-debug   # builds target/debug/bundle/macos/Leftlit.app
```

On first launch the app registers its bundled Agent as the LaunchAgent `com.magiccave.leftlit.agent`. To remove it:

```sh
launchctl bootout gui/$(id -u)/com.magiccave.leftlit.agent
rm ~/Library/LaunchAgents/com.magiccave.leftlit.agent.plist
```

"Open Leftlit at login" in Settings writes `~/Library/LaunchAgents/com.magiccave.leftlit.app.plist`; turning it off removes the file.

The Linux Agent alone builds with `cargo build -p leftlit-agent --release`.

## Contributing

Issues and pull requests are welcome. Before your first pull request is merged, the CLA bot asks you to sign the [Contributor License Agreement](CLA.md) by leaving a comment; you keep the copyright in your work.

## License

[GPL-3.0](LICENSE) © Magic Cave
