use crate::catalog_verify::{Fail, load_trust_snapshot};
use erpx_catalog::{Ed25519Trust, Manifest, TrustPort};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind};
use erpx_workflow_server::public::default_workflow::{
    Catalogue, Outcome, PgDefaultWorkflowSelectionStore, WorkflowDefault, initialize,
    require_active_selection,
};
use sqlx::PgConnection;
use std::path::Path;

pub struct SignedManifestTrust {
    authority: Ed25519Trust,
}

impl SignedManifestTrust {
    pub fn new(authority: Ed25519Trust) -> Self {
        Self { authority }
    }
}

impl TrustPort for SignedManifestTrust {
    fn verify(&self, manifest: &Manifest) -> Result<String, erpx_catalog::TrustError> {
        self.authority.verify(manifest)
    }
}

fn trust_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "WORKFLOW_INSTALL_TRUST_UNAVAILABLE",
        "The catalog trust configuration is unavailable.",
    )
}

fn trust_invalid() -> BusinessError {
    BusinessError::invalid(
        "WORKFLOW_INSTALL_TRUST_INVALID",
        "The catalog trust configuration is invalid.",
    )
}

fn trust_stale() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "WORKFLOW_INSTALL_TRUST_STALE",
        "The catalog trust snapshot is stale.",
    )
}

pub fn load_trust(path: &Path) -> Result<SignedManifestTrust, BusinessError> {
    if !path.is_absolute() {
        return Err(trust_unavailable());
    }
    let authority = load_trust_snapshot(path).map_err(|error| match error {
        Fail::Unavailable => trust_unavailable(),
        Fail::Invalid => trust_invalid(),
        Fail::Stale => trust_stale(),
    })?;
    Ok(SignedManifestTrust::new(authority))
}

fn unverified() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "WORKFLOW_INSTALL_UNVERIFIED",
        "The signed product manifest could not be verified.",
    )
}

fn missing_default() -> BusinessError {
    BusinessError::invalid(
        "WORKFLOW_INSTALL_DEFAULT_WORKFLOW_MISSING",
        "The signed product manifest declares no default workflow.",
    )
}

fn company_not_pinned() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "WORKFLOW_INSTALL_COMPANY_NOT_PINNED",
        "The signed product manifest does not pin this company for installation.",
    )
}

pub fn require_signed_company(
    manifest: &Manifest,
    company: &CompanyId,
) -> Result<(), BusinessError> {
    if manifest.companies.iter().any(|c| c == company.as_str()) {
        Ok(())
    } else {
        Err(company_not_pinned())
    }
}

fn company_denied() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "WORKFLOW_INSTALL_COMPANY_NOT_ALLOWED",
        "The verified product is not installed for this company.",
    )
}

fn manifest_invalid() -> BusinessError {
    BusinessError::invalid(
        "WORKFLOW_INSTALL_MANIFEST_INVALID",
        "The product manifest is invalid.",
    )
}

pub fn verified_catalogue(
    trust: &dyn TrustPort,
    manifest: &Manifest,
    company: &CompanyId,
) -> Result<Catalogue, BusinessError> {
    manifest.validate().map_err(|_| manifest_invalid())?;
    if manifest.signature.as_deref().is_none_or(str::is_empty) {
        return Err(unverified());
    }
    trust.verify(manifest).map_err(|_| unverified())?;
    let workflow = manifest
        .default_workflow
        .as_ref()
        .ok_or_else(missing_default)?;
    if !manifest.companies.is_empty() && !manifest.companies.iter().any(|c| c == company.as_str()) {
        return Err(company_denied());
    }
    let default = WorkflowDefault::new(
        manifest.product_id.as_str(),
        workflow.id.clone(),
        workflow.version,
    )?;
    Catalogue::new([default])
}

pub async fn install_verified_default_workflow(
    connection: &mut PgConnection,
    trust: &dyn TrustPort,
    manifest: &Manifest,
    company: &CompanyId,
) -> Result<Outcome, PgTransactionError<BusinessError>> {
    let catalogue =
        verified_catalogue(trust, manifest, company).map_err(PgTransactionError::Business)?;
    let mut store = PgDefaultWorkflowSelectionStore::new();
    let outcome = initialize(
        connection,
        &mut store,
        company,
        manifest.product_id.as_str(),
        &catalogue,
    )
    .await?;
    require_active_selection(
        connection,
        &mut store,
        company,
        manifest.product_id.as_str(),
        &catalogue,
    )
    .await?;
    Ok(outcome)
}

