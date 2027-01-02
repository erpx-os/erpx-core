//! Selected Holding transaction for verified private Inventory file bytes.
use crate::{
    field_attachment_link_routing::{WithdrawLinkRoute, inspect_withdraw_link_routing},
    files_object_store::HoldingOriginalStore,
    messaging_attachment_leases::lock_private_file_authority_sources,
};
use erpx_commercial_server::public::{
    purchase_command_boundary::lock_company_purchase_advisory_sources,
    purchases::{
        CapabilityPurpose, CommercialCatalogue, PackageEnforcementMode, PgCompanyPurchaseReader,
        PurchaseInspection, PurchaseRequest,
    },
};
use erpx_files_server::public::{
    attachment_content::{
        AttachmentContentAuthority, ContentFacts, ContentVariant, PgContentPorts, ReadContent,
        read_attachment_content, read_private_attachment_source,
    },
    attachment_http::{AttachmentContentHttpReply, content_http_reply},
};
use erpx_identity_access_server::public::{
    effective_authority::AuthorizedWorkContext,
    private_file_denial::{
        PrivateFileDenialActor, SQL_PRIVATE_FILE_DENIAL_IMAGE, witness_hash,
        witness_image_required,
    },
    queued_command_lock::lock_queued_command_authority,
    selected_command_authority::require_selected_actor_current,
};
use erpx_inventory_server::public::{
    attachment_read::{
        AttachmentCommerceImage, AttachmentDeniedReadAudit, AttachmentReadActor,
        AttachmentReadAuthority, AttachmentReadOutcome, AttachmentReadRoute, AttachmentReadSource,
        InventoryAttachmentReadPorts, attachment_file_read_changed, inventory_file_read_changed,
        is_inventory_attachment_read_target, with_inventory_attachment_content_read,
    },
    count_attachment_purchase::{
        CountAttachmentCtx, CountAttachmentOperation, authorize_count_attachment_purchase_pg,
    },
    flow_purchase_guard::{
        InventoryEnforcementMode, InventoryFlowActor, InventoryPackageDecisionCode,
        InventoryPurchaseAccessPort, InventoryPurchasedAccess, InventoryPurchasedAccessCodes,
        InventoryPurchasedAccessCodesPort,
    },
    landed_cost_attachment_purchase::{
        LandedCostAttachmentOperation, LandedCostCtx, authorize_landed_cost_attachment_purchase_pg,
    },
    lot_attachment_purchase::{
        LotAttachmentOperation, authorize_inventory_lot_attachment_read_pg,
    },
    marked_count_authority::PgMarkedCountAuthorityPort,
    transfer_attachment_purchase::{
        TransferAttachmentCtx, TransferAttachmentOperation,
        authorize_transfer_attachment_purchase_pg,
    },
};
use erpx_platform_administration_server::public::{
    scheduled_engineering_sources::lock_scheduled_engineering_sources,
    scheduled_release_sources::lock_scheduled_release_sources,
};
use erpx_platform_runtime_server::public::postgres::{
    PersistenceError, PgTransactionError, PgWorkFuture,
};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CompanyId, FailureKind, HoldingId, RecordId, TimestampMillis,
};
use sqlx::{AssertSqlSafe, PgConnection, Row};
use std::{collections::BTreeMap, sync::Arc};

type Error = PgTransactionError<BusinessError>;

#[derive(Clone)]
pub(crate) struct InventoryAttachmentContentConfiguration {
    pub(crate) store: Option<Arc<HoldingOriginalStore>>,
    pub(crate) catalogue: Arc<CommercialCatalogue>,
    pub(crate) mode: Result<InventoryEnforcementMode, BusinessError>,
    pub(crate) scheduled_release: bool,
}

fn business(error: Error) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(error) => BusinessError::new(
            FailureKind::Unavailable,
            error.code,
            "The private Inventory file read is unavailable.",
        ),
    }
}

fn file_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "FILE_UNAVAILABLE",
        "The private file is temporarily unavailable.",
    )
}

fn owner_denied() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ATTACHMENT_FORBIDDEN",
        "Your current assignment cannot read this file's record.",
    )
}

