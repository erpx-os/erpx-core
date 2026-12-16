//! Ports and orchestration for the lifecycle extras family
//! (`saveHoldingTemplate`, `adoptHoldingTemplate`, `previewPackage`
//! / `savePackage`, `bindPositionPackage`, `requestLifecycleAccess`,
//! `prepareFinalPay`). Owner Pg reads and one-transaction staged
//! commits live in `postgres`; the Identity-Access template
//! attributes service, IAM grant validation/review proposal, fresh
//! MFA, lifecycle readiness preview and Thai statutory pack
//! selection stay composition ports. This slice fails closed
//! without its ports and never falls back to TS. The retained
//! `iamCommand` envelope is replicated as replay + one-transaction
//! ledger commits (thin-actor hash caveat as in the landed writes
//! slice), and the people-purchase boundary remains
//! composition-owned.

use super::domain::{
    ADOPT_MESSAGE, AdoptInput, AdoptResult, AttrRow, BindInput, BindPreviewResult, BindResult,
    CaseRow, EngagementRow, ExtrasActor, FinalPayInput, FinalPayResult, FinalPayTaskRow,
    ImpactPerson, ImpactPosition, OP_FINAL_PAY, OP_PACKAGE_DRAFT, OP_PACKAGE_PUBLISH,
    OP_POSITION_BIND, OP_POSITION_PREVIEW, OP_REQUEST_ACCESS, OP_TEMPLATE_ADOPT,
    OP_TEMPLATE_PUBLISH, PackageCurrent, PackageDefinition, PackageInput, PackagePreviewResult,
    PublishInput, PublishResult, RequestAccessResult, SavePackageResult, SettingsRow, TemplateRow,
    ThaiPackRow, access_grant_json, adopt_input_json, bind_input_json, err, field_config_json,
    final_pay_input_json, package_command_input_json, package_computers, people_changed,
    publish_input_json, request_hash, require_holding, require_package_gate, require_permission,
    template_definition_json, template_stamp, unavailable, visible,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::{future::Future, pin::Pin, sync::Arc};

pub type ExtrasFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Owner reads on the holding pool (people-payroll read plans plus
/// the Identity-Access review-case probe renumbered owner-side).
#[allow(clippy::too_many_arguments)]
pub trait ExtrasReads: Send + Sync {
    fn adoption_template<'a>(
        &'a self,
        template_id: &'a str,
        holding_id: &'a str,
    ) -> ExtrasFuture<'a, Option<TemplateRow>>;
    fn settings_row<'a>(&'a self, company_id: &'a str) -> ExtrasFuture<'a, Option<SettingsRow>>;
    fn impact_positions<'a>(
        &'a self,
        company_id: &'a str,
        package_id: &'a str,
    ) -> ExtrasFuture<'a, Vec<ImpactPosition>>;
    fn impact_people<'a>(
        &'a self,
        company_id: &'a str,
        package_id: &'a str,
    ) -> ExtrasFuture<'a, Vec<ImpactPerson>>;
    fn impact_snapshot_definitions<'a>(
        &'a self,
        company_id: &'a str,
        package_id: &'a str,
    ) -> ExtrasFuture<'a, Vec<PackageDefinition>>;
    fn preview_package_current<'a>(
        &'a self,
        company_id: &'a str,
        package_id: &'a str,
    ) -> ExtrasFuture<'a, Option<PackageCurrent>>;
    fn case_row<'a>(
        &'a self,
        company_id: &'a str,
        case_id: &'a str,
    ) -> ExtrasFuture<'a, Option<CaseRow>>;
    /// Identity `pc_lifecycle_review_case_probe` projection.
    fn reviews_requested<'a>(
        &'a self,
        company_id: &'a str,
        case_id: &'a str,
    ) -> ExtrasFuture<'a, bool>;
    fn engagement_row<'a>(
        &'a self,
        engagement_id: &'a str,
        person_id: &'a str,
        company_id: &'a str,
    ) -> ExtrasFuture<'a, Option<EngagementRow>>;
    fn revision_definition<'a>(
        &'a self,
        company_id: &'a str,
        package_id: Option<&'a str>,
        revision: Option<i64>,
    ) -> ExtrasFuture<'a, Option<PackageDefinition>>;
    fn linked_accounts<'a>(
        &'a self,
        company_id: &'a str,
        person_id: &'a str,
        definition: &'a PackageDefinition,
    ) -> ExtrasFuture<'a, Vec<String>>;
    fn final_pay_task<'a>(
        &'a self,
        task_id: &'a str,
        company_id: &'a str,
    ) -> ExtrasFuture<'a, Option<FinalPayTaskRow>>;
}

