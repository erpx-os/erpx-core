//! PostgreSQL Branding commands and reads. Every method runs on the caller's
//! serializable Holding transaction and keeps the retained guard, receipt,
//! audit and outbox evidence in that same unit.
use crate::adapters::identity::{authorize, authorize_workspace_brand, read_active_brand_identity};
use crate::adapters::branding_use_cases::{
    BrandRecordKind, BrandingMutation, BrandingMutationAction, BrandingPorts,
    BrandingPresentationPorts, MediaMutation, ProfileMutation, StorefrontMutation,
    resolve_record_branch,
};
use crate::adapters::identity_use_cases::BrandActor;
use crate::domain::branding::{
    BrandProfileEvidence, BrandScopeKind, BrandVariant, BrandingAttachment, BrandingBranch,
    BrandingProfile, BrandingPublication, BrandingStorefront,
};
use crate::domain::identity::ActiveBrandIdentity;
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use erpx_workflow_server::public::commands::{
    CommandEventScope, CommandField, CommandJson, command_fingerprint,
};
use serde_json::Value;
use sqlx::postgres::PgRow;
use sqlx::{AssertSqlSafe, Connection, PgConnection, Row};

pub type BrandingError = PgTransactionError<BusinessError>;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BrandAttachmentTarget {
    Holding,
    Branch,
    CompanyStorefront,
}

impl BrandAttachmentTarget {
    pub fn parse(target_type: &str) -> Option<Self> {
        match target_type {
            "holding_brand" => Some(Self::Holding),
            "branch_brand" => Some(Self::Branch),
            "company_storefront_brand" => Some(Self::CompanyStorefront),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BrandAttachmentAccess {
    /// Fresh read authority also governs replay of an already-retained bind.
    Read,
    Bind,
}

#[derive(Debug, Eq, PartialEq)]
pub struct BrandAttachmentScope {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub version: i64,
}

fn attachment_scope(
    company_id: &str,
    target: BrandAttachmentTarget,
    target_id: &str,
) -> BrandAttachmentScope {
    BrandAttachmentScope {
        company_id: company_id.to_owned(),
        branch_id: (target == BrandAttachmentTarget::Branch).then(|| target_id.to_owned()),
        department_id: None,
        version: 1,
    }
}

/// Active Branch target in the Company, shared by the actor-bound attachment
/// authorization and the facts-only read scope below.
async fn active_branch_target(
    connection: &mut PgConnection,
    company_id: &str,
    branch_id: &str,
) -> Result<bool, BrandingError> {
    Ok(sqlx::query_scalar::<_, bool>(
        "SELECT true FROM organization_nodes
         WHERE id=$1 AND company_id=$2 AND kind='branch' AND status='active'
         FOR SHARE",
    )
    .bind(branch_id)
    .bind(company_id)
    .fetch_optional(connection)
    .await?
    .is_some())
}

/// Active Company node, shared by the actor-bound attachment authorization
/// and the facts-only read scope below.
async fn active_company_target(
    connection: &mut PgConnection,
    company_id: &str,
) -> Result<bool, BrandingError> {
    Ok(sqlx::query_scalar::<_, bool>(
        "SELECT true FROM organization_nodes
         WHERE id=$1 AND kind='company' AND status='active'
         FOR SHARE",
    )
    .bind(company_id)
    .fetch_optional(connection)
    .await?
    .is_some())
}

fn attachment_target_not_found(message: &'static str) -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "ATTACHMENT_TARGET_NOT_FOUND",
        message,
    )
}

fn attachment_management_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "BRAND_MANAGEMENT_FORBIDDEN",
        "A Holding owner or authorized organization administrator is required.",
    )
}

fn profile_row(row: &PgRow) -> BrandingProfile {
    BrandingProfile {
        scope_kind: row.get("scope_kind"),
        scope_id: row.get("scope_id"),
        company_id: row.get("company_id"),
        primary_attachment_id: row.get("primary_attachment_id"),
        inverse_attachment_id: row.get("inverse_attachment_id"),
        primary_publication_id: row.get("primary_publication_id"),
        inverse_publication_id: row.get("inverse_publication_id"),
        document_mode: row.get("document_mode"),
        updated_at: row.get("updated_at"),
    }
}

fn conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "CONFLICT",
        "The record changed, a reference is unavailable, or this value already exists. Refresh and review again.",
    )
}

fn statement_error(error: sqlx::Error) -> BrandingError {
    match error.as_database_error().and_then(|error| error.code()).as_deref() {
        Some("23502" | "23503" | "23505" | "23514") => conflict().into(),
        _ => PgTransactionError::Persistence(PersistenceError::from(error)),
    }
}

pub struct PgBranding<'c> {
    connection: &'c mut PgConnection,
    actor: &'c BrandActor,
    now: i64,
}

impl<'c> PgBranding<'c> {
    pub fn new(connection: &'c mut PgConnection, actor: &'c BrandActor, now: i64) -> Self {
        Self {
            connection,
            actor,
            now,
        }
    }

    async fn require_transaction(connection: &mut PgConnection) -> Result<(), BrandingError> {
        if !connection.is_in_transaction() {
            return Err(PersistenceError::new("BRANDING_COMMAND_TRANSACTION_REQUIRED").into());
        }
        Ok(())
    }

    async fn authorize_inner(&mut self, write: bool, owner: bool) -> Result<(), BrandingError> {
        authorize(self.connection, self.actor, self.now, write, owner).await
    }