pub(crate) async fn lock_inventory_content_sources(
    connection: &mut PgConnection,
    scheduled_release: bool,
) -> Result<(), Error> {
    for sql in [
        "LOCK TABLE company_package_grants IN SHARE ROW EXCLUSIVE MODE NOWAIT",
        "LOCK TABLE company_package_history_rights IN SHARE MODE NOWAIT",
    ] {
        sqlx::query(sqlx::AssertSqlSafe(sql))
            .execute(&mut *connection)
            .await
            .map_err(PersistenceError::pre_snapshot_lock_conflict)?;
    }
    lock_private_file_authority_sources(connection).await?;
    if scheduled_release {
        sqlx::query("LOCK TABLE company_feature_rollouts IN SHARE MODE NOWAIT")
            .execute(&mut *connection)
            .await
            .map_err(PersistenceError::pre_snapshot_lock_conflict)?;
        lock_scheduled_release_sources(connection).await?;
        lock_scheduled_engineering_sources(connection).await?;
    }
    Ok(())
}

fn inventory_read_actor(current: &AuthorizedWorkContext) -> AttachmentReadActor {
    let selection = current.selection();
    let workspace = selection.workspace();
    let assignment = selection.assignment();
    AttachmentReadActor {
        company_id: workspace.company_id.as_str().to_owned(),
        branch_id: workspace
            .branch_id
            .as_ref()
            .map(|value| value.as_str().to_owned()),
        department_id: workspace
            .department_id
            .as_ref()
            .map(|value| value.as_str().to_owned()),
        user_id: current.user_id().as_str().to_owned(),
        assignment_id: assignment.id.as_str().to_owned(),
        role: assignment.role.clone(),
        authority: Some(AttachmentReadAuthority {
            session_id: current.session_id().as_str().to_owned(),
            revision: selection.revision(),
            assignment_version: assignment.version,
        }),
        queued_assignment_version: Some(assignment.version),
        role_revision: i32::try_from(selection.role_revision()).ok(),
        identity_version: i32::try_from(current.identity_version()).ok(),
        emergency_until: current.emergency_until(),
        hr_appointment_version: current.hr_appointment_version(),
    }
}

fn inventory_flow_actor(current: &AuthorizedWorkContext) -> InventoryFlowActor {
    let workspace = current.selection().workspace();
    let assignment = current.selection().assignment();
    InventoryFlowActor {
        user_id: current.user_id().as_str().to_owned(),
        assignment_id: assignment.id.as_str().to_owned(),
        role: assignment.role.clone(),
        company_id: workspace.company_id.as_str().to_owned(),
        branch_id: workspace
            .branch_id
            .as_ref()
            .map(|value| value.as_str().to_owned()),
        department_id: workspace
            .department_id
            .as_ref()
            .map(|value| value.as_str().to_owned()),
        has_inventory_read: current.has_permission("inventory.read"),
    }
}

fn numbered(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 16);
    let mut n = 0usize;
    for ch in sql.chars() {
        if ch == '?' {
            n += 1;
            out.push('$');
            out.push_str(&n.to_string());
        } else {
            out.push(ch);
        }
    }
    out
}

async fn lock_exec(connection: &mut PgConnection, sql: &str) -> Result<(), Error> {
    sqlx::query(AssertSqlSafe(numbered(sql)))
        .execute(&mut *connection)
        .await?;
    Ok(())
}

async fn scalar2(
    connection: &mut PgConnection,
    sql: &str,
    first: &str,
    second: &str,
) -> Result<Option<String>, Error> {
    Ok(sqlx::query_scalar(AssertSqlSafe(numbered(sql)))
        .bind(first)
        .bind(second)
        .fetch_optional(&mut *connection)
        .await?
        .flatten())
}

fn owned(link: Option<&str>, joined: Option<&str>) -> bool {
    match (link, joined) {
        (None, None) => true,
        (Some(l), Some(a)) => l == a,
        _ => false,
    }
}

