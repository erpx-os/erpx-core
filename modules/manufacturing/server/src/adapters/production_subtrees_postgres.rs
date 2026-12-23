use crate::adapters::accounting_profile_wave3_postgres::PgProfileCommand;
use crate::adapters::posting_setup_family_postgres::{
    AUDIT_INSERT_SQL, FamilyActor, OUTBOX_INSERT_SQL, PgPostingFamilyCommand, PgPostingStateParts,
    RECEIPTS_INSERT_SQL,
};
use crate::adapters::production_subtrees_http::{
    PostingSubtreeBackend, PostingSubtreeFuture, PostingSubtreeHttpRequest,
};
use crate::application::accounting_profile_wave3::{ProfileActor, create_profile, review_profile};
use crate::application::posting_setup_family::{
    ExistingConfirmRepository, FamilyFuture, confirm_existing, create_prerequisite,
    posting_profiles_view,
};
use crate::domain::posting_setup_family::{
    ExistingConfirmFacts, ExistingConfirmRequest, PostingKind, ProfilesFacts, currency_adapter,
    existing_source_changed, history_requires_review, profiles_context_preimage,
};
use erpx_commerce_server::public::posting_setup::current_mapping;
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, PgWorkFuture, TransactionOptions,
};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CommandKey, FailureKind, TimestampMillis,
};
use serde_json::{Value, json};
use sqlx::PgConnection;
use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

type Error = PgTransactionError<BusinessError>;
type SessionFuture<'a> =
    Pin<Box<dyn Future<Output = Result<SubtreeActor, BusinessError>> + Send + 'a>>;

const CAPABILITIES: [&str; 4] = [
    "manufacturing.materials",
    "manufacturing.costs",
    "inventory.stock-core",
    "finance.production-costing",
];
const EXISTING_OPERATION: &str = "commerce.manufacturing-posting-setup.confirm-existing";
const EXISTING_MARKER: &str = "_manufacturingExistingPostingSetup";
const RECEIPT_ROW_SQL: &str = "SELECT request_hash,result_json FROM command_receipts WHERE command_id=$1 AND operation=$2 AND actor_id=$3 AND authority_json::jsonb->>'companyId'=$4 AND record_id=$5";
const ACCOUNT_RULES: [(&str, &str, &str); 9] = [
    ("receivableAccountId", "asset", "receivable"),
    ("payableAccountId", "liability", "payable"),
    ("revenueAccountId", "revenue", "none"),
    ("inventoryAccountId", "asset", "none"),
    ("clearingAccountId", "liability", "none"),
    ("cogsAccountId", "expense", "none"),
    ("inputTaxAccountId", "asset", "none"),
    ("outputTaxAccountId", "liability", "none"),
    ("cashAccountId", "asset", "bank"),
];

#[derive(Clone, Copy, Debug, Default)]
pub struct PurchaseFlags {
    pub history: bool,
    pub new_work: bool,
    pub settle_existing: bool,
}

#[derive(Clone, Debug)]
pub struct SubtreeActor {
    pub holding_id: String,
    pub company_id: String,
    pub user_id: String,
    pub assignment_id: String,
    pub role: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub scope_kind: String,
    pub scope_node_id: String,
    pub session_id: String,
    pub revision: i64,
    pub assignment_version: i64,
    pub authority: Option<Value>,
    pub iam_json: String,
    pub queued_assignment_version: Option<i64>,
    pub identity_version: Option<i64>,
    pub role_revision: Option<i64>,
    pub hr_appointment_version: Option<i64>,
    pub permissions: Vec<String>,
    pub person_user_ids: Vec<String>,
}

fn json_str(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned())
}

fn json_opt_str(value: &Option<String>) -> String {
    match value {
        Some(value) => json_str(value),
        None => "null".to_owned(),
    }
}

impl SubtreeActor {
    pub fn has_permission(&self, permission: &str) -> bool {
        self.permissions.iter().any(|value| value == permission)
    }

    pub fn holding_clean(&self) -> bool {
        self.scope_kind == "holding" && self.branch_id.is_none() && self.department_id.is_none()
    }

    fn authority_rendered(&self) -> String {
        match &self.authority {
            Some(Value::Object(fields)) => {
                let session = fields
                    .get("sessionId")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                let number = |key: &str| {
                    fields
                        .get(key)
                        .and_then(Value::as_i64)
                        .map(|value| value.to_string())
                        .unwrap_or_else(|| "null".to_owned())
                };
                format!(
                    "{{\"sessionId\":{},\"revision\":{},\"assignmentVersion\":{}}}",
                    json_str(session),
                    number("revision"),
                    number("assignmentVersion")
                )
            }
            Some(value) => serde_json::to_string(value).unwrap_or_else(|_| "null".to_owned()),
            None => "null".to_owned(),
        }
    }

    pub fn authority_image(&self) -> String {
        let iam = if self.iam_json.trim().is_empty() {
            "null"
        } else {
            self.iam_json.trim()
        };
        format!(
            "[{},{},{},{},{},{},{},{},{}]",
            json_str(&self.holding_id),
            json_str(&self.company_id),
            json_opt_str(&self.branch_id),
            json_opt_str(&self.department_id),
            json_str(&self.user_id),
            json_str(&self.assignment_id),
            json_str(&self.role),
            self.authority_rendered(),
            iam
        )
    }

