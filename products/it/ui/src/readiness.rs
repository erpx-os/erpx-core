use std::sync::Arc;

use dioxus::prelude::*;
use erpx_client::wire::{command_key, escape, valid_command_key};
use erpx_client::{Context, Transport, TransportResponse};
use serde_json::Value;

use crate::approvals::{CSS, CTX_HEADERS, ctx_stamp, fail_block, map_status, stamp_guard};
use crate::port::{Fut, ItError, format_millis};
use crate::screens::error_line;

const EXTRA: &str = ".rd-cap{border-top:1px solid var(--ui-line,#dce2e9);padding:12px 8px}.rd-gates{display:flex;flex-wrap:wrap;gap:6px;margin:8px 0}.rd-gate{font-size:12px;font-weight:600;background:var(--ui-brand-soft,#eaf0ff);border-radius:999px;padding:4px 10px}.rd-blockers{margin:8px 0;padding-left:20px}.rd-reason{font:inherit;font-size:14px;min-height:var(--ui-control-height,44px);width:min(100%,560px);padding:10px 12px;border:1px solid var(--ui-line-strong,#b9c4d1);border-radius:var(--ui-radius-md,9px);background:var(--ui-card,#fff);color:var(--ui-ink-strong,#182534)}.rd-reason:focus-visible{outline:3px solid var(--ui-brand,#2f69f5);outline-offset:2px}.rd-actions{display:flex;gap:8px;flex-wrap:wrap;margin-top:12px}details.rd-obs{margin-top:8px}details.rd-obs summary{cursor:pointer;font-weight:600;font-size:14px;min-height:var(--ui-control-height,44px);display:flex;align-items:center}";
const SIGN_IN_TEXT: &str = "Sign-in required — your session has expired, or this area is not open to your access. Sign in again, then try again.";

