//! Production Support ticket-portal owner adapter.
//!
//! Runs on the caller's serializable Holding connection. Current IAM/scope is
//! rechecked here; Commercial package purposes, replay and receipt/audit/outbox
//! retention run in this adapter without importing composition modules.
use crate::adapters::support_command_receipt::{
    SupportCommandReceipt, SupportRequestHash, replay_support_receipt, retain_support_receipt,
    support_request_hash,
};
use crate::adapters::support_ticket_read::SupportReadScope;
use crate::adapters::ticket_portal::{
    acknowledgement_prior, apply_customer_acknowledgement, apply_plan, binding_for_staff,
    binding_image, current_response, customer_binding, decision_replay_proof, guard_binding_image,
    guard_customer_binding, lock_ticket_portal_sources, portal_installed,
    record_customer_projection, response_replay_proof, staff_workspace, ticket_for_staff,
    ticket_image,
};
use crate::application::ticket_portal::{
    PortalPurpose, PortalSourceImage, PriorAcknowledgement, TicketPortalPorts,
};
use crate::domain::ticket_portal::{
    PortalActor, PortalBindingRow, PortalCustomer, PortalPlan, PortalProjection, PortalResponse,
    PortalRights, PortalTicket, PortalWorkspace,
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind};
use serde_json::Value;
use sqlx::PgConnection;
use std::collections::BTreeSet;

type Error = PgTransactionError<BusinessError>;

fn business(error: Error) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => BusinessError::new(
            FailureKind::Unavailable,
            "SUPPORT_PORTAL_UNAVAILABLE",
            "Support Portal storage is temporarily unavailable.",
        ),
    }
}

fn forbidden(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Forbidden, code, message)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum SupportCapability {
    Tickets,
    Portal,
}

impl SupportCapability {
    fn package(self) -> &'static str {
        match self {
            Self::Tickets => "support",
            Self::Portal => "support-portal",
        }
    }
}

/// Production pilot modules (`productionScope.modules` in
/// `platform/catalogue/src/production-scope.ts`), copied from the PMS
/// feature-availability registry (`feature_availability.rs`).
const PILOT_MODULE_IDS: &[&str] = &[
    "organization",
    "identity_access",
    "people_payroll",
    "operations",
    "procurement",
    "inventory",
    "finance",
    "pos",
    "pms",
    "crm",
    "marketing",
    "collaboration",
];

/// Module registry ids (`platform/catalogue/src/module-registry.json`),
/// in registry order. A drift test pins this list to the JSON file.
const MODULE_REGISTRY_IDS: &[&str] = &[
    "brand",
    "commercial",
    "identity_access",
    "organization",
    "platform_administration",
    "customer_360",
    "customer_authority",
    "support",
    "finance",
    "pos",
    "sales",
    "assets",
    "inventory",
    "maintenance",
    "operations",
    "procurement",
    "quality",
    "legal",
    "people_payroll",
    "crm",
    "marketing",
    "manufacturing",
    "planning",
    "projects",
    "ecommerce",
    "benefits",
    "learning",
    "talent",
    "field_service",
    "agent",
    "collaboration",
    "pms",
    "manage_erpx",
    "catalogue",
];

/// `isReleaseModule(moduleId)`: pilot modules plus `legal`.
fn is_release_module(module_id: &str) -> bool {
    PILOT_MODULE_IDS.contains(&module_id) || module_id == "legal"
}

/// Section ids flagged `capability: true` in the module registry,
/// parsed once from the same catalogue JSON the TS `moduleRegistry`
/// loads.
fn capability_section_ids() -> &'static [String] {
    static IDS: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    IDS.get_or_init(|| {
        let value: Value = serde_json::from_str(include_str!(
            "../../../../../platform/catalogue/src/module-registry.json"
        ))
        .expect("module registry JSON must be valid");
        let mut ids = Vec::new();
        if let Some(modules) = value.as_array() {
            for module in modules {
                if let Some(sections) = module.get("sections").and_then(Value::as_array) {
                    for section in sections {
                        if section.get("capability").and_then(Value::as_bool) == Some(true)
                            && let Some(id) = section.get("id").and_then(Value::as_str)
                        {
                            ids.push(id.to_owned());
                        }
                    }
                }
            }
        }
        ids
    })
}

/// Whether the engineering bypass may apply: a registry module id or
/// a registered capability section (TS `moduleRegistry` check).
fn engineering_applies(module_id: &str) -> bool {
    MODULE_REGISTRY_IDS.contains(&module_id)
        || capability_section_ids().iter().any(|id| id == module_id)
}

fn release_artifact_version() -> &'static str {
    static VERSION: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    VERSION
        .get_or_init(|| {
            serde_json::from_str::<Value>(include_str!(
                "../../../../../platform/catalogue/src/release-artifact.json"
            ))
            .ok()
            .and_then(|value| {
                value
                    .get("softwareVersion")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
            })
            .unwrap_or_else(|| "unbuilt".to_owned())
        })
        .as_str()
}

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