    pub fn family_actor(&self, now: TimestampMillis) -> FamilyActor {
        FamilyActor {
            holding_id: self.holding_id.clone(),
            company_id: self.company_id.clone(),
            user_id: self.user_id.clone(),
            assignment_id: self.assignment_id.clone(),
            role: self.role.clone(),
            branch_id: self.branch_id.clone(),
            department_id: self.department_id.clone(),
            session_id: self.session_id.clone(),
            revision: self.revision,
            assignment_version: self.assignment_version,
            authority: self.authority.clone().unwrap_or(Value::Null),
            iam_json: self.iam_json.clone(),
            queued_assignment_version: self.queued_assignment_version,
            identity_version: self.identity_version,
            role_revision: self.role_revision,
            hr_appointment_version: self.hr_appointment_version,
            scope_kind: self.scope_kind.clone(),
            scope_node_id: self.scope_node_id.clone(),
            now: now.get(),
        }
    }

    pub fn profile_actor(&self) -> ProfileActor {
        ProfileActor {
            user_id: self.user_id.clone(),
            company_id: self.company_id.clone(),
            branch_id: self.branch_id.clone(),
            department_id: self.department_id.clone(),
            assignment_id: self.assignment_id.clone(),
            authority_json: json!({
                "company_id": self.company_id,
                "permissions": self.permissions,
            })
            .to_string(),
        }
    }
}

pub trait SubtreeSessionPort: Send + Sync {
    fn resolve<'a>(
        &'a self,
        host: &'a str,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
    ) -> SessionFuture<'a>;
}

pub trait SubtreePurchasePort: Send + Sync {
    fn accesses<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        capabilities: &'a [&'a str],
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, BTreeMap<String, PurchaseFlags>, BusinessError>;
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "MANUFACTURING_POSTING_SUBTREE_UNAVAILABLE",
        "The Manufacturing posting setup is unavailable.",
    )
}

fn pg_err(error: BusinessError) -> Error {
    PgTransactionError::Business(error)
}

fn business(error: Error) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

fn permission_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PERMISSION_REQUIRED",
        "Your selected role does not grant this permission.",
    )
}

fn package_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PACKAGE_REQUIRED",
        "A purchased Manufacturing capability is required for this action.",
    )
}

fn require_write_authority(actor: &SubtreeActor) -> Result<(), BusinessError> {
    if !actor.has_permission("finance.read") || !actor.has_permission("finance.write") {
        return Err(permission_required());
    }
    if !actor.holding_clean() {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "COMPANY_FINANCE_REQUIRED",
            "Use a current Company Finance assignment for initial production posting configuration.",
        ));
    }
    Ok(())
}

fn flags_all(flags: &BTreeMap<String, PurchaseFlags>, axis: fn(&PurchaseFlags) -> bool) -> bool {
    CAPABILITIES
        .iter()
        .all(|capability| flags.get(*capability).is_some_and(|value| axis(value)))
}

async fn sha256_hex(connection: &mut PgConnection, preimage: &str) -> Result<String, Error> {
    sqlx::query_scalar("SELECT encode(sha256(convert_to($1,'UTF8')),'hex')")
        .bind(preimage)
        .fetch_one(&mut *connection)
        .await
        .map_err(|_| pg_err(unavailable()))
}

fn fingerprint_preimage(actor: &FamilyActor, operation: &str, record: &str, input: &str) -> String {
    format!(
        "{{\"actor\":{},\"assignment\":{},\"role\":{},\"authority\":{},\"company\":{},\"branch\":{},\"department\":{},\"operation\":{},\"recordId\":{},\"input\":{}}}",
        json_str(&actor.user_id),
        json_str(&actor.assignment_id),
        json_str(&actor.role),
        format!(
            "{{\"sessionId\":{},\"revision\":{},\"assignmentVersion\":{}}}",
            json_str(&actor.session_id),
            actor.revision,
            actor.assignment_version
        ),
        json_str(&actor.company_id),
        json_opt_str(&actor.branch_id),
        json_opt_str(&actor.department_id),
        json_str(operation),
        json_str(record),
        input
    )
}

fn authority_json(actor: &FamilyActor) -> String {
    let iam: Value = serde_json::from_str(&actor.iam_json).unwrap_or(Value::Null);
    json!({
        "role": actor.role,
        "assignmentId": actor.assignment_id,
        "iam": iam,
        "sessionId": actor.session_id,
        "revision": actor.revision,
        "assignmentVersion": actor.assignment_version,
        "companyId": actor.company_id,
        "branchId": actor.branch_id,
        "departmentId": actor.department_id,
        "scopeKind": actor.scope_kind,
        "scopeNodeId": actor.scope_node_id,
    })
    .to_string()
}

fn existing_image(parts: &PgPostingStateParts) -> Value {
    json!([
        parts.settings_image.clone(),
        parts.finance_image,
        parts.document_image,
        parts.production_image,
        parts.stock_image,
        parts.finance_image,
    ])
}

async fn existing_context_key(
    connection: &mut PgConnection,
    actor: &SubtreeActor,
    parts: &PgPostingStateParts,
    confirmation: &Option<String>,
) -> Result<String, Error> {
    let preimage = serde_json::to_string(&json!([
        actor.authority_image(),
        existing_image(parts),
        confirmation,
    ]))
    .map_err(|_| unavailable())?;
    sha256_hex(connection, &preimage).await
}