/// Identity-Access `peopleTemplateAttributes` port (composition
/// binds the native lane-12 reads and identity writes).
pub trait TemplateAttributesPort: Send + Sync {
    fn attributes<'a>(&'a self, company_id: &'a str) -> ExtrasFuture<'a, Vec<AttrRow>>;
    fn active_role<'a>(&'a self, company_id: &'a str, role: &'a str) -> ExtrasFuture<'a, bool>;
    fn group_references<'a>(&'a self, company_id: &'a str, value: &'a str)
    -> ExtrasFuture<'a, i64>;
    fn upsert_attribute<'a>(
        &'a self,
        company_id: &'a str,
        id: &'a str,
        config_json: &'a str,
    ) -> ExtrasFuture<'a, ()>;
    fn attribute_history<'a>(
        &'a self,
        company_id: &'a str,
        id: &'a str,
        version: i64,
        config_json: &'a str,
        now_ms: i64,
    ) -> ExtrasFuture<'a, ()>;
}

/// IAM grant validation + review proposal port (composition binds
/// `validateIamGrant` / `proposeIamReview`).
pub trait IamReviewPort: Send + Sync {
    fn validate_grant<'a>(&'a self, grant_json: &'a str) -> ExtrasFuture<'a, ()>;
    fn propose_review<'a>(
        &'a self,
        kind: &'a str,
        payload_json: &'a str,
        title: &'a str,
    ) -> ExtrasFuture<'a, String>;
}

/// Fresh-MFA gate port (composition binds `requireFreshMfa`).
pub trait FreshMfaPort: Send + Sync {
    fn require_fresh<'a>(&'a self, actor: &'a ExtrasActor) -> ExtrasFuture<'a, ()>;
}

/// Lifecycle readiness preview result (retained `previewLifecycle`
/// verdict the request-access mutation consumes).
#[derive(Clone, Debug, PartialEq)]
pub struct Readiness {
    pub ready: bool,
    pub blockers: Vec<String>,
}

/// Readiness port (composition binds the lifecycle-cases preview).
pub trait LifecycleReadinessPort: Send + Sync {
    fn preview<'a>(
        &'a self,
        actor: &'a ExtrasActor,
        definition_json: &'a str,
        now_ms: i64,
    ) -> ExtrasFuture<'a, Readiness>;
}

/// Thai statutory pack selection port (composition binds
/// `thaiPackForRun` on the run-shaped final-pay context).
pub trait ThaiPackPort: Send + Sync {
    #[allow(clippy::too_many_arguments)]
    fn select<'a>(
        &'a self,
        company_id: &'a str,
        pay_group_id: &'a str,
        country_pack_id: &'a str,
        pay_date: &'a str,
        currency: &'a str,
    ) -> ExtrasFuture<'a, ThaiPackRow>;
}

/// One grant row the request-access commit inserts.
#[derive(Clone, Debug, PartialEq)]
pub struct GrantPlan {
    pub grant_id: String,
    pub user_id: String,
    pub index: i64,
    pub grant_json: String,
    pub review_id: String,
}

/// Evaluated request-access bundle for the Pg unit.
#[derive(Clone, Debug)]
pub struct RequestAccessPlan {
    pub case: CaseRow,
    pub grants: Vec<GrantPlan>,
    pub result: RequestAccessResult,
}

/// Bind commit outcome (preview result or bound version).
#[derive(Clone, Debug, PartialEq)]
pub enum BindOutcome {
    Preview(BindPreviewResult),
    Bound(BindResult),
}

