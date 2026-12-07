# Each Host runs Leftlit's own Agent; the app reaches it over a Unix socket or an SSH stdio bridge

Leftlit starts and owns Preset processes itself instead of driving an outside process manager such as pitchfork, because Leftlit is a standalone public product and must not depend on another tool's daemon. Every Host, including the laptop the app runs on, runs one Agent as a user service (LaunchAgent on macOS, systemd user unit on Linux), so Presets keep running when the app quits and local and remote Hosts share one code path. The Agent opens no network port: it answers only on a Unix socket readable by the user alone, and the app reaches a remote Host by running `ssh <alias> leftlit-agent bridge`, which pipes stdio to that socket. Authentication is therefore the user's SSH keys and file permissions, with no tokens or TLS of our own.

## Considered Options

- **pitchfork as the engine**: already ran the user's Presets, but makes the product a front end for someone else's tool.
- **No Agent, run `lsof`/`ps` over SSH each refresh**: watching works, but nothing owns Preset processes, logs or restarts once the app quits.
- **HTTP on the tailnet**: needs our own auth and exposes a port; SSH already solves both.

## Consequences

- Preset processes write their output straight to log files, not through pipes held by the Agent, so an Agent restart or upgrade does not kill them; the Agent re-adopts them from a state file.
- The app must install and upgrade the Agent on each Host itself.
