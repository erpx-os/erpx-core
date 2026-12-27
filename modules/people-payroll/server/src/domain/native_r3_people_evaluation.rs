//! Pure domain contract for the native People evaluation route
//! (`GET|POST /api/v1/holdings/{holdingSlug}/people/evaluation[...]`, catch-all).
//!
//! Every rule here mirrors the retired TypeScript route and application:
//! `products/people/ui/.../evaluation/[[...path]]/route.ts`,
//! `application/people-evaluation.ts`, `application/people-evaluation-ai.ts`,
//! `domain/people-evaluation.ts` and the UI metric schemas in
//! `modules/people-payroll/ui/src/lib/people-evaluation.ts`. No SQL and no
//! HTTP live here; `application` orchestrates and `adapters` executes.

use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{json, Value};

pub const MAX_BODY: usize = 64 * 1024;
pub const MAX_KEY: usize = 180;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EvaluationTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
}

/// Gateway-resolved work context. `permissions` carries the actor's granted
/// permission ids (the Rust successor of `WorkContext` + `requirePermission`).
#[derive(Clone, Debug, PartialEq)]
pub struct EvaluationActor {
    pub company_id: String,
    pub user_id: String,
    pub assignment_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub role: String,
    pub permissions: Vec<String>,
}

impl EvaluationActor {
    pub fn has(&self, permission: &str) -> bool {
        self.permissions.iter().any(|p| p == permission)
    }
    /// Company HR: no branch/department narrowing (TS `fullHr`).
    pub fn is_company_hr(&self) -> bool {
        self.branch_id.is_none() && self.department_id.is_none()
    }
}

/// One mounted GET read of the retired route, in dispatch order.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EvaluationGetKind {
    Workspace,
    Detail,
    EvidenceRead,
    AiStatus,
}

impl EvaluationGetKind {
    pub fn from_path(path: &[&str]) -> Option<(Self, bool)> {
        Some(match path {
            [] | ["compare"] => (Self::Workspace, false),
            ["assessments", _] => (Self::Detail, true),
            ["evidence", _] => (Self::EvidenceRead, true),
            ["ai", _] => (Self::AiStatus, true),
            _ => return None,
        })
    }
}

/// One mounted POST command, in the retired route's dispatch order.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EvaluationCommandKind {
    SaveDefinition,
    ImportMarket,
    CreateAssessment,
    SaveAssessment,
    TransitionAssessment,
    AddEvidence,
    CreateCompensationDraft,
    ConfirmPayBasis,
    ApproveCompensation,
    CancelCompensation,
    QueueAi,
}

impl EvaluationCommandKind {
    /// `(kind, path carries an id segment)` for the exact TS POST shapes.
    pub fn from_path(path: &[&str]) -> Option<(Self, bool)> {
        Some(match path {
            ["criteria"] => (Self::SaveDefinition, false),
            ["market-import"] => (Self::ImportMarket, false),
            ["assessments"] => (Self::CreateAssessment, false),
            ["assessments", _, "save"] => (Self::SaveAssessment, true),
            ["assessments", _, "transition"] => (Self::TransitionAssessment, true),
            ["assessments", _, "evidence"] => (Self::AddEvidence, true),
            ["assessments", _, "compensation"] => (Self::CreateCompensationDraft, true),
            ["basis", _] => (Self::ConfirmPayBasis, true),
            ["compensation", _, "approve"] => (Self::ApproveCompensation, true),
            ["compensation", _, "cancel"] => (Self::CancelCompensation, true),
            ["ai"] => (Self::QueueAi, false),
            _ => return None,
        })
    }

    /// TS command-ledger operation id (`commands.replay`/`commit` op).
    pub fn operation(self) -> &'static str {
        match self {
            Self::SaveDefinition => "people.evaluation.criteria.save",
            Self::ImportMarket => "people.evaluation.market.import",
            Self::CreateAssessment => "people.evaluation.assessment.create",
            Self::SaveAssessment => "people.evaluation.assessment.save",
            Self::TransitionAssessment => "people.evaluation.assessment.transition",
            Self::AddEvidence => "people.evaluation.evidence.add",
            Self::CreateCompensationDraft => "people.evaluation.compensation.create",
            Self::ConfirmPayBasis => "people.evaluation.basis.confirm",
            Self::ApproveCompensation => "people.evaluation.compensation.approve",
            Self::CancelCompensation => "people.evaluation.compensation.cancel",
            Self::QueueAi => "people.evaluation.ai.prepare",
        }
    }
}

// ---------------------------------------------------------------- errors

pub fn err(kind: FailureKind, code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(kind, code, message)
}

pub fn invalid(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::invalid(code, message)
}

pub fn validation() -> BusinessError {
    invalid(
        "VALIDATION_FAILED",
        "Check the submitted evaluation values.",
    )
}

pub fn endpoint_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "NOT_FOUND",
        "Evaluation endpoint not found.",
    )
}

pub fn command_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "NOT_FOUND",
        "Evaluation command not found.",
    )
}

pub fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the application origin.",
    )
}

pub fn command_key_required() -> BusinessError {
    invalid("COMMAND_KEY_REQUIRED", "Idempotency-Key is required.")
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PEOPLE_PAYROLL_EVALUATION_UNAVAILABLE",
        "The native People Payroll evaluation service is unavailable.",
    )
}

pub fn configuration_invalid() -> BusinessError {
    invalid(
        "PEOPLE_PAYROLL_EVALUATION_CONFIG_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

// ------------------------------------------------------------- validators

/// TS `idSchema` (trimmed string, 1..=180 chars) bounded to the id charset
/// this system mints (slugs/uuids/keys), matching the sibling native slices.
pub fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 180
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b':'))
}