async fn confirmation_image(
    connection: &mut PgConnection,
    company_id: &str,
    key: Option<&str>,
) -> Result<Option<String>, Error> {
    sqlx::query_scalar::<_, String>(
        "SELECT to_jsonb(r)::text image FROM command_receipts r WHERE r.operation=$1 AND r.record_id=$2 AND r.authority_json::jsonb->>'companyId'=$3 AND ($4::text IS NULL OR r.command_id=$5) ORDER BY r.created_at,r.command_id LIMIT 1",
    )
    .bind(EXISTING_OPERATION)
    .bind(company_id)
    .bind(company_id)
    .bind(key)
    .bind(key)
    .fetch_optional(&mut *connection)
    .await
    .map_err(|_| pg_err(unavailable()))
}

fn valid_configuration(parts: &PgPostingStateParts, configuration: &Value) -> bool {
    let chart_id = configuration.get("chartId").and_then(Value::as_str);
    let Some(chart_id) = chart_id else {
        return false;
    };
    let chart = parts
        .references
        .chart
        .iter()
        .find(|row| row.get("id").and_then(Value::as_str) == Some(chart_id));
    let Some(chart) = chart else {
        return false;
    };
    if chart.get("base_currency").and_then(Value::as_str) != Some("THB")
        || chart.get("status").and_then(Value::as_str) != Some("active")
    {
        return false;
    }
    let currency = configuration.get("currency").and_then(Value::as_str);
    ACCOUNT_RULES.iter().all(|(field, category, control)| {
        let Some(account_id) = configuration.get(*field).and_then(Value::as_str) else {
            return false;
        };
        parts.references.account.iter().any(|row| {
            row.get("id").and_then(Value::as_str) == Some(account_id)
                && row.get("chart_id").and_then(Value::as_str) == Some(chart_id)
                && row.get("category").and_then(Value::as_str) == Some(*category)
                && row.get("control_kind").and_then(Value::as_str) == Some(*control)
                && row.get("status").and_then(Value::as_str) == Some("active")
                && matches!(
                    row.get("currency").and_then(Value::as_str),
                    Some(value) if Some(value) == currency || value == "THB"
                )
        })
    })
}

fn existing_unavailable(company_id: &str, reason: &str) -> Value {
    json!({
        "companyId": company_id,
        "available": false,
        "schemaAvailable": false,
        "configured": null,
        "confirmed": null,
        "version": null,
        "canConfirm": false,
        "contextKey": null,
        "configuration": null,
        "previewChart": null,
        "previewAccounts": [],
        "effectiveSalesConfiguration": null,
        "expectedSalesDefaults": null,
        "unavailableReason": reason,
    })
}

struct PgExistingConfirm<'c> {
    connection: &'c mut PgConnection,
    actor: FamilyActor,
    subtree_actor: SubtreeActor,
    key: String,
}

impl<'c> PgExistingConfirm<'c> {
    async fn parts(&mut self) -> Result<PgPostingStateParts, Error> {
        let actor = self.actor.clone();
        let mut command = PgPostingFamilyCommand::new(&mut *self.connection, actor);
        command.state_parts().await
    }

    async fn receipt_row(&mut self, key: &str) -> Result<Option<(String, String)>, Error> {
        sqlx::query_as::<_, (String, String)>(RECEIPT_ROW_SQL)
        .bind(key)
        .bind(EXISTING_OPERATION)
        .bind(&self.actor.user_id)
        .bind(&self.actor.company_id)
        .bind(&self.actor.company_id)
        .fetch_optional(&mut *self.connection)
        .await
        .map_err(|_| pg_err(unavailable()))
    }

    fn request_hash(&self, request: &ExistingConfirmRequest) -> String {
        let input = json!({
            "expectedVersion": 0,
            "contextKey": request.context_key,
            "reason": request.reason,
        })
        .to_string();
        fingerprint_preimage(
            &self.actor,
            EXISTING_OPERATION,
            &self.actor.company_id,
            &input,
        )
    }
}