/// Replay reads + one-transaction staged commits. Implemented by
/// `postgres::PgLifecycleExtras`.
#[allow(clippy::too_many_arguments)]
pub trait ExtrasUnit: Send + Sync {
    fn replay_publish<'a>(
        &'a self,
        key: &'a str,
        hash: &str,
    ) -> ExtrasFuture<'a, Option<PublishResult>>;
    fn commit_publish<'a>(
        &'a self,
        actor: &'a ExtrasActor,
        input: &'a PublishInput,
        template_id: &'a str,
        key: &'a str,
        now_ms: i64,
    ) -> ExtrasFuture<'a, PublishResult>;
    fn replay_adopt<'a>(
        &'a self,
        key: &'a str,
        hash: &str,
    ) -> ExtrasFuture<'a, Option<AdoptResult>>;
    fn commit_adopt<'a>(
        &'a self,
        actor: &'a ExtrasActor,
        company_id: &'a str,
        template: &'a TemplateRow,
        definition_json: &'a str,
        next_settings_json: &'a str,
        result: &'a AdoptResult,
        hash: &str,
        key: &'a str,
        now_ms: i64,
    ) -> ExtrasFuture<'a, AdoptResult>;
    fn replay_package<'a>(
        &'a self,
        key: &'a str,
        hash: &str,
    ) -> ExtrasFuture<'a, Option<SavePackageResult>>;
    fn commit_package<'a>(
        &'a self,
        actor: &'a ExtrasActor,
        input: &'a PackageInput,
        package_id: &'a str,
        publish: bool,
        token: Option<&'a str>,
        hash: &str,
        key: &'a str,
        now_ms: i64,
    ) -> ExtrasFuture<'a, SavePackageResult>;
    fn replay_bind<'a>(
        &'a self,
        key: &'a str,
        hash: &str,
        preview_only: bool,
    ) -> ExtrasFuture<'a, Option<BindOutcome>>;
    fn commit_bind<'a>(
        &'a self,
        actor: &'a ExtrasActor,
        input: &'a BindInput,
        preview_only: bool,
        key: &'a str,
        now_ms: i64,
    ) -> ExtrasFuture<'a, BindOutcome>;
    fn replay_request<'a>(
        &'a self,
        key: &'a str,
        hash: &str,
    ) -> ExtrasFuture<'a, Option<RequestAccessResult>>;
    fn commit_request<'a>(
        &'a self,
        actor: &'a ExtrasActor,
        plan: &'a RequestAccessPlan,
        key: &'a str,
        now_ms: i64,
    ) -> ExtrasFuture<'a, RequestAccessResult>;
    fn replay_final_pay<'a>(
        &'a self,
        key: &'a str,
        hash: &str,
    ) -> ExtrasFuture<'a, Option<FinalPayResult>>;
    fn commit_final_pay<'a>(
        &'a self,
        actor: &'a ExtrasActor,
        input: &'a FinalPayInput,
        task: &'a FinalPayTaskRow,
        pack: Option<&'a ThaiPackRow>,
        key: &'a str,
        now_ms: i64,
    ) -> ExtrasFuture<'a, FinalPayResult>;
}

pub struct ExtrasPorts {
    pub reads: Arc<dyn ExtrasReads>,
    pub unit: Arc<dyn ExtrasUnit>,
    pub attrs: Arc<dyn TemplateAttributesPort>,
    pub iam: Arc<dyn IamReviewPort>,
    pub mfa: Arc<dyn FreshMfaPort>,
    pub readiness: Arc<dyn LifecycleReadinessPort>,
    pub thai: Arc<dyn ThaiPackPort>,
}

fn template_changed(message: &'static str) -> BusinessError {
    err(FailureKind::Conflict, "TEMPLATE_CHANGED", message)
}