/// `oasisDemoStagingEnabled(env)` from `platform/contracts/src/holding-hosts.ts`.
fn oasis_demo_staging_enabled() -> bool {
    env("ERPX_OASIS_DEMO_STAGING").as_deref() == Some("1")
        && env("ERPX_ENVIRONMENT").as_deref() == Some("staging")
        && env("ERPX_PRODUCT_ENVIRONMENT").as_deref() == Some("staging")
}

/// Isolated-engineering attestation probe. The full TS predicate also
/// binds the captured attestation fingerprint/version/manifest from
/// the gateway-local seal; the native service process carries no such
/// seal, so outside the exact simulation profile this is `FALSE`,
/// and inside it the enabled attestation row for the run decides.
/// (Owner-local port of the same probe in
/// `account_switcher_launcher_ports.rs`; the sealed-fingerprint
/// recheck stays with the platform-administration predicate owner.)
async fn engineering_verified(
    connection: &mut PgConnection,
    company_id: &str,
) -> Result<bool, BusinessError> {
    let Some(run) = env("ERPX_ENGINEERING_VERIFICATION_RUN") else {
        return Ok(false);
    };
    let profile = run.chars().count() == 12
        && run.bytes().all(|byte| byte.is_ascii_hexdigit())
        && env("ERPX_ENVIRONMENT").as_deref() == Some("local")
        && env("ERPX_BROWSER_SIMULATION_PORT").as_deref() == Some("3104")
        && (env("PORT").as_deref() == Some("3104")
            || (env("NODE_ENV").as_deref() == Some("production")
                && env("ERPX_PRODUCT_ENVIRONMENT").as_deref() == Some("development")
                && env("PORT").as_deref() == Some("3213")
                && env("ERPX_APP_ID").as_deref() == Some("service")
                && env("ERPX_APP_PORT").as_deref() == Some("3213")
                && env("HOSTNAME").as_deref() == Some("127.0.0.1")));
    if !profile {
        return Ok(false);
    }
    let row = sqlx::query(
        "SELECT 1 FROM engineering_verification_contexts WHERE company_id=$1 AND run_id=$2 \
         AND enabled AND expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint",
    )
    .bind(company_id)
    .bind(&run)
    .fetch_optional(&mut *connection)
    .await
    .map_err(|error| business(Error::from(error)))?;
    Ok(row.is_some())
}

/// Retained `active(companyId, moduleId)` read over the registered
/// `pms_rd_rollout_active` plan verbatim (positional binds).
async fn rollout_active(
    connection: &mut PgConnection,
    company_id: &str,
    module_id: &str,
) -> Result<bool, BusinessError> {
    let predicate = if release_artifact_version() == "unbuilt" {
        ROLLOUT_ACTIVE_UNBUILT.to_owned()
    } else {
        ROLLOUT_ACTIVE.replace("__PMS_RELEASE__", release_artifact_version())
    };
    let sql = format!(
        "SELECT 1 FROM company_feature_rollouts f WHERE company_id=$1 AND module_id=$2 AND {predicate}"
    );
    let row = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(company_id)
        .bind(module_id)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|error| business(Error::from(error)))?;
    Ok(row.is_some())
}