pub async fn install_signed_product_default_workflow(
    connection: &mut PgConnection,
    trust: &dyn TrustPort,
    manifest: &Manifest,
    company: &CompanyId,
) -> Result<Outcome, PgTransactionError<BusinessError>> {
    require_signed_company(manifest, company).map_err(PgTransactionError::Business)?;
    install_verified_default_workflow(connection, trust, manifest, company).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_catalog::{Migration, ProductId, Surface, TrustError, Version, WorkflowRef};
    use std::time::{SystemTime, UNIX_EPOCH};

    struct OkTrust;

    impl TrustPort for OkTrust {
        fn verify(&self, manifest: &Manifest) -> Result<String, TrustError> {
            Ok(manifest.publisher.clone())
        }
    }

    struct BadTrust;

    impl TrustPort for BadTrust {
        fn verify(&self, _manifest: &Manifest) -> Result<String, TrustError> {
            Err(TrustError::Unsigned)
        }
    }

    fn manifest(companies: Vec<String>) -> Manifest {
        Manifest {
            schema: 1,
            product_id: ProductId::new("finance").unwrap(),
            owner: "finance-team".to_string(),
            publisher: "ERPX".to_string(),
            version: Version::new(1, 0, 0),
            digest: "a".repeat(64),
            signature: Some("sig:test".to_string()),
            provides_api_major: 3,
            requires_api_major_min: 2,
            surfaces: vec![Surface::Standalone],
            permissions: Vec::new(),
            routes: vec!["/finance".to_string()],
            entrypoint: "/finance".to_string(),
            depends_on: Vec::new(),
            companies,
            migration: Migration {
                id: "m1".to_string(),
                reversible: true,
            },
            default_workflow: Some(WorkflowRef::new("approve", 3).unwrap()),
        }
    }

    fn company() -> CompanyId {
        CompanyId::new("company-1").unwrap()
    }

    fn default() -> WorkflowDefault {
        WorkflowDefault::new("finance", "approve", 3).unwrap()
    }

    #[test]
    fn verified_refs_build_catalogue() {
        let catalogue = verified_catalogue(
            &OkTrust,
            &manifest(vec!["company-1".to_string()]),
            &company(),
        )
        .unwrap();
        assert_eq!(catalogue.default_for("finance").unwrap(), &default());
    }

    #[test]
    fn empty_manifest_companies_allow_any_company() {
        let catalogue = verified_catalogue(&OkTrust, &manifest(Vec::new()), &company()).unwrap();
        assert_eq!(
            catalogue.default_for("finance").unwrap().workflow,
            "approve"
        );
    }

    #[test]
    fn unverified_manifest_fails_closed() {
        let error = verified_catalogue(&BadTrust, &manifest(Vec::new()), &company()).unwrap_err();
        assert_eq!(error.code, "WORKFLOW_INSTALL_UNVERIFIED");
        assert_eq!(error.kind, FailureKind::Forbidden);
        let mut unsigned = manifest(Vec::new());
        unsigned.signature = None;
        let error = verified_catalogue(&OkTrust, &unsigned, &company()).unwrap_err();
        assert_eq!(error.code, "WORKFLOW_INSTALL_UNVERIFIED");
        assert_eq!(error.kind, FailureKind::Forbidden);
    }

    #[test]
    fn signed_ref_drives_catalogue() {
        let mut signed = manifest(Vec::new());
        signed.default_workflow = Some(WorkflowRef::new("review", 1).unwrap());
        let catalogue = verified_catalogue(&OkTrust, &signed, &company()).unwrap();
        let selected = catalogue.default_for("finance").unwrap();
        assert_eq!(selected.product, "finance");
        assert_eq!(selected.workflow, "review");
        assert_eq!(selected.version, 1);
    }

    #[test]
    fn missing_signed_default_is_rejected() {
        let mut unsigned_ref = manifest(Vec::new());
        unsigned_ref.default_workflow = None;
        let error = verified_catalogue(&OkTrust, &unsigned_ref, &company()).unwrap_err();
        assert_eq!(error.code, "WORKFLOW_INSTALL_DEFAULT_WORKFLOW_MISSING");
        assert_eq!(error.kind, FailureKind::InvalidInput);
    }

    #[test]
    fn company_outside_manifest_is_rejected() {
        let error = verified_catalogue(
            &OkTrust,
            &manifest(vec!["company-2".to_string()]),
            &company(),
        )
        .unwrap_err();
        assert_eq!(error.code, "WORKFLOW_INSTALL_COMPANY_NOT_ALLOWED");
        assert_eq!(error.kind, FailureKind::Forbidden);
    }

    #[test]
    fn invalid_signed_default_is_rejected_by_manifest_validation() {
        let mut bad = manifest(Vec::new());
        bad.default_workflow = Some(WorkflowRef {
            id: "approve".to_string(),
            version: 0,
        });
        let error = verified_catalogue(&OkTrust, &bad, &company()).unwrap_err();
        assert_eq!(error.code, "WORKFLOW_INSTALL_MANIFEST_INVALID");
    }

    #[test]
    fn installer_requires_company_pinned_in_signed_manifest() {
        let pinned = manifest(vec!["company-1".to_string()]);
        require_signed_company(&pinned, &company()).unwrap();
        let other = CompanyId::new("company-2").unwrap();
        let error = require_signed_company(&pinned, &other).unwrap_err();
        assert_eq!(error.code, "WORKFLOW_INSTALL_COMPANY_NOT_PINNED");
        assert_eq!(error.kind, FailureKind::Forbidden);
        let error = require_signed_company(&manifest(Vec::new()), &company()).unwrap_err();
        assert_eq!(error.code, "WORKFLOW_INSTALL_COMPANY_NOT_PINNED");
        assert_eq!(error.kind, FailureKind::Forbidden);
    }

    #[test]
    fn loaded_trust_without_pinned_signer_fails_closed() {
        let trust = SignedManifestTrust::new(Ed25519Trust::new(Vec::new(), 0));
        let error = verified_catalogue(&trust, &manifest(Vec::new()), &company()).unwrap_err();
        assert_eq!(error.code, "WORKFLOW_INSTALL_UNVERIFIED");
        assert_eq!(error.kind, FailureKind::Forbidden);
    }

    fn trust_error(path: &std::path::Path) -> BusinessError {
        match load_trust(path) {
            Ok(_) => panic!("expected trust rejection"),
            Err(error) => error,
        }
    }

    #[test]
    fn load_trust_rejects_relative_and_missing_paths() {
        let error = trust_error(std::path::Path::new("relative/trust.json"));
        assert_eq!(error.code, "WORKFLOW_INSTALL_TRUST_UNAVAILABLE");
        assert_eq!(error.kind, FailureKind::Unavailable);
        let missing = std::env::temp_dir().join("erpx-workflow-install-trust-missing.json");
        let _ = std::fs::remove_file(&missing);
        let error = trust_error(&missing);
        assert_eq!(error.code, "WORKFLOW_INSTALL_TRUST_UNAVAILABLE");
        assert_eq!(error.kind, FailureKind::Unavailable);
    }

    #[test]
    fn load_trust_accepts_fresh_snapshot_and_rejects_stale_snapshot() {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let path = std::env::temp_dir().join("erpx-workflow-install-trust-fresh.json");
        std::fs::write(
            &path,
            format!("{{\"issued_at_unix\":{now},\"max_age_secs\":3600,\"entries\":[]}}"),
        )
        .unwrap();
        let loaded = load_trust(&path);
        let _ = std::fs::remove_file(&path);
        loaded.unwrap();
        let stale = std::env::temp_dir().join("erpx-workflow-install-trust-stale.json");
        std::fs::write(
            &stale,
            format!(
                "{{\"issued_at_unix\":{},\"max_age_secs\":60,\"entries\":[]}}",
                now - 3600
            ),
        )
        .unwrap();
        let error = trust_error(&stale);
        let _ = std::fs::remove_file(&stale);
        assert_eq!(error.code, "WORKFLOW_INSTALL_TRUST_STALE");
        assert_eq!(error.kind, FailureKind::Unavailable);
    }

    #[test]
    fn load_trust_rejects_invalid_snapshot_through_shared_loader() {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let path = std::env::temp_dir().join("erpx-workflow-install-trust-invalid.json");
        std::fs::write(
            &path,
            format!(
                "{{\"issued_at_unix\":{now},\"max_age_secs\":3600,\"entries\":[{{\"publisher\":\"\",\"owner\":\"o\",\"product_id\":\"finance\",\"public_key_hex\":\"00\"}}]}}"
            ),
        )
        .unwrap();
        let error = trust_error(&path);
        let _ = std::fs::remove_file(&path);
        assert_eq!(error.code, "WORKFLOW_INSTALL_TRUST_INVALID");
        assert_eq!(error.kind, FailureKind::InvalidInput);
    }

    #[test]
    fn loaded_trust_from_shared_loader_rejects_unpinned_signer() {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let path = std::env::temp_dir().join("erpx-workflow-install-trust-unpinned.json");
        std::fs::write(
            &path,
            format!("{{\"issued_at_unix\":{now},\"max_age_secs\":3600,\"entries\":[]}}"),
        )
        .unwrap();
        let loaded = load_trust(&path);
        let _ = std::fs::remove_file(&path);
        let trust = loaded.unwrap();
        let error = verified_catalogue(&trust, &manifest(Vec::new()), &company()).unwrap_err();
        assert_eq!(error.code, "WORKFLOW_INSTALL_UNVERIFIED");
        assert_eq!(error.kind, FailureKind::Forbidden);
    }
}