impl ExistingConfirmRepository for PgExistingConfirm<'_> {
    type Error = Error;

    fn facts<'a>(&'a mut self) -> FamilyFuture<'a, ExistingConfirmFacts, Self::Error> {
        Box::pin(async move {
            let schema_available = sqlx::query_scalar::<_, bool>(
                "SELECT to_regclass('commerce_mfg_existing_posting_confirmations') IS NOT NULL",
            )
            .fetch_one(&mut *self.connection)
            .await
            .map_err(|_| pg_err(unavailable()))?;
            let configuration = current_mapping(&mut *self.connection, &self.actor.company_id)
                .await
                .map_err(|_| pg_err(unavailable()))?;
            let present = configuration.is_some();
            let confirmation =
                confirmation_image(&mut *self.connection, &self.actor.company_id, None).await?;
            let initialized = sqlx::query_scalar::<_, i32>(
                "SELECT 1 FROM command_receipts WHERE operation='commerce.manufacturing-posting-setup.initialize' AND record_id=$1 AND authority_json::jsonb->>'companyId'=$1 LIMIT 1",
            )
            .bind(&self.actor.company_id)
            .fetch_optional(&mut *self.connection)
            .await
            .map_err(|_| pg_err(unavailable()))?
            .is_some();
            let prior_receipt = self.receipt_row(&self.key.clone()).await?.is_some();
            let context_key = if schema_available {
                let parts = self.parts().await?;
                existing_context_key(
                    &mut *self.connection,
                    &self.subtree_actor,
                    &parts,
                    &confirmation,
                )
                .await?
            } else {
                String::new()
            };
            Ok(ExistingConfirmFacts {
                schema_available,
                configuration_present: present,
                mapping_present: present,
                confirmation_present: confirmation.is_some(),
                initialized,
                prior_receipt,
                context_key,
            })
        })
    }

    fn replay<'a>(
        &'a mut self,
        key: &'a str,
        request: &'a ExistingConfirmRequest,
    ) -> FamilyFuture<'a, Option<Value>, Self::Error> {
        Box::pin(async move {
            let Some((hash, result)) = self.receipt_row(key).await? else {
                return Ok(None);
            };
            let preimage = self.request_hash(request);
            let expected = sha256_hex(&mut *self.connection, &preimage).await?;
            if hash != expected {
                return Ok(None);
            }
            serde_json::from_str(&result)
                .map(Some)
                .map_err(|_| pg_err(unavailable()))
        })
    }

    fn commit<'a>(
        &'a mut self,
        request: &'a ExistingConfirmRequest,
        key: &'a str,
    ) -> FamilyFuture<'a, Value, Self::Error> {
        Box::pin(async move {
            let company_id = self.actor.company_id.clone();
            let configuration = current_mapping(&mut *self.connection, &company_id)
                .await
                .map_err(|_| pg_err(unavailable()))?
                .ok_or_else(|| unavailable())?;
            let parts = self.parts().await?;
            let chart_id = parts.chart_id.clone().ok_or_else(|| unavailable())?;
            let inventory_account_id = parts
                .inventory_account_id
                .clone()
                .ok_or_else(|| unavailable())?;
            let chart_is_thb = parts.references.chart.iter().any(|row| {
                row.get("id").and_then(Value::as_str) == Some(chart_id.as_str())
                    && row.get("base_currency").and_then(Value::as_str) == Some("THB")
            });
            if !chart_is_thb {
                return Err(pg_err(currency_adapter()));
            }
            if parts.history_invalid {
                return Err(pg_err(history_requires_review()));
            }
            if let Some((defaults_id, defaults_version)) = &parts.expected_sales_defaults {
                let service: Value = serde_json::from_str(&parts.service).unwrap_or(Value::Null);
                if service.get("chart_id").and_then(Value::as_str)
                    != configuration.get("chartId").and_then(Value::as_str)
                    || service.get("currency").and_then(Value::as_str)
                        != configuration.get("currency").and_then(Value::as_str)
                {
                    return Err(pg_err(existing_source_changed()));
                }
                let _ = (defaults_id, defaults_version);
            }
            if !valid_configuration(&parts, &configuration) {
                return Err(pg_err(existing_source_changed()));
            }
            let settings_image = parts.settings_image.clone().ok_or_else(|| unavailable())?;
            let service: Value = serde_json::from_str(&parts.service).unwrap_or(Value::Null);
            let proof = json!({
                "kind": "manufacturing-existing-posting-setup",
                "companyId": company_id,
                "confirmationCommandId": key,
                "mapping": serde_json::from_str::<Value>(&settings_image).unwrap_or(Value::Null),
                "expectedSalesDefaults": parts.expected_sales_defaults.as_ref().map(|(id, version)| json!({"id": id, "version": version})).unwrap_or(Value::Null),
                "effectiveService": if service.is_null() { Value::Null } else { service },
            });
            let result = json!({
                "id": company_id,
                "status": "confirmed-existing",
                "version": 1,
                EXISTING_MARKER: proof.clone(),
            });
            let request_hash = {
                let preimage = fingerprint_preimage(
                    &self.actor,
                    EXISTING_OPERATION,
                    &self.actor.company_id,
                    &json!({
                        "expectedVersion": 0,
                        "contextKey": request.context_key,
                        "reason": request.reason,
                    })
                    .to_string(),
                );
                sha256_hex(&mut *self.connection, &preimage).await?
            };
            let authority = authority_json(&self.actor);
            sqlx::query(RECEIPTS_INSERT_SQL)
                .bind(key)
                .bind(EXISTING_OPERATION)
                .bind(&self.actor.user_id)
                .bind(&request_hash)
                .bind(&company_id)
                .bind(result.to_string())
                .bind(self.actor.now)
                .bind(&authority)
                .execute(&mut *self.connection)
                .await
                .map_err(|_| pg_err(unavailable()))?;
            sqlx::query(
                "INSERT INTO commerce_mfg_existing_posting_confirmations(company_id,command_id,request_hash,chart_id,inventory_account_id,version,mapping_json,proof_json,created_by,created_at) VALUES($1,$2,$3,$4,$5,1,$6::jsonb,$7::jsonb,$8,$9)",
            )
            .bind(&company_id)
            .bind(key)
            .bind(&request_hash)
            .bind(&chart_id)
            .bind(&inventory_account_id)
            .bind(&settings_image)
            .bind(proof.to_string())
            .bind(&self.actor.user_id)
            .bind(self.actor.now)
            .execute(&mut *self.connection)
            .await
            .map_err(|_| pg_err(existing_source_changed()))?;
            sqlx::query(AUDIT_INSERT_SQL)
                .bind(key)
                .bind(&self.actor.user_id)
                .bind(&self.actor.assignment_id)
                .bind(EXISTING_OPERATION)
                .bind("mfg-existing-posting-confirmation")
                .bind(&company_id)
                .bind(self.actor.now)
                .bind(&authority)
                .bind(1_i64)
                .execute(&mut *self.connection)
                .await
                .map_err(|_| pg_err(unavailable()))?;
            sqlx::query(OUTBOX_INSERT_SQL)
                .bind(key)
                .bind(EXISTING_OPERATION)
                .bind("mfg-existing-posting-confirmation")
                .bind(&company_id)
                .bind(result.to_string())
                .bind(self.actor.now)
                .bind(1_i64)
                .execute(&mut *self.connection)
                .await
                .map_err(|_| pg_err(unavailable()))?;
            if sqlx::query("SET CONSTRAINTS ALL IMMEDIATE")
                .execute(&mut *self.connection)
                .await
                .is_err()
            {
                return Err(pg_err(existing_source_changed()));
            }
            Ok(result)
        })
    }
}