/// PMS-planned rollout-active predicates (`native_read_dynamic_sql`),
/// executed verbatim on the caller connection.
const ROLLOUT_ACTIVE: &str = r#"(CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND EXISTS(SELECT 1 FROM company_release_acceptances release
    JOIN company_legal_release_revisions revision ON revision.company_id=release.company_id
    JOIN (SELECT "company_id","status","version" FROM company_business_acceptance) setup ON setup.company_id=release.company_id
    WHERE release.company_id=f.company_id AND release.revoked_at IS NULL
    AND release.scope_version='legal-th-operations-v1' AND release.software_version='__PMS_RELEASE__'
    AND release.configuration_revision=revision.revision AND setup.status='accepted' AND setup.version=release.setup_version
    AND release.id=(SELECT latest.id FROM company_release_acceptances latest WHERE latest.company_id=release.company_id AND latest.scope_version=release.scope_version ORDER BY latest.created_at DESC,latest.id DESC LIMIT 1)
    
    AND NOT EXISTS(SELECT 1 FROM (VALUES ('legal_workflows','legal.manage'),('legal_content','legal.manage'),('legal_access','organization.manage'),('legal_documents','legal.manage'),('legal_ai','legal.manage'),('legal_release','organization.manage'),('legal_operations','organization.manage')) AS required(id,permission) WHERE NOT EXISTS(
      SELECT 1 FROM company_release_gate_reviews gate JOIN (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) reviewer ON reviewer.id=gate.assignment_id
      WHERE gate.company_id=release.company_id AND gate.release_id=release.id AND gate.criterion_id=required.id
      AND gate.state='passed' AND gate.permission=required.permission AND reviewer.user_id=gate.reviewer_id
      AND reviewer.company_id=release.company_id AND reviewer.scope_kind='holding'
      AND iam_assignment_active(reviewer.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_principal_active(reviewer.user_id,reviewer.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_role_allows(reviewer.role,reviewer.company_id,required.permission)
      AND NOT iam_same_person(gate.reviewer_id,release.requested_by,release.company_id)))) ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND EXISTS(SELECT 1 FROM company_release_acceptances release
    JOIN company_release_revisions revision ON revision.company_id=release.company_id
    JOIN (SELECT "company_id","status","version" FROM company_business_acceptance) setup ON setup.company_id=release.company_id
    WHERE release.company_id=f.company_id AND release.revoked_at IS NULL
    AND release.scope_version='thai-hotel-v1-crm-analytics' AND release.software_version='__PMS_RELEASE__'
    AND release.configuration_revision=revision.revision AND setup.status='accepted' AND setup.version=release.setup_version
    AND release.id=(SELECT latest.id FROM company_release_acceptances latest WHERE latest.company_id=release.company_id AND latest.scope_version=release.scope_version ORDER BY latest.created_at DESC,latest.id DESC LIMIT 1)
    AND (SELECT count(*) FROM (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) branch WHERE branch.company_id=release.company_id AND branch.kind='branch' AND branch.status='active')=1 AND (SELECT NOT EXISTS(SELECT 1 FROM (SELECT "id","company_id","name","base_currency","accounting_basis","status","version","created_by","created_at","updated_at" FROM finance_charts) c WHERE c.company_id=scope_company.id AND c.base_currency<>'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "company_id","chart_id","currency","receivable_account_id","payable_account_id","revenue_account_id","inventory_account_id","clearing_account_id","cogs_account_id","input_tax_account_id","output_tax_account_id","cash_account_id" FROM commerce_settings) c WHERE c.company_id=scope_company.id AND c.currency<>'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "company_id","currency" FROM pos_settings) c WHERE c.company_id=scope_company.id AND c.currency<>'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "id","company_id","branch_id","name","business_date","state","config_json","version","created_by","updated_at" FROM pms_properties) c WHERE c.company_id=scope_company.id AND c.config_json::jsonb->>'currency' IS DISTINCT FROM 'THB')
    AND NOT EXISTS(SELECT 1 FROM (SELECT "id","company_id","name","country_code","currency","frequency","timezone","calendar_json","status","created_by","created_at","updated_at","overtime_multiplier_bps","proration_method","schedule_enabled","pay_delay_days","schedule_anchor_date","schedule_version" FROM hr_pay_groups) c WHERE c.company_id=scope_company.id AND c.status='active' AND (c.country_code<>'TH' OR c.currency<>'THB'))
    FROM (SELECT release.company_id::text AS id) scope_company)
    AND NOT EXISTS(SELECT 1 FROM (VALUES ('documentation','organization.manage'),('hotel','pms.approve'),('crm_analytics','commerce.approve'),('marketing_analytics','records.write'),('restaurant','pos.approve'),('procurement','organization.manage'),('hr','people.manage'),('thai_payroll','payroll.approve'),('ai','organization.manage'),('money_access','finance.approve'),('release','organization.manage'),('operations','organization.manage'),('hotel_signoff','pms.approve'),('payroll_signoff','payroll.approve'),('finance_signoff','finance.approve')) AS required(id,permission) WHERE NOT EXISTS(
      SELECT 1 FROM company_release_gate_reviews gate JOIN (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) reviewer ON reviewer.id=gate.assignment_id
      WHERE gate.company_id=release.company_id AND gate.release_id=release.id AND gate.criterion_id=required.id
      AND gate.state='passed' AND gate.permission=required.permission AND reviewer.user_id=gate.reviewer_id
      AND reviewer.company_id=release.company_id AND reviewer.scope_kind='holding'
      AND iam_assignment_active(reviewer.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_principal_active(reviewer.user_id,reviewer.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND iam_role_allows(reviewer.role,reviewer.company_id,required.permission)
      AND NOT iam_same_person(gate.reviewer_id,release.requested_by,release.company_id)))))) END)"#;
const ROLLOUT_ACTIVE_UNBUILT: &str = r#"(CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END)"#;

/// Pure core of TS `assertProductionModuleEnabled` including the
/// adapter Oasis sales-demo branch. `engineering` is the caller's
/// read result; TS only reads it when [`engineering_applies`] holds,
/// and callers doing live reads preserve that short-circuit.
fn production_module_decision(
    environment: Option<&str>,
    module_id: &str,
    oasis_enabled: bool,
    engineering: bool,
    active: bool,
) -> Result<(), BusinessError> {
    if module_id == "sales" && oasis_enabled {
        return if active {
            Ok(())
        } else {
            Err(forbidden(
                "FEATURE_COMING_SOON",
                "This Company has not activated the Sales demo pilot",
            ))
        };
    }
    if environment != Some("production") {
        return Ok(());
    }
    if engineering_applies(module_id) && engineering {
        return Ok(());
    }
    if !is_release_module(module_id) {
        return Err(forbidden(
            "FEATURE_COMING_SOON",
            "This feature is outside the approved release scopes",
        ));
    }
    if !active {
        return Err(forbidden(
            "FEATURE_COMING_SOON",
            "This company has not activated this workflow for the pilot",
        ));
    }
    Ok(())
}