    /// Brand publication-source authority on the caller's Holding unit. The
    /// caller supplies the current selected workspace actor. This repeats the
    /// Company-scoped grant and Brand target checks without requiring access
    /// to the Brand administration UI. A source bind does not bump a version.
    pub async fn authorize_attachment_target(
        &mut self,
        target: BrandAttachmentTarget,
        target_id: &str,
        access: BrandAttachmentAccess,
    ) -> Result<BrandAttachmentScope, BrandingError> {
        Self::require_transaction(self.connection).await?;
        let permission = match (access, target) {
            (BrandAttachmentAccess::Read, _) => None,
            (BrandAttachmentAccess::Bind, BrandAttachmentTarget::Holding) => Some("company.owner"),
            (BrandAttachmentAccess::Bind, _) => Some("organization.manage"),
        };
        let branch = match &self.actor.command.branch_id {
            CommandField::Value(id) => Some(id.as_str()),
            _ => None,
        };
        let department = match &self.actor.command.department_id {
            CommandField::Value(id) => Some(id.as_str()),
            _ => None,
        };
        let management: bool = sqlx::query_scalar(
            "SELECT CASE WHEN $8::text IS NULL THEN false
                         ELSE a.scope_kind='holding' AND iam_role_allows(a.role,a.company_id,$8)
                    END
             FROM assignments a
             WHERE a.id=$1 AND a.company_id=$2 AND a.user_id=$3 AND a.role=$4
               AND iam_assignment_active(a.id,$5) AND iam_principal_active(a.user_id,a.company_id,$5)
               AND (a.scope_kind='holding' OR a.scope_kind='branch' AND a.scope_node_id=$6
                    OR a.scope_kind='department' AND a.scope_node_id=$7)
             FOR SHARE OF a",
        )
        .bind(self.actor.assignment_id())
        .bind(self.actor.company_id())
        .bind(self.actor.user_id())
        .bind(self.actor.role())
        .bind(self.now)
        .bind(branch)
        .bind(department)
        .bind(permission)
        .fetch_optional(&mut *self.connection)
        .await?
        .ok_or_else(|| {
            attachment_target_not_found("The file owner is unavailable in your current work role.")
        })?;
        if permission.is_some() && !management {
            return Err(attachment_management_forbidden().into());
        }

        let (exists, message) = match target {
            BrandAttachmentTarget::Holding => (
                target_id == self.actor.holding_id,
                "Workspace brand not found.",
            ),
            BrandAttachmentTarget::Branch => (
                active_branch_target(
                    &mut *self.connection,
                    self.actor.company_id(),
                    target_id,
                )
                .await?,
                "Branch brand not found.",
            ),
            BrandAttachmentTarget::CompanyStorefront => {
                let exists = target_id == self.actor.company_id();
                let exists = if exists && access == BrandAttachmentAccess::Bind {
                    active_company_target(&mut *self.connection, target_id).await?
                } else {
                    exists
                };
                (exists, "Storefront brand not found.")
            }
        };
        if !exists {
            return Err(if access == BrandAttachmentAccess::Bind {
                attachment_management_forbidden()
            } else {
                attachment_target_not_found(message)
            }
            .into());
        }
        Ok(attachment_scope(
            self.actor.company_id(),
            target,
            target_id,
        ))
    }

    /// Native record-Branch resolution over the caller's Holding transaction.
    /// Exposed on the re-exported adapter so composition can bind the native
    /// presentation read without importing an owner-internal use case.
    pub async fn record_branch(
        &mut self,
        kind: &str,
        id: &str,
    ) -> Result<Option<String>, BrandingError> {
        resolve_record_branch(self, kind, id).await
    }