/// Witness SQL copied verbatim from the Files crate
/// (`attachment_content_postgres.rs` `PRIVATE_SOURCE_SQL` and its
/// denied-audit query) because the opaque witness fields stay
/// crate-private there; drift is bounded by the wrapper's
/// route/witness equality checks.
const PRIVATE_SOURCE_SQL: &str = r#"
SELECT s.id set_id,s.target_type,s.target_id,s.purpose_key,s.component_kind,s.component_ref,
       l.attachment_id source_id,a.id source_row_id,
       jsonb_build_object('link',to_jsonb(l),'set',to_jsonb(s),'source',to_jsonb(a),
          'intent',to_jsonb(u),'scans',(SELECT jsonb_agg(to_jsonb(scan) ORDER BY scan.id)
              FROM attachment_scan_attempts scan WHERE scan.attachment_id=a.id))::text witness
FROM attachment_links l JOIN attachment_sets s ON s.id=l.set_id
LEFT JOIN attachments a ON a.id=l.attachment_id AND a.company_id=s.company_id
LEFT JOIN upload_intents u ON u.id=coalesce(l.upload_intent_id,a.upload_id)
     AND u.company_id=s.company_id
WHERE l.id=$1 AND s.company_id=$2
"#;

const DENIED_SQL: &str = "
SELECT event.id,event.reason,to_jsonb(event)::text witness
         FROM attachment_access_events event
         JOIN attachment_links link ON link.id=event.link_id AND link.attachment_id=event.attachment_id
         JOIN attachment_sets native_set ON native_set.id=link.set_id AND native_set.company_id=event.company_id
         WHERE event.company_id=$1 AND event.actor_id=$2 AND event.link_id=$3
           AND event.outcome='denied' AND event.variant IN ('original','preview')
         ORDER BY event.id";

struct InventoryCompositionPorts<'a> {
    current: &'a AuthorizedWorkContext,
    config: &'a InventoryAttachmentContentConfiguration,
    now: TimestampMillis,
}

