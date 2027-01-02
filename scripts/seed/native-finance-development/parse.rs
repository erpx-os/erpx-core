use crate::{finance, write_private};
use erpx_catalog::Manifest;
use erpx_platform_composition::workflow_install::{MandatoryWorkflowAdmission, load_trust};
use erpx_platform_shared_server::public::CompanyId;
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::Command,
};

const CHILD_ENV: &str = "ERPX_NATIVE_FINANCE_DEVELOPMENT_CHILD";
fn verify(trust_path: &Path, manifest_file: &Path, company: &CompanyId) {
    let trust = load_trust(trust_path).unwrap_or_else(|error| {
        panic!(
            "ARCH-05 canonical signer absent: ERPX_CATALOG_TRUST_CONFIG snapshot rejected: {}",
            error.code
        )
    });
    let raw = fs::read_to_string(manifest_file).unwrap_or_else(|_| {
        panic!("ARCH-05 canonical signer absent: signed finance manifest unreadable")
    });
    let manifest = Manifest::from_json(&raw).unwrap_or_else(|_| {
        panic!("ARCH-05 canonical signer absent: signed finance manifest invalid")
    });
    MandatoryWorkflowAdmission::from_verified_manifest(&trust, &manifest, company)
        .unwrap_or_else(|error| {
            panic!("ARCH-05 canonical signer absent: signed finance manifest rejected for company company: {}", error.code)
        });
}
pub(crate) fn main() {
    let args: Vec<_> = std::env::args().collect();
    assert!(
        args.len() == 3 || args.len() == 4,
        "usage: native-finance-development ABSOLUTE_PRIVATE_CASE_DIR LOOPBACK_LISTEN [ABSOLUTE_SIGNED_FINANCE_MANIFEST]"
    );
    let dir = PathBuf::from(&args[1]);
    assert!(
        dir.is_absolute(),
        "absolute private case directory required"
    );
    let meta = fs::symlink_metadata(&dir).expect("private case directory required");
    assert!(
        meta.is_dir() && !meta.file_type().is_symlink() && meta.permissions().mode() & 0o077 == 0,
        "private case directory required"
    );
    let dir = dir.canonicalize().expect("private case directory required");
    let listen = args[2].clone();
    let company = CompanyId::new("company").expect("finance company id invalid");
    let trust_env = erpx_platform_composition::catalog_verify::TRUST_ENV;
    let manifest_file = if std::env::var(CHILD_ENV).is_ok_and(|value| value == "1") {
        let trust_path = std::env::var(trust_env).unwrap_or_default();
        let manifest_env =
            std::env::var(finance::FINANCE_WORKFLOW_MANIFEST_ENV).unwrap_or_default();
        if trust_path.is_empty() || manifest_env.is_empty() {
            panic!(
                "ARCH-05 canonical signer absent: ERPX_CATALOG_TRUST_CONFIG and ERPX_FINANCE_WORKFLOW_MANIFEST must be set together by the launcher child stage; partial trust configuration refused"
            );
        }
        let manifest_file = if let Some(manifest_arg) = args.get(3) {
            let manifest_file = PathBuf::from(manifest_arg.as_str());
            if !manifest_file.is_absolute() {
                panic!(
                    "ARCH-05 canonical signer absent: absolute signed finance manifest path argument required; no insecure fallback"
                );
            }
            if manifest_env != manifest_file.display().to_string() {
                panic!(
                    "ARCH-05 canonical signer absent: ERPX_FINANCE_WORKFLOW_MANIFEST must match the signed finance manifest argument; partial trust configuration refused"
                );
            }
            manifest_file
        } else {
            PathBuf::from(manifest_env)
        };
        verify(Path::new(&trust_path), &manifest_file, &company);
        manifest_file
    } else {
        let (resolved_manifest, resolved_trust, anchor_files) = if let Some(manifest_arg) =
            args.get(3)
        {
            let manifest_file = PathBuf::from(manifest_arg.as_str());
            if !manifest_file.is_absolute() {
                panic!(
                    "ARCH-05 canonical signer absent: absolute signed finance manifest path argument required; no insecure fallback"
                );
            }
            let trust_path = std::env::var(trust_env).unwrap_or_default();
            if trust_path.is_empty() {
                panic!(
                    "ARCH-05 canonical signer absent: ERPX_CATALOG_TRUST_CONFIG unset or empty; supply a fresh trust snapshot pinning publisher ERPX owner finance-team product finance"
                );
            }
            (manifest_file, PathBuf::from(trust_path), Vec::new())
        } else {
            let trust_path = std::env::var(trust_env).unwrap_or_default();
            let manifest_path =
                std::env::var(finance::FINANCE_WORKFLOW_MANIFEST_ENV).unwrap_or_default();
            if !trust_path.is_empty() || !manifest_path.is_empty() {
                panic!(
                    "ARCH-05 canonical signer absent: two-argument local seed refuses pre-set ERPX_CATALOG_TRUST_CONFIG or ERPX_FINANCE_WORKFLOW_MANIFEST; unset both for local anchor generation or pass a signed manifest argument"
                );
            }
            let (manifest_json, trust_json) = finance::local_workflow_anchor(&company);
            let manifest_file =
                write_private(&dir, "finance-workflow-manifest.json", &manifest_json);
            let trust_file = write_private(&dir, "finance-workflow-trust.json", &trust_json);
            (
                manifest_file.clone(),
                trust_file.clone(),
                vec![manifest_file, trust_file],
            )
        };
        verify(Path::new(&resolved_trust), &resolved_manifest, &company);
        let status = Command::new(&args[0])
            .args(&args[1..])
            .env(trust_env, &resolved_trust)
            .env(finance::FINANCE_WORKFLOW_MANIFEST_ENV, &resolved_manifest)
            .env(CHILD_ENV, "1")
            .status();
        for file in &anchor_files {
            let _ = fs::remove_file(file);
        }
        std::process::exit(
            status
                .expect("native finance child spawn failed")
                .code()
                .unwrap_or(1),
        )
    };
    let manifest_arg = manifest_file.display().to_string();
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("native case runtime unavailable");
    runtime.block_on(crate::seed::run(listen, dir, manifest_arg));
}