    async fn replay_inner(
        &mut self,
        key: &str,
        operation: &str,
        record_id: &str,
        input: &CommandJson,
    ) -> Result<Option<Value>, BrandingError> {
        let row = sqlx::query(
            "SELECT operation,request_hash,result_json FROM command_receipts WHERE command_id=$1",
        )
        .bind(key)
        .fetch_optional(&mut *self.connection)
        .await?;
        let Some(row) = row else {
            return Ok(None);
        };
        let saved_operation: String = row.try_get("operation")?;
        let saved_hash: String = row.try_get("request_hash")?;
        let digest = command_fingerprint(&self.actor.command, operation, record_id, input)?;
        if saved_operation != operation || saved_hash != digest {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "IDEMPOTENCY_CONFLICT",
                "This command key belongs to a different request.",
            )
            .into());
        }
        let result: Option<String> = row.try_get("result_json")?;
        let Some(result) = result else {
            return Ok(None);
        };
        let value = serde_json::from_str::<Value>(&result).map_err(|_| {
            BusinessError::new(
                FailureKind::Unavailable,
                "BRANDING_COMMAND_RESULT_UNAVAILABLE",
                "The retained Branding command result is unavailable.",
            )
        })?;
        Ok(Some(value))
    }

    async fn profile_inner(
        &mut self,
        scope_kind: BrandScopeKind,
        scope_id: &str,
    ) -> Result<Option<BrandingProfile>, BrandingError> {
        let row = sqlx::query(
            "SELECT scope_kind,scope_id,company_id,primary_attachment_id,inverse_attachment_id,\
             primary_publication_id,inverse_publication_id,document_mode,updated_at \
             FROM organization_brand_profiles WHERE scope_kind=$1 AND scope_id=$2 \
             AND (scope_kind='holding' OR company_id=$3)",
        )
        .bind(scope_kind.as_str())
        .bind(scope_id)
        .bind(self.actor.company_id())
        .fetch_optional(&mut *self.connection)
        .await?;
        Ok(row.map(|row| profile_row(&row)))
    }

    async fn branch_inner(&mut self, id: &str) -> Result<Option<BrandingBranch>, BrandingError> {
        let row = sqlx::query(
            "SELECT id,display_name FROM organization_nodes WHERE id=$1 AND company_id=$2 \
             AND kind='branch' AND status='active'",
        )
        .bind(id)
        .bind(self.actor.company_id())
        .fetch_optional(&mut *self.connection)
        .await?;
        Ok(row.map(|row| BrandingBranch {
            id: row.get("id"),
            display_name: row.get("display_name"),
        }))
    }

    async fn branches_inner(&mut self) -> Result<Vec<BrandingBranch>, BrandingError> {
        let rows = sqlx::query(
            "SELECT id,display_name FROM organization_nodes WHERE company_id=$1 AND kind='branch' \
             AND status='active' ORDER BY display_name,id",
        )
        .bind(self.actor.company_id())
        .fetch_all(&mut *self.connection)
        .await?;
        Ok(rows
            .into_iter()
            .map(|row| BrandingBranch {
                id: row.get("id"),
                display_name: row.get("display_name"),
            })
            .collect())
    }

    async fn storefront_inner(&mut self) -> Result<Option<BrandingStorefront>, BrandingError> {
        let row = sqlx::query(
            "SELECT c.id company_id,c.slug company_slug,c.display_name company_name,\
             b.short_name,b.accent_color,b.logo_attachment_id,b.logo_publication_id,\
             COALESCE(b.updated_at,0) updated_at FROM organization_nodes c \
             LEFT JOIN storefront_app_brands b ON b.company_id=c.id \
             WHERE c.id=$1 AND c.kind='company' AND c.status='active'",
        )
        .bind(self.actor.company_id())
        .fetch_optional(&mut *self.connection)
        .await?;
        Ok(row.map(|row| BrandingStorefront {
            company_id: row.get("company_id"),
            company_slug: row.get("company_slug"),
            company_name: row.get("company_name"),
            short_name: row.get("short_name"),
            accent_color: row.get("accent_color"),
            logo_attachment_id: row.get("logo_attachment_id"),
            logo_publication_id: row.get("logo_publication_id"),
            updated_at: row.get("updated_at"),
        }))
    }

    async fn holding_name_inner(&mut self) -> Result<Option<String>, BrandingError> {
        let row = sqlx::query(
            "SELECT display_name FROM organization_nodes WHERE id=$1 AND kind='holding' \
             AND status='active'",
        )
        .bind(&self.actor.holding_id)
        .fetch_optional(&mut *self.connection)
        .await?;
        Ok(row.map(|row| row.get("display_name")))
    }

    async fn published_inner(&mut self) -> Result<Option<Value>, BrandingError> {
        let active = read_active_brand_identity(&mut *self.connection, self.actor.company_id()).await?;
        match active {
            Some(active) => Ok(Some(serde_json::to_value(active).map_err(|_| {
                BusinessError::new(
                    FailureKind::Unavailable,
                    "BRAND_IDENTITY_UNAVAILABLE",
                    "The published Brand identity is unavailable.",
                )
            })?)),
            None => Ok(None),
        }
    }

    /// Both profile scopes are resolved in one Company-scoped read: the Holding
    /// profile by its exact Holding id and Branch profiles by Company.
    async fn profiles_inner(&mut self) -> Result<Vec<BrandingProfile>, BrandingError> {
        let rows = sqlx::query(
            "SELECT scope_kind,scope_id,company_id,primary_attachment_id,inverse_attachment_id,\
             primary_publication_id,inverse_publication_id,document_mode,updated_at \
             FROM organization_brand_profiles \
             WHERE (scope_kind='holding' AND scope_id=$1) \
             OR (scope_kind='branch' AND company_id=$2) ORDER BY scope_kind,scope_id",
        )
        .bind(&self.actor.holding_id)
        .bind(self.actor.company_id())
        .fetch_all(&mut *self.connection)
        .await?;
        Ok(rows.iter().map(profile_row).collect())
    }

    async fn active_identity_inner(
        &mut self,
    ) -> Result<Option<ActiveBrandIdentity>, BrandingError> {
        read_active_brand_identity(&mut *self.connection, self.actor.company_id()).await
    }

    async fn evidence_inner(
        &mut self,
        branch_id: &str,
    ) -> Result<Option<BrandProfileEvidence>, BrandingError> {
        let row = sqlx::query(
            "SELECT p.scope_id id,b.display_name branch_name,p.document_mode,p.updated_at,\
             p.primary_attachment_id,p.inverse_attachment_id \
             FROM organization_brand_profiles p \
             JOIN organization_nodes b ON b.id=p.scope_id AND b.company_id=p.company_id \
             AND b.kind='branch' AND b.status='active' \
             WHERE p.scope_kind='branch' AND p.company_id=$1 AND p.scope_id=$2 LIMIT 1",
        )
        .bind(self.actor.company_id())
        .bind(branch_id)
        .fetch_optional(&mut *self.connection)
        .await?;
        Ok(row.map(|row| BrandProfileEvidence {
            id: row.get("id"),
            branch_name: row.get("branch_name"),
            document_mode: row.get("document_mode"),
            updated_at: row.get("updated_at"),
            primary_attachment_id: row.get("primary_attachment_id"),
            inverse_attachment_id: row.get("inverse_attachment_id"),
        }))
    }

    /// Resolve the authoritative Branch of a business document on the caller's
    /// Holding transaction. Every statement is Company-scoped, including the
    /// cross-owner source joins, and every CASE returns NULL when its source
    /// Branch is absent — exactly the retained reader's contract.
    async fn record_branch_inner(
        &mut self,
        kind: BrandRecordKind,
        id: &str,
    ) -> Result<Option<String>, BrandingError> {
        let sql = match kind {
            BrandRecordKind::Order =>
                "SELECT branch_id FROM commerce_orders WHERE id=$1 AND company_id=$2",
            BrandRecordKind::Expense =>
                "SELECT branch_id FROM finance_expenses WHERE id=$1 AND company_id=$2",
            BrandRecordKind::Invoice =>
                "SELECT CASE \
                   WHEN i.source_type='commerce_fulfillment' THEN (SELECT o.branch_id \
                     FROM commerce_fulfillments f JOIN commerce_orders o ON o.id=f.order_id \
                     WHERE f.id=i.source_id AND o.company_id=i.company_id) \
                   WHEN i.source_type='expense_claim' THEN (SELECT e.branch_id \
                     FROM finance_expenses e WHERE e.id=i.source_id AND e.company_id=i.company_id) \
                   ELSE NULL END branch_id \
                 FROM finance_invoices i WHERE i.id=$1 AND i.company_id=$2",
            BrandRecordKind::Payment =>
                "SELECT CASE WHEN COUNT(DISTINCT branch_id)=1 THEN MIN(branch_id) \
                   ELSE NULL END branch_id FROM ( \
                   SELECT CASE \
                     WHEN i.source_type='commerce_fulfillment' THEN (SELECT o.branch_id \
                       FROM commerce_fulfillments f JOIN commerce_orders o ON o.id=f.order_id \
                       WHERE f.id=i.source_id AND o.company_id=i.company_id) \
                     WHEN i.source_type='expense_claim' THEN (SELECT e.branch_id \
                       FROM finance_expenses e WHERE e.id=i.source_id AND e.company_id=i.company_id) \
                     ELSE NULL END branch_id \
                   FROM finance_allocations a JOIN finance_invoices i ON i.id=a.invoice_id \
                   WHERE a.payment_id=$1 AND a.company_id=$2 \
                 ) branded WHERE branch_id IS NOT NULL",
            BrandRecordKind::Journal =>
                "SELECT CASE \
                   WHEN j.source_type='expense_claim' THEN (SELECT e.branch_id \
                     FROM finance_expenses e WHERE e.id=j.source_id AND e.company_id=j.company_id) \
                   WHEN j.source_type='stock_count' THEN (SELECT c.branch_id \
                     FROM inventory_counts c WHERE c.id=j.source_id AND c.company_id=j.company_id) \
                   ELSE NULL END branch_id \
                 FROM finance_journals j WHERE j.id=$1 AND j.company_id=$2",
        };
        let row = sqlx::query(sql)
            .bind(id)
            .bind(self.actor.company_id())
            .fetch_optional(&mut *self.connection)
            .await?;
        Ok(row.and_then(|row| row.get::<Option<String>, _>("branch_id")))
    }

    async fn attachment_inner(
        &mut self,
        id: &str,
    ) -> Result<Option<BrandingAttachment>, BrandingError> {
        let row = sqlx::query(
            "SELECT id,company_id,owner_type,owner_id,purpose,revoked_at,object_key \
             FROM attachments WHERE id=$1",
        )
        .bind(id)
        .fetch_optional(&mut *self.connection)
        .await?;
        Ok(row.map(|row| BrandingAttachment {
            id: row.get("id"),
            company_id: row.get("company_id"),
            owner_type: row.get("owner_type"),
            owner_id: row.get("owner_id"),
            purpose: row.get("purpose"),
            revoked_at: row.get("revoked_at"),
            object_key: row.get("object_key"),
        }))
    }

    async fn publication_inner(
        &mut self,
        id: &str,
    ) -> Result<Option<BrandingPublication>, BrandingError> {
        let row = sqlx::query(
            "SELECT p.id,p.company_id,p.target_type,p.target_id,p.state,l.attachment_id source_attachment_id \
             FROM attachment_publications p LEFT JOIN attachment_links l ON l.id=p.source_link_id \
             WHERE p.id=$1",
        )
        .bind(id)
        .fetch_optional(&mut *self.connection)
        .await?;
        Ok(row.map(|row| BrandingPublication {
            id: row.get("id"),
            company_id: row.get("company_id"),
            target_type: row.get("target_type"),
            target_id: row.get("target_id"),
            state: row.get("state"),
            source_attachment_id: row.get("source_attachment_id"),
        }))
    }

    async fn guard_expected(
        &mut self,
        table: &'static str,
        scope_kind: Option<&str>,
        scope_id: Option<&str>,
        expected: Option<i64>,
    ) -> Result<(), BrandingError> {
        let Some(expected) = expected else {
            return Ok(());
        };
        let actual: i64 = match (scope_kind, scope_id) {
            (Some(kind), Some(id)) => sqlx::query_scalar(
                "SELECT COALESCE((SELECT updated_at FROM organization_brand_profiles WHERE scope_kind=$1 AND scope_id=$2 AND (scope_kind='holding' OR company_id=$3)),0)",
            )
            .bind(kind)
            .bind(id)
            .bind(self.actor.company_id())
            .fetch_one(&mut *self.connection)
            .await?,
            _ => sqlx::query_scalar(
                "SELECT COALESCE((SELECT updated_at FROM storefront_app_brands WHERE company_id=$1),0)",
            )
            .bind(self.actor.company_id())
            .fetch_one(&mut *self.connection)
            .await?,
        };
        if actual != expected {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                if table == "storefront" {
                    "STOREFRONT_CHANGED"
                } else {
                    "BRAND_PROFILE_CHANGED"
                },
                "The Branding record changed. Refresh and review again.",
            )
            .into());
        }
        Ok(())
    }

    async fn commit_inner(
        &mut self,
        mutation: &BrandingMutation,
        result: &Value,
    ) -> Result<(), BrandingError> {
        let actor = self.actor.clone();
        let company = actor.company_id().to_owned();
        let now = mutation.common.now;
        let key = mutation.common.key.as_str();
        let record_id = mutation.common.record_id.as_str();
        Self::require_transaction(&mut *self.connection).await?;
        let owner = match &mutation.action {
            BrandingMutationAction::Profile(p) => p.input.scope_kind == BrandScopeKind::Holding,
            BrandingMutationAction::Media(m) => m.input.scope_kind == BrandScopeKind::Holding,
            BrandingMutationAction::Storefront(_) => false,
        };
        authorize(&mut *self.connection, &actor, now, true, owner).await?;
        sqlx::query(
            "SELECT id FROM organization_nodes WHERE id=$1 AND kind='company' AND status='active' FOR UPDATE",
        )
        .bind(&company)
        .execute(&mut *self.connection)
        .await?;
        let digest = command_fingerprint(
            &actor.command,
            mutation.common.operation,
            record_id,
            &mutation.common.input,
        )?;
        sqlx::query(
            "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) \
             VALUES($1,$2,$3,$4,$5,$6,$7,$8)",
        )
        .bind(key)
        .bind(mutation.common.operation)
        .bind(actor.user_id())
        .bind(digest)
        .bind(record_id)
        .bind(result.to_string())
        .bind(now)
        .bind(actor.command.receipt_authority()?.as_str())
        .execute(&mut *self.connection)
        .await
        .map_err(statement_error)?;
        match &mutation.action {
            BrandingMutationAction::Profile(p) => {
                let ProfileMutation {
                    input,
                    current,
                    previous_attachment_id,
                    previous_publication_id,
                    ..
                } = &**p;
                self.guard_expected(
                    "profile",
                    Some(input.scope_kind.as_str()),
                    Some(&input.scope_id),
                    input.expected_updated_at,
                )
                .await?;
                let document_mode = if input.scope_kind == BrandScopeKind::Holding {
                    "holding"
                } else {
                    input
                        .document_mode
                        .map(|mode| mode.as_str())
                        .or_else(|| current.as_ref().map(|row| row.document_mode.as_str()))
                        .unwrap_or("branch")
                };
                let remove_column = match input.remove {
                    Some(BrandVariant::Primary) => Some("primary_attachment_id"),
                    Some(BrandVariant::Inverse) => Some("inverse_attachment_id"),
                    None => None,
                };
                let remove_publication_column = match input.remove {
                    Some(BrandVariant::Primary) => Some("primary_publication_id"),
                    Some(BrandVariant::Inverse) => Some("inverse_publication_id"),
                    None => None,
                };
                let mut columns = String::from(
                    "scope_kind,scope_id,company_id,document_mode,updated_by,updated_at",
                );
                let mut values = String::from("$1,$2,$3,$4,$5,$6");
                let mut updates = String::from(
                    "document_mode=excluded.document_mode,updated_by=excluded.updated_by,updated_at=excluded.updated_at",
                );
                if let Some(column) = remove_column {
                    columns.push(',');
                    columns.push_str(column);
                    values.push_str(",NULL");
                    updates.push(',');
                    updates.push_str(column);
                    updates.push_str("=NULL");
                }
                if let Some(column) = remove_publication_column {
                    columns.push(',');
                    columns.push_str(column);
                    values.push_str(",NULL");
                    updates.push(',');
                    updates.push_str(column);
                    updates.push_str("=NULL");
                }
                let sql = format!(
                    "INSERT INTO organization_brand_profiles({columns}) VALUES({values}) \
                     ON CONFLICT(scope_kind,scope_id) DO UPDATE SET {updates}"
                );
                sqlx::query(AssertSqlSafe(sql))
                    .bind(input.scope_kind.as_str())
                    .bind(&input.scope_id)
                    .bind(if input.scope_kind == BrandScopeKind::Branch { Some(company.as_str()) } else { None })
                    .bind(document_mode)
                    .bind(actor.user_id())
                    .bind(now)
                    .execute(&mut *self.connection)
                    .await
                    .map_err(statement_error)?;
                revoke_media(
                    &mut *self.connection,
                    actor.user_id(),
                    now,
                    previous_attachment_id.as_deref(),
                    previous_publication_id.as_deref(),
                    "Removed from the active workspace brand",
                )
                .await?;
            }
            BrandingMutationAction::Storefront(s) => {
                let StorefrontMutation {
                    input,
                    current,
                    previous_attachment_id,
                    previous_publication_id,
                    ..
                } = &**s;
                if read_active_brand_identity(&mut *self.connection, &company).await?.is_some() {
                    return Err(BusinessError::new(
                        FailureKind::Conflict,
                        "BRAND_PUBLISHED_IDENTITY_CONTROLLED",
                        "Save and independently publish a Brand identity draft to change the current storefront identity.",
                    )
                    .into());
                }
                self.guard_expected("storefront", None, None, input.expected_updated_at)
                    .await?;
                let short_name = input
                    .short_name
                    .clone()
                    .or_else(|| current.short_name.clone())
                    .unwrap_or_else(|| current.company_name.chars().take(40).collect());
                let accent = input
                    .accent_color
                    .clone()
                    .or_else(|| current.accent_color.clone())
                    .unwrap_or_else(|| "#3659c9".into());
                sqlx::query(
                    "INSERT INTO storefront_app_brands(company_id,short_name,accent_color,logo_attachment_id,logo_publication_id,updated_by,updated_at) \
                     VALUES($1,$2,$3,$4,$5,$6,$7) ON CONFLICT(company_id) DO UPDATE SET \
                     short_name=excluded.short_name,accent_color=excluded.accent_color,\
                     logo_attachment_id=CASE WHEN $8::boolean THEN NULL ELSE COALESCE(storefront_app_brands.logo_attachment_id,excluded.logo_attachment_id) END,\
                     logo_publication_id=CASE WHEN $8::boolean THEN NULL ELSE COALESCE(storefront_app_brands.logo_publication_id,excluded.logo_publication_id) END,\
                     updated_by=excluded.updated_by,updated_at=excluded.updated_at",
                )
                .bind(&company)
                .bind(short_name)
                .bind(accent)
                .bind(current.logo_attachment_id.as_deref())
                .bind(current.logo_publication_id.as_deref())
                .bind(actor.user_id())
                .bind(now)
                .bind(input.remove_logo.unwrap_or(false))
                .execute(&mut *self.connection)
                .await
                .map_err(statement_error)?;
                if input.remove_logo.unwrap_or(false) {
                    revoke_media(
                        &mut *self.connection,
                        actor.user_id(),
                        now,
                        previous_attachment_id.as_deref(),
                        previous_publication_id.as_deref(),
                        "Removed from the active storefront brand",
                    )
                    .await?;
                }
            }
            BrandingMutationAction::Media(m) => {
                let MediaMutation {
                    input,
                    current_profile,
                    current_storefront,
                    previous_attachment_id,
                    previous_publication_id,
                    ..
                } = &**m;
                let publication_attachment = match input.publication_id.as_deref() {
                    Some(id) => self
                        .publication_inner(id)
                        .await?
                        .and_then(|row| row.source_attachment_id),
                    None => None,
                };
                let attachment_id = input.attachment_id.clone().or(publication_attachment);
                if input.variant.is_some() {
                    self.guard_expected(
                        "profile",
                        Some(input.scope_kind.as_str()),
                        Some(&input.scope_id),
                        input.expected_updated_at,
                    )
                    .await?;
                } else {
                    self.guard_expected("storefront", None, None, input.expected_updated_at)
                        .await?;
                }
                match input.variant {
                    Some(BrandVariant::Primary) | Some(BrandVariant::Inverse) => {
                        let column = if input.variant == Some(BrandVariant::Primary) {
                            "primary_attachment_id"
                        } else {
                            "inverse_attachment_id"
                        };
                        let publication_column = if input.variant == Some(BrandVariant::Primary) {
                            "primary_publication_id"
                        } else {
                            "inverse_publication_id"
                        };
                        let document_mode = if input.scope_kind == BrandScopeKind::Holding {
                            "holding"
                        } else {
                            current_profile
                                .as_ref()
                                .map(|row| row.document_mode.as_str())
                                .unwrap_or("branch")
                        };
                        let sql = format!(
                            "INSERT INTO organization_brand_profiles(scope_kind,scope_id,company_id,document_mode,{column},{publication_column},updated_by,updated_at) \
                             VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(scope_kind,scope_id) DO UPDATE SET \
                             {column}=excluded.{column},{publication_column}=excluded.{publication_column},\
                             updated_by=excluded.updated_by,updated_at=excluded.updated_at"
                        );
                        sqlx::query(AssertSqlSafe(sql))
                            .bind(input.scope_kind.as_str())
                            .bind(&input.scope_id)
                            .bind(if input.scope_kind == BrandScopeKind::Branch { Some(company.as_str()) } else { None })
                            .bind(document_mode)
                            .bind(attachment_id.as_deref())
                            .bind(input.publication_id.as_deref())
                            .bind(actor.user_id())
                            .bind(now)
                            .execute(&mut *self.connection)
                            .await
                            .map_err(statement_error)?;
                    }
                    None => {
                        sqlx::query(
                            "INSERT INTO storefront_app_brands(company_id,short_name,accent_color,logo_attachment_id,logo_publication_id,updated_by,updated_at) \
                             SELECT $1,left(display_name,40),'#3659c9',$2,$3,$4,$5 FROM organization_nodes \
                             WHERE id=$1 AND kind='company' AND status='active' \
                             ON CONFLICT(company_id) DO UPDATE SET logo_attachment_id=excluded.logo_attachment_id,\
                             logo_publication_id=excluded.logo_publication_id,updated_by=excluded.updated_by,updated_at=excluded.updated_at",
                        )
                        .bind(&company)
                        .bind(attachment_id.as_deref())
                        .bind(input.publication_id.as_deref())
                        .bind(actor.user_id())
                        .bind(now)
                        .execute(&mut *self.connection)
                        .await
                        .map_err(statement_error)?;
                    }
                }
                revoke_media(
                    &mut *self.connection,
                    actor.user_id(),
                    now,
                    previous_attachment_id.as_deref(),
                    previous_publication_id.as_deref(),
                    if input.variant.is_some() {
                        "Removed from the active workspace brand"
                    } else {
                        "Removed from the active storefront brand"
                    },
                )
                .await?;
                let _ = (current_profile, current_storefront);
            }
        }
        insert_audit_and_outbox(&mut *self.connection, &actor.command, mutation, result, now).await?;
        sqlx::query("DELETE FROM command_assertions WHERE command_id=$1")
            .bind(key)
            .execute(&mut *self.connection)
            .await?;
        Ok(())
    }
}