pub fn valid_slug(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

pub fn valid_origin(value: &str) -> bool {
    value.starts_with("https://")
        && value.len() > 8
        && !value.ends_with('/')
        && !value[8..].contains('/')
        && !value.contains('@')
}

/// TS route rule: a present `Origin` header must equal the public origin.
pub fn origin_ok(provided: Option<&str>, expected: &str) -> bool {
    provided.is_none_or(|origin| origin == expected)
}

/// Native commit key rule (`/^[a-zA-Z0-9:_.-]{8,180}$/`).
pub fn valid_command_key(value: &str) -> bool {
    (8..=180).contains(&value.len())
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b':' | b'_' | b'.' | b'-'))
}

/// TS `reason`: trimmed string, 3..=4000 chars.
pub fn valid_reason(value: &str) -> bool {
    let trimmed = value.trim();
    (3..=4000).contains(&trimmed.len())
}

/// TS `evaluationDate`: `YYYY-MM-DD` real calendar date.
pub fn valid_date(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    let (year, month, day) = match (
        value[0..4].parse::<i32>(),
        value[5..7].parse::<i32>(),
        value[8..10].parse::<i32>(),
    ) {
        (Ok(y), Ok(m), Ok(d)) => (y, m, d),
        _ => return false,
    };
    if !(1..=12).contains(&month) {
        return false;
    }
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if leap {
                29
            } else {
                28
            }
        }
        _ => unreachable!(),
    };
    (1..=days).contains(&day)
}

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y_adj = if m <= 2 { y - 1 } else { y };
    let era = if y_adj >= 0 { y_adj } else { y_adj - 399 } / 400;
    let yoe = y_adj - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// `YYYY-MM-DD` plus whole days (TS `setUTCDate(getUTCDate()+n)` steps).
pub fn add_days(iso: &str, days: i64) -> Option<String> {
    if !valid_date(iso) {
        return None;
    }
    let (y, m, d) = (
        iso[0..4].parse::<i64>().ok()?,
        iso[5..7].parse::<i64>().ok()?,
        iso[8..10].parse::<i64>().ok()?,
    );
    let (y, m, d) = civil_from_days(days_from_civil(y, m, d) + days);
    Some(format!("{y:04}-{m:02}-{d:02}"))
}

/// UTC calendar year for the TS query-schema default (`getUTCFullYear`).
pub fn utc_year(now_ms: i64) -> i64 {
    civil_from_days(now_ms.div_euclid(86_400_000)).0
}

// ------------------------------------------------- payload shape checks
// Rust successors of the zod schemas in
// `modules/people-payroll/ui/src/lib/people-evaluation.ts`. They check the
// same fields, bounds and refinements over parsed JSON; unknown keys are
// rejected (TS `.strict()`).

fn obj(value: &Value) -> Option<&serde_json::Map<String, Value>> {
    value.as_object()
}

fn text_of<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

fn num_of(value: &Value, key: &str) -> Option<f64> {
    value.get(key).and_then(Value::as_f64)
}

fn int_of(value: &Value, key: &str) -> Option<i64> {
    value.get(key).and_then(Value::as_i64)
}

fn exact_keys(value: &Value, keys: &[&str]) -> bool {
    obj(value).is_some_and(|map| {
        map.len() == keys.len() && keys.iter().all(|k| map.contains_key(*k))
    })
}

fn is_text(value: &Value) -> bool {
    value.as_str().is_some_and(|s| {
        let t = s.trim();
        (3..=4000).contains(&t.len()) && t == s
    })
}

fn is_id(value: &Value) -> bool {
    value.as_str().is_some_and(valid_id)
}

fn is_score(value: &Value) -> bool {
    value.as_i64().is_some_and(|n| (1..=5).contains(&n))
}

fn is_ref(value: &Value) -> bool {
    exact_keys(value, &["id", "version"])
        && is_id(&value["id"])
        && value["version"].as_i64().is_some_and(|v| v > 0)
}

fn is_currency(value: &Value) -> bool {
    value.as_str().is_some_and(|s| {
        s.len() == 3 && s.bytes().all(|b| b.is_ascii_uppercase())
    })
}

fn is_date_value(value: &Value) -> bool {
    value.as_str().is_some_and(valid_date)
}