/// `assertProductionModuleEnabled` adapter order with explicit
/// environment: oasis sales branch first (active read only), then
/// env, then engineering only when it applies, then release scope,
/// then active.
async fn assert_production_module_enabled_at(
    connection: &mut PgConnection,
    company_id: &str,
    module_id: &str,
    environment: Option<&str>,
    oasis_enabled: bool,
) -> Result<(), BusinessError> {
    if module_id == "sales" && oasis_enabled {
        let active = rollout_active(connection, company_id, module_id).await?;
        return production_module_decision(environment, module_id, true, false, active);
    }
    if environment != Some("production") {
        return Ok(());
    }
    let engineering = if engineering_applies(module_id) {
        engineering_verified(connection, company_id).await?
    } else {
        false
    };
    if engineering_applies(module_id) && engineering {
        return Ok(());
    }
    if !is_release_module(module_id) {
        return production_module_decision(
            environment,
            module_id,
            oasis_enabled,
            engineering,
            false,
        );
    }
    let active = rollout_active(connection, company_id, module_id).await?;
    production_module_decision(environment, module_id, oasis_enabled, engineering, active)
}

/// Process-env `assertProductionModuleEnabled` including the Oasis
/// sales-demo branch (`NODE_ENV` and the oasis env read at call time,
/// as retained). Mirrors the PMS `assert_production_module_enabled_pg`
/// (`feature_availability_pg.rs`) for the Support portal gate.
pub async fn assert_production_module_enabled_pg(
    connection: &mut PgConnection,
    company_id: &str,
    module_id: &str,
) -> Result<(), BusinessError> {
    let environment = std::env::var("NODE_ENV").ok();
    assert_production_module_enabled_at(
        connection,
        company_id,
        module_id,
        environment.as_deref(),
        oasis_demo_staging_enabled(),
    )
    .await
}

pub struct PgTicketPortal<'a> {
    connection: &'a mut PgConnection,
    authority_json: String,
    now: i64,
}

impl<'a> PgTicketPortal<'a> {
    pub fn new(
        connection: &'a mut PgConnection,
        authority_json: impl Into<String>,
        now: i64,
    ) -> Self {
        Self {
            connection,
            authority_json: authority_json.into(),
            now,
        }
    }

    fn scope(&self, actor: &PortalActor) -> SupportReadScope {
        SupportReadScope {
            company_id: CompanyId::new(actor.company_id.clone()).expect("verified company"),
            branch_id: actor.branch_id.clone(),
            department_id: actor.department_id.clone(),
            user_id: actor.user_id.clone(),
            assignment_id: actor.assignment_id.clone(),
            role: actor.role.clone(),
            support_read: true,
            records_read: true,
            support_create: false,
            support_work: false,
            support_manage: actor.support_manage,
            commerce_read: false,
        }
    }

    async fn active_assignment(
        &mut self,
        actor: &PortalActor,
        permission: &'static str,
    ) -> Result<bool, BusinessError> {
        let sql = format!(
            "SELECT 1 FROM assignments a WHERE a.id=$1 AND a.user_id=$2 \
             AND a.company_id=$3 \
             AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) \
             AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) \
             AND iam_role_allows(a.role,a.company_id,'{permission}') \
             AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=$4) \
               OR (a.scope_kind='department' AND a.scope_node_id=$5))"
        );
        sqlx::query_scalar::<_, i32>(sqlx::AssertSqlSafe(sql))
            .bind(&actor.assignment_id)
            .bind(&actor.user_id)
            .bind(&actor.company_id)
            .bind(actor.branch_id.as_deref())
            .bind(actor.department_id.as_deref())
            .fetch_optional(&mut *self.connection)
            .await
            .map(|row| row.is_some())
            .map_err(Error::from)
            .map_err(business)
    }