/// Facts-only Brand attachment-read scope for a composition content
/// authority that carries only the Files facts (`company_id`, target type and
/// id) and the caller-verified current Holding id, on its already-open
/// `PgConnection`. This is the read counterpart of
/// `PgBranding::authorize_attachment_target(.., BrandAttachmentAccess::Read)`:
/// it applies no `BrandActor`, assignment, module or management permission —
/// `requireBrandManagement` governs writes (`Bind`) only.
///
/// Visibility mirrors the retained TypeScript oracle
/// (`authorizeAttachmentTarget` brand branch): a `holding_brand` target must
/// be the current Holding, a `company_storefront_brand` target must be the
/// Company itself (equality only — an inactive Company node still reads,
/// exactly as the oracle), and a `branch_brand` target must be an active
/// Branch of the Company. The Branch check reuses the exact `FOR SHARE`
/// target query of the actor-bound authorization, so the caller connection
/// must be in a transaction.
///
/// On success the scope is the Company with `branch_id` set only for
/// `branch_brand` (to the target id), `department_id: None` and `version: 1`
/// for every target. An absent or foreign target — or an inactive Branch —
/// fails with Business `ATTACHMENT_TARGET_NOT_FOUND` (NotFound, 404).
pub async fn read_brand_attachment_scope(
    connection: &mut PgConnection,
    company_id: &str,
    holding_id: &str,
    target: BrandAttachmentTarget,
    target_id: &str,
) -> Result<BrandAttachmentScope, BrandingError> {
    PgBranding::require_transaction(connection).await?;
    let (exists, message) = match target {
        BrandAttachmentTarget::Holding => {
            (target_id == holding_id, "Workspace brand not found.")
        }
        BrandAttachmentTarget::Branch => (
            active_branch_target(connection, company_id, target_id).await?,
            "Branch brand not found.",
        ),
        BrandAttachmentTarget::CompanyStorefront => (
            target_id == company_id,
            "Storefront brand not found.",
        ),
    };
    if !exists {
        return Err(attachment_target_not_found(message).into());
    }
    Ok(attachment_scope(company_id, target, target_id))
}