/// `definitionSchemas[kind].parse(data)` successor.
pub fn valid_definition(kind: &str, data: &Value) -> bool {
    match kind {
        "skill" => {
            exact_keys(data, &["name", "category", "behaviors", "confirmed"])
                && is_text(&data["name"])
                && matches!(
                    text_of(data, "category"),
                    Some("professional" | "knowledge" | "collaboration" | "leadership")
                )
                && data["behaviors"]
                    .as_array()
                    .is_some_and(|items| items.len() == 5 && items.iter().all(is_text))
                && data["confirmed"].is_boolean()
        }
        "role" => valid_role(data),
        "policy" => valid_policy(data),
        "benchmark" => {
            exact_keys(
                data,
                &[
                    "name",
                    "family",
                    "levelId",
                    "location",
                    "currency",
                    "source",
                    "observedOn",
                    "validUntil",
                    "basis",
                    "minimumMinor",
                    "midpointMinor",
                    "maximumMinor",
                    "confirmed",
                ],
            ) && is_text(&data["name"])
                && is_text(&data["family"])
                && is_id(&data["levelId"])
                && is_text(&data["location"])
                && is_currency(&data["currency"])
                && is_text(&data["source"])
                && is_date_value(&data["observedOn"])
                && is_date_value(&data["validUntil"])
                && text_of(data, "basis") == Some("monthly_fte")
                && int_of(data, "minimumMinor").is_some_and(|n| n >= 0)
                && int_of(data, "midpointMinor").is_some_and(|n| n > 0)
                && int_of(data, "maximumMinor").is_some_and(|n| n > 0)
                && data["confirmed"].is_boolean()
                && int_of(data, "minimumMinor") <= int_of(data, "midpointMinor")
                && int_of(data, "midpointMinor") <= int_of(data, "maximumMinor")
                && text_of(data, "observedOn") <= text_of(data, "validUntil")
        }
        "band" => {
            exact_keys(
                data,
                &[
                    "name",
                    "family",
                    "levelId",
                    "location",
                    "currency",
                    "basis",
                    "minimumMinor",
                    "midpointMinor",
                    "maximumMinor",
                    "effectiveFrom",
                    "effectiveTo",
                    "benchmark",
                    "confirmed",
                ],
            ) && is_text(&data["name"])
                && is_text(&data["family"])
                && is_id(&data["levelId"])
                && is_text(&data["location"])
                && is_currency(&data["currency"])
                && text_of(data, "basis") == Some("monthly_fte")
                && int_of(data, "minimumMinor").is_some_and(|n| n >= 0)
                && int_of(data, "midpointMinor").is_some_and(|n| n > 0)
                && int_of(data, "maximumMinor").is_some_and(|n| n > 0)
                && is_date_value(&data["effectiveFrom"])
                && is_date_value(&data["effectiveTo"])
                && (data["benchmark"].is_null() || is_ref(&data["benchmark"]))
                && data["confirmed"].is_boolean()
                && int_of(data, "minimumMinor") <= int_of(data, "midpointMinor")
                && int_of(data, "midpointMinor") <= int_of(data, "maximumMinor")
                && text_of(data, "effectiveFrom") <= text_of(data, "effectiveTo")
        }
        "cycle" => {
            exact_keys(data, &["name", "year", "policy", "status", "confirmed"])
                && is_text(&data["name"])
                && int_of(data, "year").is_some_and(|y| (2020..=2200).contains(&y))
                && is_ref(&data["policy"])
                && matches!(text_of(data, "status"), Some("draft" | "open" | "closed"))
                && data["confirmed"].is_boolean()
        }
        _ => false,
    }
}

fn valid_role(data: &Value) -> bool {
    if !exact_keys(
        data,
        &[
            "name",
            "positionId",
            "levelId",
            "family",
            "location",
            "requirements",
            "difficulty",
            "autonomy",
            "impact",
            "responsibility",
            "description",
            "confirmed",
        ],
    ) {
        return false;
    }
    let requirements = match data["requirements"].as_array() {
        Some(items) if (1..=100).contains(&items.len()) => items,
        _ => return false,
    };
    let mut seen: Vec<&str> = Vec::new();
    let requirements_ok = requirements.iter().all(|req| {
        exact_keys(req, &["skill", "level", "weight", "critical"])
            && is_ref(&req["skill"])
            && is_score(&req["level"])
            && req["weight"]
                .as_f64()
                .is_some_and(|w| w > 0.0 && w <= 100.0)
            && req["critical"].is_boolean()
            && !seen.contains(&req["skill"]["id"].as_str().unwrap_or_default())
            && {
                seen.push(req["skill"]["id"].as_str().unwrap_or_default());
                true
            }
    });
    requirements_ok
        && is_text(&data["name"])
        && is_id(&data["positionId"])
        && is_id(&data["levelId"])
        && is_text(&data["family"])
        && is_text(&data["location"])
        && is_score(&data["difficulty"])
        && is_score(&data["autonomy"])
        && is_score(&data["impact"])
        && is_score(&data["responsibility"])
        && is_text(&data["description"])
        && data["confirmed"].is_boolean()
}

fn valid_policy(data: &Value) -> bool {
    if !exact_keys(
        data,
        &[
            "name",
            "weights",
            "fitThreshold",
            "coverageThreshold",
            "outperformThreshold",
            "marketMaxAgeDays",
            "maxRaisePercent",
            "compensationRule",
            "aiEnabled",
            "confirmed",
        ],
    ) {
        return false;
    }
    let weights = &data["weights"];
    let total = num_of(weights, "results").unwrap_or(f64::NAN)
        + num_of(weights, "quality").unwrap_or(f64::NAN)
        + num_of(weights, "collaboration").unwrap_or(f64::NAN);
    exact_keys(weights, &["results", "quality", "collaboration"])
        && is_text(&data["name"])
        && ["results", "quality", "collaboration"]
            .iter()
            .all(|k| num_of(weights, k).is_some_and(|n| (0.0..=100.0).contains(&n)))
        && num_of(data, "fitThreshold").is_some_and(|n| (1.0..=100.0).contains(&n))
        && num_of(data, "coverageThreshold").is_some_and(|n| (1.0..=100.0).contains(&n))
        && is_score(&data["outperformThreshold"])
        && int_of(data, "marketMaxAgeDays").is_some_and(|n| (1..=1095).contains(&n))
        && num_of(data, "maxRaisePercent").is_some_and(|n| (0.0..=100.0).contains(&n))
        && is_text(&data["compensationRule"])
        && data["aiEnabled"].is_boolean()
        && data["confirmed"].is_boolean()
        && (total - 100.0).abs() < 0.001
}

fn is_rating(value: &Value) -> bool {
    exact_keys(value, &["score", "evidenceIds", "rationale"])
        && is_score(&value["score"])
        && value["evidenceIds"].as_array().is_some_and(|items| {
            (1..=40).contains(&items.len()) && items.iter().all(is_id)
        })
        && is_text(&value["rationale"])
}