/// Retained order: scope, `iam.roles.manage` command gate, replay,
/// staged commit. The template id is generated inside the retained
/// command run; it is minted here so the ledger record binds it.
pub async fn publish_template(
    ports: &ExtrasPorts,
    actor: &ExtrasActor,
    input: &PublishInput,
    key: &str,
    now_ms: i64,
) -> Result<PublishResult, BusinessError> {
    require_holding(actor)?;
    require_permission(actor, "iam.roles.manage")?;
    let template_id = input
        .id
        .clone()
        .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    let hash = request_hash(
        actor,
        OP_TEMPLATE_PUBLISH,
        &template_id,
        &publish_input_json(input),
    );
    if let Some(prior) = ports.unit.replay_publish(key, &hash).await? {
        return Ok(prior);
    }
    ports
        .unit
        .commit_publish(actor, input, &template_id, key, now_ms)
        .await
}

struct AdoptFacts {
    template: TemplateRow,
    definition: super::domain::TemplateDefinition,
    settings: Option<SettingsRow>,
    attributes: Vec<AttrRow>,
    stamp: String,
}

/// Shared adopt/preview reads and stamp (retained order).
async fn adopt_facts(
    ports: &ExtrasPorts,
    actor: &ExtrasActor,
    input: &AdoptInput,
) -> Result<AdoptFacts, BusinessError> {
    let holding_id = require_holding(actor)?.to_owned();
    let template = ports
        .reads
        .adoption_template(&input.template_id, &holding_id)
        .await?
        .filter(|row| row.version == input.revision)
        .ok_or_else(|| template_changed("Choose the current Holding template revision."))?;
    let stored: Value =
        serde_json::from_str(&template.definition_text).map_err(|_| unavailable())?;
    let definition = super::domain::parse_template_definition(&stored).ok_or_else(|| {
        err(
            FailureKind::InvalidInput,
            "VALIDATION_FAILED",
            "Provide valid field options and access rules.",
        )
    })?;
    if !definition.attributes.is_empty() {
        require_permission(actor, "iam.roles.manage")?;
    }
    let settings = ports.reads.settings_row(&actor.company_id).await?;
    let attributes = ports.attrs.attributes(&actor.company_id).await?;
    let stamp = template_stamp(&template, settings.as_ref(), &attributes);
    Ok(AdoptFacts {
        template,
        definition,
        settings,
        attributes,
        stamp,
    })
}

fn adopt_result(facts: &AdoptFacts) -> AdoptResult {
    AdoptResult {
        preview_token: facts.stamp.clone(),
        onboarding_tasks: facts.definition.onboarding_tasks.clone(),
        offboarding_tasks: facts.definition.offboarding_tasks.clone(),
        attributes: facts
            .definition
            .attributes
            .iter()
            .map(|field| field.label.clone())
            .collect(),
        message: ADOPT_MESSAGE.to_owned(),
    }
}

/// Retained `adoptHoldingTemplate(preview=true)` (repeatable-read
/// preview unit; no ledger write).
pub async fn preview_template(
    ports: &ExtrasPorts,
    actor: &ExtrasActor,
    input: &AdoptInput,
) -> Result<AdoptResult, BusinessError> {
    require_holding(actor)?;
    require_permission(actor, "organization.manage")?;
    let facts = adopt_facts(ports, actor, input).await?;
    Ok(adopt_result(&facts))
}

fn old_field_parts(row: &AttrRow) -> Result<(String, String, Vec<String>), BusinessError> {
    let value: Value = serde_json::from_str(&row.definition_text).map_err(|_| unavailable())?;
    let text = |key: &str| {
        value
            .get(key)
            .and_then(Value::as_str)
            .map(ToOwned::to_owned)
            .ok_or_else(unavailable)
    };
    let options = value
        .get("options")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(ToOwned::to_owned)
                .collect::<Vec<String>>()
        })
        .ok_or_else(unavailable)?;
    Ok((text("type")?, text("target")?, options))
}