async fn revoke_media(
    connection: &mut PgConnection,
    actor: &str,
    now: i64,
    attachment_id: Option<&str>,
    publication_id: Option<&str>,
    reason: &str,
) -> Result<(), BrandingError> {
    if let Some(publication_id) = publication_id {
        sqlx::query(
            "UPDATE attachment_publications SET state='revoked',revoked_by=$1,revoked_at=$2,revocation_reason=$3 \
             WHERE id=$4 AND state='approved'",
        )
        .bind(actor)
        .bind(now)
        .bind(reason)
        .bind(publication_id)
        .execute(&mut *connection)
        .await
        .map_err(statement_error)?;
        sqlx::query(
            "INSERT INTO attachment_events(id,company_id,link_id,actor_id,action,details_json,created_at) \
             SELECT gen_random_uuid()::text,company_id,source_link_id,$1,'publication.revoked',$2,$3 \
             FROM attachment_publications WHERE id=$4 AND state='revoked'",
        )
        .bind(actor)
        .bind(serde_json::json!({"publicationId":publication_id,"reason":reason}).to_string())
        .bind(now)
        .bind(publication_id)
        .execute(&mut *connection)
        .await
        .map_err(statement_error)?;
    }
    if let Some(attachment_id) = attachment_id {
        sqlx::query("UPDATE attachments SET revoked_at=$1 WHERE id=$2 AND revoked_at IS NULL")
            .bind(now)
            .bind(attachment_id)
            .execute(&mut *connection)
            .await
            .map_err(statement_error)?;
    }
    Ok(())
}

