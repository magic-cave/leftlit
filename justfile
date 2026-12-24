default: check

# Format, lint and test the core and the Agent, then typecheck and test the UI.
check:
    cargo fmt --all --check
    cargo clippy --all-targets -- -D warnings
    cargo test
    cd app && pnpm typecheck && pnpm test

# Lint and test the menu bar app crate; it needs the Agent staged as its sidecar.
check-app: (stage-agent "debug")
    cargo clippy -p leftlit-app --all-targets -- -D warnings
    cargo test -p leftlit-app

# Rewrite app/src/protocol from the core crate's protocol types.
gen-types:
    cargo test -p leftlit-core

stage-agent profile="debug":
    bash scripts/stage-agent.sh {{profile}}

dev:
    cd app && pnpm tauri dev

# Serve the four windows in a plain browser with fixed Host data (see app/review/tauri-fixture.js).
# Set REVIEW_HOST to bind another address, such as a tailnet IP.
review:
    cd app && pnpm review

bundle-debug:
    cd app && pnpm tauri build --debug --bundles app