/// Retained `adoptHoldingTemplate(preview=false)`: scope + command
/// gate, replay, field reconciliation (attribute writes via the
/// identity port, interleaved per field as retained), then the
/// settings/adoption staged commit.
#[allow(clippy::too_many_arguments)]
pub async fn adopt_template(
    ports: &ExtrasPorts,
    actor: &ExtrasActor,
    input: &AdoptInput,
    key: &str,
    now_ms: i64,
) -> Result<AdoptResult, BusinessError> {
    require_holding(actor)?;
    require_permission(actor, "organization.manage")?;
    let hash = request_hash(
        actor,
        OP_TEMPLATE_ADOPT,
        &input.template_id,
        &adopt_input_json(input),
    );
    if let Some(prior) = ports.unit.replay_adopt(key, &hash).await? {
        return Ok(prior);
    }
    let facts = adopt_facts(ports, actor, input).await?;
    if input.preview_token.as_deref() != Some(facts.stamp.as_str()) {
        return Err(err(
            FailureKind::Conflict,
            "TEMPLATE_PREVIEW_CHANGED",
            "The Company configuration changed after preview.",
        ));
    }
    for field in &facts.definition.attributes {
        let attribute_id = format!("template:{}:{}", facts.template.id, field.key);
        let old = facts.attributes.iter().find(|row| row.id == attribute_id);
        let mut roles: Vec<&str> = Vec::new();
        if let Some(read) = &field.read_roles {
            for role in read {
                if !roles.contains(&role.as_str()) {
                    roles.push(role);
                }
            }
        }
        if let Some(write) = &field.write_roles {
            for role in write {
                if !roles.contains(&role.as_str()) {
                    roles.push(role);
                }
            }
        }
        if let Some(owner) = &field.owner_role
            && !roles.contains(&owner.as_str())
        {
            roles.push(owner);
        }
        for role in roles {
            if !ports.attrs.active_role(&actor.company_id, role).await? {
                return Err(err(
                    FailureKind::InvalidInput,
                    "ATTRIBUTE_ROLE_INVALID",
                    "This Company must have the field's owner and access roles before adoption.",
                ));
            }
        }
        if let Some(old) = old {
            let (old_type, old_target, old_options) = old_field_parts(old)?;
            if (field.archived || old_options != field.options)
                && ports
                    .attrs
                    .group_references(&actor.company_id, &format!("custom:{attribute_id}"))
                    .await?
                    > 0
            {
                return Err(err(
                    FailureKind::Conflict,
                    "TEMPLATE_FIELD_IN_USE",
                    "Update active group rules before changing this template field.",
                ));
            }
            if old_type != field.field_type
                || old_target != field.target
                || old_options
                    .iter()
                    .any(|option| !field.options.contains(option))
            {
                return Err(err(
                    FailureKind::Conflict,
                    "TEMPLATE_FIELD_INCOMPATIBLE",
                    "Retain the field type, target and existing choices when updating a shared template.",
                ));
            }
        }
        let config = field_config_json(field);
        ports
            .attrs
            .upsert_attribute(&actor.company_id, &attribute_id, &config)
            .await?;
        ports
            .attrs
            .attribute_history(
                &actor.company_id,
                &attribute_id,
                old.map_or(1, |row| row.version + 1),
                &config,
                now_ms,
            )
            .await?;
    }
    let mut next: serde_json::Map<String, Value> = match &facts.settings {
        Some(row) => serde_json::from_str::<Value>(&row.definition_text)
            .ok()
            .and_then(|value| value.as_object().cloned())
            .unwrap_or_default(),
        None => {
            let mut map = serde_json::Map::new();
            map.insert("itAssigneeId".into(), Value::Null);
            map
        }
    };
    next.insert(
        "onboardingTasks".into(),
        Value::Array(
            facts
                .definition
                .onboarding_tasks
                .iter()
                .map(|task| Value::String(task.clone()))
                .collect(),
        ),
    );
    next.insert(
        "offboardingTasks".into(),
        Value::Array(
            facts
                .definition
                .offboarding_tasks
                .iter()
                .map(|task| Value::String(task.clone()))
                .collect(),
        ),
    );
    let next_settings = Value::Object(next).to_string();
    let result = adopt_result(&facts);
    ports
        .unit
        .commit_adopt(
            actor,
            &actor.company_id,
            &facts.template,
            &template_definition_json(&facts.definition),
            &next_settings,
            &result,
            &hash,
            key,
            now_ms,
        )
        .await
}