async fn insert_audit_and_outbox(
    connection: &mut PgConnection,
    actor: &erpx_workflow_server::public::commands::CommandActor,
    mutation: &BrandingMutation,
    result: &Value,
    now: i64,
) -> Result<(), BrandingError> {
    let operation = mutation.common.operation;
    let record_type = operation.split('.').take(2).collect::<Vec<_>>().join("_");
    sqlx::query(
        "INSERT INTO audit_events(id,command_id,actor_id,assignment_id,action,record_type,record_id,record_version,purpose,created_at,authority_json) \
         VALUES(gen_random_uuid()::text,$1,$2,$3,$4,$5,$6,$7,$4,$8,(SELECT authority_json FROM command_receipts WHERE command_id=$1))",
    )
    .bind(&mutation.common.key)
    .bind(actor.user_id.as_str())
    .bind(actor.assignment_id.as_str())
    .bind(operation)
    .bind(&record_type)
    .bind(&mutation.common.record_id)
    .bind(mutation.common.version)
    .bind(now)
    .execute(&mut *connection)
    .await
    .map_err(statement_error)?;
    let state = result
        .get("state")
        .and_then(Value::as_str)
        .or_else(|| result.get("status").and_then(Value::as_str));
    let scope = CommandEventScope::from(actor);
    let payload = actor.outbox_payload(
        &mutation.common.record_id,
        mutation.common.version,
        state,
        &scope,
    )?;
    sqlx::query(
        "INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,payload_json,created_at) \
         VALUES(gen_random_uuid()::text,$1,$2,$3,$4,$5,$6,$7)",
    )
    .bind(&mutation.common.key)
    .bind(operation)
    .bind(&record_type)
    .bind(&mutation.common.record_id)
    .bind(mutation.common.version)
    .bind(payload.as_str())
    .bind(now)
    .execute(&mut *connection)
    .await
    .map_err(statement_error)?;
    Ok(())
}