/// `assessmentContentSchema.parse(content)` successor.
pub fn valid_assessment_content(data: &Value) -> bool {
    if !exact_keys(
        data,
        &[
            "skills",
            "performance",
            "actualWork",
            "targetRole",
            "targetConfirmed",
            "recommendation",
        ],
    ) {
        return false;
    }
    let skills_ok = data["skills"].as_array().is_some_and(|skills| {
        skills.len() <= 100
            && skills.iter().all(|s| {
                exact_keys(
                    s,
                    &[
                        "skillId",
                        "skillVersion",
                        "level",
                        "evidenceIds",
                        "rationale",
                    ],
                ) && is_id(&s["skillId"])
                    && s["skillVersion"].as_i64().is_some_and(|v| v > 0)
                    && is_score(&s["level"])
                    && s["evidenceIds"].as_array().is_some_and(|items| {
                        (1..=40).contains(&items.len()) && items.iter().all(is_id)
                    })
                    && is_text(&s["rationale"])
            })
    });
    let performance = &data["performance"];
    let performance_ok = exact_keys(
        performance,
        &["results", "quality", "collaboration", "goals"],
    ) && ["results", "quality", "collaboration"]
        .iter()
        .all(|k| performance[k].is_null() || is_rating(&performance[k]))
        && performance["goals"].as_array().is_some_and(|goals| {
            goals.len() <= 30
                && goals.iter().all(|g| {
                    exact_keys(g, &["goal", "target", "outcome"])
                        && is_text(&g["goal"])
                        && is_text(&g["target"])
                        && g["outcome"]
                            .as_str()
                            .is_some_and(|s| s.trim().len() <= 4000)
                })
        });
    let actual_work_ok = data["actualWork"].is_null()
        || (exact_keys(
            &data["actualWork"],
            &[
                "description",
                "difficulty",
                "autonomy",
                "impact",
                "responsibility",
                "evidenceIds",
            ],
        ) && is_text(&data["actualWork"]["description"])
            && is_score(&data["actualWork"]["difficulty"])
            && is_score(&data["actualWork"]["autonomy"])
            && is_score(&data["actualWork"]["impact"])
            && is_score(&data["actualWork"]["responsibility"])
            && data["actualWork"]["evidenceIds"]
                .as_array()
                .is_some_and(|items| {
                    (1..=40).contains(&items.len()) && items.iter().all(is_id)
                }));
    let mut seen: Vec<String> = Vec::new();
    let unique_ok = data["skills"].as_array().is_some_and(|skills| {
        skills.iter().all(|s| {
            let key = format!(
                "{}:{}",
                s["skillId"].as_str().unwrap_or_default(),
                s["skillVersion"].as_i64().unwrap_or_default()
            );
            !seen.contains(&key) && {
                seen.push(key);
                true
            }
        })
    });
    skills_ok
        && performance_ok
        && actual_work_ok
        && unique_ok
        && (data["targetRole"].is_null() || is_ref(&data["targetRole"]))
        && data["targetConfirmed"].is_boolean()
        && (data["recommendation"].is_null() || is_text(&data["recommendation"]))
}

/// `basisSchema.parse(basis)` successor.
pub fn valid_basis(data: &Value) -> bool {
    exact_keys(
        data,
        &[
            "type",
            "fte",
            "fullTimeMonthlyHours",
            "fullTimeMonthlyDays",
            "reason",
        ],
    ) && matches!(text_of(data, "type"), Some("monthly" | "daily" | "hourly"))
        && num_of(data, "fte").is_some_and(|n| n > 0.0 && n <= 1.0)
        && num_of(data, "fullTimeMonthlyHours").is_some_and(|n| n > 0.0 && n <= 744.0)
        && num_of(data, "fullTimeMonthlyDays").is_some_and(|n| n > 0.0 && n <= 31.0)
        && is_text(&data["reason"])
}

pub fn default_policy() -> Value {
    json!({
        "name": "Annual evaluation",
        "weights": {"results": 50, "quality": 30, "collaboration": 20},
        "fitThreshold": 80,
        "coverageThreshold": 80,
        "outperformThreshold": 4,
        "marketMaxAgeDays": 365,
        "maxRaisePercent": 0,
        "compensationRule": "HR must define and confirm the Company's compensation policy before pay recommendations.",
        "aiEnabled": false,
        "confirmed": false
    })
}

pub fn empty_assessment() -> Value {
    json!({
        "skills": [],
        "performance": {"results": null, "quality": null, "collaboration": null, "goals": []},
        "actualWork": null,
        "targetRole": null,
        "targetConfirmed": false,
        "recommendation": null
    })
}

// ------------------------------------------------------------- metrics
// Ports of `skillFit`, `evaluationMetrics`, `monthlyFtePay` and
// `compensationMetrics` from the UI lib. Unknown is never coerced to zero.