pub struct PgPostingSubtreeBackend {
    pool: DatabasePool,
    clock: Arc<dyn Clock + Send + Sync>,
    sessions: Arc<dyn SubtreeSessionPort>,
    purchases: Arc<dyn SubtreePurchasePort>,
}

impl PgPostingSubtreeBackend {
    pub fn new(
        pool: DatabasePool,
        clock: Arc<dyn Clock + Send + Sync>,
        sessions: Arc<dyn SubtreeSessionPort>,
        purchases: Arc<dyn SubtreePurchasePort>,
    ) -> Self {
        Self {
            pool,
            clock,
            sessions,
            purchases,
        }
    }

    async fn resolve(
        &self,
        request: &PostingSubtreeHttpRequest<'_>,
    ) -> Result<SubtreeActor, BusinessError> {
        self.sessions
            .resolve(&request.host, &request.holding_slug, &request.headers)
            .await
    }

    async fn create_prerequisite_kind(
        &self,
        request: &PostingSubtreeHttpRequest<'_>,
        kind: PostingKind,
        input: &Value,
        key: &str,
    ) -> Result<Value, BusinessError> {
        let actor = self.resolve(request).await?;
        require_write_authority(&actor)?;
        if !actor.has_permission(kind.permission()) {
            return Err(permission_required());
        }
        let family = actor.family_actor(self.clock.now());
        let company = actor.company_id.clone();
        let user = actor.user_id.clone();
        let input = input.clone();
        let key = key.to_owned();
        let purchases = self.purchases.clone();
        let now = self.clock.now();
        let result = PgUnitOfWork::new(self.pool.clone())
            .run::<Value, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let family = family.clone();
                let company = company.clone();
                let user = user.clone();
                let input = input.clone();
                let key = key.clone();
                let purchases = purchases.clone();
                Box::pin(async move {
                    let flags = purchases
                        .accesses(&mut *connection, &company, &CAPABILITIES, now)
                        .await?;
                    if !flags_all(&flags, |value| value.new_work) {
                        return Err(pg_err(package_required()));
                    }
                    let mut repository = PgPostingFamilyCommand::new(&mut *connection, family);
                    create_prerequisite(kind, &input, &key, &company, &user, &mut repository).await
                })
            })
            .await;
        result.map_err(business)
    }
}