    async fn package_allowed(
        &mut self,
        company_id: &str,
        capability: SupportCapability,
        purpose: PortalPurpose,
    ) -> Result<bool, BusinessError> {
        let package = capability.package();
        let dependency = if capability == SupportCapability::Portal {
            "AND EXISTS(SELECT 1 FROM sources parent WHERE parent.package_id='support' AND parent.package_version=1)"
        } else {
            ""
        };
        let sql = match purpose {
            PortalPurpose::NewWork => format!(
                "WITH sources AS (SELECT package_id,package_version FROM company_package_grants \
                 WHERE company_id=$1 AND starts_at<=$2 AND state='active' \
                   AND (ends_at IS NULL OR ends_at>$2)) \
                 SELECT EXISTS(SELECT 1 FROM sources purchase \
                   WHERE purchase.package_id=$3 AND purchase.package_version=1 {dependency})"
            ),
            PortalPurpose::SettleExisting => format!(
                "WITH sources AS (SELECT package_id,package_version FROM company_package_grants \
                 WHERE company_id=$1 AND starts_at<=$2 AND state<>'inactive') \
                 SELECT EXISTS(SELECT 1 FROM sources purchase \
                   WHERE purchase.package_id=$3 AND purchase.package_version=1 {dependency})"
            ),
            PortalPurpose::History => format!(
                "WITH sources AS (SELECT package_id,package_version FROM company_package_grants \
                 WHERE company_id=$1 AND starts_at<=$2 AND state<>'inactive' \
                 UNION SELECT package_id,package_version FROM company_package_history_rights \
                 WHERE company_id=$1 AND retained_at<=$2 AND retained_at>=0 \
                   AND retained_at<=9007199254740991 AND source_grant_version>0 \
                   AND source_event_id<>'') \
                 SELECT EXISTS(SELECT 1 FROM sources purchase \
                   WHERE purchase.package_id=$3 AND purchase.package_version=1 {dependency})"
            ),
        };
        sqlx::query_scalar::<_, bool>(sqlx::AssertSqlSafe(sql))
            .bind(company_id)
            .bind(self.now)
            .bind(package)
            .fetch_one(&mut *self.connection)
            .await
            .map_err(Error::from)
            .map_err(business)
    }

    async fn require_capability(
        &mut self,
        company_id: &str,
        purpose: PortalPurpose,
    ) -> Result<(), BusinessError> {
        for capability in [SupportCapability::Tickets, SupportCapability::Portal] {
            if !self
                .package_allowed(company_id, capability, purpose)
                .await?
            {
                return Err(forbidden(
                    "PACKAGE_REQUIRED",
                    "The Company purchase does not permit this Support Portal capability.",
                ));
            }
        }
        Ok(())
    }

    async fn enforce_staff(
        &mut self,
        actor: &PortalActor,
        manage: bool,
    ) -> Result<(), BusinessError> {
        if !self.active_assignment(actor, "support.read").await? {
            return Err(forbidden(
                "SUPPORT_READ_REQUIRED",
                "Support read access is required.",
            ));
        }
        if manage && !self.active_assignment(actor, "support.manage").await? {
            return Err(forbidden(
                "SUPPORT_MANAGE_REQUIRED",
                "A current Support manager is required.",
            ));
        }
        Ok(())
    }

    pub async fn lock_sources(&mut self) -> Result<(), BusinessError> {
        lock_ticket_portal_sources(self.connection)
            .await
            .map_err(business)
    }

    pub async fn staff_workspace(
        &mut self,
        actor: &PortalActor,
        ticket_id: Option<&str>,
        binding_id: Option<&str>,
        rights: &PortalRights,
    ) -> Result<PortalWorkspace, BusinessError> {
        self.enforce_staff(actor, false).await?;
        self.require_capability(&actor.company_id, PortalPurpose::History)
            .await?;
        let scope = self.scope(actor);
        staff_workspace(
            self.connection,
            &scope,
            actor,
            ticket_id,
            binding_id,
            rights,
            self.now,
        )
        .await
        .map_err(business)
    }

    pub async fn projection(
        &mut self,
        customer: &PortalCustomer,
    ) -> Result<PortalProjection, BusinessError> {
        let companies: Vec<String> = sqlx::query_scalar(
            "SELECT DISTINCT company_id FROM support_ticket_portal_bindings \
             WHERE email=$1 AND status='approved' AND expires_at>$2",
        )
        .bind(customer.normalized_email())
        .bind(self.now)
        .fetch_all(&mut *self.connection)
        .await
        .map_err(Error::from)
        .map_err(business)?;
        let mut allowed = BTreeSet::new();
        for company in companies {
            if self
                .package_allowed(&company, SupportCapability::Tickets, PortalPurpose::History)
                .await?
                && self
                    .package_allowed(&company, SupportCapability::Portal, PortalPurpose::History)
                    .await?
            {
                allowed.insert(company);
            }
        }
        record_customer_projection(self.connection, customer, self.now, |company| {
            allowed.contains(company)
        })
        .await
        .map_err(business)
    }

    pub async fn acknowledgement(
        &mut self,
        customer: &PortalCustomer,
        id: &str,
        raw: &Value,
        key: &str,
    ) -> Result<Value, BusinessError> {
        crate::application::ticket_portal::acknowledge(self, customer, id, raw, key).await
    }

    fn request_hash(
        &self,
        actor: &PortalActor,
        operation: &str,
        record_id: &str,
        input: &Value,
    ) -> String {
        support_request_hash(&SupportRequestHash {
            actor_id: &actor.user_id,
            assignment_id: &actor.assignment_id,
            role: &actor.role,
            company_id: &actor.company_id,
            branch_id: actor.branch_id.as_deref(),
            department_id: actor.department_id.as_deref(),
            operation,
            record_id,
            input,
        })
    }
}

