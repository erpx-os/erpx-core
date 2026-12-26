#![cfg(not(target_arch = "wasm32"))]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};

use erpx_catalog::Manifest;

const SAMPLE: &str = include_str!("fixtures/external-product.json");
const PUBLIC_KEY: &str = "14de147e2b985c398d1e72cdb834da106459466dceb7a92f961011303e7c98ff";
const PACKAGE: &[u8] = b"example-kitchen-package-v1";
const PACKAGE_DIGEST: &str = "b2d2f0eabd38e60896ff88a0334c1642c6635126a6a77f9785000aee452fbb5f";
const PACKAGE_SIGNATURE: &str = "ba50e528c3b516b9a3df8316bdff5b58db34c1869bb665565d26d21a792a4148a35c0912cfbe9eeb12cc2abb120fff500116f6bb85644b19929694f3bb9fc001";
const NOW: &str = "1700000000";

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let next = NEXT.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("erpx-catalog-cli-{}-{next}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn manifest_text() -> String {
    let mut manifest = Manifest::from_json(SAMPLE).unwrap();
    manifest.digest = PACKAGE_DIGEST.to_string();
    manifest.signature = Some(PACKAGE_SIGNATURE.to_string());
    manifest.to_json().unwrap()
}

fn trust_text() -> String {
    format!(
        "{{\"issued_at_unix\":{NOW},\"max_age_secs\":86400,\"entries\":[{{\"publisher\":\"Example Kitchen Ltd\",\"owner\":\"kitchen-team\",\"product_id\":\"external.example.kitchen\",\"public_key_hex\":\"{PUBLIC_KEY}\"}}]}}"
    )
}

fn run(dir: &Path, extra: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_erpx-catalog"))
        .args([
            "--registry",
            dir.join("registry.json").to_str().unwrap(),
            "--trust",
            dir.join("trust.json").to_str().unwrap(),
            "--now",
            NOW,
        ])
        .args(extra)
        .output()
        .unwrap()
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

#[test]
fn cli_install_status_enable_uninstall_round_trip() {
    let tmp = TempDir::new();
    let dir = tmp.path();
    std::fs::write(dir.join("manifest.json"), manifest_text()).unwrap();
    std::fs::write(dir.join("package.bin"), PACKAGE).unwrap();
    std::fs::write(dir.join("trust.json"), trust_text()).unwrap();

    let installed = run(
        dir,
        &[
            "install",
            "--command-id",
            "install-kitchen-cli",
            "--manifest",
            dir.join("manifest.json").to_str().unwrap(),
            "--package",
            dir.join("package.bin").to_str().unwrap(),
            "--module",
            "pos@3.2.0",
            "--permission",
            "kitchen.read",
            "--permission",
            "kitchen.write",
        ],
    );
    assert!(installed.status.success(), "{}", stderr(&installed));
    assert!(stdout(&installed).contains("installed external.example.kitchen 1.4.0"));

    let staged = run(dir, &["status", "--product", "external.example.kitchen"]);
    assert!(staged.status.success(), "{}", stderr(&staged));
    assert!(
        stdout(&staged).contains("active none"),
        "{}",
        stdout(&staged)
    );
    assert!(
        stdout(&staged).contains("staged 1.4.0"),
        "{}",
        stdout(&staged)
    );

    let enabled = run(dir, &["enable", "--product", "external.example.kitchen"]);
    assert!(enabled.status.success(), "{}", stderr(&enabled));
    assert!(stdout(&enabled).contains("enabled external.example.kitchen 1.4.0"));

    let active = run(dir, &["status", "--product", "external.example.kitchen"]);
    assert!(active.status.success(), "{}", stderr(&active));
    assert!(
        stdout(&active).contains("active 1.4.0"),
        "{}",
        stdout(&active)
    );

    let rollback = run(dir, &["rollback", "--product", "external.example.kitchen"]);
    assert!(!rollback.status.success());

    let refused = run(dir, &["uninstall", "--product", "external.example.kitchen"]);
    assert!(!refused.status.success());
    assert!(
        stderr(&refused).contains("--keep-data"),
        "{}",
        stderr(&refused)
    );

    let removed = run(
        dir,
        &[
            "uninstall",
            "--product",
            "external.example.kitchen",
            "--keep-data",
        ],
    );
    assert!(removed.status.success(), "{}", stderr(&removed));
    assert!(
        stdout(&removed).contains("keep-data=true"),
        "{}",
        stdout(&removed)
    );

    let gone = run(dir, &["status", "--product", "external.example.kitchen"]);
    assert!(gone.status.success(), "{}", stderr(&gone));
    assert!(stdout(&gone).contains("active none"), "{}", stdout(&gone));
    assert!(stdout(&gone).contains("staged none"), "{}", stdout(&gone));
}

#[test]
fn cli_install_rejects_tampered_package() {
    let tmp = TempDir::new();
    let dir = tmp.path();
    std::fs::write(dir.join("manifest.json"), manifest_text()).unwrap();
    std::fs::write(dir.join("package.bin"), b"tampered-package").unwrap();
    std::fs::write(dir.join("trust.json"), trust_text()).unwrap();

    let refused = run(
        dir,
        &[
            "install",
            "--command-id",
            "install-kitchen-tampered",
            "--manifest",
            dir.join("manifest.json").to_str().unwrap(),
            "--package",
            dir.join("package.bin").to_str().unwrap(),
            "--module",
            "pos@3.2.0",
            "--permission",
            "kitchen.read",
            "--permission",
            "kitchen.write",
        ],
    );
    assert!(!refused.status.success());
    assert!(!dir.join("registry.json").exists());
}