impl PostingSubtreeBackend for PgPostingSubtreeBackend {
    fn profiles<'a>(
        &'a self,
        request: PostingSubtreeHttpRequest<'a>,
    ) -> PostingSubtreeFuture<'a, Value> {
        Box::pin(async move {
            let actor = self.resolve(&request).await?;
            let authority_ok = actor.holding_clean() && actor.has_permission("finance.read");
            let family = actor.family_actor(self.clock.now());
            let authority_image = actor.authority_image();
            let can_review = actor.has_permission("finance.approve");
            let can_write = actor.has_permission("finance.write");
            let company_flags = actor.company_id.clone();
            let user_id = actor.user_id.clone();
            let purchases = self.purchases.clone();
            let now = self.clock.now();
            let result = PgUnitOfWork::new(self.pool.clone())
                .run::<Value, BusinessError, _>(
                    TransactionOptions::default(),
                    move |connection| {
                        let family = family.clone();
                        let company_flags = company_flags.clone();
                        let user_id = user_id.clone();
                        let authority_image = authority_image.clone();
                        let purchases = purchases.clone();
                        Box::pin(async move {
                            let mut command =
                                PgPostingFamilyCommand::new(&mut *connection, family);
                            let parts = command
                                .state_parts()
                                .await
                                .map_err(PgTransactionError::<BusinessError>::from)?;
                            let flags = purchases
                                .accesses(&mut *connection, &company_flags, &CAPABILITIES, now)
                                .await
                                ?;
                            let rows = sqlx::query(
                                "SELECT id,status,version,currency,chart_id,inventory_account_id,wip_account_id,labor_account_id,overhead_account_id,scrap_account_id,created_by,to_jsonb(p)::text source FROM manufacturing_accounting_profiles p WHERE p.company_id=$1 ORDER BY p.updated_at DESC,p.id",
                            )
                            .bind(&company_flags)
                            .fetch_all(&mut *connection)
                            .await
                            .map_err(|_| pg_err(unavailable()))?;
                            let profiles = rows
                                .iter()
                                .map(|row| {
                                    use sqlx::Row;
                                    let id: String = row.try_get("id").unwrap_or_default();
                                    let status: String =
                                        row.try_get("status").unwrap_or_default();
                                    let version: i64 = row.try_get("version").unwrap_or_default();
                                    let currency: String =
                                        row.try_get("currency").unwrap_or_default();
                                    let chart_id: String =
                                        row.try_get("chart_id").unwrap_or_default();
                                    let inventory_account_id: String = row
                                        .try_get("inventory_account_id")
                                        .unwrap_or_default();
                                    let wip_account_id: String =
                                        row.try_get("wip_account_id").unwrap_or_default();
                                    let labor_account_id: String =
                                        row.try_get("labor_account_id").unwrap_or_default();
                                    let overhead_account_id: String =
                                        row.try_get("overhead_account_id").unwrap_or_default();
                                    let scrap_account_id: String =
                                        row.try_get("scrap_account_id").unwrap_or_default();
                                    let created_by: String =
                                        row.try_get("created_by").unwrap_or_default();
                                    let source: String =
                                        row.try_get("source").unwrap_or_default();
                                    json!({
                                        "id": id,
                                        "status": status,
                                        "version": version,
                                        "currency": currency,
                                        "chartId": chart_id,
                                        "inventoryAccountId": inventory_account_id,
                                        "wipAccountId": wip_account_id,
                                        "laborAccountId": labor_account_id,
                                        "overheadAccountId": overhead_account_id,
                                        "scrapAccountId": scrap_account_id,
                                        "createdBy": created_by,
                                        "source": source,
                                    })
                                })
                                .collect::<Vec<_>>();
                            let facts = ProfilesFacts {
                                company_id: company_flags.clone(),
                                user_id: user_id.clone(),
                                authority_ok,
                                purchase_history_ok: flags_all(&flags, |value| value.history),
                                can_review,
                                can_write,
                                active: flags_all(&flags, |value| value.new_work),
                                settle: flags_all(&flags, |value| value.settle_existing),
                                authority_image: authority_image.clone(),
                                refs_image: parts.refs_image.clone(),
                                configured: parts.configured,
                                unsupported_existing_mapping: parts.unsupported_existing_mapping,
                                chart_id: parts.chart_id.clone(),
                                inventory_account_id: parts.inventory_account_id.clone(),
                                charts: parts.references.chart.clone(),
                                accounts: parts.references.account.clone(),
                                profiles,
                            };
                            let preimage = profiles_context_preimage(&facts);
                            let context_key = sha256_hex(&mut *connection, &preimage).await?;
                            Ok(posting_profiles_view(&facts, &|_| context_key.clone()))
                        })
                    },
                )
                .await;
            result.map_err(business)
        })
    }

    fn existing<'a>(
        &'a self,
        request: PostingSubtreeHttpRequest<'a>,
    ) -> PostingSubtreeFuture<'a, Value> {
        Box::pin(async move {
            let actor = self.resolve(&request).await?;
            if !actor.holding_clean()
                || !actor.has_permission("finance.read")
                || !actor.has_permission("finance.write")
            {
                return Ok(existing_unavailable(
                    &actor.company_id,
                    "authority-required",
                ));
            }
            let family = actor.family_actor(self.clock.now());
            let company = actor.company_id.clone();
            let authority_image = actor.authority_image();
            let purchases = self.purchases.clone();
            let now = self.clock.now();
            let result = PgUnitOfWork::new(self.pool.clone())
                .run::<Value, BusinessError, _>(
                    TransactionOptions::default(),
                    move |connection| {
                        let family = family.clone();
                        let company = company.clone();
                        let authority_image = authority_image.clone();
                        let purchases = purchases.clone();
                        Box::pin(async move {
                            let flags = purchases
                                .accesses(&mut *connection, &company, &CAPABILITIES, now)
                                .await
                                ?;
                            if !flags_all(&flags, |value| value.history) {
                                return Ok(existing_unavailable(&company, "purchase-required"));
                            }
                            let mut command =
                                PgPostingFamilyCommand::new(&mut *connection, family);
                            let parts = command.state_parts().await?;
                            let configuration =
                                current_mapping(&mut *connection, &company)
                                    .await
                                    .map_err(|_| pg_err(unavailable()))?;
                            let schema_available = sqlx::query_scalar::<_, bool>(
                                "SELECT to_regclass('commerce_mfg_existing_posting_confirmations') IS NOT NULL",
                            )
                            .fetch_one(&mut *connection)
                            .await
                            .map_err(|_| pg_err(unavailable()))?;
                            let confirmation = confirmation_image(&mut *connection, &company, None)
                                .await?;
                            let confirmed = confirmation.is_some();
                            let initialized = sqlx::query_scalar::<_, i32>(
                                "SELECT 1 FROM command_receipts WHERE operation='commerce.manufacturing-posting-setup.initialize' AND record_id=$1 AND authority_json::jsonb->>'companyId'=$1 LIMIT 1",
                            )
                            .bind(&company)
                            .fetch_optional(&mut *connection)
                            .await
                            .map_err(|_| pg_err(unavailable()))?
                            .is_some();
                            let mut reason: Option<&str> = None;
                            if !schema_available {
                                reason = Some("schema-required");
                            } else if configuration.is_none() {
                                reason = Some("mapping-required");
                            } else if initialized {
                                reason = Some("already-manufacturing-configured");
                            } else if !confirmed {
                                if let Some(configuration) = &configuration {
                                    if !valid_configuration(&parts, configuration)
                                        || parts.history_invalid
                                    {
                                        reason = Some("invalid-existing-mapping");
                                    }
                                }
                            }
                            let context_key = if schema_available {
                                let preimage = serde_json::to_string(&json!([
                                    authority_image,
                                    existing_image(&parts),
                                    confirmation,
                                ]))
                                .map_err(|_| pg_err(unavailable()))?;
                                sha256_hex(&mut *connection, &preimage).await?
                            } else {
                                String::new()
                            };
                            Ok(json!({
                                "companyId": company,
                                "available": true,
                                "schemaAvailable": schema_available,
                                "configured": configuration.is_some(),
                                "confirmed": confirmed,
                                "version": if confirmed { 1 } else { 0 },
                                "canConfirm": !confirmed && reason.is_none() && flags_all(&flags, |value| value.new_work),
                                "contextKey": if schema_available { Value::String(context_key) } else { Value::Null },
                                "configuration": configuration.clone(),
                                "previewChart": preview_chart(&parts),
                                "previewAccounts": preview_accounts(&parts, configuration.as_ref()),
                                "effectiveSalesConfiguration": effective_sales(&parts),
                                "expectedSalesDefaults": parts.expected_sales_defaults.as_ref().map(|(id, version)| json!({"id": id, "version": *version})).unwrap_or(Value::Null),
                                "unavailableReason": reason,
                            }))
                        })
                    },
                )
                .await;
            result.map_err(business)
        })
    }

    fn create_chart<'a>(
        &'a self,
        request: PostingSubtreeHttpRequest<'a>,
        input: Value,
        key: &'a str,
    ) -> PostingSubtreeFuture<'a, Value> {
        Box::pin(async move {
            self.create_prerequisite_kind(&request, PostingKind::Chart, &input, key)
                .await
        })
    }

    fn create_account<'a>(
        &'a self,
        request: PostingSubtreeHttpRequest<'a>,
        input: Value,
        key: &'a str,
    ) -> PostingSubtreeFuture<'a, Value> {
        Box::pin(async move {
            self.create_prerequisite_kind(&request, PostingKind::Account, &input, key)
                .await
        })
    }

    fn create_period<'a>(
        &'a self,
        request: PostingSubtreeHttpRequest<'a>,
        input: Value,
        key: &'a str,
    ) -> PostingSubtreeFuture<'a, Value> {
        Box::pin(async move {
            self.create_prerequisite_kind(&request, PostingKind::Period, &input, key)
                .await
        })
    }

    fn confirm_rate<'a>(
        &'a self,
        request: PostingSubtreeHttpRequest<'a>,
        input: Value,
        key: &'a str,
    ) -> PostingSubtreeFuture<'a, Value> {
        Box::pin(async move {
            self.create_prerequisite_kind(&request, PostingKind::Rate, &input, key)
                .await
        })
    }

    fn confirm_existing<'a>(
        &'a self,
        request: PostingSubtreeHttpRequest<'a>,
        input: Value,
        key: &'a str,
    ) -> PostingSubtreeFuture<'a, Value> {
        Box::pin(async move {
            let actor = self.resolve(&request).await?;
            require_write_authority(&actor)?;
            let family = actor.family_actor(self.clock.now());
            let company = actor.company_id.clone();
            let key_owned = key.to_owned();
            let purchases = self.purchases.clone();
            let now = self.clock.now();
            let subtree_actor = actor.clone();
            let result = PgUnitOfWork::new(self.pool.clone())
                .run::<Value, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let family = family.clone();
                    let company = company.clone();
                    let input = input.clone();
                    let key_owned = key_owned.clone();
                    let purchases = purchases.clone();
                    let subtree_actor = subtree_actor.clone();
                    Box::pin(async move {
                        let prior_receipt = {
                            let mut probe = PgExistingConfirm {
                                connection: &mut *connection,
                                actor: family.clone(),
                                subtree_actor: subtree_actor.clone(),
                                key: key_owned.clone(),
                            };
                            let facts = probe.facts().await?;
                            let prior = facts.prior_receipt;
                            let schema = facts.schema_available;
                            (prior, schema)
                        };
                        if prior_receipt.1 {
                            let flags = purchases
                                .accesses(&mut *connection, &company, &CAPABILITIES, now)
                                .await?;
                            let ok = if prior_receipt.0 {
                                flags_all(&flags, |value| value.history)
                            } else {
                                flags_all(&flags, |value| value.new_work)
                            };
                            if !ok {
                                return Err(pg_err(package_required()));
                            }
                        }
                        let mut repository = PgExistingConfirm {
                            connection: &mut *connection,
                            actor: family,
                            subtree_actor,
                            key: key_owned.clone(),
                        };
                        confirm_existing(&input, &key_owned, &company, &mut repository)
                            .await
                            .map_err(PgTransactionError::<BusinessError>::from)
                    })
                })
                .await;
            result.map_err(business)
        })
    }

    fn accounting_available(&self) -> bool {
        true
    }

    fn accounting_profile<'a>(
        &'a self,
        request: PostingSubtreeHttpRequest<'a>,
        review_id: Option<&'a str>,
        input: &'a Value,
        key: &'a str,
    ) -> PostingSubtreeFuture<'a, Option<Value>> {
        Box::pin(async move {
            let actor = self.resolve(&request).await?;
            let profile_actor = actor.profile_actor();
            let company = actor.company_id.clone();
            let input_owned = input.clone();
            let review_owned = review_id.map(str::to_owned);
            let command_key = Some(CommandKey::new(key)?);
            let key_owned = key.to_owned();
            let now = self.clock.now();
            let result = PgUnitOfWork::new(self.pool.clone())
                .run::<Value, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let profile_actor = profile_actor.clone();
                    let company = company.clone();
                    let input_owned = input_owned.clone();
                    let review_owned = review_owned.clone();
                    let command_key = command_key.clone();
                    let key_owned = key_owned.clone();
                    Box::pin(async move {
                        let mut repository = PgProfileCommand::new(&mut *connection, &company);
                        match &review_owned {
                            None => {
                                create_profile(
                                    &profile_actor,
                                    format!("mfg-accounting-{key_owned}"),
                                    &input_owned,
                                    command_key.as_ref(),
                                    &mut repository,
                                    now,
                                )
                                .await
                            }
                            Some(review_id) => {
                                review_profile(
                                    &profile_actor,
                                    review_id,
                                    &input_owned,
                                    command_key.as_ref(),
                                    &mut repository,
                                    now,
                                )
                                .await
                            }
                        }
                        .map_err(PgTransactionError::<BusinessError>::from)
                    })
                })
                .await;
            result.map(Some).map_err(business)
        })
    }
}

