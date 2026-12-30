use erpx_platform_runtime_server::public::malware_scan::{ClamScan, MalwareScanPort, ScanOutcome};
use std::{
    path::PathBuf,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

#[tokio::test]
async fn real_local_clamscan_child_proves_clean_and_standard_test_signature_verdicts() {
    let binary = PathBuf::from(
        std::env::var("ERPX_CLAMSCAN_BIN").expect("Explicit local clamscan binary required"),
    );
    let definitions = PathBuf::from(
        std::env::var("ERPX_CLAMAV_DATABASE_DIR")
            .expect("Explicit ClamAV provider definitions required"),
    );
    assert!(binary.is_absolute() && definitions.is_absolute());
    let scanner = ClamScan::new(
        binary,
        definitions,
        Duration::from_secs(86400),
        Duration::from_secs(5),
        Duration::from_secs(30),
    )
    .unwrap();
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64;
    let (identity, clean) = <ClamScan as MalwareScanPort>::scan(
        &scanner,
        b"ERPX synthetic native scanner provider fixture",
        now,
    )
    .await
    .unwrap();
    assert!(identity.engine.starts_with("ClamAV "));
    assert_eq!(clean, ScanOutcome::Clean);
    let standard = concat!(
        "X5O!P%@AP[4\\PZX54(P^)7CC)7}$",
        "EICAR-STANDARD-ANTIVIRUS-TEST-FILE!$H+H*"
    );
    let (_, infected) = <ClamScan as MalwareScanPort>::scan(&scanner, standard.as_bytes(), now)
        .await
        .unwrap();
    match infected {
        ScanOutcome::Infected(signature) => {
            assert!(signature.contains("Eicar") || signature.contains("EICAR"))
        }
        ScanOutcome::Clean => panic!("The real clamscan child failed its standard detection test"),
    }
}