impl InventoryAttachmentReadPorts for InventoryCompositionPorts<'_> {
    fn lock_package_settlement_sources<'a>(
        &'a self,
        connection: &'a mut PgConnection,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            lock_exec(
                connection,
                "LOCK TABLE company_package_grants IN SHARE ROW EXCLUSIVE MODE",
            )
            .await
            
        })
    }

    fn lock_dependent_read_sources<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        _actor: &'a AttachmentReadActor,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            async fn run(connection: &mut PgConnection) -> Result<(), Error> {
                for kind in [
                    "commerce_lock_inventory_attachment_sources",
                    "commerce_lock_quality_sources",
                ] {
                    let sql =
                        erpx_commerce_server::public::native_commerce_lock_sql::lock_plan(kind)
                            .expect("registered commerce lock kind");
                    lock_exec(connection, sql).await?;
                }
                lock_exec(
                    connection,
                    "LOCK TABLE inventory_quality_holds,inventory_quality_disposition_events,\
                     inventory_counts,inventory_count_lines,inventory_count_lot_lines IN SHARE MODE",
                )
                .await?;
                let finance = erpx_finance_server::public::native_finance_lock_sql::lock_statement(
                    "finance_lock_inventory_attachment_sre",
                )
                .expect("registered finance lock kind");
                lock_exec(connection, finance.sql).await?;
                let files = erpx_files_server::public::native_files_lock_sql::lock_plan(
                    "files_lock_private_read_sources",
                )
                .expect("registered files lock kind");
                lock_exec(connection, files).await?;
                lock_exec(connection, "LOCK TABLE iam_permissions IN SHARE MODE").await
            }
            run(connection).await
        })
    }

    fn lock_queued_command_authority<'a>(
        &'a self,
        connection: &'a mut PgConnection,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move { lock_queued_command_authority(connection).await })
    }

    fn lock_scheduled_feature_sources<'a>(
        &'a self,
        connection: &'a mut PgConnection,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            if !self.config.scheduled_release {
                return Ok(());
            }
            async fn run(connection: &mut PgConnection) -> Result<(), Error> {
                sqlx::query(AssertSqlSafe(
                    "LOCK TABLE company_feature_rollouts IN SHARE MODE NOWAIT",
                ))
                .execute(&mut *connection)
                .await
                .map_err(PersistenceError::pre_snapshot_lock_conflict)?;
                lock_scheduled_release_sources(connection).await?;
                lock_scheduled_engineering_sources(connection).await
            }
            run(connection).await
        })
    }

    fn lock_company_purchase_reads_tail<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            let company = CompanyId::new(company_id)?;
            lock_company_purchase_advisory_sources(connection, &company)
                .await
                
        })
    }

    fn read_source<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        link_id: &'a str,
    ) -> PgWorkFuture<'a, Option<AttachmentReadSource>, BusinessError> {
        Box::pin(async move {
            async fn run(
                connection: &mut PgConnection,
                company_id: &str,
                link_id: &str,
            ) -> Result<Option<AttachmentReadSource>, Error> {
                let row = sqlx::query(AssertSqlSafe(PRIVATE_SOURCE_SQL))
                    .bind(link_id)
                    .bind(company_id)
                    .fetch_optional(&mut *connection)
                    .await?;
                let Some(row) = row else { return Ok(None) };
                let source_id: Option<String> = row.get("source_id");
                let joined_id: Option<String> = row.get("source_row_id");
                if !owned(source_id.as_deref(), joined_id.as_deref()) {
                    return Ok(None);
                }
                Ok(Some(AttachmentReadSource {
                    set_id: row.try_get("set_id")?,
                    target_type: row.try_get("target_type")?,
                    target_id: row.try_get("target_id")?,
                    purpose_key: row.try_get("purpose_key")?,
                    component_kind: row.try_get("component_kind")?,
                    component_ref: row.try_get("component_ref")?,
                    witness: row.try_get("witness")?,
                }))
            }
            run(connection, company_id, link_id).await
        })
    }

    fn denied_read_audits<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a AttachmentReadActor,
        link_id: &'a str,
    ) -> PgWorkFuture<'a, Vec<AttachmentDeniedReadAudit>, BusinessError> {
        Box::pin(async move {
            async fn run(
                connection: &mut PgConnection,
                actor: &AttachmentReadActor,
                link_id: &str,
            ) -> Result<Vec<AttachmentDeniedReadAudit>, Error> {
                let rows = sqlx::query(AssertSqlSafe(DENIED_SQL))
                    .bind(&actor.company_id)
                    .bind(&actor.user_id)
                    .bind(link_id)
                    .fetch_all(&mut *connection)
                    .await?;
                Ok(rows
                    .into_iter()
                    .map(|row| AttachmentDeniedReadAudit {
                        id: row.get("id"),
                        reason: row
                            .get::<Option<String>, _>("reason")
                            .unwrap_or_default(),
                        witness: row.get("witness"),
                    })
                    .collect())
            }
            run(connection, actor, link_id).await
        })
    }

    fn require_reader_current<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        _actor: &'a AttachmentReadActor,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            require_selected_actor_current(connection, self.current, self.now.get())
                .await
                .map_err(|error| match error {
                    PgTransactionError::Business(_) => {
                        Error::Business(attachment_file_read_changed())
                    }
                    error => error,
                })
        })
    }

    fn denial_authority_witness<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a AttachmentReadActor,
    ) -> PgWorkFuture<'a, Option<String>, BusinessError> {
        Box::pin(async move {
            let denial = PrivateFileDenialActor {
                company_id: actor.company_id.clone(),
                user_id: actor.user_id.clone(),
                assignment_id: actor.assignment_id.clone(),
                role: actor.role.clone(),
                session_id: actor.authority.as_ref().map(|a| a.session_id.clone()),
            };
            let image: String =
                sqlx::query_scalar(AssertSqlSafe(SQL_PRIVATE_FILE_DENIAL_IMAGE))
                    .bind(&denial.company_id)
                    .bind(&denial.user_id)
                    .bind(&denial.assignment_id)
                    .bind(&denial.role)
                    .bind(&denial.session_id)
                    .fetch_one(&mut *connection)
                    .await
                    .map_err(|_| Error::Business(witness_image_required()))?;
            if image.is_empty() {
                return Err(Error::Business(witness_image_required()));
            }
            Ok(Some(witness_hash(&denial, &image)))
        })
    }

    fn commerce_source_image<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a AttachmentReadActor,
        warehouse_ids: &'a [String],
        product_ids: &'a [String],
        receipt_id: Option<&'a str>,
    ) -> PgWorkFuture<'a, AttachmentCommerceImage, BusinessError> {
        Box::pin(async move {
            async fn run(
                connection: &mut PgConnection,
                actor: &AttachmentReadActor,
                warehouse_ids: &[String],
                product_ids: &[String],
                receipt_id: Option<&str>,
            ) -> Result<AttachmentCommerceImage, Error> {
                let company = actor.company_id.as_str();
                let warehouses_json = serde_json::to_string(warehouse_ids).unwrap();
                let products_json = serde_json::to_string(product_ids).unwrap();
                let warehouses_sql =
                    erpx_commerce_server::public::native_commerce_read_sql::read_statement(
                        "commerce_rd_inventory_attachment_warehouses",
                    )
                    .expect("registered commerce warehouse image")
                    .sql;
                let warehouses = scalar2(connection, warehouses_sql, company, &warehouses_json).await?;
                let products_sql =
                    erpx_commerce_server::public::native_commerce_read_sql::read_statement(
                        "commerce_rd_inventory_attachment_products",
                    )
                    .expect("registered commerce product image")
                    .sql;
                let products = scalar2(connection, products_sql, company, &products_json).await?;
                let stock_sql =
                    erpx_commerce_server::public::native_commerce_read_sql::read_statement(
                        "commerce_rd_inventory_attachment_stock",
                    )
                    .expect("registered commerce stock image")
                    .sql;
                let stock = sqlx::query_scalar::<_, Option<String>>(AssertSqlSafe(numbered(stock_sql)))
                    .bind(company)
                    .bind(&warehouses_json)
                    .bind(&products_json)
                    .fetch_optional(&mut *connection)
                    .await?
                    .flatten();
                let (receipt_image, journal_id) = match receipt_id {
                    Some(receipt) => {
                        let receipt_sql =
                            erpx_commerce_server::public::native_commerce_read_sql::read_statement(
                                "commerce_rd_inventory_attachment_receipt",
                            )
                            .expect("registered commerce receipt image")
                            .sql;
                        let row = sqlx::query(AssertSqlSafe(numbered(receipt_sql)))
                            .bind(company)
                            .bind(receipt)
                            .fetch_optional(&mut *connection)
                            .await?;
                        match row {
                            Some(row) => (
                                row.get::<Option<String>, _>("image"),
                                row.get::<Option<String>, _>("journal_id"),
                            ),
                            None => (None, None),
                        }
                    }
                    None => (None, None),
                };
                Ok(AttachmentCommerceImage {
                    image: serde_json::json!([warehouses, products, stock, receipt_image])
                        .to_string(),
                    journal_id,
                })
            }
            run(connection, actor, warehouse_ids, product_ids, receipt_id)
                .await
                
        })
    }

    fn finance_source_image<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        journal_ids: &'a [String],
    ) -> PgWorkFuture<'a, Option<String>, BusinessError> {
        Box::pin(async move {
            async fn run(
                connection: &mut PgConnection,
                company_id: &str,
                journal_ids: &[String],
            ) -> Result<Option<String>, Error> {
                let sql = erpx_finance_server::public::native_finance_read::read_statement(
                    "finance_rd_inventory_attachment_image",
                )
                .expect("registered finance inventory image")
                .sql;
                let journals = serde_json::to_string(journal_ids).unwrap();
                scalar2(connection, sql, company_id, &journals).await
            }
            run(connection, company_id, journal_ids).await
        })
    }

    fn flush_finance_deferred_effects<'a>(
        &'a self,
        connection: &'a mut PgConnection,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            erpx_finance_server::public::finance_deferred_effects::flush_finance_deferred_effects(
                connection,
            )
            .await
            
        })
    }
}