/// Retained `previewPackage` (plain reads, no ledger).
pub async fn preview_package(
    ports: &ExtrasPorts,
    actor: &ExtrasActor,
    input: &PackageInput,
) -> Result<PackagePreviewResult, BusinessError> {
    require_package_gate(actor)?;
    let package_id = input.id.clone().unwrap_or_else(|| "new".to_owned());
    let positions = ports
        .reads
        .impact_positions(&actor.company_id, &package_id)
        .await?;
    let people = ports
        .reads
        .impact_people(&actor.company_id, &package_id)
        .await?;
    let snapshots = ports
        .reads
        .impact_snapshot_definitions(&actor.company_id, &package_id)
        .await?;
    let computers = package_computers(&snapshots, &input.definition);
    let current = match &input.id {
        Some(id) => {
            ports
                .reads
                .preview_package_current(&actor.company_id, id)
                .await?
        }
        None => None,
    };
    Ok(PackagePreviewResult {
        token: super::domain::package_preview_token(
            &actor.company_id,
            input,
            current.as_ref(),
            &positions,
            &people,
            &computers,
        ),
        affected_positions: positions.iter().map(|row| row.title.clone()).collect(),
        affected_people: people.iter().map(|row| row.legal_name.clone()).collect(),
        affected_computers: computers,
    })
}

/// Retained `savePackage` (draft and publish share the unit).
pub async fn save_package(
    ports: &ExtrasPorts,
    actor: &ExtrasActor,
    input: &PackageInput,
    key: &str,
    publish: bool,
    token: Option<&Value>,
    now_ms: i64,
) -> Result<SavePackageResult, BusinessError> {
    require_package_gate(actor)?;
    let package_id = input.id.clone().unwrap_or_else(|| format!("package-{key}"));
    let operation = if publish {
        OP_PACKAGE_PUBLISH
    } else {
        OP_PACKAGE_DRAFT
    };
    let hash = request_hash(
        actor,
        operation,
        &package_id,
        &package_command_input_json(input, publish, token),
    );
    if let Some(prior) = ports.unit.replay_package(key, &hash).await? {
        return Ok(prior);
    }
    let token_str = token.and_then(Value::as_str);
    ports
        .unit
        .commit_package(
            actor,
            input,
            &package_id,
            publish,
            token_str,
            &hash,
            key,
            now_ms,
        )
        .await
}

/// Retained `bindPositionPackage` (preview is ledgered through the
/// same command envelope as retained).
pub async fn bind_position_package(
    ports: &ExtrasPorts,
    actor: &ExtrasActor,
    input: &BindInput,
    key: &str,
    preview_only: bool,
    now_ms: i64,
) -> Result<BindOutcome, BusinessError> {
    require_package_gate(actor)?;
    let operation = if preview_only {
        OP_POSITION_PREVIEW
    } else {
        OP_POSITION_BIND
    };
    let hash = request_hash(
        actor,
        operation,
        &input.position_id,
        &bind_input_json(input),
    );
    if let Some(prior) = ports.unit.replay_bind(key, &hash, preview_only).await? {
        return Ok(prior);
    }
    ports
        .unit
        .commit_bind(actor, input, preview_only, key, now_ms)
        .await
}