fn preview_chart(parts: &PgPostingStateParts) -> Value {
    let Some(chart_id) = &parts.chart_id else {
        return Value::Null;
    };
    match parts
        .references
        .chart
        .iter()
        .find(|row| row.get("id").and_then(Value::as_str) == Some(chart_id.as_str()))
    {
        Some(row) => json!({
            "id": row.get("id").cloned().unwrap_or(Value::Null),
            "name": row.get("name").cloned().unwrap_or(Value::Null),
            "baseCurrency": row.get("base_currency").cloned().unwrap_or(Value::Null),
        }),
        None => Value::Null,
    }
}

fn preview_accounts(parts: &PgPostingStateParts, configuration: Option<&Value>) -> Value {
    let Some(configuration) = configuration else {
        return json!([]);
    };
    let mut accounts = Vec::new();
    for (field, _, _) in ACCOUNT_RULES {
        let Some(account_id) = configuration.get(field).and_then(Value::as_str) else {
            continue;
        };
        if let Some(row) = parts
            .references
            .account
            .iter()
            .find(|row| row.get("id").and_then(Value::as_str) == Some(account_id))
        {
            accounts.push(json!({
                "id": row.get("id").cloned().unwrap_or(Value::Null),
                "code": row.get("code").cloned().unwrap_or(Value::Null),
                "name": row.get("name").cloned().unwrap_or(Value::Null),
                "currency": row.get("currency").cloned().unwrap_or(Value::Null),
            }));
        }
    }
    Value::Array(accounts)
}

