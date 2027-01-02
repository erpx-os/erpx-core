use crate::field_files_runtime_configuration::FieldFilesProviderTarget;
use erpx_files_server::public::{
    attachment_scan::AttachmentScanScope,
    field_visit_upload::{
        FieldCleanupTransactions, LocalFieldQuarantineWriter, expire_field_drafts,
        next_field_cleanup_candidate, reconcile_field_upload_object,
    },
};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError, Clock, CompanyId, FailureKind};
use sqlx::PgConnection;
use std::path::{Path, PathBuf};

pub struct FieldFilesCleanupWorker<C> {
    transactions: crate::files_system_scan::DevelopmentFilesScanTransactions<C>,
    writer: LocalFieldQuarantineWriter,
    clock: std::sync::Arc<C>,
    files_binding: String,
    scope: AttachmentScanScope,
    root: PathBuf,
    cursor: Option<String>,
}
struct BoundCleanupTransactions<C> {
    inner: crate::files_system_scan::DevelopmentFilesScanTransactions<C>,
    files_binding: String,
    scope: AttachmentScanScope,
}
fn invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "FIELD_FILES_CONFIGURATION_INVALID",
        "The configured Field file providers are unavailable.",
    )
}
fn require_scope(
    files_binding: &str,
    scope: &AttachmentScanScope,
    bound_binding: &str,
    bound_scope: &AttachmentScanScope,
) -> Result<(), BusinessError> {
    if files_binding != bound_binding || scope != bound_scope {
        return Err(invalid());
    }
    Ok(())
}
fn require_company(bound: &CompanyId, company: &CompanyId) -> Result<(), BusinessError> {
    if bound != company {
        return Err(invalid());
    }
    Ok(())
}
impl<C: Clock + Send + Sync + 'static> FieldCleanupTransactions
    for BoundCleanupTransactions<C>
{
    async fn metadata<T, F>(&self, work: F) -> Result<T, PgTransactionError<BusinessError>>
    where
        T: Send + 'static,
        F: for<'a> Fn(
                &'a mut PgConnection,
                &'a CompanyId,
            ) -> PgWorkFuture<'a, T, BusinessError>
            + Clone
            + Send
            + Sync
            + 'static,
    {
        require_scope(
            self.inner.files_binding(),
            self.inner.scope(),
            &self.files_binding,
            &self.scope,
        )
        .map_err(PgTransactionError::Business)?;
        let inner = self.inner.clone();
        let files_binding = self.files_binding.clone();
        let scope = self.scope.clone();
        self.inner
            .metadata(move |c, company| {
                let work = work.clone();
                let inner = inner.clone();
                let files_binding = files_binding.clone();
                let scope = scope.clone();
                Box::pin(async move {
                    require_scope(
                        inner.files_binding(),
                        inner.scope(),
                        &files_binding,
                        &scope,
                    )?;
                    require_company(&scope.company_id, company)?;
                    work(c, company).await
                })
            })
            .await
    }
    async fn physical<T, F>(&self, work: F) -> Result<T, PgTransactionError<BusinessError>>
    where
        T: Send + 'static,
        F: for<'a> FnOnce(
                &'a mut PgConnection,
                &'a CompanyId,
            ) -> PgWorkFuture<'a, T, BusinessError>
            + Send
            + 'static,
    {
        require_scope(
            self.inner.files_binding(),
            self.inner.scope(),
            &self.files_binding,
            &self.scope,
        )
        .map_err(PgTransactionError::Business)?;
        let inner = self.inner.clone();
        let files_binding = self.files_binding.clone();
        let scope = self.scope.clone();
        self.inner
            .physical(move |c, company| {
                let inner = inner;
                let files_binding = files_binding;
                let scope = scope;
                Box::pin(async move {
                    require_scope(
                        inner.files_binding(),
                        inner.scope(),
                        &files_binding,
                        &scope,
                    )?;
                    require_company(&scope.company_id, company)?;
                    work(c, company).await
                })
            })
            .await
    }
}
fn bound_root(
    files_binding: &str,
    scope: &AttachmentScanScope,
    target: &FieldFilesProviderTarget,
) -> Result<PathBuf, BusinessError> {
    if files_binding != target.files_binding
        || scope.holding_id != target.holding_id
        || scope.company_id != target.company_id
    {
        return Err(invalid());
    }
    Ok(target.files_root_for(files_binding)?.clone())
}
impl<C: Clock + Send + Sync + 'static> FieldFilesCleanupWorker<C> {
    pub fn bound(
        transactions: crate::files_system_scan::DevelopmentFilesScanTransactions<C>,
        target: &FieldFilesProviderTarget,
        clock: std::sync::Arc<C>,
    ) -> Result<Self, BusinessError> {
        let scope = transactions.scope().clone();
        let binding = transactions.files_binding().to_owned();
        let root = bound_root(&binding, &scope, target)?;
        let writer = LocalFieldQuarantineWriter::open(&root, 2).map_err(|_| invalid())?;
        Ok(Self {
            transactions,
            writer,
            clock,
            files_binding: binding,
            scope,
            root,
            cursor: None,
        })
    }
    pub fn files_binding(&self) -> &str {
        &self.files_binding
    }
    pub fn scope(&self) -> &AttachmentScanScope {
        &self.scope
    }
    pub fn root(&self) -> &Path {
        &self.root
    }
    pub fn writer(&self) -> &LocalFieldQuarantineWriter {
        &self.writer
    }
    pub fn transactions(
        &self,
    ) -> &crate::files_system_scan::DevelopmentFilesScanTransactions<C> {
        &self.transactions
    }
    fn require_current(&self) -> Result<(), BusinessError> {
        require_scope(
            self.transactions.files_binding(),
            self.transactions.scope(),
            &self.files_binding,
            &self.scope,
        )
    }
    pub async fn run_once(&mut self) -> Result<(), PgTransactionError<BusinessError>> {
        self.require_current()
            .map_err(PgTransactionError::Business)?;
        let clock = self.clock.clone();
        self.transactions
            .run_field_cleanup_phase(move |c, scope| {
                let clock = clock.clone();
                Box::pin(
                    async move { expire_field_drafts(c, &scope.company_id, clock.as_ref()).await },
                )
            })
            .await?;
        let after = self.cursor.clone();
        let now = self.clock.now().get();
        let candidate = self
            .transactions
            .run_field_cleanup_phase(move |c, scope| {
                let after = after.clone();
                Box::pin(async move {
                    next_field_cleanup_candidate(c, &scope.company_id, after.as_deref(), now).await
                })
            })
            .await?;
        if let Some(id) = candidate {
            self.require_current()
                .map_err(PgTransactionError::Business)?;
            self.cursor = Some(id.clone());
            let scoped = BoundCleanupTransactions {
                inner: self.transactions.clone(),
                files_binding: self.files_binding.clone(),
                scope: self.scope.clone(),
            };
            reconcile_field_upload_object(&self.writer, &scoped, &id, self.clock.clone()).await?;
        } else {
            self.cursor = None;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::attachment_scan_worker::{NativeFilesScanConfiguration, NativeFilesScannerConfig};
    use erpx_files_server::public::{
        malware_scanner::ClamAvConfig, preview::PreviewToolConfiguration,
    };
    use erpx_platform_shared_server::public::{CompanyId, HoldingId};
    use std::{
        collections::BTreeMap,
        path::{Path, PathBuf},
        time::Duration,
    };
    fn target(root: &Path) -> FieldFilesProviderTarget {
        let mut files_roots = BTreeMap::new();
        files_roots.insert("H001_FILES".to_owned(), root.to_path_buf());
        FieldFilesProviderTarget {
            holding_id: HoldingId::new("h001").unwrap(),
            company_id: CompanyId::new("c001").unwrap(),
            files_binding: "H001_FILES".to_owned(),
            files_root: root.to_path_buf(),
            providers: NativeFilesScanConfiguration {
                files_roots,
                temporary_root: root.to_path_buf(),
                preview_binary: PathBuf::from("/usr/bin/true"),
                preview_tools: PreviewToolConfiguration::new(
                    Path::new("/usr/bin/true"),
                    Path::new("/usr/bin/true"),
                )
                .unwrap(),
                scanner: NativeFilesScannerConfig::Clamd(ClamAvConfig {
                    socket: root.join("clamd.sock"),
                    database_directory: root.join("clamdb"),
                    maximum_definition_age: Duration::from_millis(86_400_000),
                    command_timeout: Duration::from_millis(1000),
                    scan_timeout: Duration::from_millis(5000),
                    concurrent_scans: 1,
                }),
            },
        }
    }
    fn scope(holding: &str, company: &str) -> AttachmentScanScope {
        AttachmentScanScope {
            holding_id: HoldingId::new(holding).unwrap(),
            company_id: CompanyId::new(company).unwrap(),
        }
    }
    #[test]
    fn bound_root_accepts_exact_binding_and_scope_only() {
        let root = PathBuf::from("/tmp/erpx-field-files-cleanup-root");
        let parsed = target(&root);
        assert_eq!(
            bound_root("H001_FILES", &scope("h001", "c001"), &parsed).unwrap(),
            root
        );
        assert!(bound_root("OTHER", &scope("h001", "c001"), &parsed).is_err());
        assert!(bound_root("h001_files", &scope("h001", "c001"), &parsed).is_err());
        assert!(bound_root("", &scope("h001", "c001"), &parsed).is_err());
        assert!(bound_root("H001_FILES", &scope("h002", "c001"), &parsed).is_err());
        assert!(bound_root("H001_FILES", &scope("h001", "c002"), &parsed).is_err());
    }
    #[test]
    fn bound_root_rejects_provider_root_drift() {
        let root = PathBuf::from("/tmp/erpx-field-files-cleanup-root");
        let mut parsed = target(&root);
        parsed
            .providers
            .files_roots
            .insert("H001_FILES".into(), PathBuf::from("/tmp/erpx-other-root"));
        assert!(bound_root("H001_FILES", &scope("h001", "c001"), &parsed).is_err());
        parsed.providers.files_roots.remove("H001_FILES");
        assert!(bound_root("H001_FILES", &scope("h001", "c001"), &parsed).is_err());
    }
    #[test]
    fn bound_scope_rejects_other_tenant_sharing_the_root() {
        let bound = scope("h001", "c001");
        assert!(require_scope("H001_FILES", &bound, "H001_FILES", &bound).is_ok());
        assert!(
            require_scope("H001_FILES", &scope("h001", "c002"), "H001_FILES", &bound).is_err()
        );
        assert!(
            require_scope("H001_FILES", &scope("h002", "c001"), "H001_FILES", &bound).is_err()
        );
        assert!(require_scope("OTHER", &bound, "H001_FILES", &bound).is_err());
        assert!(require_company(&bound.company_id, &bound.company_id.clone()).is_ok());
        assert!(
            require_company(&bound.company_id, &scope("h001", "c002").company_id).is_err()
        );
    }
}