/// Retained `requestLifecycleAccess` order: `iam.manage` gate,
/// fresh MFA, replay, then the mutation's case/probe/engagement/
/// readiness/package/account checks and per-grant IAM review
/// proposals (port writes precede the Pg commit; see report
/// caveat), closing with the staged grant/case commit.
pub async fn request_access(
    ports: &ExtrasPorts,
    actor: &ExtrasActor,
    case_id: &str,
    expected_version: i64,
    key: &str,
    now_ms: i64,
) -> Result<RequestAccessResult, BusinessError> {
    require_permission(actor, "iam.manage")?;
    ports.mfa.require_fresh(actor).await?;
    let hash = request_hash(
        actor,
        OP_REQUEST_ACCESS,
        case_id,
        &format!(
            "{{\"id\":{},\"version\":{}}}",
            super::domain::quoted(case_id),
            expected_version
        ),
    );
    if let Some(prior) = ports.unit.replay_request(key, &hash).await? {
        return Ok(prior);
    }
    let case = ports
        .reads
        .case_row(&actor.company_id, case_id)
        .await?
        .filter(|row| row.version == expected_version && row.status == "pending_review")
        .ok_or_else(|| {
            people_changed("Refresh the lifecycle case before requesting personal access.")
        })?;
    if ports
        .reads
        .reviews_requested(&actor.company_id, case_id)
        .await?
    {
        return Err(err(
            FailureKind::Conflict,
            "REVIEWS_ALREADY_REQUESTED",
            "Individual reviews have already been requested. Follow them in Work.",
        ));
    }
    let engagement = ports
        .reads
        .engagement_row(&case.engagement_id, &case.person_id, &actor.company_id)
        .await?
        .filter(|row| {
            visible(
                actor,
                row.branch_id.as_deref(),
                row.department_id.as_deref(),
            )
        })
        .ok_or_else(|| {
            err(
                FailureKind::NotFound,
                "ENGAGEMENT_NOT_FOUND",
                "Choose an engagement in your workspace.",
            )
        })?;
    let readiness = ports
        .readiness
        .preview(actor, &case.definition_text, now_ms)
        .await?;
    if !readiness.ready {
        return Err(err(
            FailureKind::Conflict,
            "LIFECYCLE_NOT_READY",
            super::domain::dyn_message(readiness.blockers.join(" ")),
        ));
    }
    let definition = ports
        .reads
        .revision_definition(
            &actor.company_id,
            case.package_id.as_deref(),
            case.package_revision,
        )
        .await?
        .ok_or_else(|| people_changed("IT must publish this position's package first."))?;
    let users = ports
        .reads
        .linked_accounts(&actor.company_id, &case.person_id, &definition)
        .await?;
    if users.is_empty() {
        return Err(people_changed("Verify and link an account first."));
    }
    if users.iter().any(|user| user == &actor.user_id) {
        return Err(err(
            FailureKind::Forbidden,
            "SELF_ACCESS_CHANGE",
            "Another administrator must request your access.",
        ));
    }
    let reason: String = serde_json::from_str::<Value>(&case.definition_text)
        .ok()
        .and_then(|value| {
            value
                .get("reason")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned)
        })
        .ok_or_else(unavailable)?;
    let mut grants: Vec<GrantPlan> = Vec::new();
    let mut reviews: Vec<String> = Vec::new();
    for user_id in &users {
        for (index, grant) in definition.grants.iter().enumerate() {
            if grant.valid_until <= case.effective_at {
                return Err(people_changed(
                    "Access expires before the requested start date.",
                ));
            }
            let grant_json = access_grant_json(grant, user_id, &reason);
            ports.iam.validate_grant(&grant_json).await?;
            let grant_id = format!("{case_id}-{user_id}-{index}");
            let payload = format!(
                "{{\"userId\":{},\"roleId\":{},\"expectedRoleRevision\":{},\"scopeKind\":{},\"scopeNodeId\":{},\"validUntil\":{},\"reason\":{},\"caseId\":{},\"grantId\":{},\"parentId\":{}}}",
                super::domain::quoted(user_id),
                super::domain::quoted(&grant.role_id),
                grant.expected_role_revision,
                super::domain::quoted(&grant.scope_kind),
                match &grant.scope_node_id {
                    Some(node) => super::domain::quoted(node),
                    None => "null".to_owned(),
                },
                grant.valid_until,
                super::domain::quoted(&reason),
                super::domain::quoted(case_id),
                super::domain::quoted(&grant_id),
                super::domain::quoted(&actor.assignment_id),
            );
            let title = format!("Review individual access · {}", engagement.legal_name);
            let review_id = ports
                .iam
                .propose_review("people.lifecycle.grant", &payload, &title)
                .await?;
            grants.push(GrantPlan {
                grant_id,
                user_id: user_id.clone(),
                index: index as i64,
                grant_json,
                review_id: review_id.clone(),
            });
            reviews.push(review_id);
        }
    }
    if reviews.is_empty() {
        let payload = format!(
            "{{\"caseId\":{},\"parentId\":{}}}",
            super::domain::quoted(case_id),
            super::domain::quoted(&actor.assignment_id),
        );
        let title = format!("Review onboarding · {}", engagement.legal_name);
        let review_id = ports
            .iam
            .propose_review("people.lifecycle.activate", &payload, &title)
            .await?;
        reviews.push(review_id);
    }
    let plan = RequestAccessPlan {
        result: RequestAccessResult {
            id: case_id.to_owned(),
            reviews,
        },
        case,
        grants,
    };
    ports.unit.commit_request(actor, &plan, key, now_ms).await
}