fn package_mode(mode: InventoryEnforcementMode) -> PackageEnforcementMode {
    match mode {
        InventoryEnforcementMode::Disabled => PackageEnforcementMode::Disabled,
        InventoryEnforcementMode::Shadow => PackageEnforcementMode::Shadow,
        InventoryEnforcementMode::Enforced => PackageEnforcementMode::Enforced,
    }
}

struct InventoryAttachmentPurchaseFacts {
    holding: HoldingId,
    catalogue: Arc<CommercialCatalogue>,
}

impl InventoryPurchaseAccessPort for InventoryAttachmentPurchaseFacts {
    fn purchased_accesses<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company: &'a str,
        capabilities: &'a [&'a str],
        mode: InventoryEnforcementMode,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, BTreeMap<String, InventoryPurchasedAccess>, BusinessError> {
        Box::pin(async move {
            let company_id = CompanyId::new(company)?;
            let package_mode = package_mode(mode);
            let owned: Vec<String> = capabilities
                .iter()
                .map(|value| (*value).to_owned())
                .collect();
            let mut reader = PgCompanyPurchaseReader::new(
                self.holding.clone(),
                company_id,
                connection,
                &self.catalogue,
            );
            let inspect = |purpose| PurchaseRequest {
                capabilities: owned.clone(),
                purpose,
                mode: package_mode,
            };
            let history = reader
                .inspect(&inspect(CapabilityPurpose::History), now)
                .await
                .map_err(business)?;
            let new_work = reader
                .inspect(&inspect(CapabilityPurpose::NewWork), now)
                .await
                .map_err(business)?;
            let settle_existing = reader
                .inspect(&inspect(CapabilityPurpose::SettleExisting), now)
                .await
                .map_err(business)?;
            let allowed = |inspection: &PurchaseInspection, capability: &str| {
                inspection
                    .access
                    .iter()
                    .find(|access| access.capability == capability)
                    .is_some_and(|access| access.allowed_by_mode)
            };
            Ok(capabilities
                .iter()
                .map(|capability| {
                    (
                        (*capability).to_owned(),
                        InventoryPurchasedAccess {
                            new_work: allowed(&new_work, capability),
                            settle_existing: allowed(&settle_existing, capability),
                            history: allowed(&history, capability),
                        },
                    )
                })
                .collect())
        })
    }
}