pub const PILOT_MODULES: [&str; 12] = [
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Gate {
    pub id: String,
    pub label: String,
    pub owner: String,
    pub permission: String,
    pub state: String,
    pub reviewer_id: Option<String>,
    pub reason: Option<String>,
    pub reviewed_at: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseInputs {
    pub scope_version: String,
    pub software_version: String,
    pub configuration_revision: i64,
    pub setup_version: i64,
    pub setup_accepted: bool,
    pub establishment_count: i64,
    pub currency_compatible: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseRecord {
    pub id: String,
    pub version: i64,
    pub requested_by: String,
    pub reason: String,
    pub scope_version: String,
    pub software_version: String,
    pub configuration_revision: i64,
    pub setup_version: i64,
    pub evidence_sha256: String,
    pub revoked_at: Option<i64>,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseStatus {
    pub state: String,
    pub inputs: ReleaseInputs,
    pub release: Option<ReleaseRecord>,
    pub gates: Vec<Gate>,
    pub blockers: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Check {
    pub id: String,
    pub label: String,
    pub ready: bool,
    pub owner: String,
    pub detail: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AcceptanceEvent {
    pub id: String,
    pub action: String,
    pub actor_id: String,
    pub version: i64,
    pub reason: String,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompanyAcceptance {
    pub company_id: String,
    pub status: String,
    pub version: i64,
    pub checks: Vec<Check>,
    pub blockers: Vec<String>,
    pub can_submit: bool,
    pub can_review: bool,
    pub can_revoke: bool,
    pub requested_by: Option<String>,
    pub reviewed_by: Option<String>,
    pub reason: Option<String>,
    pub review_reason: Option<String>,
    pub updated_at: Option<i64>,
    pub events: Vec<AcceptanceEvent>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Observation {
    pub id: String,
    pub gate: String,
    pub environment: String,
    pub outcome: String,
    pub scope: String,
    pub observed_at: String,
    pub recorded_by: String,
    pub limitations: Vec<String>,
    pub evidence_count: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Capability {
    pub id: String,
    pub label: String,
    pub owner: String,
    pub package: String,
    pub scenarios: Vec<String>,
    pub gaps: Vec<String>,
    pub implementation_status: String,
    pub implementation_gap: String,
    pub gates: Vec<(String, String)>,
    pub observations: Vec<Observation>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scenario {
    pub id: String,
    pub capability_ids: Vec<String>,
    pub observation_ids: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Readiness {
    pub scope: String,
    pub company_sign_off: bool,
    pub setup_sign_off: bool,
    pub release_sign_off: bool,
    pub release_acceptance: ReleaseStatus,
    pub company_acceptance: CompanyAcceptance,
    pub evidence_ledger_sha256: String,
    pub capabilities: Vec<Capability>,
    pub scenarios: Vec<Scenario>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Feature {
    pub id: String,
    pub name: String,
    pub state: String,
    pub delivery: String,
    pub rollout: String,
    pub version: i64,
    pub setup_ready: bool,
    pub setup_checked: bool,
    pub production_accepted: bool,
    pub business_accepted: bool,
    pub permitted: bool,
    pub environment: String,
    pub reason: Option<String>,
    pub changed_at: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RolloutReceipt {
    pub id: String,
    pub state: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ControlHealth {
    pub service: String,
    pub heartbeat_at: i64,
    pub details: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HoldingHealth {
    pub id: String,
    pub slug: String,
    pub display_name: String,
    pub status: String,
    pub pending_events: i64,
    pub dead_letter_events: i64,
    pub claimed_events: i64,
    pub oldest_pending_at: Option<i64>,
    pub job_heartbeat_at: Option<i64>,
    pub error: Option<String>,
    pub migration_track: String,
    pub migration_applied: i64,
    pub migration_pending: usize,
    pub migration_latest: Option<String>,
    pub migration_error: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlatformHealth {
    pub generated_at: i64,
    pub actor_role: String,
    pub control_health: Vec<ControlHealth>,
    pub holdings: Vec<HoldingHealth>,
    pub total_holdings: i64,
    pub total_pending: i64,
    pub total_dead_letters: i64,
    pub total_claimed: i64,
}

pub fn is_pilot(id: &str) -> bool {
    PILOT_MODULES.contains(&id)
}

pub fn pilot_features(features: &[Feature]) -> Vec<Feature> {
    features
        .iter()
        .filter(|item| is_pilot(&item.id))
        .cloned()
        .collect()
}

pub fn rollout_ok(reason: &str) -> bool {
    (3..=1000).contains(&reason.trim().chars().count())
}

pub fn rollout_key(feature: &Feature, state: &str, reason: &str) -> String {
    command_key(
        "it-readiness-rollout",
        &[
            &feature.id,
            state,
            &feature.version.to_string(),
            reason.trim(),
        ],
    )
}

pub fn suite_stamp(slug: &str, port_stamp: &str) -> String {
    format!("{slug}\u{1f}{port_stamp}")
}

pub fn attempt_current(
    attempt_stamp: &str,
    now_stamp: &str,
    attempt_key: &str,
    came_key: &str,
) -> bool {
    attempt_stamp == now_stamp && attempt_key == came_key
}

pub fn capability_matches(
    capability: &Capability,
    package: &str,
    scenario: &str,
    query: &str,
) -> bool {
    if !package.is_empty() && capability.package != package {
        return false;
    }
    if !scenario.is_empty() && !capability.scenarios.iter().any(|item| item == scenario) {
        return false;
    }
    if query.trim().is_empty() {
        return true;
    }
    let needle = query.trim().to_lowercase();
    format!(
        "{} {} {}",
        capability.id, capability.label, capability.owner
    )
    .to_lowercase()
    .contains(&needle)
}

pub fn pending_gate_count(capabilities: &[Capability]) -> usize {
    capabilities
        .iter()
        .flat_map(|item| item.gates.iter())
        .filter(|(_, state)| state == "pending")
        .count()
}

pub trait ReadinessPort: Send + Sync {
    fn readiness<'a>(&'a self) -> Fut<'a, Readiness>;
    fn features<'a>(&'a self) -> Fut<'a, Vec<Feature>>;
    fn set_rollout<'a>(
        &'a self,
        feature: &'a Feature,
        state: &'a str,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, RolloutReceipt>;
    fn platform_health<'a>(&'a self) -> Fut<'a, PlatformHealth>;
    fn scope_stamp(&self) -> String {
        String::new()
    }
}

pub struct HttpReadiness<T: Transport> {
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    context: Option<Context>,
    origin: Option<String>,
    platform_base: Option<String>,
    transport: T,
}

impl<T: Transport> HttpReadiness<T> {
    pub fn new(
        base_url: impl Into<String>,
        holding_slug: impl Into<String>,
        headers: Vec<(String, String)>,
        transport: T,
    ) -> Self {
        Self {
            base: base_url.into().trim_end_matches('/').to_owned(),
            slug: holding_slug.into(),
            headers,
            context: None,
            origin: None,
            platform_base: None,
            transport,
        }
    }

    pub fn with_context(mut self, context: Context) -> Self {
        self.context = Some(context);
        self
    }

    pub fn scope_stamp(&self) -> String {
        ctx_stamp(&self.slug, self.context.as_ref())
    }

    pub fn with_origin(mut self, origin: impl Into<String>) -> Self {
        self.origin = Some(origin.into());
        self
    }

    pub fn with_platform_base(mut self, base: impl Into<String>) -> Self {
        self.platform_base = Some(base.into().trim_end_matches('/').to_owned());
        self
    }

    fn send_headers(&self, holding_scoped: bool) -> Vec<(String, String)> {
        let mut scoped_out: Vec<(String, String)> = self
            .headers
            .iter()
            .filter(|(name, _)| {
                !CTX_HEADERS
                    .iter()
                    .any(|seen| seen.eq_ignore_ascii_case(name))
                    && !(holding_scoped
                        && (name.eq_ignore_ascii_case("x-erpx-context-branch")
                            || name.eq_ignore_ascii_case("x-erpx-context-department")))
            })
            .cloned()
            .collect();
        if let Some(context) = &self.context {
            scoped_out.push((
                "x-erpx-context-company".to_owned(),
                context.company().to_owned(),
            ));
            scoped_out.push((
                "x-erpx-context-assignment".to_owned(),
                context.assignment().to_owned(),
            ));
            scoped_out.push((
                "x-erpx-context-revision".to_owned(),
                context.revision().to_string(),
            ));
            scoped_out.push((
                "x-erpx-context-assignment-version".to_owned(),
                context.assignment_version().to_string(),
            ));
            if !holding_scoped {
                if let Some(branch) = context.branch() {
                    scoped_out.push(("x-erpx-workspace-branch".to_owned(), branch.to_owned()));
                }
                if let Some(department) = context.department() {
                    scoped_out.push((
                        "x-erpx-workspace-department".to_owned(),
                        department.to_owned(),
                    ));
                }
            }
        }
        if !scoped_out
            .iter()
            .any(|(name, _)| name.eq_ignore_ascii_case("accept"))
        {
            scoped_out.push(("accept".to_owned(), "application/json".to_owned()));
        }
        scoped_out
    }

    fn url(&self, suffix: &str) -> String {
        format!(
            "{}/api/v1/holdings/{}{}",
            self.base,
            escape(&self.slug),
            suffix
        )
    }

    fn get(&self, url: &str, holding_scoped: bool) -> Result<TransportResponse, ItError> {
        if holding_scoped && self.slug.is_empty() {
            return Err(ItError::Invalid("holding slug is required".into()));
        }
        let reply = self
            .transport
            .get(url, &self.send_headers(holding_scoped))
            .map_err(ItError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        Err(map_status(reply.status, &reply.body))
    }
}

fn text_of(row: &Value, keys: &[&str]) -> String {
    keys.iter()
        .find_map(|key| row.get(*key).and_then(Value::as_str))
        .map(str::to_owned)
        .unwrap_or_default()
}

fn opt_text_of(row: &Value, keys: &[&str]) -> Option<String> {
    keys.iter()
        .find_map(|key| row.get(*key).and_then(Value::as_str))
        .map(str::to_owned)
}

fn num_of(row: &Value, keys: &[&str]) -> i64 {
    keys.iter()
        .find_map(|key| row.get(*key).and_then(Value::as_i64))
        .unwrap_or(0)
}

fn opt_num_of(row: &Value, keys: &[&str]) -> Option<i64> {
    keys.iter()
        .find_map(|key| row.get(*key).and_then(Value::as_i64))
}

fn bool_of(row: &Value, keys: &[&str]) -> bool {
    keys.iter()
        .find_map(|key| row.get(*key).and_then(Value::as_bool))
        .unwrap_or(false)
}

fn strs_of(row: &Value, keys: &[&str]) -> Vec<String> {
    for key in keys {
        if let Some(items) = row.get(*key).and_then(Value::as_array) {
            return items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect();
        }
    }
    Vec::new()
}

fn data_of(body: &str) -> Result<Value, ItError> {
    let root: Value = serde_json::from_str(body)
        .map_err(|_| ItError::Unavailable("malformed response".into()))?;
    root.get("data")
        .cloned()
        .ok_or_else(|| ItError::Unavailable("malformed response".into()))
}

fn rows_req<'a>(row: &'a Value, key: &str) -> Result<&'a Vec<Value>, ItError> {
    row.get(key)
        .and_then(Value::as_array)
        .ok_or_else(|| ItError::Unavailable("malformed response".into()))
}

fn obj_req<'a>(row: &'a Value, key: &str) -> Result<&'a Value, ItError> {
    row.get(key)
        .filter(|value| value.is_object())
        .ok_or_else(|| ItError::Unavailable("malformed response".into()))
}

fn gate_of(row: &Value) -> Gate {
    Gate {
        id: text_of(row, &["id"]),
        label: text_of(row, &["label"]),
        owner: text_of(row, &["owner"]),
        permission: text_of(row, &["permission"]),
        state: text_of(row, &["state"]),
        reviewer_id: opt_text_of(row, &["reviewerId", "reviewer_id"]),
        reason: opt_text_of(row, &["reason"]),
        reviewed_at: opt_num_of(row, &["reviewedAt", "reviewed_at"]),
    }
}

fn check_of(row: &Value) -> Check {
    Check {
        id: text_of(row, &["id"]),
        label: text_of(row, &["label"]),
        ready: bool_of(row, &["ready"]),
        owner: text_of(row, &["owner"]),
        detail: text_of(row, &["detail"]),
    }
}

fn event_of(row: &Value) -> AcceptanceEvent {
    AcceptanceEvent {
        id: text_of(row, &["id"]),
        action: text_of(row, &["action"]),
        actor_id: text_of(row, &["actorId", "actor_id"]),
        version: num_of(row, &["version"]),
        reason: text_of(row, &["reason"]),
        created_at: num_of(row, &["createdAt", "created_at"]),
    }
}

fn observation_of(row: &Value) -> Observation {
    Observation {
        id: text_of(row, &["id"]),
        gate: text_of(row, &["gate"]),
        environment: text_of(row, &["environment"]),
        outcome: text_of(row, &["outcome"]),
        scope: text_of(row, &["scope"]),
        observed_at: text_of(row, &["observedAt", "observed_at"]),
        recorded_by: text_of(row, &["recordedBy", "recorded_by"]),
        limitations: strs_of(row, &["limitations"]),
        evidence_count: row
            .get("evidence")
            .and_then(Value::as_array)
            .map(Vec::len)
            .unwrap_or(0),
    }
}

fn capability_of(row: &Value) -> Capability {
    let implementation = row.get("implementation").cloned().unwrap_or(Value::Null);
    let gates = match row.get("gates") {
        Some(Value::Object(map)) => map
            .iter()
            .map(|(name, value)| (name.clone(), text_of(value, &["state"])))
            .collect(),
        _ => Vec::new(),
    };
    Capability {
        id: text_of(row, &["id"]),
        label: text_of(row, &["label"]),
        owner: text_of(row, &["owner"]),
        package: text_of(row, &["package"]),
        scenarios: strs_of(row, &["scenarios"]),
        gaps: strs_of(row, &["gaps"]),
        implementation_status: text_of(&implementation, &["status"]),
        implementation_gap: text_of(&implementation, &["gap"]),
        gates,
        observations: row
            .get("observations")
            .and_then(Value::as_array)
            .map(|items| items.iter().map(observation_of).collect())
            .unwrap_or_default(),
    }
}

fn readiness_of(data: &Value) -> Result<Readiness, ItError> {
    let release = obj_req(data, "releaseAcceptance")?;
    let inputs = obj_req(release, "inputs")?;
    let company = obj_req(data, "companyAcceptance")?;
    let release_record = match release.get("release") {
        Some(row) if row.is_object() => Some(ReleaseRecord {
            id: text_of(row, &["id"]),
            version: num_of(row, &["version"]),
            requested_by: text_of(row, &["requestedBy", "requested_by"]),
            reason: text_of(row, &["reason"]),
            scope_version: text_of(row, &["scopeVersion", "scope_version"]),
            software_version: text_of(row, &["softwareVersion", "software_version"]),
            configuration_revision: num_of(
                row,
                &["configurationRevision", "configuration_revision"],
            ),
            setup_version: num_of(row, &["setupVersion", "setup_version"]),
            evidence_sha256: text_of(row, &["evidenceSha256", "evidence_sha256"]),
            revoked_at: opt_num_of(row, &["revokedAt", "revoked_at"]),
            created_at: num_of(row, &["createdAt", "created_at"]),
        }),
        _ => None,
    };
    Ok(Readiness {
        scope: text_of(data, &["scope"]),
        company_sign_off: bool_of(data, &["companySignOff", "company_sign_off"]),
        setup_sign_off: bool_of(data, &["setupSignOff", "setup_sign_off"]),
        release_sign_off: bool_of(data, &["releaseSignOff", "release_sign_off"]),
        release_acceptance: ReleaseStatus {
            state: text_of(release, &["state"]),
            inputs: ReleaseInputs {
                scope_version: text_of(inputs, &["scopeVersion", "scope_version"]),
                software_version: text_of(inputs, &["softwareVersion", "software_version"]),
                configuration_revision: num_of(
                    inputs,
                    &["configurationRevision", "configuration_revision"],
                ),
                setup_version: num_of(inputs, &["setupVersion", "setup_version"]),
                setup_accepted: bool_of(inputs, &["setupAccepted", "setup_accepted"]),
                establishment_count: num_of(inputs, &["establishmentCount", "establishment_count"]),
                currency_compatible: bool_of(
                    inputs,
                    &["currencyCompatible", "currency_compatible"],
                ),
            },
            release: release_record,
            gates: rows_req(release, "gates")?.iter().map(gate_of).collect(),
            blockers: strs_of(release, &["blockers"]),
        },
        company_acceptance: CompanyAcceptance {
            company_id: text_of(company, &["companyId", "company_id"]),
            status: text_of(company, &["status"]),
            version: num_of(company, &["version"]),
            checks: rows_req(company, "checks")?.iter().map(check_of).collect(),
            blockers: strs_of(company, &["blockers"]),
            can_submit: bool_of(company, &["canSubmit", "can_submit"]),
            can_review: bool_of(company, &["canReview", "can_review"]),
            can_revoke: bool_of(company, &["canRevoke", "can_revoke"]),
            requested_by: opt_text_of(company, &["requestedBy", "requested_by"]),
            reviewed_by: opt_text_of(company, &["reviewedBy", "reviewed_by"]),
            reason: opt_text_of(company, &["reason"]),
            review_reason: opt_text_of(company, &["reviewReason", "review_reason"]),
            updated_at: opt_num_of(company, &["updatedAt", "updated_at"]),
            events: company
                .get("events")
                .and_then(Value::as_array)
                .map(|items| items.iter().map(event_of).collect())
                .unwrap_or_default(),
        },
        evidence_ledger_sha256: text_of(data, &["evidenceLedgerSha256", "evidence_ledger_sha256"]),
        capabilities: rows_req(data, "capabilities")?
            .iter()
            .map(capability_of)
            .collect(),
        scenarios: data
            .get("scenarios")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .map(|row| Scenario {
                        id: text_of(row, &["id"]),
                        capability_ids: strs_of(row, &["capabilityIds", "capability_ids"]),
                        observation_ids: strs_of(row, &["observationIds", "observation_ids"]),
                    })
                    .collect()
            })
            .unwrap_or_default(),
    })
}

fn feature_of(row: &Value) -> Option<Feature> {
    Some(Feature {
        id: text_of(row, &["id"]),
        name: text_of(row, &["name"]),
        state: text_of(row, &["state"]),
        delivery: text_of(row, &["delivery"]),
        rollout: text_of(row, &["rollout"]),
        version: opt_num_of(row, &["version"]).filter(|value| *value >= 0)?,
        setup_ready: bool_of(row, &["setupReady", "setup_ready"]),
        setup_checked: bool_of(row, &["setupChecked", "setup_checked"]),
        production_accepted: bool_of(row, &["productionAccepted", "production_accepted"]),
        business_accepted: bool_of(row, &["businessAccepted", "business_accepted"]),
        permitted: bool_of(row, &["permitted"]),
        environment: text_of(row, &["environment"]),
        reason: opt_text_of(row, &["reason"]),
        changed_at: opt_num_of(row, &["changedAt", "changed_at"]),
    })
}

fn health_of(data: &Value) -> Result<PlatformHealth, ItError> {
    let totals = obj_req(data, "totals")?;
    let holdings = rows_req(data, "holdings")?
        .iter()
        .map(|row| {
            let migrations = row.get("migrations").cloned().unwrap_or(Value::Null);
            HoldingHealth {
                id: text_of(row, &["id"]),
                slug: text_of(row, &["slug"]),
                display_name: text_of(row, &["displayName", "display_name"]),
                status: text_of(row, &["status"]),
                pending_events: num_of(row, &["pendingEvents", "pending_events"]),
                dead_letter_events: num_of(row, &["deadLetterEvents", "dead_letter_events"]),
                claimed_events: num_of(row, &["claimedEvents", "claimed_events"]),
                oldest_pending_at: opt_num_of(row, &["oldestPendingAt", "oldest_pending_at"]),
                job_heartbeat_at: opt_num_of(row, &["jobHeartbeatAt", "job_heartbeat_at"]),
                error: opt_text_of(row, &["error"]),
                migration_track: text_of(&migrations, &["track"]),
                migration_applied: num_of(&migrations, &["applied"]),
                migration_pending: migrations
                    .get("pending")
                    .and_then(Value::as_array)
                    .map(Vec::len)
                    .unwrap_or(0),
                migration_latest: opt_text_of(&migrations, &["latestApplied", "latest_applied"]),
                migration_error: opt_text_of(&migrations, &["error"]),
            }
        })
        .collect();
    Ok(PlatformHealth {
        generated_at: num_of(data, &["generatedAt", "generated_at"]),
        actor_role: text_of(data, &["actorRole", "actor_role"]),
        control_health: data
            .get("controlHealth")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .map(|row| ControlHealth {
                        service: text_of(row, &["service"]),
                        heartbeat_at: num_of(row, &["heartbeatAt", "heartbeat_at"]),
                        details: text_of(row, &["details"]),
                    })
                    .collect()
            })
            .unwrap_or_default(),
        holdings,
        total_holdings: num_of(totals, &["holdings"]),
        total_pending: num_of(totals, &["pendingEvents", "pending_events"]),
        total_dead_letters: num_of(totals, &["deadLetterEvents", "dead_letter_events"]),
        total_claimed: num_of(totals, &["claimedEvents", "claimed_events"]),
    })
}

impl<T: Transport + Send + Sync> ReadinessPort for HttpReadiness<T> {
    fn scope_stamp(&self) -> String {
        HttpReadiness::scope_stamp(self)
    }

    fn readiness<'a>(&'a self) -> Fut<'a, Readiness> {
        Box::pin(async move {
            let reply = self.get(&self.url("/business-readiness"), true)?;
            let data = data_of(&reply.body)?;
            readiness_of(&data)
        })
    }

    fn features<'a>(&'a self) -> Fut<'a, Vec<Feature>> {
        Box::pin(async move {
            let reply = self.get(&self.url("/feature-catalogue"), true)?;
            let data = data_of(&reply.body)?;
            let rows = data
                .as_array()
                .ok_or_else(|| ItError::Unavailable("malformed response".into()))?;
            Ok(rows
                .iter()
                .map(feature_of)
                .collect::<Option<Vec<Feature>>>()
                .ok_or_else(|| ItError::Unavailable("malformed response".into()))?)
        })
    }

    fn set_rollout<'a>(
        &'a self,
        feature: &'a Feature,
        state: &'a str,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, RolloutReceipt> {
        Box::pin(async move {
            if self.slug.is_empty() {
                return Err(ItError::Invalid("holding slug is required".into()));
            }
            if !is_pilot(&feature.id) {
                return Err(ItError::Invalid("pilot feature is required".into()));
            }
            if !feature.permitted {
                return Err(ItError::Invalid(
                    "rollout change is not permitted for this access".into(),
                ));
            }
            if !matches!(state, "off" | "pilot") {
                return Err(ItError::Invalid("rollout state is invalid".into()));
            }
            if !rollout_ok(reason) {
                return Err(ItError::Invalid(
                    "reason must be at least three characters".into(),
                ));
            }
            if feature.version < 0 || !valid_command_key(key) {
                return Err(ItError::Invalid("rollout version or key is invalid".into()));
            }
            let body = serde_json::json!({
                "moduleId": feature.id,
                "state": state,
                "expectedVersion": feature.version,
                "reason": reason.trim(),
            })
            .to_string();
            let mut headers = self.send_headers(true);
            headers.push(("content-type".to_owned(), "application/json".to_owned()));
            headers.push(("idempotency-key".to_owned(), key.to_owned()));
            if let Some(origin) = &self.origin {
                headers.push(("origin".to_owned(), origin.clone()));
            }
            let reply = self
                .transport
                .post(&self.url("/feature-catalogue"), &headers, &body)
                .map_err(|message| {
                    ItError::Uncertain(format!(
                        "rollout result is uncertain: {message}; reload pilot features before trying again"
                    ))
                })?;
            if !(200..300).contains(&reply.status) {
                return Err(map_status(reply.status, &reply.body));
            }
            let data = data_of(&reply.body).map_err(|_| {
                ItError::Uncertain(
                    "rollout receipt could not be read; reload pilot features before trying again"
                        .into(),
                )
            })?;
            let receipt = RolloutReceipt {
                id: text_of(&data, &["id"]),
                state: text_of(&data, &["state"]),
                version: num_of(&data, &["version"]),
            };
            if receipt.id != feature.id
                || receipt.state != state
                || receipt.version != feature.version + 1
            {
                return Err(ItError::Uncertain(
                    "rollout receipt did not confirm the change; reload pilot features before trying again".into(),
                ));
            }
            Ok(receipt)
        })
    }

    fn platform_health<'a>(&'a self) -> Fut<'a, PlatformHealth> {
        Box::pin(async move {
            let base = self
                .platform_base
                .clone()
                .unwrap_or_else(|| self.base.clone());
            let url = format!("{base}/api/v1/platform/operations");
            let reply = self.get(&url, false)?;
            let data = data_of(&reply.body)?;
            health_of(&data)
        })
    }
}