fn skill_fit(role: Option<&Value>, content: &Value, policy: &Value) -> Value {
    let Some(role) = role else {
        return json!({"fit": null, "coverage": 0, "conclusion": "unassessed", "criticalGaps": [], "unknown": []});
    };
    let requirements = role["requirements"].as_array().cloned().unwrap_or_default();
    let skills = content["skills"].as_array().cloned().unwrap_or_default();
    let find_skill = |req: &Value| {
        skills.iter().find(|s| {
            s["skillId"] == req["skill"]["id"] && s["skillVersion"] == req["skill"]["version"]
        })
    };
    let assessed: Vec<&Value> = requirements
        .iter()
        .filter(|r| find_skill(r).is_some())
        .collect();
    let total: f64 = requirements
        .iter()
        .map(|r| r["weight"].as_f64().unwrap_or(0.0))
        .sum();
    let passed: Vec<&&Value> = assessed
        .iter()
        .filter(|r| {
            find_skill(r).is_some_and(|s| {
                s["level"].as_i64().unwrap_or(0) >= r["level"].as_i64().unwrap_or(0)
            })
        })
        .collect();
    let fit = if assessed.is_empty() {
        Value::Null
    } else {
        json!(
            passed
                .iter()
                .map(|r| r["weight"].as_f64().unwrap_or(0.0))
                .sum::<f64>()
                / total
                * 100.0
        )
    };
    let coverage = if requirements.is_empty() {
        0.0
    } else {
        assessed.len() as f64 / requirements.len() as f64 * 100.0
    };
    let critical_gaps: Vec<Value> = assessed
        .iter()
        .filter(|r| r["critical"].as_bool().unwrap_or(false) && !passed.contains(r))
        .map(|r| r["skill"]["id"].clone())
        .collect();
    let unknown: Vec<Value> = requirements
        .iter()
        .filter(|r| !assessed.contains(r))
        .map(|r| r["skill"]["id"].clone())
        .collect();
    let critical_unknown = requirements
        .iter()
        .any(|r| r["critical"].as_bool().unwrap_or(false) && unknown.contains(&r["skill"]["id"]));
    let fit_threshold = policy["fitThreshold"].as_f64().unwrap_or(80.0);
    let coverage_threshold = policy["coverageThreshold"].as_f64().unwrap_or(80.0);
    let conclusion = if coverage < coverage_threshold || critical_unknown {
        "insufficient_evidence"
    } else if fit.as_f64().is_some_and(|f| f >= fit_threshold) && critical_gaps.is_empty() {
        "meets_role"
    } else {
        "confirmed_gap"
    };
    json!({"fit": fit, "coverage": coverage, "conclusion": conclusion, "criticalGaps": critical_gaps, "unknown": unknown})
}

pub fn evaluation_metrics(
    role: Option<&Value>,
    target: Option<&Value>,
    content: &Value,
    policy: &Value,
) -> Value {
    let weights = &policy["weights"];
    let performance = &content["performance"];
    let missing_weighted = ["results", "quality", "collaboration"]
        .iter()
        .any(|k| weights[k].as_f64().unwrap_or(0.0) > 0.0 && performance[k].is_null());
    let performance_value = if missing_weighted {
        Value::Null
    } else {
        let sum: f64 = ["results", "quality", "collaboration"]
            .iter()
            .map(|k| {
                performance[k]["score"].as_f64().unwrap_or(0.0) * weights[k].as_f64().unwrap_or(0.0)
                    / 100.0
            })
            .sum();
        json!(sum)
    };
    let current = skill_fit(role, content, policy);
    let mut out = current.as_object().cloned().unwrap_or_default();
    let outperform = match performance_value.as_f64() {
        Some(score) => json!(score >= policy["outperformThreshold"].as_f64().unwrap_or(4.0)),
        None => Value::Null,
    };
    out.insert("performance".to_owned(), performance_value);
    out.insert("outperform".to_owned(), outperform);
    out.insert(
        "targetFit".to_owned(),
        match target {
            Some(t) => skill_fit(Some(t), content, policy),
            None => Value::Null,
        },
    );
    out.insert(
        "targetReady".to_owned(),
        json!(
            target.is_some()
                && content["targetConfirmed"].as_bool().unwrap_or(false)
                && out["targetFit"]["conclusion"] == "meets_role"
        ),
    );
    out.insert(
        "difficulty".to_owned(),
        content["actualWork"]["difficulty"].clone(),
    );
    out.insert(
        "responsibility".to_owned(),
        content["actualWork"]["responsibility"].clone(),
    );
    Value::Object(out)
}

/// Returns `(monthly FTE minor value, missing reason)` (TS `monthlyFtePay`).
pub fn monthly_fte_pay(
    pay: Option<&Value>,
    basis: Option<&Value>,
) -> (Option<f64>, Option<&'static str>) {
    let (Some(pay), Some(basis)) = (pay, basis) else {
        return if pay.is_none() {
            (None, Some("No approved wage on comparison date"))
        } else {
            (None, Some("HR has not confirmed the FTE/hour basis"))
        };
    };
    let amount = |key: &str| pay[key].as_f64().unwrap_or(0.0);
    match basis["type"].as_str() {
        Some("monthly") => {
            let fte = basis["fte"].as_f64().unwrap_or(0.0);
            if pay["pay_frequency"] == "monthly" && amount("base_amount_minor") > 0.0 && fte > 0.0 {
                (Some(amount("base_amount_minor") / fte), None)
            } else {
                (
                    None,
                    Some("Pay period or monthly base does not match the confirmed basis"),
                )
            }
        }
        Some("daily") => {
            let days = basis["fullTimeMonthlyDays"].as_f64().unwrap_or(0.0);
            let hours = basis["fullTimeMonthlyHours"].as_f64().unwrap_or(0.0);
            let standard = pay["standard_daily_hours"].as_f64().unwrap_or(0.0);
            if amount("daily_rate_minor") > 0.0 && (days * standard - hours).abs() < 0.01 {
                (Some(amount("daily_rate_minor") * days), None)
            } else {
                (None, Some("Daily rate or confirmed hours do not match"))
            }
        }
        _ => {
            let hours = basis["fullTimeMonthlyHours"].as_f64().unwrap_or(0.0);
            if amount("hourly_rate_minor") > 0.0 {
                (Some(amount("hourly_rate_minor") * hours), None)
            } else {
                (None, Some("No hourly rate for the confirmed basis"))
            }
        }
    }
}