struct InventoryAttachmentCodesPort {
    holding: HoldingId,
    catalogue: Arc<CommercialCatalogue>,
}

impl InventoryPurchasedAccessCodesPort for InventoryAttachmentCodesPort {
    fn purchased_access_codes<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company: &'a str,
        capabilities: &'a [&'a str],
        mode: InventoryEnforcementMode,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, BTreeMap<String, InventoryPurchasedAccessCodes>, BusinessError> {
        Box::pin(async move {
            let company_id = CompanyId::new(company)?;
            let package_mode = package_mode(mode);
            let owned: Vec<String> = capabilities
                .iter()
                .map(|value| (*value).to_owned())
                .collect();
            let mut reader = PgCompanyPurchaseReader::new(
                self.holding.clone(),
                company_id,
                connection,
                &self.catalogue,
            );
            let inspect = |purpose| PurchaseRequest {
                capabilities: owned.clone(),
                purpose,
                mode: package_mode,
            };
            let history = reader
                .inspect(&inspect(CapabilityPurpose::History), now)
                .await
                .map_err(business)?;
            let new_work = reader
                .inspect(&inspect(CapabilityPurpose::NewWork), now)
                .await
                .map_err(business)?;
            let settle_existing = reader
                .inspect(&inspect(CapabilityPurpose::SettleExisting), now)
                .await
                .map_err(business)?;
            let code = |inspection: &PurchaseInspection, capability: &str| {
                inspection
                    .access
                    .iter()
                    .find(|access| access.capability == capability)
                    .map(|access| {
                        InventoryPackageDecisionCode::from_wire(access.decision.code.as_code())
                            .unwrap_or(InventoryPackageDecisionCode::PackageRequired)
                    })
                    .unwrap_or(InventoryPackageDecisionCode::PackageRequired)
            };
            Ok(capabilities
                .iter()
                .map(|capability| {
                    (
                        (*capability).to_owned(),
                        InventoryPurchasedAccessCodes {
                            new_work: code(&new_work, capability),
                            settle_existing: code(&settle_existing, capability),
                            history: code(&history, capability),
                        },
                    )
                })
                .collect())
        })
    }
}