impl TicketPortalPorts for PgTicketPortal<'_> {
    fn now(&self) -> i64 {
        self.now
    }

    async fn authorize_staff(
        &mut self,
        actor: &PortalActor,
        manage: bool,
    ) -> Result<(), BusinessError> {
        self.enforce_staff(actor, manage).await
    }

    async fn authorize_capability(
        &mut self,
        company_id: &str,
        purpose: PortalPurpose,
    ) -> Result<(), BusinessError> {
        self.require_capability(company_id, purpose).await
    }

    async fn rights(&mut self, actor: &PortalActor) -> Result<PortalRights, BusinessError> {
        let tickets_new = self
            .package_allowed(
                &actor.company_id,
                SupportCapability::Tickets,
                PortalPurpose::NewWork,
            )
            .await?;
        let portal_new = self
            .package_allowed(
                &actor.company_id,
                SupportCapability::Portal,
                PortalPurpose::NewWork,
            )
            .await?;
        let tickets_settle = self
            .package_allowed(
                &actor.company_id,
                SupportCapability::Tickets,
                PortalPurpose::SettleExisting,
            )
            .await?;
        let portal_settle = self
            .package_allowed(
                &actor.company_id,
                SupportCapability::Portal,
                PortalPurpose::SettleExisting,
            )
            .await?;
        Ok(PortalRights {
            new_work: tickets_new && portal_new,
            settle_existing: tickets_settle && portal_settle,
        })
    }

    async fn installed(&mut self) -> Result<bool, BusinessError> {
        portal_installed(self.connection).await.map_err(business)
    }

    async fn replay(
        &mut self,
        actor: &PortalActor,
        key: &str,
        operation: &str,
        record_id: &str,
        input: &Value,
    ) -> Result<Option<Value>, BusinessError> {
        let hash = self.request_hash(actor, operation, record_id, input);
        replay_support_receipt(
            self.connection,
            key,
            operation,
            &actor.user_id,
            record_id,
            &hash,
        )
        .await
        .map_err(business)
    }

    async fn replay_proof(
        &mut self,
        actor: &PortalActor,
        key: &str,
        binding_id: &str,
        action: &str,
        result: &Value,
    ) -> Result<(), BusinessError> {
        if action == "respond" {
            response_replay_proof(self.connection, actor, binding_id, key, result)
                .await
                .map_err(business)
        } else {
            decision_replay_proof(self.connection, actor, binding_id, key, action, result)
                .await
                .map_err(business)
        }
    }

    async fn ticket(
        &mut self,
        actor: &PortalActor,
        id: &str,
    ) -> Result<PortalTicket, BusinessError> {
        let scope = self.scope(actor);
        ticket_for_staff(self.connection, &scope, id)
            .await
            .map_err(business)?
            .ok_or_else(|| {
                BusinessError::new(
                    FailureKind::NotFound,
                    "SUPPORT_PORTAL_TICKET_NOT_FOUND",
                    "Support ticket is unavailable.",
                )
            })
    }

    async fn binding(
        &mut self,
        actor: &PortalActor,
        id: &str,
    ) -> Result<Option<PortalBindingRow>, BusinessError> {
        let scope = self.scope(actor);
        binding_for_staff(self.connection, &scope, id)
            .await
            .map_err(business)
    }

    async fn current_response(
        &mut self,
        binding_id: &str,
    ) -> Result<Option<PortalResponse>, BusinessError> {
        current_response(self.connection, binding_id)
            .await
            .map_err(business)
    }

    async fn snapshot(
        &mut self,
        binding_ids: &[String],
        ticket_id: Option<&str>,
    ) -> Result<PortalSourceImage, BusinessError> {
        let bindings = binding_image(self.connection, binding_ids)
            .await
            .map_err(business)?;
        let ticket = match ticket_id {
            Some(ticket_id) => ticket_image(self.connection, ticket_id)
                .await
                .map_err(business)?,
            None => None,
        };
        Ok(PortalSourceImage { bindings, ticket })
    }

    async fn apply(
        &mut self,
        actor: &PortalActor,
        key: &str,
        operation: &str,
        plan: &PortalPlan,
        input: &Value,
        result: &Value,
    ) -> Result<(), BusinessError> {
        let (record_id, version, state) = match plan {
            PortalPlan::Prepare {
                binding, result, ..
            } => (binding.id.as_str(), result.version, "draft"),
            PortalPlan::Decide { event, result, .. } => (
                event.binding_id.as_str(),
                result.version,
                result.status.as_str(),
            ),
            PortalPlan::Respond {
                response, result, ..
            } => (response.binding_id.as_str(), result.version, "published"),
            PortalPlan::Acknowledge { .. } => {
                return apply_customer_acknowledgement(self.connection, plan)
                    .await
                    .map_err(business);
            }
        };
        apply_plan(self.connection, actor, plan)
            .await
            .map_err(business)?;
        let receipt = SupportCommandReceipt {
            key,
            actor_id: &actor.user_id,
            assignment_id: &actor.assignment_id,
            role: &actor.role,
            company_id: &actor.company_id,
            branch_id: actor.branch_id.as_deref(),
            department_id: actor.department_id.as_deref(),
            operation,
            record_id,
            record_type: "support_ticket_portal",
            aggregate_type: "support_ticket_portal",
            version,
            state,
            input,
            result,
            authority_json: &self.authority_json,
            created_at: self.now,
        };
        retain_support_receipt(self.connection, &receipt)
            .await
            .map_err(business)
    }

    async fn guard(
        &mut self,
        actor: &PortalActor,
        binding_ids: &[String],
        ticket_id: Option<&str>,
        purpose: PortalPurpose,
        expected: &PortalSourceImage,
    ) -> Result<(), BusinessError> {
        self.enforce_staff(actor, true).await?;
        self.require_capability(&actor.company_id, purpose).await?;
        let scope = self.scope(actor);
        for binding_id in binding_ids {
            if binding_for_staff(self.connection, &scope, binding_id)
                .await
                .map_err(business)?
                .is_none()
            {
                return Err(BusinessError::new(
                    FailureKind::Conflict,
                    "SUPPORT_PORTAL_SOURCE_CHANGED",
                    "The original ticket or verified customer access changed before completion.",
                ));
            }
        }
        guard_binding_image(
            self.connection,
            binding_ids,
            ticket_id,
            &(expected.bindings.clone(), expected.ticket.clone()),
        )
        .await
        .map_err(business)
    }

    async fn customer_binding(
        &mut self,
        customer: &PortalCustomer,
        id: &str,
    ) -> Result<PortalBindingRow, BusinessError> {
        let binding = customer_binding(self.connection, customer, id, self.now)
            .await
            .map_err(business)?;
        self.require_capability(&binding.company_id, PortalPurpose::History)
            .await?;
        assert_production_module_enabled_pg(self.connection, &binding.company_id, "support")
            .await?;
        Ok(binding)
    }

    async fn acknowledgement_prior(
        &mut self,
        key: &str,
    ) -> Result<Option<PriorAcknowledgement>, BusinessError> {
        acknowledgement_prior(self.connection, key)
            .await
            .map_err(business)
            .map(|value| {
                value.map(
                    |(binding_id, user_id, request_hash, result)| PriorAcknowledgement {
                        binding_id,
                        user_id,
                        request_hash,
                        result,
                    },
                )
            })
    }

    async fn apply_acknowledgement(
        &mut self,
        _customer: &PortalCustomer,
        _key: &str,
        plan: &PortalPlan,
        _input: &Value,
        _result: &Value,
    ) -> Result<(), BusinessError> {
        apply_customer_acknowledgement(self.connection, plan)
            .await
            .map_err(business)
    }

    async fn guard_acknowledgement(
        &mut self,
        customer: &PortalCustomer,
        binding_id: &str,
        response_id: &str,
    ) -> Result<(), BusinessError> {
        guard_customer_binding(self.connection, customer, binding_id, response_id, self.now)
            .await
            .map_err(business)
    }
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::fixture;
    use super::*;
    use erpx_platform_runtime_server::public::postgres::{
        DatabasePool, MigrationTrack, load_migrations, migrate_database,
    };
    use sqlx::Connection;

    #[test]
    fn support_portal_requires_both_package_capabilities() {
        assert_eq!(SupportCapability::Tickets.package(), "support");
        assert_eq!(SupportCapability::Portal.package(), "support-portal");
    }

    fn decision(
        environment: Option<&str>,
        module_id: &str,
        oasis_enabled: bool,
        engineering: bool,
        active: bool,
    ) -> Result<(), BusinessError> {
        production_module_decision(environment, module_id, oasis_enabled, engineering, active)
    }

    #[test]
    fn production_module_non_production_admits_every_module() {
        for module in ["support", "finance", "sales", "nope"] {
            assert_eq!(
                decision(None, module, false, false, false),
                Ok(()),
                "{module}"
            );
            assert_eq!(
                decision(Some("development"), module, false, false, false),
                Ok(()),
                "{module}"
            );
        }
    }

    #[test]
    fn production_module_engineering_bypasses_registered_support() {
        // `support` is a registered module outside the release scopes:
        // only the engineering bypass admits it in production.
        assert_eq!(
            decision(Some("production"), "support", false, true, false),
            Ok(())
        );
        assert_eq!(
            decision(Some("production"), "finance", false, true, false),
            Ok(())
        );
    }

    #[test]
    fn production_module_support_outside_release_scopes_when_not_engineering() {
        let error = decision(Some("production"), "support", false, false, true).unwrap_err();
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "FEATURE_COMING_SOON");
        assert_eq!(
            error.message,
            "This feature is outside the approved release scopes"
        );
    }

    #[test]
    fn production_module_unknown_module_outside_release_scopes() {
        // Unknown ids never take the engineering bypass and are not
        // release modules, even with an active row or engineering.
        for engineering in [false, true] {
            let error = decision(Some("production"), "nope", false, engineering, true).unwrap_err();
            assert_eq!(error.kind, FailureKind::Forbidden);
            assert_eq!(error.code, "FEATURE_COMING_SOON");
            assert_eq!(
                error.message,
                "This feature is outside the approved release scopes"
            );
        }
    }

    #[test]
    fn production_module_release_enabled_and_disabled() {
        assert_eq!(
            decision(Some("production"), "finance", false, false, true),
            Ok(())
        );
        assert_eq!(
            decision(Some("production"), "legal", false, false, true),
            Ok(())
        );
        let error = decision(Some("production"), "finance", false, false, false).unwrap_err();
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "FEATURE_COMING_SOON");
        assert_eq!(
            error.message,
            "This company has not activated this workflow for the pilot"
        );
    }

    #[test]
    fn production_module_oasis_sales_branch_precedes_environment() {
        // Oasis staging: only the active rollout row is consulted,
        // before any production check.
        assert_eq!(decision(None, "sales", true, false, true), Ok(()));
        let error = decision(None, "sales", true, false, false).unwrap_err();
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "FEATURE_COMING_SOON");
        assert_eq!(
            error.message,
            "This Company has not activated the Sales demo pilot"
        );
        // Without the oasis branch, `sales` is outside the release scopes.
        let error = decision(Some("production"), "sales", false, false, true).unwrap_err();
        assert_eq!(
            error.message,
            "This feature is outside the approved release scopes"
        );
    }

    #[test]
    fn registry_ids_match_the_catalogue_json() {
        let value: Value = serde_json::from_str(include_str!(
            "../../../../../platform/catalogue/src/module-registry.json"
        ))
        .unwrap();
        let ids: Vec<&str> = value
            .as_array()
            .unwrap()
            .iter()
            .map(|module| module["id"].as_str().unwrap())
            .collect();
        assert_eq!(ids.as_slice(), MODULE_REGISTRY_IDS);
        assert!(!is_release_module("support"));
        assert!(is_release_module("finance"));
        assert!(is_release_module("legal"));
        assert!(!is_release_module("nope"));
    }

    #[test]
    fn rollout_sql_plan_texts_are_pms_byte_exact() {
        assert_eq!(
            ROLLOUT_ACTIVE_UNBUILT,
            "(CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END)"
        );
        assert_eq!(ROLLOUT_ACTIVE.len(), 6494);
        assert_eq!(ROLLOUT_ACTIVE.matches("__PMS_RELEASE__").count(), 2);
        assert!(ROLLOUT_ACTIVE.starts_with("(CASE WHEN f.module_id='legal' THEN"));
        assert!(ROLLOUT_ACTIVE.ends_with("END)"));
    }

    const COMPANY: &str = "company";

    async fn setup(pool: &DatabasePool) {
        let root =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
        let files = load_migrations(root, MigrationTrack::HoldingWrite)
            .await
            .unwrap();
        migrate_database(pool, MigrationTrack::HoldingWrite, &files)
            .await
            .unwrap();
        // Unbuilt artifact in this checkout: only `pilot` rollouts are
        // active, so finance=pilot is the enabled row.
        sqlx::raw_sql(
            "INSERT INTO company_feature_rollouts(company_id,module_id,rollout_state,version,reason,changed_by,changed_at) VALUES \
             ('company','finance','pilot',1,'fixture','fixture',0),\
             ('company','support','pilot',1,'fixture','fixture',0)",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn production_module_pg_reads_rollout_rows() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection.begin().await.unwrap();

            // Enabled: pilot rollout admits the release module.
            assert_production_module_enabled_at(
                &mut transaction,
                COMPANY,
                "finance",
                Some("production"),
                false,
            )
            .await
            .unwrap();
            // Disabled: no rollout row refuses NOT_ACTIVATED.
            let error = assert_production_module_enabled_at(
                &mut transaction,
                COMPANY,
                "pos",
                Some("production"),
                false,
            )
            .await
            .unwrap_err();
            assert_eq!(error.kind, FailureKind::Forbidden);
            assert_eq!(error.code, "FEATURE_COMING_SOON");
            assert_eq!(
                error.message,
                "This company has not activated this workflow for the pilot"
            );
            // Registered non-release `support` (pilot row present, no
            // engineering env in the test process): outside scopes.
            let error = assert_production_module_enabled_at(
                &mut transaction,
                COMPANY,
                "support",
                Some("production"),
                false,
            )
            .await
            .unwrap_err();
            assert_eq!(error.code, "FEATURE_COMING_SOON");
            assert_eq!(
                error.message,
                "This feature is outside the approved release scopes"
            );
            // Unknown module: outside scopes, no bypass.
            let error = assert_production_module_enabled_at(
                &mut transaction,
                COMPANY,
                "nope",
                Some("production"),
                false,
            )
            .await
            .unwrap_err();
            assert_eq!(error.code, "FEATURE_COMING_SOON");
            assert_eq!(
                error.message,
                "This feature is outside the approved release scopes"
            );
            // Non-production short-circuits before any read.
            assert_production_module_enabled_at(&mut transaction, COMPANY, "pos", None, false)
                .await
                .unwrap();
        })
        .await;
    }
}
