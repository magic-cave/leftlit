fn main() {
    // Tests find the staged Agent sidecar by the triple scripts/stage-agent.sh names it with.
    let target = std::env::var("TARGET").expect("cargo sets TARGET for build scripts");
    println!("cargo:rustc-env=LEFTLIT_TARGET_TRIPLE={target}");
    tauri_build::build()
}
