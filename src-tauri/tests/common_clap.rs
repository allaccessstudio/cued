//! Builds the test CLAP plug-in (tests/fixtures/clap-gain) once per test
//! binary and returns its path.
use std::path::PathBuf;
use std::sync::OnceLock;

pub fn test_gain_plugin() -> PathBuf {
    static PATH: OnceLock<PathBuf> = OnceLock::new();
    PATH.get_or_init(|| {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let target = root.join("target").join("clap-fixture");
        let status = std::process::Command::new(env!("CARGO"))
            .args(["build", "--quiet", "--manifest-path"])
            .arg(root.join("tests/fixtures/clap-gain/Cargo.toml"))
            .env("CARGO_TARGET_DIR", &target)
            .status()
            .expect("run cargo for the test plug-in");
        assert!(status.success(), "building the test plug-in failed");
        let file = if cfg!(windows) {
            "cued_test_clap_gain.dll"
        } else if cfg!(target_os = "macos") {
            "libcued_test_clap_gain.dylib"
        } else {
            "libcued_test_clap_gain.so"
        };
        target.join("debug").join(file)
    })
    .clone()
}