impl BrandingPorts for PgBranding<'_> {
    type Error = BrandingError;

    fn actor(&self) -> &BrandActor {
        self.actor
    }

    fn now(&self) -> i64 {
        self.now
    }

    fn assert_media_writable(&self) -> Result<(), BusinessError> {
        if std::env::var("ERPX_ATTACHMENTS_V2").ok().as_deref() != Some("true")
            && std::env::var("ERPX_ATTACHMENTS_READ_ONLY").ok().as_deref() == Some("true")
        {
            return Err(BusinessError::new(
                FailureKind::Unavailable,
                "ATTACHMENTS_READ_ONLY",
                "Brand media changes are disabled during attachment rollback. Existing approved media remains readable.",
            ));
        }
        Ok(())
    }

    fn authorize(
        &mut self,
        write: bool,
        owner: bool,
    ) -> impl std::future::Future<Output = Result<(), Self::Error>> + Send {
        self.authorize_inner(write, owner)
    }

    fn replay(
        &mut self,
        key: &str,
        operation: &str,
        record_id: &str,
        input: &CommandJson,
    ) -> impl std::future::Future<Output = Result<Option<Value>, Self::Error>> + Send {
        self.replay_inner(key, operation, record_id, input)
    }

    fn profile(
        &mut self,
        scope_kind: BrandScopeKind,
        scope_id: &str,
    ) -> impl std::future::Future<Output = Result<Option<BrandingProfile>, Self::Error>> + Send {
        self.profile_inner(scope_kind, scope_id)
    }

    fn branch(
        &mut self,
        id: &str,
    ) -> impl std::future::Future<Output = Result<Option<BrandingBranch>, Self::Error>> + Send {
        self.branch_inner(id)
    }

    fn branches(
        &mut self,
    ) -> impl std::future::Future<Output = Result<Vec<BrandingBranch>, Self::Error>> + Send {
        self.branches_inner()
    }

    fn storefront(
        &mut self,
    ) -> impl std::future::Future<Output = Result<Option<BrandingStorefront>, Self::Error>> + Send {
        self.storefront_inner()
    }

    fn published(
        &mut self,
    ) -> impl std::future::Future<Output = Result<Option<Value>, Self::Error>> + Send {
        self.published_inner()
    }

    fn holding_name(
        &mut self,
    ) -> impl std::future::Future<Output = Result<Option<String>, Self::Error>> + Send {
        self.holding_name_inner()
    }

    fn attachment(
        &mut self,
        id: &str,
    ) -> impl std::future::Future<Output = Result<Option<BrandingAttachment>, Self::Error>> + Send {
        self.attachment_inner(id)
    }

    fn publication(
        &mut self,
        id: &str,
    ) -> impl std::future::Future<Output = Result<Option<BrandingPublication>, Self::Error>> + Send {
        self.publication_inner(id)
    }

    fn commit(
        &mut self,
        mutation: &BrandingMutation,
        result: &Value,
    ) -> impl std::future::Future<Output = Result<(), Self::Error>> + Send {
        self.commit_inner(mutation, result)
    }
}