pub fn compensation_metrics(
    pay: Option<&Value>,
    basis: Option<&Value>,
    band: Option<&Value>,
    market: Option<&Value>,
    date: &str,
    policy: &Value,
) -> Value {
    let (value, mut missing) = monthly_fte_pay(pay, basis);
    let band_ok = band.is_some_and(|band| {
        band["confirmed"].as_bool().unwrap_or(false)
            && date >= band["effectiveFrom"].as_str().unwrap_or("")
            && date <= band["effectiveTo"].as_str().unwrap_or("")
    });
    if missing.is_none() && !band_ok {
        missing = Some("No confirmed pay band on comparison date");
    }
    if missing.is_none()
        && pay.is_some_and(|p| band.is_some_and(|b| p["currency"] != b["currency"]))
    {
        missing = Some("Currency/basis mismatch");
    }
    let max_age = policy["marketMaxAgeDays"].as_f64().unwrap_or(365.0);
    let market_status = match market {
        None => "unavailable",
        Some(market) => {
            let observed = market["observedOn"].as_str().unwrap_or("");
            let age_days = (days_from_civil(
                date[0..4].parse().unwrap_or(0),
                date[5..7].parse().unwrap_or(0),
                date[8..10].parse().unwrap_or(0),
            ) - days_from_civil(
                observed[0..4].parse().unwrap_or(0),
                observed[5..7].parse().unwrap_or(0),
                observed[8..10].parse().unwrap_or(0),
            )) as f64;
            if !market["confirmed"].as_bool().unwrap_or(false)
                || age_days < 0.0
                || age_days > max_age
                || market["validUntil"].as_str().unwrap_or("") < date
            {
                "expired"
            } else {
                "current"
            }
        }
    };
    let compa = match (missing, value, band) {
        (None, Some(value), Some(band)) => {
            let midpoint = band["midpointMinor"].as_f64().unwrap_or(0.0);
            if midpoint > 0.0 {
                json!(value / midpoint * 100.0)
            } else {
                Value::Null
            }
        }
        _ => Value::Null,
    };
    json!({
        "monthlyFteMinor": value.map_or(Value::Null, |v| json!(v)),
        "compaRatio": compa,
        "missing": missing.map_or(Value::Null, |m| json!(m)),
        "marketStatus": market_status
    })
}

// ----------------------------------------------------------- transitions

/// TS transition table successor. `reopen` from the current status is
/// rejected by the caller (TS refuses reopening a draft).
pub fn transition_next(action: &str, current: &str) -> Option<&'static str> {
    match (action, current) {
        ("submit", "draft") => Some("submitted"),
        ("calibrate", "submitted") => Some("calibrating"),
        ("confirm", "calibrating") => Some("confirmed"),
        ("reopen", _) if current != "draft" => Some("draft"),
        _ => None,
    }
}

fn ai_text(value: &Value, max_chars: usize) -> bool {
    value
        .as_str()
        .is_some_and(|text| text.chars().count() <= max_chars)
}

fn ai_str_list(value: &Value, max_items: usize, max_chars: usize) -> bool {
    value.as_array().is_some_and(|items| {
        items.len() <= max_items
            && items
                .iter()
                .all(|item| item.as_str().is_some_and(|text| text.chars().count() <= max_chars))
    })
}

fn ai_citation_ok(evidence: &[Value], id: &str, engagement_id: &str) -> bool {
    evidence.iter().any(|item| {
        item["id"].as_str() == Some(id) && item["engagementId"].as_str() == Some(engagement_id)
    })
}