use crate::screens::{View, view};

#[derive(Clone)]
struct RolloutAttempt {
    feature: Feature,
    state: String,
    reason: String,
    key: String,
    stamp: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tab {
    Readiness,
    Pilot,
    Health,
}

impl Tab {
    fn all() -> [Tab; 3] {
        [Tab::Readiness, Tab::Pilot, Tab::Health]
    }

    fn id(self) -> &'static str {
        match self {
            Tab::Readiness => "it-readiness-tab-readiness",
            Tab::Pilot => "it-readiness-tab-pilot",
            Tab::Health => "it-readiness-tab-health",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Tab::Readiness => "Business readiness",
            Tab::Pilot => "Pilot features",
            Tab::Health => "Platform health",
        }
    }

    fn step(self, forward: bool) -> Tab {
        let all = Tab::all();
        let at = all.iter().position(|item| *item == self).unwrap_or(0);
        let next = if forward {
            (at + 1) % all.len()
        } else if at == 0 {
            all.len() - 1
        } else {
            at - 1
        };
        all[next]
    }
}

#[cfg(target_arch = "wasm32")]
fn focus_tab(id: &str) {
    document::eval(&format!("document.getElementById({id:?})?.focus();"));
}

#[cfg(not(target_arch = "wasm32"))]
fn focus_tab(_id: &str) {}

fn when(millis: i64) -> String {
    if millis > 0 {
        format_millis(millis)
    } else {
        "—".to_owned()
    }
}

fn when_opt(millis: Option<i64>) -> String {
    when(millis.unwrap_or(0))
}

fn sign(done: bool) -> &'static str {
    if done { "Passed" } else { "Pending" }
}