impl BrandingPresentationPorts for PgBranding<'_> {
    type Error = BrandingError;

    fn actor(&self) -> &BrandActor {
        self.actor
    }

    fn authorize(
        &mut self,
    ) -> impl std::future::Future<Output = Result<(), Self::Error>> + Send {
        self.authorize_inner(false, false)
    }

    fn authorize_workspace(
        &mut self,
    ) -> impl std::future::Future<Output = Result<(), Self::Error>> + Send {
        authorize_workspace_brand(self.connection, self.actor, self.now)
    }

    fn profile(
        &mut self,
        scope_kind: BrandScopeKind,
        scope_id: &str,
    ) -> impl std::future::Future<Output = Result<Option<BrandingProfile>, Self::Error>> + Send {
        self.profile_inner(scope_kind, scope_id)
    }

    fn profiles(
        &mut self,
    ) -> impl std::future::Future<Output = Result<Vec<BrandingProfile>, Self::Error>> + Send {
        self.profiles_inner()
    }

    fn branch(
        &mut self,
        id: &str,
    ) -> impl std::future::Future<Output = Result<Option<BrandingBranch>, Self::Error>> + Send {
        self.branch_inner(id)
    }

    fn branches(
        &mut self,
    ) -> impl std::future::Future<Output = Result<Vec<BrandingBranch>, Self::Error>> + Send {
        self.branches_inner()
    }

    fn storefront(
        &mut self,
    ) -> impl std::future::Future<Output = Result<Option<BrandingStorefront>, Self::Error>> + Send {
        self.storefront_inner()
    }

    fn active_identity(
        &mut self,
    ) -> impl std::future::Future<
        Output = Result<Option<ActiveBrandIdentity>, Self::Error>,
    > + Send {
        self.active_identity_inner()
    }

    fn evidence(
        &mut self,
        branch_id: &str,
    ) -> impl std::future::Future<
        Output = Result<Option<BrandProfileEvidence>, Self::Error>,
    > + Send {
        self.evidence_inner(branch_id)
    }

    fn record_branch(
        &mut self,
        kind: BrandRecordKind,
        id: &str,
    ) -> impl std::future::Future<Output = Result<Option<String>, Self::Error>> + Send {
        self.record_branch_inner(kind, id)
    }
}

#[cfg(test)]
mod tests {
    use super::BrandAttachmentTarget::{Branch, CompanyStorefront, Holding};
    use super::*;

    #[test]
    fn attachment_targets_parse_only_the_three_brand_types() {
        assert_eq!(BrandAttachmentTarget::parse("holding_brand"), Some(Holding));
        assert_eq!(BrandAttachmentTarget::parse("branch_brand"), Some(Branch));
        assert_eq!(
            BrandAttachmentTarget::parse("company_storefront_brand"),
            Some(CompanyStorefront)
        );
        assert_eq!(BrandAttachmentTarget::parse("pms_property"), None);
        assert_eq!(BrandAttachmentTarget::parse(""), None);
    }

    #[test]
    fn attachment_scope_shape_per_target() {
        assert_eq!(
            attachment_scope("company", Holding, "h001"),
            BrandAttachmentScope {
                company_id: "company".into(),
                branch_id: None,
                department_id: None,
                version: 1,
            }
        );
        assert_eq!(
            attachment_scope("company", Branch, "branch-1"),
            BrandAttachmentScope {
                company_id: "company".into(),
                branch_id: Some("branch-1".into()),
                department_id: None,
                version: 1,
            }
        );
        assert_eq!(
            attachment_scope("company", CompanyStorefront, "company"),
            BrandAttachmentScope {
                company_id: "company".into(),
                branch_id: None,
                department_id: None,
                version: 1,
            }
        );
    }
}