/// Retained `prepareFinalPay` order: `payroll.prepare` gate,
/// company-workspace scope, replay, period checks, task checks,
/// statutory pack selection, staged commit. The path task id is
/// not consulted by the retained handler (the body `taskId` rules).
pub async fn prepare_final_pay(
    ports: &ExtrasPorts,
    actor: &ExtrasActor,
    input: &FinalPayInput,
    key: &str,
    now_ms: i64,
) -> Result<FinalPayResult, BusinessError> {
    require_permission(actor, "payroll.prepare")?;
    if actor.branch_id.is_some() || actor.department_id.is_some() {
        return Err(err(
            FailureKind::Forbidden,
            "COMPANY_PAYROLL_SCOPE_REQUIRED",
            "Final payroll requires a holding-level assignment.",
        ));
    }
    let prep_id = format!("final-pay-{key}");
    let hash = request_hash(actor, OP_FINAL_PAY, &prep_id, &final_pay_input_json(input));
    if let Some(prior) = ports.unit.replay_final_pay(key, &hash).await? {
        return Ok(prior);
    }
    if input.period_end < input.period_start || input.pay_date < input.period_end {
        return Err(err(
            FailureKind::InvalidInput,
            "INVALID_PAYROLL_PERIOD",
            "Review the final-pay period and pay date.",
        ));
    }
    let task = ports
        .reads
        .final_pay_task(&input.task_id, &actor.company_id)
        .await?
        .ok_or_else(|| {
            err(
                FailureKind::NotFound,
                "CLEARANCE_TASK_NOT_FOUND",
                "Final payroll clearance task not found.",
            )
        })?;
    if task.clearance_type.as_deref() != Some("payroll")
        || task.status != "pending"
        || task.assignee_id.as_deref() != Some(actor.user_id.as_str())
    {
        return Err(err(
            FailureKind::Forbidden,
            "FINAL_PAY_OWNER_REQUIRED",
            "Only the assigned Payroll clearance owner can prepare final pay.",
        ));
    }
    if task.version != input.expected_task_version {
        return Err(err(
            FailureKind::Conflict,
            "CLEARANCE_TASK_CHANGED",
            "Refresh the clearance task before preparing final pay.",
        ));
    }
    if task.pay_group_id.as_deref() != Some(input.pay_group_id.as_str())
        || task.currency != input.currency
    {
        return Err(err(
            FailureKind::InvalidInput,
            "FINAL_PAY_POLICY_MISMATCH",
            "Final pay must use the engagement pay group and currency.",
        ));
    }
    let last_working = serde_json::from_str::<Value>(&task.definition_text)
        .ok()
        .and_then(|value| {
            value
                .get("lastWorkingDate")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned)
        })
        .or_else(|| task.end_date.clone());
    match &last_working {
        Some(last) if input.period_end <= *last => {}
        _ => {
            return Err(err(
                FailureKind::InvalidInput,
                "FINAL_PAY_AFTER_LAST_DAY",
                "Final-pay period cannot extend beyond the last working day.",
            ));
        }
    }
    let pack = match &input.country_pack_id {
        Some(pack_id) => Some(
            ports
                .thai
                .select(
                    &actor.company_id,
                    &input.pay_group_id,
                    pack_id,
                    &input.pay_date,
                    &input.currency,
                )
                .await?,
        ),
        None => None,
    };
    ports
        .unit
        .commit_final_pay(actor, input, &task, pack.as_ref(), key, now_ms)
        .await
}