fn effective_sales(parts: &PgPostingStateParts) -> Value {
    let service: Value = serde_json::from_str(&parts.service).unwrap_or(Value::Null);
    if service.is_null() {
        return Value::Null;
    }
    json!({
        "chartId": service.get("chart_id").cloned().unwrap_or(Value::Null),
        "currency": service.get("currency").cloned().unwrap_or(Value::Null),
        "receivableAccountId": service.get("receivable_account_id").cloned().unwrap_or(Value::Null),
        "revenueAccountId": service.get("revenue_account_id").cloned().unwrap_or(Value::Null),
        "outputTaxAccountId": service.get("output_tax_account_id").cloned().unwrap_or(Value::Null),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn family_actor() -> FamilyActor {
        FamilyActor {
            holding_id: "h1".into(),
            company_id: "co1".into(),
            user_id: "u1".into(),
            assignment_id: "a1".into(),
            role: "admin".into(),
            branch_id: None,
            department_id: None,
            session_id: "s1".into(),
            revision: 3,
            assignment_version: 7,
            authority: Value::Null,
            iam_json: "{}".into(),
            queued_assignment_version: None,
            identity_version: None,
            role_revision: None,
            hr_appointment_version: None,
            scope_kind: "holding".into(),
            scope_node_id: "h1".into(),
            now: 42,
        }
    }

    #[test]
    fn receipt_row_sql_binds_command_tenant_actor_operation_record() {
        assert!(RECEIPT_ROW_SQL.contains("command_id=$1"));
        assert!(RECEIPT_ROW_SQL.contains("operation=$2"));
        assert!(RECEIPT_ROW_SQL.contains("actor_id=$3"));
        assert!(RECEIPT_ROW_SQL.contains("authority_json::jsonb->>'companyId'=$4"));
        assert!(RECEIPT_ROW_SQL.contains("record_id=$5"));
    }

    #[test]
    fn fingerprint_binds_actor_company_operation_record() {
        let actor = family_actor();
        let preimage = fingerprint_preimage(&actor, EXISTING_OPERATION, &actor.company_id, "{}");
        assert!(preimage.contains("\"actor\":\"u1\""));
        assert!(preimage.contains("\"company\":\"co1\""));
        assert!(preimage.contains(
            "\"operation\":\"commerce.manufacturing-posting-setup.confirm-existing\""
        ));
        assert!(preimage.contains("\"recordId\":\"co1\""));
        let mut other = family_actor();
        other.company_id = "co2".into();
        assert_ne!(
            preimage,
            fingerprint_preimage(&other, EXISTING_OPERATION, &other.company_id, "{}")
        );
    }
}
