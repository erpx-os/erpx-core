//! Trusted, explicitly supplied development Files provider configuration.
//! This parser grants no Account, Holding, database or filesystem authority.
use crate::attachment_scan_worker::{NativeFilesScanConfiguration, NativeFilesScannerConfig};
use erpx_files_server::public::{
    malware_scanner::{ClamAvConfig, ClamAvScanner},
    preview::PreviewToolConfiguration,
};
use erpx_identity_access_server::public::account_holding_bindings::ConfiguredHoldingRegistry;
use erpx_platform_runtime_server::public::malware_scan::ClamScan;
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind, HoldingId};
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Component, Path, PathBuf},
    time::Duration,
};

pub struct FieldFilesProviderTarget {
    pub holding_id: HoldingId,
    pub company_id: CompanyId,
    pub files_binding: String,
    /// Canonical private files root for this Holding. Reused by other owner
    /// ports (Messaging attachments) so they never invent a storage path.
    pub files_root: PathBuf,
    pub providers: NativeFilesScanConfiguration,
}
impl FieldFilesProviderTarget {
    pub fn files_root_for(&self, files_binding: &str) -> Result<&PathBuf, BusinessError> {
        if files_binding != self.files_binding {
            return Err(invalid());
        }
        let root = self.providers.files_roots.get(files_binding).ok_or_else(invalid)?;
        if root != &self.files_root {
            return Err(invalid());
        }
        Ok(root)
    }
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Document {
    targets: Vec<Target>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Target {
    holding_id: String,
    company_id: String,
    files_binding: String,
    files_root: PathBuf,
    temporary_root: PathBuf,
    preview_binary: PathBuf,
    heif_convert: PathBuf,
    pdftoppm: PathBuf,
    clamav_socket: Option<PathBuf>,
    #[serde(rename = "clamScanBinary")]
    clamscan_binary: Option<PathBuf>,
    malware_scanner_provider: Option<String>,
    clamav_database_directory: PathBuf,
    maximum_definition_age_ms: u64,
    command_timeout_ms: u64,
    scan_timeout_ms: u64,
    concurrent_scans: Option<usize>,
}
fn invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "FIELD_FILES_CONFIGURATION_INVALID",
        "The configured Field file providers are unavailable.",
    )
}
fn explicit_path(path: &Path) -> bool {
    path.is_absolute()
        && path != Path::new("/")
        && path.as_os_str().len() <= 4096
        && path
            .components()
            .all(|c| matches!(c, Component::RootDir | Component::Normal(_)))
}
const ISOLATED_FILES_URL_ENV: &str = "ERPX_FILES_DATABASE_URL";
fn isolated_files() -> bool {
    !matches!(
        std::env::var(ISOLATED_FILES_URL_ENV),
        Err(std::env::VarError::NotPresent)
    )
}
fn require_files_route(isolated: bool) -> Result<(), BusinessError> {
    if isolated {
        Err(invalid())
    } else {
        Ok(())
    }
}
/// Parse bounded operator-owned bytes against the already verified registry.
/// Provider readiness and leased database authority are checked by assembly.
pub fn parse_field_files_runtime_configuration(
    raw: &[u8],
    registry: &ConfiguredHoldingRegistry,
) -> Result<Vec<FieldFilesProviderTarget>, BusinessError> {
    parse_inner(raw, registry, isolated_files())
}
fn parse_inner(
    raw: &[u8],
    registry: &ConfiguredHoldingRegistry,
    isolated: bool,
) -> Result<Vec<FieldFilesProviderTarget>, BusinessError> {
    require_files_route(isolated)?;
    if raw.is_empty() || raw.len() > 256 * 1024 {
        return Err(invalid());
    }
    let doc: Document = serde_json::from_slice(raw).map_err(|_| invalid())?;
    if doc.targets.is_empty() || doc.targets.len() > 64 {
        return Err(invalid());
    }
    let mut scopes = BTreeSet::new();
    let mut bindings: BTreeMap<String, PathBuf> = BTreeMap::new();
    let mut temporary_roots: Vec<PathBuf> = Vec::new();
    let mut output = Vec::with_capacity(doc.targets.len());
    for mut t in doc.targets {
        let holding = HoldingId::new(t.holding_id).map_err(|_| invalid())?;
        let company = CompanyId::new(t.company_id).map_err(|_| invalid())?;
        let registered = registry
            .configured()
            .find(|entry| entry.holding_id == holding)
            .ok_or_else(invalid)?;
        if registered.files_binding != t.files_binding
            || !scopes.insert((holding.clone(), company.clone()))
        {
            return Err(invalid());
        }
        if [
            &t.files_root,
            &t.temporary_root,
            &t.preview_binary,
            &t.heif_convert,
            &t.pdftoppm,
            &t.clamav_database_directory,
        ]
        .iter()
        .any(|p| !explicit_path(p))
        {
            return Err(invalid());
        }
        if t.clamav_socket.as_deref().is_some_and(|p| !explicit_path(p))
            || t.clamscan_binary.as_deref().is_some_and(|p| !explicit_path(p))
        {
            return Err(invalid());
        }
        t.files_root = std::fs::canonicalize(&t.files_root).map_err(|_| invalid())?;
        t.temporary_root = std::fs::canonicalize(&t.temporary_root).map_err(|_| invalid())?;
        if !t.files_root.is_dir()
            || !t.temporary_root.is_dir()
            || t.files_root == Path::new("/")
            || t.temporary_root == Path::new("/")
        {
            return Err(invalid());
        }
        if bindings
            .get(&t.files_binding)
            .is_some_and(|root| root != &t.files_root)
        {
            return Err(invalid());
        }
        if bindings.iter().any(|(b, root)| {
            b != &t.files_binding
                && (root.starts_with(&t.files_root) || t.files_root.starts_with(root))
        }) {
            return Err(invalid());
        }
        bindings.insert(t.files_binding.clone(), t.files_root.clone());
        if temporary_roots
            .iter()
            .any(|p| p.starts_with(&t.temporary_root) || t.temporary_root.starts_with(p))
        {
            return Err(invalid());
        }
        temporary_roots.push(t.temporary_root.clone());
        let tools =
            PreviewToolConfiguration::new(&t.heif_convert, &t.pdftoppm).map_err(|_| invalid())?;
        if t.concurrent_scans.is_some_and(|value| !(1..=16).contains(&value)) {
            return Err(invalid());
        }
        let on_demand = match t.malware_scanner_provider.as_deref() {
            Some("clamscan") => true,
            Some("clamd") => false,
            None => t.clamscan_binary.is_some(),
            Some(_) => return Err(invalid()),
        };
        let scanner = if on_demand {
            if t.clamav_socket.is_some() {
                return Err(invalid());
            }
            let scanner = ClamScan::new(
                t.clamscan_binary.ok_or_else(invalid)?,
                t.clamav_database_directory,
                Duration::from_millis(t.maximum_definition_age_ms),
                Duration::from_millis(t.command_timeout_ms),
                Duration::from_millis(t.scan_timeout_ms),
            )
            .map_err(|_| invalid())?;
            NativeFilesScannerConfig::ClamScan(scanner)
        } else {
            if t.clamscan_binary.is_some() {
                return Err(invalid());
            }
            let config = ClamAvConfig {
                socket: t.clamav_socket.ok_or_else(invalid)?,
                database_directory: t.clamav_database_directory,
                maximum_definition_age: Duration::from_millis(t.maximum_definition_age_ms),
                command_timeout: Duration::from_millis(t.command_timeout_ms),
                scan_timeout: Duration::from_millis(t.scan_timeout_ms),
                concurrent_scans: t.concurrent_scans.ok_or_else(invalid)?,
            };
            ClamAvScanner::new(config.clone()).map_err(|_| invalid())?;
            NativeFilesScannerConfig::Clamd(config)
        };
        let files_root = t.files_root.clone();
        let mut files_roots = BTreeMap::new();
        files_roots.insert(t.files_binding.clone(), t.files_root.clone());
        output.push(FieldFilesProviderTarget {
            holding_id: holding,
            company_id: company,
            files_binding: t.files_binding,
            files_root,
            providers: NativeFilesScanConfiguration {
                files_roots,
                temporary_root: t.temporary_root,
                preview_binary: t.preview_binary,
                preview_tools: tools,
                scanner,
            },
        });
    }
    if temporary_roots.iter().any(|temp| {
        bindings
            .values()
            .any(|root: &PathBuf| temp.starts_with(root) || root.starts_with(temp))
    }) {
        return Err(invalid());
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_identity_access_server::public::{
        AccountPolicy, HoldingOrigin, account_holding_bindings::ConfiguredAccountHolding,
    };
    fn registry() -> ConfiguredHoldingRegistry {
        let policy = AccountPolicy {
            account_origin: "https://account.example.test".into(),
            account_host: "account.example.test".into(),
            environment: "development".into(),
            require_email_verification: true,
            holdings: vec![HoldingOrigin {
                origin: "https://acme.example.test".into(),
                host: "acme.example.test".into(),
                audience: "holding:development:h001:acme.example.test".into(),
            }],
            products: vec![],
        };
        ConfiguredHoldingRegistry::new(
            &policy,
            vec![ConfiguredAccountHolding {
                holding_id: HoldingId::new("h001").unwrap(),
                slug: "acme".into(),
                write_binding: "H001_DB".into(),
                read_binding: "H001_READ".into(),
                files_binding: "H001_FILES".into(),
            }],
        )
        .unwrap()
    }
    fn registry_two() -> ConfiguredHoldingRegistry {
        let policy = AccountPolicy {
            account_origin: "https://account.example.test".into(),
            account_host: "account.example.test".into(),
            environment: "development".into(),
            require_email_verification: true,
            holdings: vec![
                HoldingOrigin {
                    origin: "https://acme.example.test".into(),
                    host: "acme.example.test".into(),
                    audience: "holding:development:h001:acme.example.test".into(),
                },
                HoldingOrigin {
                    origin: "https://northstar.example.test".into(),
                    host: "northstar.example.test".into(),
                    audience: "holding:development:h002:northstar.example.test".into(),
                },
            ],
            products: vec![],
        };
        ConfiguredHoldingRegistry::new(
            &policy,
            vec![
                ConfiguredAccountHolding {
                    holding_id: HoldingId::new("h001").unwrap(),
                    slug: "acme".into(),
                    write_binding: "H001_DB".into(),
                    read_binding: "H001_READ".into(),
                    files_binding: "H001_FILES".into(),
                },
                ConfiguredAccountHolding {
                    holding_id: HoldingId::new("h002").unwrap(),
                    slug: "northstar".into(),
                    write_binding: "H002_DB".into(),
                    read_binding: "H002_READ".into(),
                    files_binding: "H002_FILES".into(),
                },
            ],
        )
        .unwrap()
    }
    fn target(root: &Path) -> serde_json::Value {
        for path in ["files", "temp", "temp2", "other", "files/nested"] {
            std::fs::create_dir_all(root.join(path)).unwrap();
        }
        serde_json::json!({"holdingId":"h001","companyId":"c001","filesBinding":"H001_FILES","filesRoot":root.join("files"),"temporaryRoot":root.join("temp"),"previewBinary":"/usr/bin/true","heifConvert":"/usr/bin/true","pdftoppm":"/usr/bin/true","clamavSocket":root.join("clamd.sock"),"clamavDatabaseDirectory":root.join("clamdb"),"maximumDefinitionAgeMs":86400000,"commandTimeoutMs":1000,"scanTimeoutMs":5000,"concurrentScans":1})
    }
    fn parse(value: serde_json::Value) -> Result<Vec<FieldFilesProviderTarget>, BusinessError> {
        parse_field_files_runtime_configuration(&serde_json::to_vec(&value).unwrap(), &registry())
    }
    fn parse_two(value: serde_json::Value) -> Result<Vec<FieldFilesProviderTarget>, BusinessError> {
        parse_field_files_runtime_configuration(
            &serde_json::to_vec(&value).unwrap(),
            &registry_two(),
        )
    }
    #[test]
    fn accepts_exact_registered_scope_and_shared_root_for_distinct_companies() {
        let fixture = tempfile::tempdir().unwrap();
        let first = target(fixture.path());
        let mut second = first.clone();
        second["companyId"] = "c002".into();
        second["temporaryRoot"] = fixture.path().join("temp2").to_str().unwrap().into();
        let result = parse(serde_json::json!({"targets":[first,second]})).unwrap();
        assert_eq!(result.len(), 2);
        assert_eq!(result[0].holding_id.as_str(), "h001");
        assert_eq!(result[1].company_id.as_str(), "c002");
    }
    #[test]
    fn rejects_files_root_shared_or_nested_across_bindings() {
        let fixture = tempfile::tempdir().unwrap();
        let first = target(fixture.path());
        let mut second = target(fixture.path());
        second["holdingId"] = "h002".into();
        second["companyId"] = "c002".into();
        second["filesBinding"] = "H002_FILES".into();
        second["filesRoot"] = fixture.path().join("other").to_str().unwrap().into();
        second["temporaryRoot"] = fixture.path().join("temp2").to_str().unwrap().into();
        assert_eq!(
            parse_two(serde_json::json!({"targets":[first.clone(),second.clone()]}))
                .unwrap()
                .len(),
            2
        );
        let mut bad = second.clone();
        bad["filesRoot"] = fixture.path().join("files").to_str().unwrap().into();
        assert!(parse_two(serde_json::json!({"targets":[first.clone(),bad]})).is_err());
        let mut bad = second.clone();
        bad["filesRoot"] = fixture.path().join("files/nested").to_str().unwrap().into();
        assert!(parse_two(serde_json::json!({"targets":[first.clone(),bad]})).is_err());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(fixture.path().join("files"), fixture.path().join("alias"))
                .unwrap();
            let mut bad = second;
            bad["filesRoot"] = fixture.path().join("alias").to_str().unwrap().into();
            assert!(parse_two(serde_json::json!({"targets":[first,bad]})).is_err());
        }
    }
    #[test]
    fn rejects_unknown_fields_duplicates_and_unregistered_or_conflicting_bindings() {
        let fixture = tempfile::tempdir().unwrap();
        let t = target(fixture.path());
        assert!(parse(serde_json::json!({"targets":[t.clone(),t.clone()]})).is_err());
        let mut bad = t.clone();
        bad["filesBinding"] = "OTHER".into();
        assert!(parse(serde_json::json!({"targets":[bad]})).is_err());
        let mut bad = t.clone();
        bad["unknown"] = true.into();
        assert!(parse(serde_json::json!({"targets":[bad]})).is_err());
        let mut bad = t.clone();
        bad["companyId"] = "c002".into();
        bad["temporaryRoot"] = fixture.path().join("temp2").to_str().unwrap().into();
        bad["filesRoot"] = fixture.path().join("other").to_str().unwrap().into();
        assert!(parse(serde_json::json!({"targets":[t,bad]})).is_err());
    }
    #[test]
    fn rejects_relative_paths_and_out_of_bounds_provider_settings() {
        let fixture = tempfile::tempdir().unwrap();
        let mut bad = target(fixture.path());
        bad["filesRoot"] = "relative".into();
        assert!(parse(serde_json::json!({"targets":[bad]})).is_err());
        let mut bad = target(fixture.path());
        bad["clamavSocket"] = "/tmp/../other".into();
        assert!(parse(serde_json::json!({"targets":[bad]})).is_err());
        let mut bad = target(fixture.path());
        bad["temporaryRoot"] = fixture.path().join("files/nested").to_str().unwrap().into();
        assert!(parse(serde_json::json!({"targets":[bad]})).is_err());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(fixture.path().join("files"), fixture.path().join("alias"))
                .unwrap();
            let mut bad = target(fixture.path());
            bad["temporaryRoot"] = fixture.path().join("alias/nested").to_str().unwrap().into();
            assert!(parse(serde_json::json!({"targets":[bad]})).is_err());
        }
        let mut bad = target(fixture.path());
        bad["concurrentScans"] = 0.into();
        assert!(parse(serde_json::json!({"targets":[bad]})).is_err());
        let mut bad = target(fixture.path());
        bad["commandTimeoutMs"] = 6000.into();
        assert!(parse(serde_json::json!({"targets":[bad]})).is_err());
    }
    #[test]
    fn carries_validated_files_binding_and_resolves_only_that_root() {
        let fixture = tempfile::tempdir().unwrap();
        let result = parse(serde_json::json!({"targets":[target(fixture.path())]})).unwrap();
        let parsed = &result[0];
        assert_eq!(parsed.files_binding, "H001_FILES");
        assert_eq!(parsed.providers.files_roots.len(), 1);
        assert_eq!(
            parsed.files_root_for(&parsed.files_binding).unwrap(),
            &parsed.files_root
        );
        assert!(parsed.files_root_for("OTHER").is_err());
        assert!(parsed.files_root_for("").is_err());
        assert!(parsed.files_root_for("h001_files").is_err());
    }
    #[test]
    fn accepts_explicit_clamscan_and_rejects_mixed_or_unknown_provider() {
        let fixture = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(fixture.path().join("clamdb")).unwrap();
        let binary = fixture.path().join("clamscan");
        std::fs::write(&binary, b"stub").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&binary, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let mut scan = target(fixture.path());
        scan.as_object_mut().unwrap().remove("clamavSocket");
        scan["malwareScannerProvider"] = "clamscan".into();
        scan["clamScanBinary"] = binary.to_str().unwrap().into();
        let result = parse(serde_json::json!({"targets":[scan.clone()]})).unwrap();
        assert!(matches!(
            result[0].providers.scanner,
            NativeFilesScannerConfig::ClamScan(_)
        ));
        let mut both = scan.clone();
        both["clamavSocket"] = fixture.path().join("clamd.sock").to_str().unwrap().into();
        assert!(parse(serde_json::json!({"targets":[both]})).is_err());
        let mut no_binary = scan.clone();
        no_binary.as_object_mut().unwrap().remove("clamScanBinary");
        assert!(parse(serde_json::json!({"targets":[no_binary]})).is_err());
        let mut unknown = scan.clone();
        unknown["malwareScannerProvider"] = "other".into();
        assert!(parse(serde_json::json!({"targets":[unknown]})).is_err());
        let mut binary_alone = scan.clone();
        binary_alone
            .as_object_mut()
            .unwrap()
            .remove("malwareScannerProvider");
        let result = parse(serde_json::json!({"targets":[binary_alone.clone()]})).unwrap();
        assert!(matches!(
            result[0].providers.scanner,
            NativeFilesScannerConfig::ClamScan(_)
        ));
        let mut ambiguous = binary_alone.clone();
        ambiguous["clamavSocket"] = fixture.path().join("clamd.sock").to_str().unwrap().into();
        assert!(parse(serde_json::json!({"targets":[ambiguous]})).is_err());
        let mut neither = binary_alone.clone();
        neither.as_object_mut().unwrap().remove("clamScanBinary");
        assert!(parse(serde_json::json!({"targets":[neither]})).is_err());
        let mut clamd_with_binary = binary_alone;
        clamd_with_binary["malwareScannerProvider"] = "clamd".into();
        assert!(parse(serde_json::json!({"targets":[clamd_with_binary]})).is_err());
        let mut relative = scan;
        relative["clamScanBinary"] = "clamscan".into();
        assert!(parse(serde_json::json!({"targets":[relative]})).is_err());
    }
    #[test]
    fn rejects_provider_root_drift_from_carried_binding() {
        let fixture = tempfile::tempdir().unwrap();
        let mut result = parse(serde_json::json!({"targets":[target(fixture.path())]})).unwrap();
        let parsed = &mut result[0];
        parsed.providers.files_roots.insert(
            "H001_FILES".into(),
            fixture.path().join("other"),
        );
        assert!(parsed.files_root_for(&parsed.files_binding).is_err());
        parsed.providers.files_roots.remove("H001_FILES");
        assert!(parsed.files_root_for(&parsed.files_binding).is_err());
        parsed
            .providers
            .files_roots
            .insert("OTHER".into(), parsed.files_root.clone());
        assert!(parsed.files_root_for(&parsed.files_binding).is_err());
    }
    #[test]
    fn isolated_files_configuration_fails_closed_without_owner_route() {
        let fixture = tempfile::tempdir().unwrap();
        let raw =
            serde_json::to_vec(&serde_json::json!({"targets":[target(fixture.path())]}))
                .unwrap();
        assert!(matches!(
            parse_inner(&raw, &registry(), true),
            Err(e) if e.code == "FIELD_FILES_CONFIGURATION_INVALID"
                && e.kind == FailureKind::Unavailable
        ));
        assert_eq!(parse_inner(&raw, &registry(), false).unwrap().len(), 1);
    }
}
