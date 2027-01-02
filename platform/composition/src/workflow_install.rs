use crate::catalog_verify::{Fail, load_trust_snapshot};
use erpx_catalog::{Ed25519Trust, Manifest, TrustPort};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind};
use erpx_workflow_server::public::default_workflow::{
    Catalogue, Origin, Outcome, PgDefaultWorkflowSelectionStore, Selection, SelectionStore,
    WorkflowDefault, initialize, require_active_selection,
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

async fn install_with_store<C>(
    connection: &mut C,
    store: &mut impl SelectionStore<C>,
    company: &CompanyId,
    product: &str,
    catalogue: &Catalogue,
) -> Result<Outcome, PgTransactionError<BusinessError>> {
    let outcome = initialize(connection, store, company, product, catalogue).await?;
    let active = require_active_selection(connection, store, company, product, catalogue).await?;
    let selected = match &outcome {
        Outcome::Installed(selection)
        | Outcome::Preserved(selection)
        | Outcome::AlreadyDefault(selection) => selection,
    };
    if selected == &active {
        return Ok(outcome);
    }
    Ok(match active.origin {
        Origin::Published => Outcome::Preserved(active),
        Origin::Default => Outcome::AlreadyDefault(active),
    })
}

fn install_catalogue(
    trust: &dyn TrustPort,
    manifest: &Manifest,
    company: &CompanyId,
) -> Result<Catalogue, BusinessError> {
    require_signed_company(manifest, company)?;
    verified_catalogue(trust, manifest, company)
}

pub async fn install_verified_default_workflow(
    connection: &mut PgConnection,
    trust: &dyn TrustPort,
    manifest: &Manifest,
    company: &CompanyId,
) -> Result<Outcome, PgTransactionError<BusinessError>> {
    let catalogue =
        install_catalogue(trust, manifest, company).map_err(PgTransactionError::Business)?;
    let mut store = PgDefaultWorkflowSelectionStore::new();
    install_with_store(
        connection,
        &mut store,
        company,
        manifest.product_id.as_str(),
        &catalogue,
    )
    .await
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

#[derive(Clone, Debug)]
pub struct MandatoryWorkflowAdmission {
    company: CompanyId,
    product: String,
    catalogue: Catalogue,
}

impl MandatoryWorkflowAdmission {
    fn new(
        catalogue: Catalogue,
        product: &str,
        company: &CompanyId,
    ) -> Result<Self, BusinessError> {
        catalogue.default_for(product)?;
        Ok(Self {
            company: company.clone(),
            product: product.to_owned(),
            catalogue,
        })
    }

    #[cfg(test)]
    fn from_installed(
        installed: WorkflowDefault,
        company: &CompanyId,
    ) -> Result<Self, BusinessError> {
        let product = installed.product.clone();
        Self::new(Catalogue::new([installed])?, &product, company)
    }

    #[cfg(test)]
    fn from_catalogue(
        catalogue: Catalogue,
        product: &str,
        company: &CompanyId,
    ) -> Result<Self, BusinessError> {
        Self::new(catalogue, product, company)
    }

    pub fn from_verified_manifest(
        trust: &dyn TrustPort,
        manifest: &Manifest,
        company: &CompanyId,
    ) -> Result<Self, BusinessError> {
        let catalogue = verified_catalogue(trust, manifest, company)?;
        require_signed_company(manifest, company)?;
        Self::new(catalogue, manifest.product_id.as_str(), company)
    }

    pub fn company(&self) -> &CompanyId {
        &self.company
    }

    pub fn product(&self) -> &str {
        &self.product
    }

    async fn admit_with_store<C>(
        &self,
        connection: &mut C,
        store: &mut impl SelectionStore<C>,
        tenant: &CompanyId,
    ) -> Result<Selection, PgTransactionError<BusinessError>> {
        if tenant != &self.company {
            return Err(PgTransactionError::Business(company_denied()));
        }
        require_active_selection(connection, store, tenant, &self.product, &self.catalogue).await
    }

    pub async fn admit(
        &self,
        connection: &mut PgConnection,
        tenant: &CompanyId,
    ) -> Result<Selection, PgTransactionError<BusinessError>> {
        let mut store = PgDefaultWorkflowSelectionStore::new();
        self.admit_with_store(connection, &mut store, tenant).await
    }

    #[cfg(test)]
    fn run_authorized_with_store<'c, C, S, T, F>(
        &'c self,
        connection: &'c mut C,
        store: &'c mut S,
        tenant: &'c CompanyId,
        authorized: F,
    ) -> PgWorkFuture<'c, T, BusinessError>
    where
        S: SelectionStore<C>,
        C: Send,
        T: Send,
        F: FnOnce(&'c mut C, Selection) -> PgWorkFuture<'c, T, BusinessError> + Send + 'c,
    {
        Box::pin(async move {
            let selection = self.admit_with_store(connection, store, tenant).await?;
            authorized(connection, selection).await
        })
    }

    pub fn run_authorized<'c, T, F>(
        &'c self,
        connection: &'c mut PgConnection,
        tenant: &'c CompanyId,
        authorized: F,
    ) -> PgWorkFuture<'c, T, BusinessError>
    where
        T: Send,
        F: FnOnce(&'c mut PgConnection, Selection) -> PgWorkFuture<'c, T, BusinessError>
            + Send
            + 'c,
    {
        Box::pin(async move {
            let mut store = PgDefaultWorkflowSelectionStore::new();
            let selection = self.admit_with_store(connection, &mut store, tenant).await?;
            authorized(connection, selection).await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_catalog::{Migration, ProductId, Surface, TrustError, Version, WorkflowRef};
    use erpx_workflow_server::public::default_workflow::Origin;
    use std::collections::HashMap;
    use std::collections::hash_map::Entry;
    use std::future::Future;
    use std::pin::Pin;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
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
    fn install_catalogue_requires_pinned_company_before_install() {
        let error = install_catalogue(&OkTrust, &manifest(Vec::new()), &company()).unwrap_err();
        assert_eq!(error.code, "WORKFLOW_INSTALL_COMPANY_NOT_PINNED");
        assert_eq!(error.kind, FailureKind::Forbidden);
        let other = CompanyId::new("company-2").unwrap();
        let error = install_catalogue(
            &OkTrust,
            &manifest(vec!["company-1".to_string()]),
            &other,
        )
        .unwrap_err();
        assert_eq!(error.code, "WORKFLOW_INSTALL_COMPANY_NOT_PINNED");
        assert_eq!(error.kind, FailureKind::Forbidden);
        let catalogue = install_catalogue(
            &OkTrust,
            &manifest(vec!["company-1".to_string()]),
            &company(),
        )
        .unwrap();
        assert_eq!(catalogue.default_for("finance").unwrap(), &default());
        let error = install_catalogue(
            &BadTrust,
            &manifest(vec!["company-1".to_string()]),
            &company(),
        )
        .unwrap_err();
        assert_eq!(error.code, "WORKFLOW_INSTALL_UNVERIFIED");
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

    #[derive(Default)]
    struct AdmissionStore {
        values: HashMap<(String, String), Selection>,
        reads: usize,
        installs: usize,
        replaces: usize,
    }

    impl SelectionStore<()> for AdmissionStore {
        fn current<'a>(
            &'a mut self,
            _connection: &'a mut (),
            company: &'a CompanyId,
            product: &'a str,
        ) -> Pin<
            Box<
                dyn Future<Output = Result<Option<Selection>, PgTransactionError<BusinessError>>>
                    + Send
                    + 'a,
            >,
        > {
            Box::pin(async move {
                self.reads += 1;
                Ok(self
                    .values
                    .get(&(company.as_str().to_owned(), product.to_owned()))
                    .cloned())
            })
        }

        fn install<'a>(
            &'a mut self,
            _connection: &'a mut (),
            company: &'a CompanyId,
            selection: &'a Selection,
        ) -> Pin<Box<dyn Future<Output = Result<bool, PgTransactionError<BusinessError>>> + Send + 'a>>
        {
            Box::pin(async move {
                self.installs += 1;
                match self
                    .values
                    .entry((company.as_str().to_owned(), selection.product.clone()))
                {
                    Entry::Vacant(slot) => {
                        slot.insert(selection.clone());
                        Ok(true)
                    }
                    Entry::Occupied(_) => Ok(false),
                }
            })
        }

        fn replace<'a>(
            &'a mut self,
            _connection: &'a mut (),
            company: &'a CompanyId,
            expected: &'a Selection,
            selection: &'a Selection,
        ) -> Pin<Box<dyn Future<Output = Result<bool, PgTransactionError<BusinessError>>> + Send + 'a>>
        {
            Box::pin(async move {
                self.replaces += 1;
                let key = (company.as_str().to_owned(), selection.product.clone());
                let hit = self.values.get(&key) == Some(expected)
                    && expected.origin == Origin::Default
                    && selection.origin == Origin::Default
                    && expected.product == selection.product;
                if hit {
                    self.values.insert(key, selection.clone());
                }
                Ok(hit)
            })
        }
    }

    fn admission() -> MandatoryWorkflowAdmission {
        MandatoryWorkflowAdmission::from_installed(default(), &company()).unwrap()
    }

    fn stored(workflow: &str, version: i64, origin: Origin) -> Selection {
        Selection {
            product: "finance".to_owned(),
            workflow: workflow.to_owned(),
            version,
            origin,
        }
    }

    fn admit_store() -> AdmissionStore {
        AdmissionStore::default()
    }

    fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
        match error {
            PgTransactionError::Business(error) => error,
            PgTransactionError::Persistence(error) => {
                panic!("expected business error, got {error:?}")
            }
        }
    }

    #[tokio::test]
    async fn admission_accepts_current_default_without_write() {
        let mut connection = ();
        let mut store = admit_store();
        store.values.insert(
            ("company-1".to_owned(), "finance".to_owned()),
            stored("approve", 3, Origin::Default),
        );
        let selection = admission()
            .admit_with_store(&mut connection, &mut store, &company())
            .await
            .unwrap();
        assert_eq!(selection.workflow, "approve");
        assert_eq!(selection.version, 3);
        assert_eq!(selection.origin, Origin::Default);
        assert_eq!(store.installs, 0);
        assert_eq!(store.replaces, 0);
    }

    #[tokio::test]
    async fn admission_accepts_published_choice_without_write() {
        let mut connection = ();
        let mut store = admit_store();
        store.values.insert(
            ("company-1".to_owned(), "finance".to_owned()),
            stored("custom", 2, Origin::Published),
        );
        let selection = admission()
            .admit_with_store(&mut connection, &mut store, &company())
            .await
            .unwrap();
        assert_eq!(selection.workflow, "custom");
        assert_eq!(selection.version, 2);
        assert_eq!(selection.origin, Origin::Published);
        assert_eq!(store.installs, 0);
        assert_eq!(store.replaces, 0);
        assert_eq!(
            store
                .values
                .get(&("company-1".to_owned(), "finance".to_owned())),
            Some(&stored("custom", 2, Origin::Published))
        );
    }

    #[tokio::test]
    async fn admission_rejects_missing_default_without_write() {
        let mut connection = ();
        let mut store = admit_store();
        let error = business(
            admission()
                .admit_with_store(&mut connection, &mut store, &company())
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "DEFAULT_WORKFLOW_SELECTION_MISSING");
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(store.installs, 0);
        assert_eq!(store.replaces, 0);
        assert!(store.values.is_empty());
        let error = business(
            admission()
                .admit_with_store(&mut connection, &mut store, &company())
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "DEFAULT_WORKFLOW_SELECTION_MISSING");
        assert_eq!(store.installs, 0);
        assert_eq!(store.replaces, 0);
        assert!(store.values.is_empty());
    }

    #[tokio::test]
    async fn install_with_store_is_idempotent_and_preserves_published() {
        let mut connection = ();
        let catalogue = Catalogue::new([default()]).unwrap();
        let mut store = admit_store();
        let first = install_with_store(
            &mut connection,
            &mut store,
            &company(),
            "finance",
            &catalogue,
        )
        .await
        .unwrap();
        assert!(matches!(
            first,
            Outcome::Installed(ref taken)
                if taken.workflow == "approve" && taken.version == 3 && taken.origin == Origin::Default
        ));
        let retry = install_with_store(
            &mut connection,
            &mut store,
            &company(),
            "finance",
            &catalogue,
        )
        .await
        .unwrap();
        assert!(matches!(retry, Outcome::AlreadyDefault(_)));
        assert_eq!(store.installs, 1);
        let mut store = admit_store();
        store.values.insert(
            ("company-1".to_owned(), "finance".to_owned()),
            stored("custom", 2, Origin::Published),
        );
        let outcome = install_with_store(
            &mut connection,
            &mut store,
            &company(),
            "finance",
            &catalogue,
        )
        .await
        .unwrap();
        assert!(matches!(
            outcome,
            Outcome::Preserved(ref taken)
                if taken.workflow == "custom" && taken.version == 2 && taken.origin == Origin::Published
        ));
        assert_eq!(store.installs, 0);
        assert_eq!(
            store
                .values
                .get(&("company-1".to_owned(), "finance".to_owned())),
            Some(&stored("custom", 2, Origin::Published))
        );
    }

    #[tokio::test]
    async fn admission_rejects_missing_and_leaves_other_tenant_untouched() {
        let mut connection = ();
        let mut store = admit_store();
        store.values.insert(
            ("company-2".to_owned(), "finance".to_owned()),
            stored("approve", 3, Origin::Default),
        );
        let error = business(
            admission()
                .admit_with_store(&mut connection, &mut store, &company())
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "DEFAULT_WORKFLOW_SELECTION_MISSING");
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(store.installs, 0);
        assert_eq!(store.replaces, 0);
        assert_eq!(store.values.len(), 1);
        assert_eq!(
            store
                .values
                .get(&("company-2".to_owned(), "finance".to_owned())),
            Some(&stored("approve", 3, Origin::Default))
        );
    }

    #[tokio::test]
    async fn admission_and_require_deny_stale_default_without_write() {
        let mut connection = ();
        let mut store = admit_store();
        store.values.insert(
            ("company-1".to_owned(), "finance".to_owned()),
            stored("approve", 2, Origin::Default),
        );
        let catalogue = Catalogue::new([default()]).unwrap();
        let error = business(
            require_active_selection(&mut connection, &mut store, &company(), "finance", &catalogue)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "DEFAULT_WORKFLOW_SELECTION_STALE");
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(store.installs, 0);
        assert_eq!(store.replaces, 0);
        assert_eq!(
            store
                .values
                .get(&("company-1".to_owned(), "finance".to_owned())),
            Some(&stored("approve", 2, Origin::Default))
        );
        let error = business(
            admission()
                .admit_with_store(&mut connection, &mut store, &company())
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "DEFAULT_WORKFLOW_SELECTION_STALE");
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(store.installs, 0);
        assert_eq!(store.replaces, 0);
        assert_eq!(
            store
                .values
                .get(&("company-1".to_owned(), "finance".to_owned())),
            Some(&stored("approve", 2, Origin::Default))
        );
        store.values.insert(
            ("company-1".to_owned(), "finance".to_owned()),
            stored("legacy", 3, Origin::Default),
        );
        let error = business(
            admission()
                .admit_with_store(&mut connection, &mut store, &company())
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "DEFAULT_WORKFLOW_SELECTION_STALE");
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(store.installs, 0);
        assert_eq!(store.replaces, 0);
        assert_eq!(
            store
                .values
                .get(&("company-1".to_owned(), "finance".to_owned())),
            Some(&stored("legacy", 3, Origin::Default))
        );
    }

    #[tokio::test]
    async fn admission_rejects_wrong_product_and_invalid_selection_without_write() {
        let mut connection = ();
        let mut store = admit_store();
        store.values.insert(
            ("company-1".to_owned(), "finance".to_owned()),
            Selection {
                product: "people".to_owned(),
                workflow: "review".to_owned(),
                version: 1,
                origin: Origin::Published,
            },
        );
        let error = business(
            admission()
                .admit_with_store(&mut connection, &mut store, &company())
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "DEFAULT_WORKFLOW_PRODUCT_MISMATCH");
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert_eq!(store.installs, 0);
        assert_eq!(store.replaces, 0);
        store.values.insert(
            ("company-1".to_owned(), "finance".to_owned()),
            stored("custom", 0, Origin::Published),
        );
        let error = business(
            admission()
                .admit_with_store(&mut connection, &mut store, &company())
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "DEFAULT_WORKFLOW_INVALID");
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert_eq!(store.installs, 0);
        assert_eq!(store.replaces, 0);
    }

    #[test]
    fn admission_construction_fails_closed_without_fallback() {
        let error = MandatoryWorkflowAdmission::from_catalogue(
            Catalogue::default(),
            "finance",
            &company(),
        )
        .unwrap_err();
        assert_eq!(error.code, "DEFAULT_WORKFLOW_ABSENT");
        assert_eq!(error.kind, FailureKind::Unavailable);
        let people = Catalogue::new([WorkflowDefault::new("people", "review", 1).unwrap()])
            .unwrap();
        let error =
            MandatoryWorkflowAdmission::from_catalogue(people, "finance", &company()).unwrap_err();
        assert_eq!(error.code, "DEFAULT_WORKFLOW_ABSENT");
        assert_eq!(error.kind, FailureKind::Unavailable);
        let ambiguous = Catalogue::new([
            WorkflowDefault::new("finance", "a", 1).unwrap(),
            WorkflowDefault::new("finance", "b", 1).unwrap(),
        ])
        .unwrap();
        let error = MandatoryWorkflowAdmission::from_catalogue(ambiguous, "finance", &company())
            .unwrap_err();
        assert_eq!(error.code, "DEFAULT_WORKFLOW_AMBIGUOUS");
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(admission().product(), "finance");
        assert_eq!(admission().company(), &company());
    }

    #[test]
    fn admission_from_verified_manifest_requires_pinned_company() {
        let error = MandatoryWorkflowAdmission::from_verified_manifest(
            &OkTrust,
            &manifest(Vec::new()),
            &company(),
        )
        .unwrap_err();
        assert_eq!(error.code, "WORKFLOW_INSTALL_COMPANY_NOT_PINNED");
        assert_eq!(error.kind, FailureKind::Forbidden);
    }

    #[tokio::test]
    async fn admission_rejects_different_tenant_before_store_read() {
        let mut connection = ();
        let mut store = admit_store();
        store.values.insert(
            ("company-1".to_owned(), "finance".to_owned()),
            stored("approve", 3, Origin::Default),
        );
        store.values.insert(
            ("company-2".to_owned(), "finance".to_owned()),
            stored("approve", 3, Origin::Default),
        );
        let other = CompanyId::new("company-2").unwrap();
        let error = business(
            admission()
                .admit_with_store(&mut connection, &mut store, &other)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "WORKFLOW_INSTALL_COMPANY_NOT_ALLOWED");
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(store.reads, 0);
        assert_eq!(store.installs, 0);
        assert_eq!(store.replaces, 0);
        assert_eq!(store.values.len(), 2);
        let signed = MandatoryWorkflowAdmission::from_verified_manifest(
            &OkTrust,
            &manifest(vec!["company-1".to_string()]),
            &company(),
        )
        .unwrap();
        let error = business(
            signed
                .admit_with_store(&mut connection, &mut store, &other)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "WORKFLOW_INSTALL_COMPANY_NOT_ALLOWED");
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(store.reads, 0);
        assert_eq!(store.installs, 0);
        assert_eq!(store.replaces, 0);
        assert_eq!(store.values.len(), 2);
    }

    #[tokio::test]
    async fn admission_from_verified_manifest_uses_signed_version() {
        let signed = MandatoryWorkflowAdmission::from_verified_manifest(
            &OkTrust,
            &manifest(vec!["company-1".to_string()]),
            &company(),
        )
        .unwrap();
        assert_eq!(signed.product(), "finance");
        assert_eq!(signed.company(), &company());
        let mut connection = ();
        let mut store = admit_store();
        store.values.insert(
            ("company-1".to_owned(), "finance".to_owned()),
            stored("approve", 3, Origin::Default),
        );
        let selection = signed
            .admit_with_store(&mut connection, &mut store, &company())
            .await
            .unwrap();
        assert_eq!(selection.version, 3);
        assert_eq!(store.installs, 0);
        let unverified = MandatoryWorkflowAdmission::from_verified_manifest(
            &BadTrust,
            &manifest(vec!["company-1".to_string()]),
            &company(),
        )
        .unwrap_err();
        assert_eq!(unverified.code, "WORKFLOW_INSTALL_UNVERIFIED");
        assert_eq!(unverified.kind, FailureKind::Forbidden);
        let denied = MandatoryWorkflowAdmission::from_verified_manifest(
            &OkTrust,
            &manifest(vec!["company-2".to_owned()]),
            &company(),
        )
        .unwrap_err();
        assert_eq!(denied.code, "WORKFLOW_INSTALL_COMPANY_NOT_ALLOWED");
        assert_eq!(denied.kind, FailureKind::Forbidden);
    }

    #[tokio::test]
    async fn admission_from_signed_review_manifest_denies_prior_default_without_write() {
        let mut signed_manifest = manifest(vec!["company-1".to_string()]);
        signed_manifest.default_workflow = Some(WorkflowRef::new("review", 1).unwrap());
        let signed = MandatoryWorkflowAdmission::from_verified_manifest(
            &OkTrust,
            &signed_manifest,
            &company(),
        )
        .unwrap();
        let mut connection = ();
        let mut store = admit_store();
        store.values.insert(
            ("company-1".to_owned(), "finance".to_owned()),
            stored("review", 1, Origin::Default),
        );
        let selection = signed
            .admit_with_store(&mut connection, &mut store, &company())
            .await
            .unwrap();
        assert_eq!(selection.workflow, "review");
        assert_eq!(selection.version, 1);
        assert_eq!(store.installs, 0);
        assert_eq!(store.replaces, 0);
        store.values.insert(
            ("company-1".to_owned(), "finance".to_owned()),
            stored("approve", 3, Origin::Default),
        );
        let error = business(
            signed
                .admit_with_store(&mut connection, &mut store, &company())
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "DEFAULT_WORKFLOW_SELECTION_STALE");
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(store.installs, 0);
        assert_eq!(store.replaces, 0);
        assert_eq!(
            store
                .values
                .get(&("company-1".to_owned(), "finance".to_owned())),
            Some(&stored("approve", 3, Origin::Default))
        );
    }

    struct FlipStore {
        reads: usize,
        installs: usize,
        winner: Selection,
    }

    impl SelectionStore<()> for FlipStore {
        fn current<'a>(
            &'a mut self,
            _connection: &'a mut (),
            _company: &'a CompanyId,
            _product: &'a str,
        ) -> Pin<
            Box<
                dyn Future<Output = Result<Option<Selection>, PgTransactionError<BusinessError>>>
                    + Send
                    + 'a,
            >,
        > {
            Box::pin(async move {
                self.reads += 1;
                Ok(if self.installs > 0 {
                    Some(self.winner.clone())
                } else {
                    None
                })
            })
        }

        fn install<'a>(
            &'a mut self,
            _connection: &'a mut (),
            _company: &'a CompanyId,
            _selection: &'a Selection,
        ) -> Pin<Box<dyn Future<Output = Result<bool, PgTransactionError<BusinessError>>> + Send + 'a>>
        {
            Box::pin(async move {
                self.installs += 1;
                Ok(true)
            })
        }
    }

    struct RacingReplaceStore {
        reads: usize,
        installs: usize,
        replaces: usize,
        first: Option<Selection>,
        winner: Selection,
    }

    impl SelectionStore<()> for RacingReplaceStore {
        fn current<'a>(
            &'a mut self,
            _connection: &'a mut (),
            _company: &'a CompanyId,
            _product: &'a str,
        ) -> Pin<
            Box<
                dyn Future<Output = Result<Option<Selection>, PgTransactionError<BusinessError>>>
                    + Send
                    + 'a,
            >,
        > {
            Box::pin(async move {
                self.reads += 1;
                Ok(if self.reads == 1 {
                    self.first.clone()
                } else {
                    Some(self.winner.clone())
                })
            })
        }

        fn install<'a>(
            &'a mut self,
            _connection: &'a mut (),
            _company: &'a CompanyId,
            _selection: &'a Selection,
        ) -> Pin<Box<dyn Future<Output = Result<bool, PgTransactionError<BusinessError>>> + Send + 'a>>
        {
            Box::pin(async move {
                self.installs += 1;
                Ok(false)
            })
        }

        fn replace<'a>(
            &'a mut self,
            _connection: &'a mut (),
            _company: &'a CompanyId,
            _expected: &'a Selection,
            _selection: &'a Selection,
        ) -> Pin<Box<dyn Future<Output = Result<bool, PgTransactionError<BusinessError>>> + Send + 'a>>
        {
            Box::pin(async move {
                self.replaces += 1;
                Ok(false)
            })
        }
    }

    struct FlakyStore {
        value: Option<Selection>,
        reads: usize,
        installs: usize,
        fail_at: usize,
    }

    impl SelectionStore<()> for FlakyStore {
        fn current<'a>(
            &'a mut self,
            _connection: &'a mut (),
            _company: &'a CompanyId,
            _product: &'a str,
        ) -> Pin<
            Box<
                dyn Future<Output = Result<Option<Selection>, PgTransactionError<BusinessError>>>
                    + Send
                    + 'a,
            >,
        > {
            Box::pin(async move {
                self.reads += 1;
                if self.reads == self.fail_at {
                    return Err(PgTransactionError::Business(BusinessError::new(
                        FailureKind::Unavailable,
                        "TEST_READ_FAILED",
                        "test read failed",
                    )));
                }
                Ok(self.value.clone())
            })
        }

        fn install<'a>(
            &'a mut self,
            _connection: &'a mut (),
            _company: &'a CompanyId,
            selection: &'a Selection,
        ) -> Pin<Box<dyn Future<Output = Result<bool, PgTransactionError<BusinessError>>> + Send + 'a>>
        {
            Box::pin(async move {
                self.installs += 1;
                if self.value.is_none() {
                    self.value = Some(selection.clone());
                    Ok(true)
                } else {
                    Ok(false)
                }
            })
        }
    }

    #[tokio::test]
    async fn install_returns_verified_winner_over_own_install() {
        let mut connection = ();
        let catalogue = Catalogue::new([default()]).unwrap();
        let mut store = FlipStore {
            reads: 0,
            installs: 0,
            winner: stored("custom", 2, Origin::Published),
        };
        let outcome = install_with_store(
            &mut connection,
            &mut store,
            &company(),
            "finance",
            &catalogue,
        )
        .await
        .unwrap();
        assert!(matches!(
            outcome,
            Outcome::Preserved(ref taken)
                if taken.workflow == "custom" && taken.version == 2 && taken.origin == Origin::Published
        ));
        assert_eq!(store.installs, 1);
        let mut store = FlipStore {
            reads: 0,
            installs: 0,
            winner: stored("custom", 2, Origin::Published),
        };
        let error = business(
            admission()
                .admit_with_store(&mut connection, &mut store, &company())
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "DEFAULT_WORKFLOW_SELECTION_MISSING");
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(store.installs, 0);
    }

    #[tokio::test]
    async fn install_preserves_concurrent_published_winner_over_retired_replace() {
        let mut connection = ();
        let catalogue = Catalogue::new([default()]).unwrap();
        let mut store = RacingReplaceStore {
            reads: 0,
            installs: 0,
            replaces: 0,
            first: Some(stored("approve", 2, Origin::Default)),
            winner: stored("custom", 2, Origin::Published),
        };
        let outcome = install_with_store(
            &mut connection,
            &mut store,
            &company(),
            "finance",
            &catalogue,
        )
        .await
        .unwrap();
        assert!(matches!(
            outcome,
            Outcome::Preserved(ref taken)
                if taken.workflow == "custom" && taken.version == 2 && taken.origin == Origin::Published
        ));
        assert_eq!(store.installs, 0);
        assert_eq!(store.replaces, 1);
        assert_eq!(store.reads, 3);
        let mut store = RacingReplaceStore {
            reads: 0,
            installs: 0,
            replaces: 0,
            first: Some(stored("approve", 2, Origin::Default)),
            winner: stored("custom", 2, Origin::Published),
        };
        let error = business(
            admission()
                .admit_with_store(&mut connection, &mut store, &company())
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "DEFAULT_WORKFLOW_SELECTION_STALE");
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(store.installs, 0);
        assert_eq!(store.replaces, 0);
        assert_eq!(store.reads, 1);
    }

    #[tokio::test]
    async fn install_retry_after_require_failure_installs_exactly_once() {
        let mut connection = ();
        let catalogue = Catalogue::new([default()]).unwrap();
        let mut store = FlakyStore {
            value: None,
            reads: 0,
            installs: 0,
            fail_at: 2,
        };
        let error = business(
            install_with_store(&mut connection, &mut store, &company(), "finance", &catalogue)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "TEST_READ_FAILED");
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(store.installs, 1);
        assert_eq!(store.value, Some(stored("approve", 3, Origin::Default)));
        let retry = install_with_store(
            &mut connection,
            &mut store,
            &company(),
            "finance",
            &catalogue,
        )
        .await
        .unwrap();
        assert!(matches!(
            retry,
            Outcome::AlreadyDefault(ref taken) if *taken == stored("approve", 3, Origin::Default)
        ));
        assert_eq!(store.installs, 1);
        assert_eq!(store.value, Some(stored("approve", 3, Origin::Default)));
    }

    #[tokio::test]
    async fn run_authorized_rejects_missing_without_invoking_callback() {
        let guard = admission();
        let mut connection = ();
        let mut store = admit_store();
        let calls = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&calls);
        let error = business(
            guard
                .run_authorized_with_store(
                    &mut connection,
                    &mut store,
                    &company(),
                    move |_connection, _selection| {
                        let counter = Arc::clone(&counter);
                        Box::pin(async move {
                            counter.fetch_add(1, Ordering::SeqCst);
                            Ok::<_, PgTransactionError<BusinessError>>(())
                        })
                    },
                )
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "DEFAULT_WORKFLOW_SELECTION_MISSING");
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        assert_eq!(store.installs, 0);
        assert_eq!(store.replaces, 0);
    }

    #[tokio::test]
    async fn run_authorized_rejects_stale_without_invoking_callback() {
        let guard = admission();
        let mut connection = ();
        let mut store = admit_store();
        store.values.insert(
            ("company-1".to_owned(), "finance".to_owned()),
            stored("approve", 2, Origin::Default),
        );
        let calls = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&calls);
        let error = business(
            guard
                .run_authorized_with_store(
                    &mut connection,
                    &mut store,
                    &company(),
                    move |_connection, _selection| {
                        let counter = Arc::clone(&counter);
                        Box::pin(async move {
                            counter.fetch_add(1, Ordering::SeqCst);
                            Ok::<_, PgTransactionError<BusinessError>>(())
                        })
                    },
                )
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "DEFAULT_WORKFLOW_SELECTION_STALE");
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        assert_eq!(store.installs, 0);
        assert_eq!(store.replaces, 0);
    }

    #[tokio::test]
    async fn run_authorized_rejects_wrong_tenant_without_invoking_callback() {
        let guard = admission();
        let mut connection = ();
        let mut store = admit_store();
        store.values.insert(
            ("company-1".to_owned(), "finance".to_owned()),
            stored("approve", 3, Origin::Default),
        );
        store.values.insert(
            ("company-2".to_owned(), "finance".to_owned()),
            stored("approve", 3, Origin::Default),
        );
        let other = CompanyId::new("company-2").unwrap();
        let calls = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&calls);
        let error = business(
            guard
                .run_authorized_with_store(
                    &mut connection,
                    &mut store,
                    &other,
                    move |_connection, _selection| {
                        let counter = Arc::clone(&counter);
                        Box::pin(async move {
                            counter.fetch_add(1, Ordering::SeqCst);
                            Ok::<_, PgTransactionError<BusinessError>>(())
                        })
                    },
                )
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "WORKFLOW_INSTALL_COMPANY_NOT_ALLOWED");
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        assert_eq!(store.reads, 0);
        assert_eq!(store.installs, 0);
        assert_eq!(store.replaces, 0);
    }

    #[tokio::test]
    async fn run_authorized_invokes_callback_exactly_once_with_verified_selection() {
        let guard = admission();
        let mut connection = ();
        let mut store = admit_store();
        store.values.insert(
            ("company-1".to_owned(), "finance".to_owned()),
            stored("approve", 3, Origin::Default),
        );
        let calls = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&calls);
        let selection = guard
            .run_authorized_with_store(
                &mut connection,
                &mut store,
                &company(),
                move |_connection, selection| {
                    let counter = Arc::clone(&counter);
                    Box::pin(async move {
                        counter.fetch_add(1, Ordering::SeqCst);
                        Ok::<_, PgTransactionError<BusinessError>>(selection)
                    })
                },
            )
            .await
            .unwrap();
        assert_eq!(selection, stored("approve", 3, Origin::Default));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(store.installs, 0);
        assert_eq!(store.replaces, 0);
        let counter = Arc::clone(&calls);
        let error = business(
            guard
                .run_authorized_with_store(
                    &mut connection,
                    &mut store,
                    &company(),
                    move |_connection, _selection| {
                        let counter = Arc::clone(&counter);
                        Box::pin(async move {
                            counter.fetch_add(1, Ordering::SeqCst);
                            Err::<(), PgTransactionError<BusinessError>>(
                                PgTransactionError::Business(BusinessError::new(
                                    FailureKind::Unavailable,
                                    "TEST_CALLBACK_FAILED",
                                    "test callback failed",
                                )),
                            )
                        })
                    },
                )
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "TEST_CALLBACK_FAILED");
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }
}