pub fn validate_evaluation_ai_result(
    raw: &Value,
    facts: &Value,
) -> Result<Value, BusinessError> {
    if !exact_keys(raw, &["people"]) {
        return Err(validation());
    }
    let people = raw["people"].as_array().ok_or_else(validation)?;
    if !(1..=30).contains(&people.len()) {
        return Err(validation());
    }
    for person in people {
        let suggestions_ok = person["suggestions"].as_array().is_some_and(|items| {
            items.len() <= 20
                && items.iter().all(|item| {
                    exact_keys(item, &["kind", "text", "evidenceIds"])
                        && matches!(
                            text_of(item, "kind"),
                            Some("development" | "compensation_review" | "role_review")
                        )
                        && ai_text(&item["text"], 2000)
                        && item["evidenceIds"].as_array().is_some_and(|ids| {
                            (1..=50).contains(&ids.len())
                                && ids.iter().all(|id| id.as_str().is_some())
                        })
                })
        });
        if !exact_keys(
            person,
            &[
                "engagementId",
                "summary",
                "supportingEvidenceIds",
                "contradictions",
                "unknowns",
                "suggestions",
            ],
        ) || person["engagementId"].as_str().is_none()
            || !person["summary"]
                .as_str()
                .is_some_and(|text| (1..=2000).contains(&text.chars().count()))
            || !ai_str_list(&person["supportingEvidenceIds"], 100, usize::MAX)
            || !ai_str_list(&person["contradictions"], 20, 1000)
            || !ai_str_list(&person["unknowns"], 20, 1000)
            || !suggestions_ok
        {
            return Err(validation());
        }
    }
    let rows = facts["rows"].as_array().cloned().unwrap_or_default();
    let evidence = facts["evidence"].as_array().cloned().unwrap_or_default();
    let can_compensation = facts["canCompensation"].as_bool().unwrap_or(false);
    let row_ids: Vec<&str> = rows
        .iter()
        .map(|row| row["employee"]["id"].as_str().unwrap_or_default())
        .collect();
    let mut seen: Vec<&str> = Vec::new();
    for person in people {
        let engagement_id = person["engagementId"].as_str().unwrap_or_default();
        if seen.contains(&engagement_id) || !row_ids.contains(&engagement_id) {
            return Err(invalid(
                "EVALUATION_AI_INVALID_CITATION",
                "AI referenced an unavailable employee.",
            ));
        }
        seen.push(engagement_id);
        for id in person["supportingEvidenceIds"]
            .as_array()
            .cloned()
            .unwrap_or_default()
        {
            if !ai_citation_ok(&evidence, id.as_str().unwrap_or_default(), engagement_id) {
                return Err(invalid(
                    "EVALUATION_AI_INVALID_CITATION",
                    "AI referenced evidence that does not support this employee.",
                ));
            }
        }
        let suggestions = person["suggestions"].as_array().cloned().unwrap_or_default();
        for suggestion in &suggestions {
            for id in suggestion["evidenceIds"].as_array().cloned().unwrap_or_default() {
                if !ai_citation_ok(&evidence, id.as_str().unwrap_or_default(), engagement_id) {
                    return Err(invalid(
                        "EVALUATION_AI_INVALID_CITATION",
                        "AI referenced evidence that does not support this employee.",
                    ));
                }
            }
        }
        if !can_compensation
            && suggestions
                .iter()
                .any(|item| item["kind"].as_str() == Some("compensation_review"))
        {
            return Err(invalid(
                "EVALUATION_AI_PAY_FORBIDDEN",
                "This proposal cannot include compensation.",
            ));
        }
        if suggestions.iter().any(|item| {
            item["kind"].as_str() == Some("compensation_review")
                && item["text"]
                    .as_str()
                    .is_some_and(|text| text.bytes().any(|byte| byte.is_ascii_digit()))
        }) {
            return Err(invalid(
                "EVALUATION_AI_PAY_AMOUNT",
                "Pay proposals require a separate human-entered policy-approved draft.",
            ));
        }
    }
    let mut distinct_rows: Vec<&str> = Vec::new();
    for id in &row_ids {
        if !distinct_rows.contains(id) {
            distinct_rows.push(id);
        }
    }
    if seen.len() != distinct_rows.len() {
        return Err(invalid(
            "EVALUATION_AI_INCOMPLETE",
            "AI must identify unknowns for every selected employee.",
        ));
    }
    Ok(raw.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dispatch_matches_retired_route() {
        assert_eq!(
            EvaluationGetKind::from_path(&[]),
            Some((EvaluationGetKind::Workspace, false))
        );
        assert_eq!(
            EvaluationGetKind::from_path(&["compare"]),
            Some((EvaluationGetKind::Workspace, false))
        );
        assert_eq!(
            EvaluationGetKind::from_path(&["ai", "j-1"]),
            Some((EvaluationGetKind::AiStatus, true))
        );
        assert_eq!(EvaluationGetKind::from_path(&["ai"]), None);
        let posts = [
            (
                &["criteria"][..],
                EvaluationCommandKind::SaveDefinition,
                false,
            ),
            (
                &["market-import"][..],
                EvaluationCommandKind::ImportMarket,
                false,
            ),
            (
                &["assessments"][..],
                EvaluationCommandKind::CreateAssessment,
                false,
            ),
            (
                &["assessments", "a-1", "save"][..],
                EvaluationCommandKind::SaveAssessment,
                true,
            ),
            (
                &["assessments", "a-1", "transition"][..],
                EvaluationCommandKind::TransitionAssessment,
                true,
            ),
            (
                &["assessments", "a-1", "evidence"][..],
                EvaluationCommandKind::AddEvidence,
                true,
            ),
            (
                &["assessments", "a-1", "compensation"][..],
                EvaluationCommandKind::CreateCompensationDraft,
                true,
            ),
            (
                &["basis", "e-1"][..],
                EvaluationCommandKind::ConfirmPayBasis,
                true,
            ),
            (
                &["compensation", "d-1", "approve"][..],
                EvaluationCommandKind::ApproveCompensation,
                true,
            ),
            (
                &["compensation", "d-1", "cancel"][..],
                EvaluationCommandKind::CancelCompensation,
                true,
            ),
            (&["ai"][..], EvaluationCommandKind::QueueAi, false),
        ];
        for (path, kind, has_id) in posts {
            assert_eq!(
                EvaluationCommandKind::from_path(path),
                Some((kind, has_id)),
                "{path:?}"
            );
        }
        assert_eq!(
            EvaluationCommandKind::from_path(&["assessments", "a-1"]),
            None
        );
        assert_eq!(EvaluationCommandKind::from_path(&[]), None);
    }

    #[test]
    fn bounds_and_dates_are_pure() {
        assert!(valid_id("acme-co"));
        assert!(!valid_id("bad id"));
        assert!(valid_command_key("key-1234"));
        assert!(!valid_command_key("short"));
        assert!(valid_date("2026-02-28"));
        assert!(!valid_date("2026-02-29"));
        assert_eq!(add_days("2026-01-31", 1).as_deref(), Some("2026-02-01"));
        assert_eq!(add_days("2026-03-01", -1).as_deref(), Some("2026-02-28"));
        assert_eq!(utc_year(0), 1970);
    }

    #[test]
    fn metrics_keep_unknown_null() {
        let policy = default_policy();
        let role = json!({"requirements": [{"skill": {"id": "skill-1", "version": 1}, "level": 3, "weight": 1, "critical": true}]});
        let metrics = evaluation_metrics(Some(&role), None, &empty_assessment(), &policy);
        assert_eq!(metrics["fit"], Value::Null);
        assert_eq!(metrics["performance"], Value::Null);
        assert_eq!(metrics["conclusion"], "insufficient_evidence");
        let (value, missing) = monthly_fte_pay(
            Some(&json!({"pay_frequency": "monthly", "base_amount_minor": 1500000})),
            Some(&json!({"type": "monthly", "fte": 0.5})),
        );
        assert_eq!(value, Some(3_000_000.0));
        assert_eq!(missing, None);
    }

    #[test]
    fn evaluation_ai_result_citation_rules_match() {
        let facts = json!({
            "rows": [{"employee": {"id": "emp-1"}}, {"employee": {"id": "emp-2"}}],
            "evidence": [
                {"id": "ev-1", "engagementId": "emp-1"},
                {"id": "ev-2", "engagementId": "emp-2"}
            ],
            "canCompensation": false
        });
        let person = |id: &str, evidence: Vec<&str>, suggestions: Value| {
            json!({
                "engagementId": id,
                "summary": "Ready",
                "supportingEvidenceIds": evidence,
                "contradictions": [],
                "unknowns": ["gap"],
                "suggestions": suggestions
            })
        };
        let valid = json!({"people": [
            person("emp-1", vec!["ev-1"], json!([{"kind": "development", "text": "Coach", "evidenceIds": ["ev-1"]}])),
            person("emp-2", vec!["ev-2"], json!([]))
        ]});
        assert_eq!(validate_evaluation_ai_result(&valid, &facts).unwrap(), valid);
        let duplicate = json!({"people": [
            person("emp-1", vec!["ev-1"], json!([])),
            person("emp-1", vec!["ev-1"], json!([]))
        ]});
        let err = validate_evaluation_ai_result(&duplicate, &facts).unwrap_err();
        assert_eq!(err.code, "EVALUATION_AI_INVALID_CITATION");
        assert_eq!(err.message, "AI referenced an unavailable employee.");
        let unknown = json!({"people": [
            person("emp-9", vec![], json!([])),
            person("emp-2", vec!["ev-2"], json!([]))
        ]});
        assert_eq!(
            validate_evaluation_ai_result(&unknown, &facts).unwrap_err().code,
            "EVALUATION_AI_INVALID_CITATION"
        );
        let wrong_evidence = json!({"people": [
            person("emp-1", vec!["ev-2"], json!([])),
            person("emp-2", vec!["ev-2"], json!([]))
        ]});
        let err = validate_evaluation_ai_result(&wrong_evidence, &facts).unwrap_err();
        assert_eq!(err.code, "EVALUATION_AI_INVALID_CITATION");
        assert_eq!(
            err.message,
            "AI referenced evidence that does not support this employee."
        );
        let wrong_suggestion_evidence = json!({"people": [
            person("emp-1", vec!["ev-1"], json!([{"kind": "role_review", "text": "Review", "evidenceIds": ["ev-2"]}])),
            person("emp-2", vec!["ev-2"], json!([]))
        ]});
        assert_eq!(
            validate_evaluation_ai_result(&wrong_suggestion_evidence, &facts)
                .unwrap_err()
                .code,
            "EVALUATION_AI_INVALID_CITATION"
        );
        let pay_forbidden = json!({"people": [
            person("emp-1", vec!["ev-1"], json!([{"kind": "compensation_review", "text": "Review", "evidenceIds": ["ev-1"]}])),
            person("emp-2", vec!["ev-2"], json!([]))
        ]});
        assert_eq!(
            validate_evaluation_ai_result(&pay_forbidden, &facts)
                .unwrap_err()
                .code,
            "EVALUATION_AI_PAY_FORBIDDEN"
        );
        let facts_pay = json!({
            "rows": [{"employee": {"id": "emp-1"}}, {"employee": {"id": "emp-2"}}],
            "evidence": [
                {"id": "ev-1", "engagementId": "emp-1"},
                {"id": "ev-2", "engagementId": "emp-2"}
            ],
            "canCompensation": true
        });
        let pay_amount = json!({"people": [
            person("emp-1", vec!["ev-1"], json!([{"kind": "compensation_review", "text": "Raise 5000", "evidenceIds": ["ev-1"]}])),
            person("emp-2", vec!["ev-2"], json!([]))
        ]});
        assert_eq!(
            validate_evaluation_ai_result(&pay_amount, &facts_pay)
                .unwrap_err()
                .code,
            "EVALUATION_AI_PAY_AMOUNT"
        );
        let pay_without_amount = json!({"people": [
            person("emp-1", vec!["ev-1"], json!([{"kind": "compensation_review", "text": "Review soon", "evidenceIds": ["ev-1"]}])),
            person("emp-2", vec!["ev-2"], json!([]))
        ]});
        assert!(validate_evaluation_ai_result(&pay_without_amount, &facts_pay).is_ok());
        let incomplete = json!({"people": [person("emp-1", vec!["ev-1"], json!([]))]});
        assert_eq!(
            validate_evaluation_ai_result(&incomplete, &facts)
                .unwrap_err()
                .code,
            "EVALUATION_AI_INCOMPLETE"
        );
        let mut extra = valid.clone();
        extra["extra"] = json!(true);
        assert_eq!(
            validate_evaluation_ai_result(&extra, &facts).unwrap_err().code,
            "VALIDATION_FAILED"
        );
        assert_eq!(
            validate_evaluation_ai_result(&json!({"people": []}), &facts)
                .unwrap_err()
                .code,
            "VALIDATION_FAILED"
        );
        let mut blank_summary = valid.clone();
        blank_summary["people"][0]["summary"] = json!("");
        assert_eq!(
            validate_evaluation_ai_result(&blank_summary, &facts)
                .unwrap_err()
                .code,
            "VALIDATION_FAILED"
        );
        let mut empty_evidence = valid.clone();
        empty_evidence["people"][0]["suggestions"][0]["evidenceIds"] = json!([]);
        assert_eq!(
            validate_evaluation_ai_result(&empty_evidence, &facts)
                .unwrap_err()
                .code,
            "VALIDATION_FAILED"
        );
    }
}
