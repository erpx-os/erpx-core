//! Business-readiness facts owned by Runtime.
//!
//! The bundled catalogue snapshot is reference inventory, never sign-off:
//! gates stay exactly as recorded (all `pending` in the generated snapshot),
//! and observations never promote a capability gate. Setup sign-off and
//! release sign-off are separate Company facts read through the application
//! facts port.
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::sync::OnceLock;

pub const SCOPE: &str = "workspace_simulation";
pub const SCENARIO_COUNT: usize = 21;

pub fn access_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "COMPANY_READINESS_ACCESS_REQUIRED",
        "Use an active Company organization-management assignment to review readiness.",
    )
}

/// The Work assignment facts the readiness read binds. Branch and department
/// scopes are rejected before any owner fact is read, mirroring the retained
/// TypeScript truthiness check (absent or empty means Company scope).
///
/// The remaining fields are the verified `WorkContext` facts the retained
/// owner reads consume: the assignment-scoped Company-authority read binds
/// `assignment_id`, the setup-acceptance read derives its decision flags from
/// `user_id`/`person_ids` (`samePerson`) and the resolved permission ids
/// (`hasPermission(actor, "organization.manage")`), and its Company-workspace
/// fence reads `scope_kind`. Composition resolves these from the verified
/// session exactly as the TypeScript `WorkContext` carried them; an empty
/// `scope_kind` keeps the wave-1 Company-scope meaning.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ReadinessActor {
    pub holding_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub user_id: String,
    pub assignment_id: String,
    pub person_ids: Vec<String>,
    pub permissions: Vec<String>,
    pub scope_kind: String,
}

impl ReadinessActor {
    pub fn company_scope(&self) -> bool {
        self.branch_id.as_deref().is_none_or(str::is_empty)
            && self.department_id.as_deref().is_none_or(str::is_empty)
    }

    /// The retained `requireCompanyScope` workspace fence: Company scope in
    /// the Holding (`holding`) workspace only.
    pub fn company_workspace(&self) -> bool {
        self.scope_kind.is_empty() || self.scope_kind == "holding"
    }

    /// Parity with `samePerson(actor, id)` in the retained contracts read.
    pub fn same_person(&self, id: &str) -> bool {
        self.user_id == id || self.person_ids.iter().any(|value| value == id)
    }