fn ready_text(done: bool) -> &'static str {
    if done { "ready" } else { "not ready" }
}

fn permitted_text(done: bool) -> &'static str {
    if done { "permitted" } else { "not granted" }
}

fn accepted_text(done: bool) -> &'static str {
    if done { "accepted" } else { "pending" }
}

fn setup_text(feature: &Feature) -> &'static str {
    if !feature.setup_checked {
        "not verified"
    } else if feature.setup_ready {
        "ready"
    } else {
        "required"
    }
}

fn rd_fail(error: &ItError, retry: Callback<()>, not_found_text: &str) -> Element {
    fail_block(error, retry, SIGN_IN_TEXT, not_found_text)
}

#[allow(non_snake_case)]
pub fn ReadinessSuite(port: Arc<dyn ReadinessPort>, holding_slug: String) -> Element {
    let stamp = suite_stamp(&holding_slug, &port.scope_stamp());
    rsx! {
        div { key: "{stamp}",
            { ReadinessSuiteBody(port, holding_slug) }
        }
    }
}

#[allow(non_snake_case)]
fn ReadinessSuiteBody(port: Arc<dyn ReadinessPort>, holding_slug: String) -> Element {
    let mut tab = use_signal(|| Tab::Readiness);
    let mut picked = use_signal(|| None::<String>);
    let mut attempt = use_signal(|| None::<RolloutAttempt>);
    let mut reason = use_signal(String::new);
    let mut notice = use_signal(|| None::<String>);
    let mut failed = use_signal(|| None::<ItError>);
    let mut pkg = use_signal(String::new);
    let mut scen = use_signal(String::new);
    let mut query = use_signal(String::new);
    let mut bound = use_signal(|| port.clone());
    if bound.read().scope_stamp() != port.scope_stamp() {
        bound.set(port.clone());
        attempt.set(None);
        picked.set(None);
        reason.set(String::new());
        notice.set(None);
        failed.set(None);
        pkg.set(String::new());
        scen.set(String::new());
        query.set(String::new());
    }
    let ready_r = use_resource(move || {
        let p = bound.read().clone();
        async move {
            let stamp = p.scope_stamp();
            let outcome = p.readiness().await;
            stamp_guard(&stamp, &bound.read().scope_stamp(), outcome)
        }
    });
    let feat_r = use_resource(move || {
        let p = bound.read().clone();
        async move {
            let stamp = p.scope_stamp();
            let outcome = p.features().await;
            stamp_guard(&stamp, &bound.read().scope_stamp(), outcome)
        }
    });
    let health_r = use_resource(move || {
        let p = bound.read().clone();
        async move {
            let stamp = p.scope_stamp();
            let outcome = p.platform_health().await;
            stamp_guard(&stamp, &bound.read().scope_stamp(), outcome)
        }
    });
    let trans = use_resource(move || {
        let p = bound.read().clone();
        async move {
            let a = attempt.read().clone();
            match a {
                Some(a) => {
                    let stamp = p.scope_stamp();
                    let outcome = p.set_rollout(&a.feature, &a.state, &a.reason, &a.key).await;
                    Some((
                        a.key.clone(),
                        stamp_guard(&stamp, &bound.read().scope_stamp(), outcome),
                    ))
                }
                None => None,
            }
        }
    });
    let effect_slug = holding_slug.clone();
    use_effect(move || {
        let current = attempt.read().clone();
        let Some(current) = current else {
            return;
        };
        let outcome = (*trans.read()).clone();
        let Some(Some((came_key, result))) = outcome else {
            return;
        };
        if !attempt_current(
            &current.stamp,
            &suite_stamp(&effect_slug, &bound.read().scope_stamp()),
            &current.key,
            &came_key,
        ) {
            if attempt
                .read()
                .as_ref()
                .is_some_and(|item| item.key == came_key)
            {
                attempt.set(None);
            }
            return;
        }
        let mut a = attempt;
        a.set(None);
        match result {
            Ok(receipt) => {
                let mut m = notice;
                m.set(Some(format!(
                    "{} is now {} (version {}). Reload the workspace to update navigation.",
                    current.feature.name, receipt.state, receipt.version
                )));
                let mut r = reason;
                r.set(String::new());
                let mut lst = feat_r;
                lst.restart();
            }
            Err(error) => {
                let mut f = failed;
                f.set(Some(error));
            }
        }
    });
    let retry_ready = Callback::new(move |_: ()| {
        let mut r = ready_r;
        r.restart();
    });
    let retry_feat = Callback::new(move |_: ()| {
        let mut r = feat_r;
        r.restart();
    });
    let retry_health = Callback::new(move |_: ()| {
        let mut r = health_r;
        r.restart();
    });
    let check_rollout = Callback::new(move |_: ()| {
        let mut f = failed;
        f.set(None);
        let mut a = attempt;
        a.set(None);
        let mut lst = feat_r;
        lst.restart();
    });
    let busy = attempt.read().is_some();
    let reason_text = reason.read().clone();
    let failed_now = failed.read().clone();
    let notice_now = notice.read().clone();
    let picked_now = picked.read().clone();
    let pkg_now = pkg.read().clone();
    let scen_now = scen.read().clone();
    let query_now = query.read().clone();
    let ready_tab = {
        let got = ready_r.read();
        match view((*got).as_ref()) {
            View::Wait => rsx! { p { class: "it-muted", "Loading…" } },
            View::Fail(error) => rd_fail(
                error,
                retry_ready,
                "Business readiness is not available on this access path.",
            ),
            View::Ready(page) => {
                let pending = pending_gate_count(&page.capabilities);
                let shown: Vec<Capability> = page
                    .capabilities
                    .iter()
                    .filter(|item| capability_matches(item, &pkg_now, &scen_now, &query_now))
                    .cloned()
                    .collect();
                let company = &page.company_acceptance;
                let release = &page.release_acceptance;
                rsx! {
                    section { class: "it-tiles", aria_label: "Sign-off summary",
                        div { class: "it-tile",
                            span { class: "it-tile-label", "Company acceptance" }
                            span { class: "it-tile-value", "{sign(page.company_sign_off)}" }
                            span { class: "it-tile-caption", "{company.status} · version {company.version}" }
                        }
                        div { class: "it-tile",
                            span { class: "it-tile-label", "Setup sign-off" }
                            span { class: "it-tile-value", "{sign(page.setup_sign_off)}" }
                            span { class: "it-tile-caption", "Independent of company acceptance" }
                        }
                        div { class: "it-tile",
                            span { class: "it-tile-label", "Release acceptance" }
                            span { class: "it-tile-value", "{sign(page.release_sign_off)}" }
                            span { class: "it-tile-caption", "{release.state} · {release.inputs.scope_version}" }
                        }
                        div { class: "it-tile",
                            span { class: "it-tile-label", "Inventory gates pending" }
                            span { class: "it-tile-value", "{pending}" }
                            span { class: "it-tile-caption", "{page.capabilities.len()} capabilities · {page.scenarios.len()} scenarios" }
                        }
                    }
                    section { class: "it-card", aria_label: "Release acceptance",
                        h2 { class: "it-h2", "Release acceptance · {sign(page.release_sign_off)}" }
                        p { class: "it-muted", "Company setup, test observations and release acceptance are separate decisions. The ten-working-day checkpoint is a readiness review, not a launch date." }
                        p { class: "it-muted", "Build {release.inputs.software_version} · configuration revision {release.inputs.configuration_revision} · setup version {release.inputs.setup_version} · ledger {page.evidence_ledger_sha256}" }
                        if !release.blockers.is_empty() {
                            ul { class: "rd-blockers",
                                for blocker in release.blockers.clone() {
                                    li { key: "{blocker}", "{blocker}" }
                                }
                            }
                        }
                        div { class: "it-rows",
                            for gate in release.gates.clone() {
                                div { class: "it-row", key: "{gate.id}",
                                    span {
                                        span { class: "it-row-title", "{gate.label}" }
                                        span { class: "it-row-sub", "{gate.owner} · {gate.permission}" }
                                        if let Some(text) = &gate.reason {
                                            span { class: "it-row-sub", "{text}" }
                                        }
                                    }
                                    span { class: "it-row-amount", "{gate.state}" }
                                }
                            }
                        }
                        if let Some(record) = &release.release {
                            dl { class: "it-fields",
                                div { class: "it-field", dt { "Release" }, dd { "{record.id} · version {record.version}" } }
                                div { class: "it-field", dt { "Requested by" }, dd { "{record.requested_by}" } }
                                div { class: "it-field", dt { "Evidence SHA-256" }, dd { "{record.evidence_sha256}" } }
                                div { class: "it-field", dt { "Created" }, dd { "{when(record.created_at)}" } }
                            }
                        }
                    }
                    section { class: "it-card", aria_label: "Company acceptance",
                        h2 { class: "it-h2", "Company acceptance · {company.status}" }
                        p { class: "it-muted", "Checks, blockers and recorded events from the current Company workspace scope." }
                        if !company.blockers.is_empty() {
                            ul { class: "rd-blockers",
                                for blocker in company.blockers.clone() {
                                    li { key: "{blocker}", "{blocker}" }
                                }
                            }
                        }
                        div { class: "it-rows",
                            for check in company.checks.clone() {
                                div { class: "it-row", key: "{check.id}",
                                    span {
                                        span { class: "it-row-title", "{check.label}" }
                                        span { class: "it-row-sub", "{check.owner} · {check.detail}" }
                                    }
                                    span { class: "it-row-amount", "{ready_text(check.ready)}" }
                                }
                            }
                        }
                        dl { class: "it-fields",
                            div { class: "it-field", dt { "Requested by" }, dd { "{company.requested_by.clone().unwrap_or_default()}" } }
                            div { class: "it-field", dt { "Reviewed by" }, dd { "{company.reviewed_by.clone().unwrap_or_default()}" } }
                            div { class: "it-field", dt { "Updated" }, dd { "{when_opt(company.updated_at)}" } }
                            div { class: "it-field", dt { "Events" }, dd { "{company.events.len()}" } }
                            div { class: "it-field", dt { "Can submit / review / revoke" }, dd { "{company.can_submit} / {company.can_review} / {company.can_revoke}" } }
                        }
                    }
                    section { class: "it-card", aria_label: "Capability inventory",
                        h2 { class: "it-h2", "Workspace capability inventory" }
                        p { class: "it-muted", "{shown.len()} matching capabilities. Implementation labels and passing subsets are not business sign-off." }
                        label { class: "it-form-label", "Work package",
                            select {
                                class: "it-select",
                                value: "{pkg_now}",
                                onchange: move |evt| pkg.set(evt.value()),
                                option { value: "", "All packages" }
                                for letter in ["A", "B", "C", "D", "E", "F", "G", "H", "I"] {
                                    option { key: "{letter}", value: "{letter}", "{letter}" }
                                }
                            }
                        }
                        label { class: "it-form-label", "Scenario",
                            select {
                                class: "it-select",
                                value: "{scen_now}",
                                onchange: move |evt| scen.set(evt.value()),
                                option { value: "", "All scenarios" }
                                for scenario in page.scenarios.clone() {
                                    option { value: "{scenario.id}", key: "{scenario.id}", "{scenario.id} · {scenario.capability_ids.len()} capabilities" }
                                }
                            }
                        }
                        label { class: "it-search", "Capability or owner",
                            input {
                                class: "it-search-input",
                                value: "{query_now}",
                                aria_label: "Capability or owner",
                                oninput: move |evt| query.set(evt.value()),
                            }
                        }
                        button {
                            class: "it-btn it-btn-ghost",
                            onclick: move |_| {
                                pkg.set(String::new());
                                scen.set(String::new());
                                query.set(String::new());
                            },
                            "Clear filters"
                        }
                        if shown.is_empty() {
                            div { class: "it-empty",
                                p { class: "it-empty-title", "No capabilities match these filters" }
                            }
                        }
                        for capability in shown {
                            div { class: "rd-cap", key: "{capability.id}",
                                p { class: "it-row-title", "{capability.package} · {capability.label}" }
                                p { class: "it-muted", "{capability.id} · {capability.owner}" }
                                p { class: "it-muted", "{capability.implementation_status}" }
                                if !capability.implementation_gap.is_empty() {
                                    p { class: "it-muted", "{capability.implementation_gap}" }
                                }
                                div { class: "rd-gates",
                                    for (name, state) in capability.gates.clone() {
                                        span { class: "rd-gate", key: "{name}", "{name}: {state}" }
                                    }
                                }
                                p { class: "it-muted", "Scenarios {capability.scenarios.join(\", \")} · gaps {capability.gaps.join(\", \")} · {capability.observations.len()} observations" }
                                for observation in capability.observations.clone() {
                                    details { class: "rd-obs", key: "{observation.id}",
                                        summary { "{observation.gate} · {observation.environment} · {observation.outcome}" }
                                        p { class: "it-muted", "{observation.scope}" }
                                        p { class: "it-muted", "{observation.observed_at} · {observation.recorded_by} · {observation.evidence_count} evidence files" }
                                        if !observation.limitations.is_empty() {
                                            ul { class: "rd-blockers",
                                                for limitation in observation.limitations.clone() {
                                                    li { key: "{limitation}", "{limitation}" }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    };
    let now_stamp = suite_stamp(&holding_slug, &bound.read().scope_stamp());
    let pilot_tab = {
        let got = feat_r.read();
        match view((*got).as_ref()) {
            View::Wait => rsx! { p { class: "it-muted", "Loading…" } },
            View::Fail(error) => rd_fail(
                error,
                retry_feat,
                "Pilot features are not available on this access path.",
            ),
            View::Ready(page) => {
                let pilot = pilot_features(page);
                rsx! {
                    section { class: "it-card", aria_label: "Pilot feature rollout",
                        h2 { class: "it-h2", "Pilot feature rollout" }
                        p { class: "it-muted", "Production starts with every module off. Activate only the hotel and restaurant modules approved for this company. Switching off a module stops new work; historical records stay readable where authorized." }
                        if let Some(text) = &notice_now {
                            p { class: "it-done", role: "status", "{text}" }
                        }
                        if let Some(error) = &failed_now {
                            div { class: "it-load-error",
                                p { class: "it-error", role: "alert", "{error_line(error)}" }
                                p { class: "it-muted", "Nothing was submitted again. Reload to check the current state." }
                                button {
                                    class: "it-btn it-btn-ghost",
                                    onclick: move |_| check_rollout.call(()),
                                    "Reload pilot features"
                                }
                            }
                        }
                        if pilot.is_empty() {
                            div { class: "it-empty",
                                p { class: "it-empty-title", "No pilot modules in the catalogue" }
                                p { class: "it-muted", "The catalogue returned no entries for the hotel pilot scope." }
                            }
                        }
                        for feature in pilot {
                            div { class: "rd-cap", key: "{feature.id}",
                                p { class: "it-row-title", "{feature.name}" }
                                p { class: "it-muted", {if feature.environment == "development" { "Development state" } else { "Production state" }}, ": {feature.state} · rollout {feature.rollout} · version {feature.version}" }
                                p { class: "it-muted", "Setup: {setup_text(&feature)} · access: {permitted_text(feature.permitted)} · evidence: {accepted_text(feature.production_accepted)} · business: {accepted_text(feature.business_accepted)} · delivery {feature.delivery}" }
                                if let Some(text) = &feature.reason {
                                    p { class: "it-muted", "Last reason: {text} · {when_opt(feature.changed_at)}" }
                                }
                                if !feature.permitted {
                                    p { class: "it-muted", "Rollout change is not permitted for your access. Ask a holding administrator if this change is required." }
                                } else if picked_now.as_ref() == Some(&feature.id) {
                                    label { class: "it-form-label", "Reason for the change",
                                        input {
                                            class: "rd-reason",
                                            value: "{reason_text}",
                                            aria_label: "Reason for the change",
                                            disabled: busy,
                                            oninput: move |evt| reason.set(evt.value()),
                                        }
                                    }
                                    p { class: "it-muted", "A reason of 3 to 1,000 characters is required and is recorded with the change." }
                                    div { class: "rd-actions",
                                        button {
                                            class: "it-btn",
                                            disabled: busy || feature.rollout == "pilot" || !rollout_ok(&reason_text),
                                            onclick: {
                                                let activate = feature.clone();
                                                let activate_reason = reason_text.clone();
                                                let attempt_stamp = now_stamp.clone();
                                                move |_| {
                                                    let key = rollout_key(&activate, "pilot", &activate_reason);
                                                    failed.set(None);
                                                    notice.set(None);
                                                    attempt.set(Some(RolloutAttempt { feature: activate.clone(), state: "pilot".to_owned(), reason: activate_reason.clone(), key, stamp: attempt_stamp.clone() }));
                                                }
                                            },
                                            "Activate pilot"
                                        }
                                        button {
                                            class: "it-btn it-btn-ghost",
                                            disabled: busy || feature.rollout == "off" || !rollout_ok(&reason_text),
                                            onclick: {
                                                let deactivate = feature.clone();
                                                let deactivate_reason = reason_text.clone();
                                                let attempt_stamp = now_stamp.clone();
                                                move |_| {
                                                    let key = rollout_key(&deactivate, "off", &deactivate_reason);
                                                    failed.set(None);
                                                    notice.set(None);
                                                    attempt.set(Some(RolloutAttempt { feature: deactivate.clone(), state: "off".to_owned(), reason: deactivate_reason.clone(), key, stamp: attempt_stamp.clone() }));
                                                }
                                            },
                                            "Switch off"
                                        }
                                    }
                                } else {
                                    div { class: "rd-actions",
                                        button {
                                            class: "it-btn it-btn-ghost",
                                            disabled: busy,
                                            onclick: move |_| {
                                                let same = picked.read().as_ref() == Some(&feature.id);
                                                picked.set(Some(feature.id.clone()));
                                                if !same {
                                                    failed.set(None);
                                                    notice.set(None);
                                                    reason.set(String::new());
                                                }
                                            },
                                            "Change rollout"
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    };
    let health_tab = {
        let got = health_r.read();
        match view((*got).as_ref()) {
            View::Wait => rsx! { p { class: "it-muted", "Loading…" } },
            View::Fail(error) => rd_fail(
                error,
                retry_health,
                "Scoped platform health is not available on this access path.",
            ),
            View::Ready(page) => rsx! {
                section { class: "it-tiles", aria_label: "Platform health summary",
                    div { class: "it-tile",
                        span { class: "it-tile-label", "Customers" }
                        span { class: "it-tile-value", "{page.total_holdings}" }
                        span { class: "it-tile-caption", "Active customer bindings" }
                    }
                    div { class: "it-tile",
                        span { class: "it-tile-label", "Pending jobs" }
                        span { class: "it-tile-value", "{page.total_pending}" }
                        span { class: "it-tile-caption", "Waiting for projection or worker retry" }
                    }
                    div { class: "it-tile",
                        span { class: "it-tile-label", "Dead letters" }
                        span { class: "it-tile-value", "{page.total_dead_letters}" }
                        span { class: "it-tile-caption", "Require operator recovery" }
                    }
                    div { class: "it-tile",
                        span { class: "it-tile-label", "Claimed" }
                        span { class: "it-tile-value", "{page.total_claimed}" }
                        span { class: "it-tile-caption", "Currently leased by a worker" }
                    }
                }
                section { class: "it-card", aria_label: "Operational health",
                    h2 { class: "it-h2", "Operational health" }
                    p { class: "it-muted", "Snapshot {when(page.generated_at)} · platform role {page.actor_role}" }
                    if page.control_health.is_empty() {
                        p { class: "it-muted", "No control-plane heartbeat has been recorded yet." }
                    }
                    div { class: "it-rows",
                        for health in page.control_health.clone() {
                            div { class: "it-row", key: "{health.service}",
                                span {
                                    span { class: "it-row-title", "{health.service}" }
                                    span { class: "it-row-sub", "{health.details}" }
                                }
                                span { class: "it-row-amount", "{when(health.heartbeat_at)}" }
                            }
                        }
                    }
                    for holding in page.holdings.clone() {
                        div { class: "rd-cap", key: "{holding.id}",
                            p { class: "it-row-title", "{holding.display_name}" }
                            dl { class: "it-fields",
                                div { class: "it-field", dt { "Holding" }, dd { "{holding.slug} · {holding.id}" } }
                                div { class: "it-field", dt { "Status" }, dd { "{holding.status}" } }
                                div { class: "it-field", dt { "Pending / dead letters / claimed" }, dd { "{holding.pending_events} / {holding.dead_letter_events} / {holding.claimed_events}" } }
                                div { class: "it-field", dt { "Oldest pending" }, dd { "{when_opt(holding.oldest_pending_at)}" } }
                                div { class: "it-field", dt { "Job heartbeat" }, dd { "{when_opt(holding.job_heartbeat_at)}" } }
                                div { class: "it-field", dt { "Migrations" }, dd { "{holding.migration_track} · applied {holding.migration_applied} · pending {holding.migration_pending}" } }
                            }
                            if let Some(text) = &holding.error {
                                p { class: "it-error", "{text}" }
                            }
                            if let Some(text) = &holding.migration_error {
                                p { class: "it-error", "{text}" }
                            }
                            if let Some(text) = &holding.migration_latest {
                                p { class: "it-muted", "Latest applied: {text}" }
                            }
                        }
                    }
                }
            },
        }
    };
    let current = tab.read();
    rsx! {
        div { class: "it-root",
            style { "{CSS}\n{EXTRA}" }
            div { class: "it-head",
                p { class: "it-eyebrow", "Technology · {holding_slug}" }
                h1 { class: "it-title", "Business readiness" }
                p { class: "it-muted", "Release acceptance, pilot feature rollout and scoped platform health for this company." }
            }
            nav { class: "it-nav", role: "tablist", aria_label: "Readiness views",
                for item in Tab::all() {
                    button {
                        key: "{item.id()}",
                        id: "{item.id()}",
                        class: if *current == item { "it-tab it-tab-active" } else { "it-tab" },
                        role: "tab",
                        aria_selected: if *current == item { "true" } else { "false" },
                        tabindex: if *current == item { "0" } else { "-1" },
                        onclick: move |_| tab.set(item),
                        onkeydown: move |evt| {
                            let next = match evt.key() {
                                Key::Named(NamedKey::ArrowRight) => Some(item.step(true)),
                                Key::Named(NamedKey::ArrowLeft) => Some(item.step(false)),
                                Key::Named(NamedKey::Home) => Some(Tab::Readiness),
                                Key::Named(NamedKey::End) => Some(Tab::Health),
                                _ => None,
                            };
                            if let Some(next) = next {
                                evt.prevent_default();
                                tab.set(next);
                                focus_tab(next.id());
                            }
                        },
                        "{item.label()}"
                    }
                }
            }
            if *current == Tab::Readiness {
                div { role: "tabpanel", aria_labelledby: "{Tab::Readiness.id()}", class: "it-panel",
                    {ready_tab}
                }
            }
            if *current == Tab::Pilot {
                div { role: "tabpanel", aria_labelledby: "{Tab::Pilot.id()}", class: "it-panel",
                    {pilot_tab}
                }
            }
            if *current == Tab::Health {
                div { role: "tabpanel", aria_labelledby: "{Tab::Health.id()}", class: "it-panel",
                    {health_tab}
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::future::Future;
    use std::task::{Context as TaskContext, Poll, Waker};

    fn run<T>(future: impl Future<Output = T>) -> T {
        let mut future = Box::pin(future);
        let waker = Waker::noop();
        let mut cx = TaskContext::from_waker(&waker);
        loop {
            match future.as_mut().poll(&mut cx) {
                Poll::Ready(value) => return value,
                Poll::Pending => std::thread::yield_now(),
            }
        }
    }

    #[derive(Clone)]
    struct Rec {
        log: std::sync::Arc<std::sync::Mutex<Vec<(String, String, Vec<(String, String)>, String)>>>,
        reply: std::sync::Arc<Result<(u16, String), String>>,
    }

    impl Rec {
        fn new(status: u16, body: &str) -> Self {
            Self {
                log: std::sync::Arc::new(std::sync::Mutex::new(Vec::new())),
                reply: std::sync::Arc::new(Ok((status, body.to_owned()))),
            }
        }

        fn post_down(message: &str) -> Self {
            Self {
                log: std::sync::Arc::new(std::sync::Mutex::new(Vec::new())),
                reply: std::sync::Arc::new(Err(message.to_owned())),
            }
        }

        fn calls(&self) -> Vec<(String, String, Vec<(String, String)>, String)> {
            self.log.lock().expect("log lock").clone()
        }
    }

    impl Transport for Rec {
        fn get(
            &self,
            url: &str,
            headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            self.log.lock().expect("log lock").push((
                "GET".to_owned(),
                url.to_owned(),
                headers.to_vec(),
                String::new(),
            ));
            match self.reply.as_ref() {
                Ok((status, body)) => Ok(TransportResponse {
                    status: *status,
                    body: body.clone(),
                }),
                Err(message) => Err(message.clone()),
            }
        }

        fn post(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.log.lock().expect("log lock").push((
                "POST".to_owned(),
                url.to_owned(),
                headers.to_vec(),
                body.to_owned(),
            ));
            match self.reply.as_ref() {
                Ok((status, text)) => Ok(TransportResponse {
                    status: *status,
                    body: text.clone(),
                }),
                Err(message) => Err(message.clone()),
            }
        }

        fn patch(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.log.lock().expect("log lock").push((
                "PATCH".to_owned(),
                url.to_owned(),
                headers.to_vec(),
                body.to_owned(),
            ));
            match self.reply.as_ref() {
                Ok((status, text)) => Ok(TransportResponse {
                    status: *status,
                    body: text.clone(),
                }),
                Err(message) => Err(message.clone()),
            }
        }
    }

    fn port(rec: Rec) -> HttpReadiness<Rec> {
        let context = Context::new(
            "co-1",
            "as-1",
            7,
            3,
            Some("branch-1".to_owned()),
            Some("dept-1".to_owned()),
        )
        .expect("test context");
        HttpReadiness::new(
            "https://acme.example.test",
            "acme",
            vec![
                ("x-erpx-context-user".to_owned(), "user-1".to_owned()),
                (
                    "x-erpx-context-permissions".to_owned(),
                    "organization.manage".to_owned(),
                ),
                ("x-erpx-context-scope".to_owned(), "holding".to_owned()),
            ],
            rec,
        )
        .with_context(context)
        .with_origin("https://acme.example.test")
    }

    fn feature() -> Feature {
        Feature {
            id: "pms".to_owned(),
            name: "PMS".to_owned(),
            state: "Pilot".to_owned(),
            delivery: "partial".to_owned(),
            rollout: "off".to_owned(),
            version: 2,
            setup_ready: true,
            setup_checked: true,
            production_accepted: false,
            business_accepted: false,
            permitted: true,
            environment: "development".to_owned(),
            reason: None,
            changed_at: None,
        }
    }

    #[test]
    fn readiness_uses_exact_route_without_branch_scope_headers() {
        let body = r#"{"data":{"scope":"workspace_simulation","companySignOff":true,"setupSignOff":true,"releaseSignOff":false,"releaseAcceptance":{"state":"pending","inputs":{"scopeVersion":"thai-hotel-v1-crm-analytics","softwareVersion":"1.0","configurationRevision":4,"setupVersion":2,"setupAccepted":true,"establishmentCount":1,"currencyCompatible":true},"release":null,"gates":[{"id":"hotel","label":"Hotel","owner":"Hotel manager","permission":"pms.approve","state":"pending","reviewerId":null,"reason":null,"reviewedAt":null}],"blockers":["Hotel: independent acceptance pending."]},"companyAcceptance":{"companyId":"co-1","status":"accepted","version":2,"checks":[{"id":"branches","label":"Branches","ready":true,"owner":"Organization","detail":"1 branch"}],"blockers":[],"canSubmit":false,"canReview":false,"canRevoke":true,"requestedBy":"user-1","reviewedBy":"user-2","reason":"Ready","reviewReason":null,"updatedAt":11,"events":[{"id":"ev-1","action":"accepted","actor_id":"user-2","version":2,"reason":"Done","created_at":11}]},"evidenceLedgerSha256":"abc","capabilities":[{"id":"pms/rooms","label":"Rooms","owner":"PMS","package":"F","scenarios":["S01"],"gaps":[],"implementation":{"status":"flow_accepted","gap":"gap text"},"gates":{"automated":{"state":"pending"}},"observations":[]}],"scenarios":[{"id":"S01","capabilityIds":["pms/rooms"],"observationIds":[]}]}}"#;
        let rec = Rec::new(200, body);
        let page = run(port(rec.clone()).readiness()).expect("readiness");
        assert!(page.company_sign_off);
        assert_eq!(page.release_acceptance.gates[0].id, "hotel");
        assert_eq!(page.company_acceptance.events[0].actor_id, "user-2");
        assert_eq!(pending_gate_count(&page.capabilities), 1);
        let calls = rec.calls();
        assert_eq!(
            calls[0].1,
            "https://acme.example.test/api/v1/holdings/acme/business-readiness"
        );
        let names: Vec<String> = calls[0]
            .2
            .iter()
            .map(|(name, _)| name.to_lowercase())
            .collect();
        assert!(!names.iter().any(|name| name == "x-erpx-context-branch"));
        assert!(!names.iter().any(|name| name == "x-erpx-context-department"));
        assert!(!names.iter().any(|name| name == "x-erpx-workspace-branch"));
        assert!(names.iter().any(|name| name == "x-erpx-context-user"));
        assert!(names.iter().any(|name| name == "x-erpx-context-scope"));
    }

    #[test]
    fn stamp_guard_rejects_swapped_readiness_port_outcome() {
        let body = r#"{"data":{"scope":"workspace_simulation","companySignOff":true,"setupSignOff":true,"releaseSignOff":false,"releaseAcceptance":{"state":"pending","inputs":{"scopeVersion":"thai-hotel-v1-crm-analytics","softwareVersion":"1.0","configurationRevision":4,"setupVersion":2,"setupAccepted":true,"establishmentCount":1,"currencyCompatible":true},"release":null,"gates":[{"id":"hotel","label":"Hotel","owner":"Hotel manager","permission":"pms.approve","state":"pending","reviewerId":null,"reason":null,"reviewedAt":null}],"blockers":["Hotel: independent acceptance pending."]},"companyAcceptance":{"companyId":"co-1","status":"accepted","version":2,"checks":[{"id":"branches","label":"Branches","ready":true,"owner":"Organization","detail":"1 branch"}],"blockers":[],"canSubmit":false,"canReview":false,"canRevoke":true,"requestedBy":"user-1","reviewedBy":"user-2","reason":"Ready","reviewReason":null,"updatedAt":11,"events":[{"id":"ev-1","action":"accepted","actor_id":"user-2","version":2,"reason":"Done","created_at":11}]},"evidenceLedgerSha256":"abc","capabilities":[{"id":"pms/rooms","label":"Rooms","owner":"PMS","package":"F","scenarios":["S01"],"gaps":[],"implementation":{"status":"flow_accepted","gap":"gap text"},"gates":{"automated":{"state":"pending"}},"observations":[]}],"scenarios":[{"id":"S01","capabilityIds":["pms/rooms"],"observationIds":[]}]}}"#;
        let old_port = port(Rec::new(200, body));
        let new_port = port(Rec::new(200, body)).with_context(
            Context::new(
                "co-2",
                "as-2",
                9,
                4,
                Some("branch-1".to_owned()),
                Some("dept-1".to_owned()),
            )
            .expect("new context"),
        );
        assert_ne!(old_port.scope_stamp(), new_port.scope_stamp());
        let started_old = old_port.scope_stamp();
        let switched = stamp_guard(
            &started_old,
            &new_port.scope_stamp(),
            run(old_port.readiness()),
        );
        assert!(
            matches!(switched, Err(ItError::Unavailable(ref text)) if text.contains("context changed")),
            "{switched:?}"
        );
        let started_new = new_port.scope_stamp();
        let fresh = stamp_guard(
            &started_new,
            &new_port.scope_stamp(),
            run(new_port.readiness()),
        )
        .expect("fresh readiness");
        assert!(fresh.company_sign_off);
    }

    #[test]
    fn features_filter_to_pilot_modules() {
        let body = r#"{"data":[{"id":"pms","name":"PMS","state":"Pilot","delivery":"partial","rollout":"off","version":2,"setupReady":true,"setupChecked":true,"productionAccepted":false,"businessAccepted":false,"permitted":true,"environment":"development"},{"id":"agent","name":"Agent","state":"Prototype","delivery":"prototype","rollout":"off","version":0,"setupReady":false,"setupChecked":false,"productionAccepted":false,"businessAccepted":false,"permitted":false,"environment":"production"}]}"#;
        let rec = Rec::new(200, body);
        let rows = run(port(rec.clone()).features()).expect("features");
        let pilot = pilot_features(&rows);
        assert_eq!(pilot.len(), 1);
        assert_eq!(pilot[0].id, "pms");
        assert_eq!(
            rec.calls()[0].1,
            "https://acme.example.test/api/v1/holdings/acme/feature-catalogue"
        );
    }

    #[test]
    fn rollout_posts_exact_body_with_stable_key_and_origin() {
        let rec = Rec::new(200, r#"{"data":{"id":"pms","state":"pilot","version":3}}"#);
        let item = feature();
        let key = rollout_key(&item, "pilot", "  Hotel pilot starts  ");
        assert_eq!(key, rollout_key(&item, "pilot", "Hotel pilot starts"));
        assert!(valid_command_key(&key));
        let receipt =
            run(port(rec.clone()).set_rollout(&item, "pilot", "Hotel pilot starts", &key))
                .expect("rollout");
        assert_eq!(receipt.version, 3);
        let calls = rec.calls();
        assert_eq!(calls[0].0, "POST");
        assert_eq!(
            calls[0].1,
            "https://acme.example.test/api/v1/holdings/acme/feature-catalogue"
        );
        let sent: Value = serde_json::from_str(&calls[0].3).expect("sent body");
        assert_eq!(sent["moduleId"], "pms");
        assert_eq!(sent["state"], "pilot");
        assert_eq!(sent["expectedVersion"], 2);
        assert_eq!(sent["reason"], "Hotel pilot starts");
        let headers = &calls[0].2;
        assert!(
            headers
                .iter()
                .any(|(n, v)| n == "idempotency-key" && *v == key)
        );
        assert!(
            headers
                .iter()
                .any(|(n, v)| n == "origin" && v == "https://acme.example.test")
        );
        assert!(
            headers
                .iter()
                .any(|(n, v)| n == "content-type" && v == "application/json")
        );
    }

    #[test]
    fn tab_step_wraps_and_home_end_targets() {
        assert_eq!(Tab::Readiness.step(true), Tab::Pilot);
        assert_eq!(Tab::Pilot.step(true), Tab::Health);
        assert_eq!(Tab::Health.step(true), Tab::Readiness);
        assert_eq!(Tab::Readiness.step(false), Tab::Health);
        assert_eq!(Tab::Health.step(false), Tab::Pilot);
        assert_eq!(Tab::all().len(), 3);
    }

    #[test]
    fn rollout_rejects_short_reason_non_pilot_and_uncertain_post() {
        assert!(!rollout_ok("ab"));
        assert!(!rollout_ok("  ab  "));
        assert!(rollout_ok("abc"));
        let rec = Rec::new(200, "{}");
        let mut other = feature();
        other.id = "agent".to_owned();
        let err =
            run(port(rec.clone()).set_rollout(&other, "pilot", "Hotel pilot starts", "k-12345678"))
                .expect_err("non pilot");
        assert!(matches!(err, ItError::Invalid(_)));
        assert!(rec.calls().is_empty());
        let mut denied = feature();
        denied.permitted = false;
        let err = run(port(rec.clone()).set_rollout(&denied, "pilot", "Hotel pilot starts", "k-12345678"))
            .expect_err("not permitted");
        assert!(matches!(err, ItError::Invalid(_)));
        assert!(rec.calls().is_empty());
        let down = Rec::post_down("connection lost");
        let err = run(port(down).set_rollout(&feature(), "off", "Hotel pilot stops", "k-12345678"))
            .expect_err("uncertain");
        assert!(matches!(err, ItError::Uncertain(_)));
    }

    #[test]
    fn platform_health_uses_platform_route_without_holding_prefix() {
        let body = r#"{"data":{"generatedAt":100,"actorRole":"platform_admin","controlHealth":[{"service":"jobs","heartbeatAt":90,"details":"ok"}],"holdings":[{"id":"h001","slug":"acme","displayName":"Acme","status":"active","pendingEvents":3,"deadLetterEvents":1,"claimedEvents":0,"oldestPendingAt":50,"jobHeartbeatAt":90,"error":null,"deadLetters":[],"migrations":{"track":"holding-write","applied":9,"pending":["0010"],"latestApplied":"0009","error":null}}],"totals":{"holdings":1,"pendingEvents":3,"deadLetterEvents":1,"claimedEvents":0}}}"#;
        let rec = Rec::new(200, body);
        let health = run(port(rec.clone()).platform_health()).expect("health");
        assert_eq!(health.actor_role, "platform_admin");
        assert_eq!(health.total_dead_letters, 1);
        assert_eq!(health.holdings[0].migration_pending, 1);
        assert_eq!(health.control_health[0].service, "jobs");
        assert_eq!(
            rec.calls()[0].1,
            "https://acme.example.test/api/v1/platform/operations"
        );
    }

    #[test]
    fn forbidden_maps_to_denied_and_conflict_stays_conflict() {
        let denied = Rec::new(
            403,
            r#"{"error":{"code":"COMPANY_READINESS_ACCESS_REQUIRED","message":"denied"}}"#,
        );
        let err = run(port(denied).readiness()).expect_err("denied");
        assert_eq!(err, ItError::Denied("denied".to_owned()));
        let conflict = Rec::new(
            409,
            r#"{"error":{"code":"FEATURE_ROLLOUT_VERSION_CONFLICT","message":"stale"}}"#,
        );
        let item = feature();
        let err =
            run(port(conflict).set_rollout(&item, "pilot", "Hotel pilot starts", "k-12345678"))
                .expect_err("conflict");
        assert!(matches!(err, ItError::Conflict(_)));
    }

    #[test]
    fn readiness_422_access_code_denies_but_read_invalid_stays_invalid() {
        let denied = Rec::new(
            422,
            r#"{"error":{"code":"COMPANY_READINESS_ACCESS_REQUIRED","message":"no access"}}"#,
        );
        let err = run(port(denied).readiness()).expect_err("denied");
        assert_eq!(err, ItError::Denied("no access".to_owned()));
        let invalid = Rec::new(
            422,
            r#"{"error":{"code":"ORGANIZATION_BUSINESS_READINESS_READ_INVALID","message":"Use one bounded business-readiness read."}}"#,
        );
        let err = run(port(invalid).readiness()).expect_err("invalid");
        assert_eq!(
            err,
            ItError::Invalid("Use one bounded business-readiness read.".to_owned())
        );
    }

    #[test]
    fn capability_filter_matches_package_scenario_and_text() {
        let cap = Capability {
            id: "pms/rooms".to_owned(),
            label: "Rooms".to_owned(),
            owner: "PMS team".to_owned(),
            package: "F".to_owned(),
            scenarios: vec!["S01".to_owned()],
            gaps: vec![],
            implementation_status: "flow_accepted".to_owned(),
            implementation_gap: String::new(),
            gates: vec![("automated".to_owned(), "pending".to_owned())],
            observations: vec![],
        };
        assert!(capability_matches(&cap, "", "", ""));
        assert!(capability_matches(&cap, "F", "S01", "rooms"));
        assert!(!capability_matches(&cap, "A", "", ""));
        assert!(!capability_matches(&cap, "", "S02", ""));
        assert!(!capability_matches(&cap, "", "", "missing"));
    }

    #[test]
    fn suite_stamp_differs_on_holding_switch_and_role_downgrade() {
        assert_ne!(suite_stamp("acme", ""), suite_stamp("northstar", ""));
        assert_eq!(suite_stamp("acme", "s"), suite_stamp("acme", "s"));
        let old_port = port(Rec::new(200, "{}"));
        let downgraded = port(Rec::new(200, "{}")).with_context(
            Context::new(
                "co-1",
                "as-1",
                7,
                2,
                Some("branch-1".to_owned()),
                Some("dept-1".to_owned()),
            )
            .expect("downgraded context"),
        );
        assert_ne!(
            suite_stamp("acme", &old_port.scope_stamp()),
            suite_stamp("acme", &downgraded.scope_stamp())
        );
    }

    #[test]
    fn late_rollout_outcome_rejected_after_scope_change() {
        let started = suite_stamp("acme", "stamp-a");
        assert!(attempt_current(&started, &started, "k-1", "k-1"));
        assert!(!attempt_current(
            &started,
            &suite_stamp("northstar", "stamp-a"),
            "k-1",
            "k-1"
        ));
        assert!(!attempt_current(
            &started,
            &suite_stamp("acme", "stamp-b"),
            "k-1",
            "k-1"
        ));
        assert!(!attempt_current(&started, &started, "k-1", "k-2"));
    }

    #[test]
    fn late_load_outcomes_rejected_after_holding_switch() {
        let ready_body = r#"{"data":{"scope":"workspace_simulation","companySignOff":true,"setupSignOff":true,"releaseSignOff":false,"releaseAcceptance":{"state":"pending","inputs":{"scopeVersion":"thai-hotel-v1-crm-analytics","softwareVersion":"1.0","configurationRevision":4,"setupVersion":2,"setupAccepted":true,"establishmentCount":1,"currencyCompatible":true},"release":null,"gates":[],"blockers":[]},"companyAcceptance":{"companyId":"co-1","status":"accepted","version":2,"checks":[],"blockers":[],"canSubmit":false,"canReview":false,"canRevoke":true,"requestedBy":null,"reviewedBy":null,"reason":null,"reviewReason":null,"updatedAt":null,"events":[]},"evidenceLedgerSha256":"abc","capabilities":[],"scenarios":[]}}"#;
        let feat_body = r#"{"data":[{"id":"pms","name":"PMS","state":"Pilot","delivery":"partial","rollout":"off","version":2,"setupReady":true,"setupChecked":true,"productionAccepted":false,"businessAccepted":false,"permitted":true,"environment":"development"}]}"#;
        let health_body = r#"{"data":{"generatedAt":100,"actorRole":"platform_admin","controlHealth":[],"holdings":[],"totals":{"holdings":0,"pendingEvents":0,"deadLetterEvents":0,"claimedEvents":0}}}"#;
        let northstar = |body: &str| {
            HttpReadiness::new(
                "https://acme.example.test",
                "northstar",
                vec![("x-erpx-context-user".to_owned(), "user-1".to_owned())],
                Rec::new(200, body),
            )
            .with_context(
                Context::new(
                    "co-1",
                    "as-1",
                    7,
                    3,
                    Some("branch-1".to_owned()),
                    Some("dept-1".to_owned()),
                )
                .expect("northstar context"),
            )
        };
        let old_ready = port(Rec::new(200, ready_body));
        let new_ready = northstar(ready_body);
        let old_stamp = suite_stamp("acme", &old_ready.scope_stamp());
        let new_stamp = suite_stamp("northstar", &new_ready.scope_stamp());
        assert_ne!(old_stamp, new_stamp);
        let switched = stamp_guard(&old_stamp, &new_stamp, run(old_ready.readiness()));
        assert!(
            matches!(switched, Err(ItError::Unavailable(ref text)) if text.contains("context changed")),
            "{switched:?}"
        );
        let fresh =
            stamp_guard(&new_stamp, &new_stamp.clone(), run(new_ready.readiness()))
                .expect("fresh readiness");
        assert!(fresh.company_sign_off);
        let old_feat = port(Rec::new(200, feat_body));
        let new_feat = northstar(feat_body);
        let switched = stamp_guard(&old_stamp, &new_stamp, run(old_feat.features()));
        assert!(
            matches!(switched, Err(ItError::Unavailable(ref text)) if text.contains("context changed")),
            "{switched:?}"
        );
        let fresh = stamp_guard(&new_stamp, &new_stamp.clone(), run(new_feat.features()))
            .expect("fresh features");
        assert_eq!(fresh.len(), 1);
        let old_health = port(Rec::new(200, health_body));
        let new_health = northstar(health_body);
        let switched = stamp_guard(
            &old_stamp,
            &new_stamp,
            run(old_health.platform_health()),
        );
        assert!(
            matches!(switched, Err(ItError::Unavailable(ref text)) if text.contains("context changed")),
            "{switched:?}"
        );
        let fresh = stamp_guard(
            &new_stamp,
            &new_stamp.clone(),
            run(new_health.platform_health()),
        )
        .expect("fresh health");
        assert_eq!(fresh.actor_role, "platform_admin");
    }

    #[test]
    fn late_load_outcomes_rejected_after_role_downgrade() {
        let ready_body = r#"{"data":{"scope":"workspace_simulation","companySignOff":true,"setupSignOff":true,"releaseSignOff":false,"releaseAcceptance":{"state":"pending","inputs":{"scopeVersion":"thai-hotel-v1-crm-analytics","softwareVersion":"1.0","configurationRevision":4,"setupVersion":2,"setupAccepted":true,"establishmentCount":1,"currencyCompatible":true},"release":null,"gates":[],"blockers":[]},"companyAcceptance":{"companyId":"co-1","status":"accepted","version":2,"checks":[],"blockers":[],"canSubmit":false,"canReview":false,"canRevoke":true,"requestedBy":null,"reviewedBy":null,"reason":null,"reviewReason":null,"updatedAt":null,"events":[]},"evidenceLedgerSha256":"abc","capabilities":[],"scenarios":[]}}"#;
        let feat_body = r#"{"data":[{"id":"pms","name":"PMS","state":"Pilot","delivery":"partial","rollout":"off","version":2,"setupReady":true,"setupChecked":true,"productionAccepted":false,"businessAccepted":false,"permitted":false,"environment":"development"}]}"#;
        let downgraded = |body: &str| {
            port(Rec::new(200, body)).with_context(
                Context::new(
                    "co-1",
                    "as-1",
                    7,
                    2,
                    Some("branch-1".to_owned()),
                    Some("dept-1".to_owned()),
                )
                .expect("downgraded context"),
            )
        };
        let old_ready = port(Rec::new(200, ready_body));
        let new_ready = downgraded(ready_body);
        let old_stamp = suite_stamp("acme", &old_ready.scope_stamp());
        let new_stamp = suite_stamp("acme", &new_ready.scope_stamp());
        assert_ne!(old_stamp, new_stamp);
        let switched = stamp_guard(&old_stamp, &new_stamp, run(old_ready.readiness()));
        assert!(
            matches!(switched, Err(ItError::Unavailable(ref text)) if text.contains("context changed")),
            "{switched:?}"
        );
        let fresh =
            stamp_guard(&new_stamp, &new_stamp.clone(), run(new_ready.readiness()))
                .expect("fresh readiness");
        assert!(fresh.company_sign_off);
        let old_feat = port(Rec::new(200, feat_body));
        let new_feat = downgraded(feat_body);
        let switched = stamp_guard(&old_stamp, &new_stamp, run(old_feat.features()));
        assert!(
            matches!(switched, Err(ItError::Unavailable(ref text)) if text.contains("context changed")),
            "{switched:?}"
        );
        let fresh = stamp_guard(&new_stamp, &new_stamp.clone(), run(new_feat.features()))
            .expect("fresh features");
        assert!(!fresh[0].permitted);
    }
}