#[derive(Clone)]
struct InventoryAuthorizeInputs {
    flow: InventoryFlowActor,
    holding: HoldingId,
    catalogue: Arc<CommercialCatalogue>,
    mode: Result<InventoryEnforcementMode, BusinessError>,
    has_inventory_read: bool,
}

fn inventory_authorize_inputs(
    current: &AuthorizedWorkContext,
    config: &InventoryAttachmentContentConfiguration,
) -> InventoryAuthorizeInputs {
    InventoryAuthorizeInputs {
        flow: inventory_flow_actor(current),
        holding: current.holding_id().clone(),
        catalogue: config.catalogue.clone(),
        mode: config.mode.clone(),
        has_inventory_read: current.has_permission("inventory.read"),
    }
}

async fn authorize_inventory_attachment_read_inner(
    connection: &mut PgConnection,
    inputs: &InventoryAuthorizeInputs,
    now: TimestampMillis,
    target_type: &str,
    target_id: &str,
    purpose_key: &str,
) -> Result<(), Error> {
    if !inputs.has_inventory_read {
        return Err(Error::Business(owner_denied()));
    }
    let flow = &inputs.flow;
    let mode = inputs.mode.clone()?;
    let facts = InventoryAttachmentPurchaseFacts {
        holding: inputs.holding.clone(),
        catalogue: inputs.catalogue.clone(),
    };
    match target_type {
        "stock_count" | "inventory_stock_count" => {
            let authority = PgMarkedCountAuthorityPort::new();
            authorize_count_attachment_purchase_pg(
                connection,
                &flow,
                target_type,
                target_id,
                CountAttachmentOperation::Read,
                CountAttachmentCtx {
                    mode,
                    now,
                    facts: &facts,
                    authority: &authority,
                },
            )
            .await?;
        }
        "stock_transfer" | "inventory_transfer" | "inventory_transit" => {
            authorize_transfer_attachment_purchase_pg(
                connection,
                &flow,
                target_type,
                purpose_key,
                target_id,
                TransferAttachmentOperation::Read,
                TransferAttachmentCtx {
                    mode,
                    now,
                    facts: &facts,
                },
            )
            .await?;
        }
        "landed_cost" => {
            authorize_landed_cost_attachment_purchase_pg(
                connection,
                &flow,
                target_type,
                target_id,
                LandedCostAttachmentOperation::Read,
                LandedCostCtx {
                    mode,
                    now,
                    facts: &facts,
                },
            )
            .await?;
        }
        "inventory_lot" => {
            let codes = InventoryAttachmentCodesPort {
                holding: inputs.holding.clone(),
                catalogue: inputs.catalogue.clone(),
            };
            authorize_inventory_lot_attachment_read_pg(
                connection,
                &flow.company_id,
                target_type,
                LotAttachmentOperation::Read,
                mode,
                now,
                &codes,
            )
            .await?;
        }
        _ => return Err(inventory_file_read_changed().into()),
    }
    Ok(())
}

async fn authorize_inventory_attachment_read_pg(
    connection: &mut PgConnection,
    inputs: &InventoryAuthorizeInputs,
    now: TimestampMillis,
    target_type: &str,
    target_id: &str,
    purpose_key: &str,
) -> Result<(), BusinessError> {
    authorize_inventory_attachment_read_inner(
        connection,
        inputs,
        now,
        target_type,
        target_id,
        purpose_key,
    )
    .await
    .map_err(business)
}

struct InventoryContentAuthority {
    inputs: InventoryAuthorizeInputs,
    now: TimestampMillis,
}

impl AttachmentContentAuthority for InventoryContentAuthority {
    fn authorize<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        facts: &'a ContentFacts,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            authorize_inventory_attachment_read_pg(
                connection,
                &self.inputs,
                self.now,
                &facts.target_type,
                &facts.target_id,
                facts.purpose_key.as_deref().unwrap_or_default(),
            )
            .await
            .map_err(Error::from)
        })
    }
}