    /// The resolved-permission half of
    /// `hasPermission(actor, "organization.manage")`: composition supplies
    /// the already-authorized permission ids, matched exactly.
    pub fn has_organization_manage(&self) -> bool {
        self.permissions
            .iter()
            .any(|value| value == "organization.manage")
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Gate {
    pub state: String,
    pub evidence: Option<String>,
    pub reviewer: Option<String>,
    pub reviewed_at: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Gates {
    pub automated: Gate,
    pub browser: Gate,
    pub provider: Gate,
    pub production: Gate,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Implementation {
    pub stage: i64,
    pub status: String,
    pub ui: String,
    pub api: String,
    pub service: String,
    pub schema: String,
    pub test: String,
    pub gap: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Capability {
    pub id: String,
    pub label: String,
    pub phase: i64,
    pub owner: String,
    pub scenarios: Vec<String>,
    pub gaps: Vec<String>,
    pub implementation: Implementation,
    pub gates: Gates,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Evidence {
    pub path: String,
    pub sha256: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Observation {
    pub id: String,
    pub capability_ids: Vec<String>,
    pub scenario_ids: Vec<String>,
    pub gate: String,
    pub environment: String,
    pub outcome: String,
    pub scope: String,
    pub observed_at: String,
    pub recorded_by: String,
    pub evidence: Vec<Evidence>,
    pub limitations: Vec<String>,
    pub supersedes: Option<String>,
}

/// The bundled generated snapshot: ledger checksum, capabilities, observations.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub evidence_ledger_sha256: String,
    pub capabilities: Vec<Capability>,
    pub observations: Vec<Observation>,
}

/// One capability as returned by the readiness read: the snapshot row plus
/// the derived `package` letter and its non-superseded observations.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CapabilityView {
    pub id: String,
    pub label: String,
    pub phase: i64,
    pub owner: String,
    pub scenarios: Vec<String>,
    pub gaps: Vec<String>,
    pub implementation: Implementation,
    pub gates: Gates,
    pub package: String,
    pub observations: Vec<Observation>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScenarioView {
    pub id: String,
    pub capability_ids: Vec<String>,
    pub observation_ids: Vec<String>,
}

/// `String.fromCharCode(65 + phase)` in the retained TypeScript read.
pub fn package_for_phase(phase: i64) -> String {
    let code = (65 + phase).rem_euclid(65_536) as u32;
    char::from_u32(code).unwrap_or('\u{fffd}').to_string()
}

pub fn superseded_ids(snapshot: &Snapshot) -> HashSet<String> {
    snapshot
        .observations
        .iter()
        .filter_map(|row| row.supersedes.clone())
        .collect()
}

fn live<'a>(
    snapshot: &'a Snapshot,
    superseded: &'a HashSet<String>,
) -> impl Iterator<Item = &'a Observation> + 'a {
    snapshot
        .observations
        .iter()
        .filter(move |row| !superseded.contains(&row.id))
}

pub fn capabilities(snapshot: &Snapshot) -> Vec<CapabilityView> {
    let superseded = superseded_ids(snapshot);
    snapshot
        .capabilities
        .iter()
        .map(|cap| CapabilityView {
            id: cap.id.clone(),
            label: cap.label.clone(),
            phase: cap.phase,
            owner: cap.owner.clone(),
            scenarios: cap.scenarios.clone(),
            gaps: cap.gaps.clone(),
            implementation: cap.implementation.clone(),
            gates: cap.gates.clone(),
            package: package_for_phase(cap.phase),
            observations: live(snapshot, &superseded)
                .filter(|row| row.capability_ids.contains(&cap.id))
                .cloned()
                .collect(),
        })
        .collect()
}

pub fn scenario_id(index: usize) -> String {
    format!("S{:02}", index + 1)
}

pub fn scenarios(snapshot: &Snapshot) -> Vec<ScenarioView> {
    let superseded = superseded_ids(snapshot);
    (0..SCENARIO_COUNT)
        .map(|index| {
            let id = scenario_id(index);
            ScenarioView {
                capability_ids: snapshot
                    .capabilities
                    .iter()
                    .filter(|cap| cap.scenarios.contains(&id))
                    .map(|cap| cap.id.clone())
                    .collect(),
                observation_ids: live(snapshot, &superseded)
                    .filter(|row| row.scenario_ids.contains(&id))
                    .map(|row| row.id.clone())
                    .collect(),
                id,
            }
        })
        .collect()
}

const SNAPSHOT_JSON: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../catalogue/src/business-readiness.generated.json"
));

/// The bundled snapshot, parsed once. A corrupt bundled asset is unavailable,
/// never an empty readiness view.
pub fn snapshot() -> Result<&'static Snapshot, BusinessError> {
    static SNAPSHOT: OnceLock<Result<Snapshot, ()>> = OnceLock::new();
    match SNAPSHOT.get_or_init(|| serde_json::from_str(SNAPSHOT_JSON).map_err(|_| ())) {
        Ok(snapshot) => Ok(snapshot),
        Err(()) => Err(BusinessError::new(
            FailureKind::Unavailable,
            "BUSINESS_READINESS_SNAPSHOT_UNAVAILABLE",
            "The bundled readiness snapshot is unavailable.",
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gate() -> Gate {
        Gate {
            state: "pending".into(),
            evidence: None,
            reviewer: None,
            reviewed_at: None,
        }
    }

    fn cap(id: &str, phase: i64, scenarios: &[&str]) -> Capability {
        Capability {
            id: id.into(),
            label: id.into(),
            phase,
            owner: "owner".into(),
            scenarios: scenarios.iter().map(|s| s.to_string()).collect(),
            gaps: vec![],
            implementation: Implementation {
                stage: 1,
                status: "flow_accepted".into(),
                ui: "ui".into(),
                api: "api".into(),
                service: "service".into(),
                schema: "schema".into(),
                test: "test".into(),
                gap: "gap".into(),
            },
            gates: Gates {
                automated: gate(),
                browser: gate(),
                provider: gate(),
                production: gate(),
            },
        }
    }

    fn obs(id: &str, caps: &[&str], scenarios: &[&str], supersedes: Option<&str>) -> Observation {
        Observation {
            id: id.into(),
            capability_ids: caps.iter().map(|s| s.to_string()).collect(),
            scenario_ids: scenarios.iter().map(|s| s.to_string()).collect(),
            gate: "automated".into(),
            environment: "simulation".into(),
            outcome: "passed".into(),
            scope: "scope".into(),
            observed_at: "2026-01-01T00:00:00Z".into(),
            recorded_by: "tester".into(),
            evidence: vec![Evidence {
                path: "path".into(),
                sha256: "hash".into(),
            }],
            limitations: vec![],
            supersedes: supersedes.map(str::to_owned),
        }
    }

    fn sample() -> Snapshot {
        Snapshot {
            evidence_ledger_sha256: "ledger".into(),
            capabilities: vec![cap("a/one", 0, &["S01"]), cap("b/two", 8, &["S01", "S21"])],
            observations: vec![
                obs("old", &["a/one"], &["S01"], None),
                obs("new", &["a/one", "b/two"], &["S01"], Some("old")),
            ],
        }
    }

    #[test]
    fn package_is_phase_letter() {
        assert_eq!(package_for_phase(0), "A");
        assert_eq!(package_for_phase(8), "I");
    }

    #[test]
    fn company_scope_rejects_branch_and_department_only() {
        let base = ReadinessActor {
            holding_id: "h".into(),
            company_id: "c".into(),
            branch_id: None,
            department_id: None,
            ..Default::default()
        };
        assert!(base.company_scope());
        assert!(
            !ReadinessActor {
                branch_id: Some("branch".into()),
                ..base.clone()
            }
            .company_scope()
        );
        assert!(
            !ReadinessActor {
                department_id: Some("dept".into()),
                ..base.clone()
            }
            .company_scope()
        );
        // Empty strings are falsy in the retained TypeScript check.
        assert!(
            ReadinessActor {
                branch_id: Some(String::new()),
                department_id: Some(String::new()),
                ..base
            }
            .company_scope()
        );
    }

    #[test]
    fn company_workspace_same_person_and_permission_match_owner_reads() {
        let mut actor = ReadinessActor {
            user_id: "user-1".into(),
            person_ids: vec!["person-1".into()],
            permissions: vec!["organization.manage".into()],
            ..Default::default()
        };
        assert!(actor.company_workspace());
        actor.scope_kind = "holding".into();
        assert!(actor.company_workspace());
        actor.scope_kind = "branch".into();
        assert!(!actor.company_workspace());
        assert!(actor.same_person("user-1"));
        assert!(actor.same_person("person-1"));
        assert!(!actor.same_person("other"));
        assert!(actor.has_organization_manage());
        actor.permissions.clear();
        assert!(!actor.has_organization_manage());
    }

    #[test]
    fn superseded_observations_leave_capabilities_and_scenarios() {
        let snap = sample();
        let caps = capabilities(&snap);
        assert_eq!(caps[0].package, "A");
        assert_eq!(caps[1].package, "I");
        assert_eq!(
            caps[0]
                .observations
                .iter()
                .map(|o| o.id.as_str())
                .collect::<Vec<_>>(),
            ["new"]
        );
        assert_eq!(
            caps[1]
                .observations
                .iter()
                .map(|o| o.id.as_str())
                .collect::<Vec<_>>(),
            ["new"]
        );
        let views = scenarios(&snap);
        assert_eq!(views.len(), 21);
        assert_eq!(views[0].id, "S01");
        assert_eq!(views[20].id, "S21");
        assert_eq!(views[0].capability_ids, ["a/one", "b/two"]);
        assert_eq!(views[0].observation_ids, ["new"]);
        assert!(views[1].capability_ids.is_empty());
        assert!(views[1].observation_ids.is_empty());
    }

    #[test]
    fn bundled_snapshot_shape() {
        let snap = snapshot().expect("bundled snapshot");
        assert_eq!(snap.capabilities.len(), 187);
        assert_eq!(snap.observations.len(), 142);
        assert_eq!(snap.evidence_ledger_sha256.len(), 64);
        let views = capabilities(snap);
        let superseded = superseded_ids(snap);
        assert!(
            views
                .iter()
                .flat_map(|cap| cap.observations.iter())
                .all(|row| !superseded.contains(&row.id))
        );
        assert!(
            views
                .iter()
                .all(|cap| cap.gates.automated.state == "pending")
        );
        assert_eq!(scenarios(snap).len(), 21);
    }
}