pub(crate) struct InventoryLinkRead<'a, C> {
    pub(crate) connection: &'a mut PgConnection,
    pub(crate) current: &'a AuthorizedWorkContext,
    pub(crate) company: &'a CompanyId,
    pub(crate) config: &'a InventoryAttachmentContentConfiguration,
    pub(crate) clock: &'a C,
    pub(crate) link_id: &'a str,
    pub(crate) variant: ContentVariant,
    pub(crate) expected_attachment: Option<&'a RecordId>,
}

pub(crate) async fn read_inventory_link_content<C: Clock + Send + Sync>(
    read: InventoryLinkRead<'_, C>,
) -> Result<Result<Option<AttachmentContentHttpReply>, BusinessError>, Error> {
    let InventoryLinkRead {
        connection,
        current,
        company,
        config,
        clock,
        link_id,
        variant,
        expected_attachment,
    } = read;
    let id = RecordId::new(link_id)?;
    lock_company_purchase_advisory_sources(connection, company).await?;
    let Some(witness) = read_private_attachment_source(connection, company, &id).await? else {
        return Ok(Ok(None));
    };
    if !is_inventory_attachment_read_target(&witness.target_type) {
        return Ok(Ok(None));
    }
    let routing = inspect_withdraw_link_routing(connection, company, link_id).await?;
    if routing.route() == WithdrawLinkRoute::Field {
        return Err(BusinessError::new(
            FailureKind::Unavailable,
            "FIELD_FILES_NATIVE_REQUIRED",
            "The native Field file service is required.",
        )
        .into());
    }
    if routing.route() != WithdrawLinkRoute::Generic {
        return Err(inventory_file_read_changed().into());
    }
    if let Some(expected) = expected_attachment {
        let attachment_id: Option<String> = sqlx::query_scalar::<_, Option<String>>(
            "SELECT l.attachment_id FROM attachment_links l \
             JOIN attachment_sets s ON s.id=l.set_id \
             WHERE l.id=$1 AND s.company_id=$2",
        )
        .bind(link_id)
        .bind(company.as_str())
        .fetch_optional(&mut *connection)
        .await?
        .flatten();
        if attachment_id.as_deref() != Some(expected.as_str()) {
            return Err(inventory_file_read_changed().into());
        }
    }
    let Some(store) = config.store.clone() else {
        return Ok(Err(file_unavailable()));
    };
    let actor = inventory_read_actor(current);
    let selected = AttachmentReadRoute {
        set_id: witness.set_id.clone(),
        target_type: witness.target_type.clone(),
        target_id: witness.target_id.clone(),
        purpose_key: witness.purpose_key.clone(),
        component_kind: witness.component_kind.clone(),
        component_ref: witness.component_ref.clone(),
    };
    let now = clock.now();
    let ports = InventoryCompositionPorts {
        current,
        config,
        now,
    };
    let pg_authority = InventoryContentAuthority {
        inputs: inventory_authorize_inputs(current, config),
        now,
    };
    let pg_ports = PgContentPorts::new(pg_authority);
    let company_id = company.as_str().to_owned();
    let user_id = current.user_id().as_str().to_owned();
    let link_id_arg = link_id.to_owned();
    let link_id = link_id.to_owned();
    let outcome = with_inventory_attachment_content_read(
        connection,
        &ports,
        true,
        &actor,
        &link_id_arg,
        &selected,
        move |c| {
            Box::pin(async move {
                read_attachment_content(
                    c,
                    &pg_ports,
                    store.as_ref(),
                    ReadContent {
                        company_id: &company_id,
                        user_id: &user_id,
                        link_id: &link_id,
                        variant,
                        now: now.get(),
                    },
                )
                .await
            })
        },
        {
            let inputs = inventory_authorize_inputs(current, config);
            move |c, source| {
                Box::pin(async move {
                    authorize_inventory_attachment_read_pg(
                        c,
                        &inputs,
                        now,
                        &source.target_type,
                        &source.target_id,
                        &source.purpose_key,
                    )
                    .await
                    .map_err(Error::from)
                })
            }
        },
    )
    .await?;
    match outcome {
        AttachmentReadOutcome::Read(read) => Ok(Ok(Some(content_http_reply(read)))),
        AttachmentReadOutcome::Denied(error) => Ok(Err(error)),
    }
}
