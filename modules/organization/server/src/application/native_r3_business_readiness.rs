//! Owner application handler for the native business-readiness read.
//!
//! Field-for-field successor of the retained platform-runtime
//! `createBusinessReadinessApplication(...).businessReadiness(actor)` fed by
//! the Organization `companyBusinessAcceptance` read and the Platform
//! Administration `companyReleaseStatus` read: the readiness gate, the two
//! sign-off derivations, the release-status assembly (pending/passed gates
//! and blockers) and the catalogue snapshot projection. The injected port
//! contains no SQL, no pool and no HTTP details.

use crate::adapters::native_acceptance_read::{AcceptanceQuery, AcceptanceResult, checks};
use crate::domain::native_r3_business_readiness::{
    Gate, ReadinessEnvelope, ReadinessFacts, ReadinessResult, ReleaseFacts, ReleaseInputs,
    ReleaseRecord, ReleaseStatus, LEGAL_SCOPE, PRODUCTION_SCOPE, criteria_for_scope,
    input_blockers, parse_scope, require_readiness_scope, unavailable, validate_query,
};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::{Value, json};
use std::collections::HashSet;
use std::{future::Future, pin::Pin};

pub type ReadinessFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// The owner reader. Composition supplies the Postgres implementation; the
/// router and tests may inject any bounded implementation of the same port.
pub trait BusinessReadinessRead: Send + Sync {
    fn read<'a>(&'a self, query: &'a AcceptanceQuery) -> ReadinessFuture<'a, ReadinessFacts>;
}

/// `currentReleaseInputs(selectedScope)` from the retained application.
pub fn current_inputs(
    facts: &ReleaseFacts,
    scope: &str,
    software_version: &str,
) -> ReleaseInputs {
    ReleaseInputs {
        scope_version: scope.to_owned(),
        software_version: software_version.to_owned(),
        configuration_revision: facts.revision.unwrap_or(0),
        setup_version: facts.setup.as_ref().map(|(version, _)| *version).unwrap_or(0),
        setup_accepted: facts
            .setup
            .as_ref()
            .is_some_and(|(_, status)| status == "accepted"),
        establishment_count: facts.branches.unwrap_or(0),
        currency_compatible: scope == LEGAL_SCOPE
            || facts.currency_compatible.unwrap_or(false),
    }
}

fn pending_gate(criterion: &(&str, &str, &str, &str)) -> Gate {
    Gate {
        id: criterion.0.to_owned(),
        label: criterion.1.to_owned(),
        owner: criterion.2.to_owned(),
        permission: criterion.3.to_owned(),
        state: "pending".into(),
        reviewer_id: None,
        reason: None,
        reviewed_at: None,
    }
}

/// Field-for-field successor of the retained `companyReleaseStatus(undefined)`
/// assembly: the latest production-scope row (or none), its scope-selected
/// inputs, per-criterion gates and blockers.
pub fn assemble_release_status(
    facts: &ReleaseFacts,
    software_version: &str,
) -> Result<ReleaseStatus, BusinessError> {
    let selected_scope = match &facts.row {
        Some(row) => parse_scope(&row.scope_version)?,
        None => PRODUCTION_SCOPE,
    };
    let inputs = current_inputs(facts, selected_scope, software_version);
    let criteria = criteria_for_scope(selected_scope);
    let Some(row) = &facts.row else {
        let mut blockers = vec!["No release has been submitted for independent review.".to_owned()];
        if inputs.software_version == "unbuilt" {
            blockers.push("Use an isolated production release build for release acceptance.".to_owned());
        }
        if !inputs.setup_accepted {
            blockers.push("Company setup needs current independent acceptance.".to_owned());
        }
        if selected_scope == PRODUCTION_SCOPE && inputs.establishment_count != 1 {
            blockers.push("This release requires exactly one active establishment.".to_owned());
        }
        if !inputs.currency_compatible {
            blockers.push("Company settings must use THB and Thai payroll jurisdiction.".to_owned());
        }
        return Ok(ReleaseStatus {
            state: "pending".into(),
            inputs,
            release: None,
            gates: criteria.iter().map(pending_gate).collect(),
            blockers,
        });
    };
    let gates: Vec<Gate> = criteria
        .iter()
        .map(|criterion| {
            let review = facts
                .reviews
                .iter()
                .find(|entry| entry.criterion_id == criterion.0);
            Gate {
                id: criterion.0.to_owned(),
                label: criterion.1.to_owned(),
                owner: criterion.2.to_owned(),
                permission: criterion.3.to_owned(),
                state: match review {
                    Some(entry) if entry.authority_current => entry.state.clone(),
                    _ => "pending".into(),
                },
                reviewer_id: review.map(|entry| entry.reviewer_id.clone()),
                reason: review.map(|entry| entry.reason.clone()),
                reviewed_at: review.map(|entry| entry.reviewed_at),
            }
        })
        .collect();
    // The retained handler passes no release id, so the selected row is the
    // latest-row identity and the superseded blocker never fires here.
    let mut blockers = input_blockers(row, &inputs);
    blockers.extend(
        gates
            .iter()
            .filter(|gate| gate.state != "passed")
            .map(|gate| format!("{}: independent acceptance pending.", gate.label)),
    );
    let evidence: Value =
        serde_json::from_str(&row.evidence_json).map_err(|_| unavailable())?;
    Ok(ReleaseStatus {
        state: if blockers.is_empty() { "passed" } else { "pending" }.into(),
        inputs,
        release: Some(ReleaseRecord {
            id: row.id.clone(),
            version: row.version,
            requested_by: row.requested_by.clone(),
            reason: row.reason.clone(),
            scope_version: row.scope_version.clone(),
            software_version: row.software_version.clone(),
            configuration_revision: row.configuration_revision,
            setup_version: row.setup_version,
            evidence_sha256: row.evidence_sha256.clone(),
            evidence,
            revoked_at: row.revoked_at,
            created_at: row.created_at,
        }),
        gates,
        blockers,
    })
}

fn string_list(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

/// The retained snapshot projection: superseded observations are dropped,
/// each capability gains its phase letter (`A` + phase) and its surviving
/// observations, and scenarios S01–S21 index capabilities and observations.
pub fn project_snapshot(
    snapshot: &Value,
) -> Result<(String, Value, Value), BusinessError> {
    let ledger = snapshot
        .get("evidenceLedgerSha256")
        .and_then(Value::as_str)
        .ok_or_else(unavailable)?
        .to_owned();
    let capabilities = snapshot
        .get("capabilities")
        .and_then(Value::as_array)
        .ok_or_else(unavailable)?;
    let observations = snapshot
        .get("observations")
        .and_then(Value::as_array)
        .ok_or_else(unavailable)?;
    let superseded: HashSet<String> = observations
        .iter()
        .filter_map(|record| record.get("supersedes").and_then(Value::as_str))
        .map(str::to_owned)
        .collect();
    let surviving: Vec<&Value> = observations
        .iter()
        .filter(|record| {
            record
                .get("id")
                .and_then(Value::as_str)
                .is_some_and(|id| !superseded.contains(id))
        })
        .collect();
    let projected: Vec<Value> = capabilities
        .iter()
        .map(|capability| {
            let mut object = capability
                .as_object()
                .cloned()
                .ok_or_else(unavailable)?;
            let id = object
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            let phase = object.get("phase").and_then(Value::as_i64).unwrap_or(0);
            let package = char::from_u32(u32::try_from(65 + phase).unwrap_or(0))
                .unwrap_or('\0')
                .to_string();
            let own: Vec<Value> = surviving
                .iter()
                .filter(|record| {
                    string_list(record.get("capabilityIds"))
                        .iter()
                        .any(|owner| owner == &id)
                })
                .map(|record| (*record).clone())
                .collect();
            object.insert("package".into(), Value::String(package));
            object.insert("observations".into(), Value::Array(own));
            Ok::<Value, BusinessError>(Value::Object(object))
        })
        .collect::<Result<Vec<_>, BusinessError>>()?;
    let scenarios: Vec<Value> = (1..=21)
        .map(|index| {
            let id = format!("S{:02}", index);
            json!({
                "id": id,
                "capabilityIds": capabilities
                    .iter()
                    .filter(|capability| {
                        string_list(capability.get("scenarios"))
                            .iter()
                            .any(|scenario| scenario == &id)
                    })
                    .filter_map(|capability| capability.get("id").and_then(Value::as_str))
                    .collect::<Vec<_>>(),
                "observationIds": surviving
                    .iter()
                    .filter(|record| {
                        string_list(record.get("scenarioIds"))
                            .iter()
                            .any(|scenario| scenario == &id)
                    })
                    .filter_map(|record| record.get("id").and_then(Value::as_str))
                    .collect::<Vec<_>>(),
            })
        })
        .collect();
    Ok((ledger, Value::Array(projected), Value::Array(scenarios)))
}

/// The company-acceptance payload derivation, mirroring the retained
/// `companyBusinessAcceptance` return (checks and decision flags).
fn project_company_acceptance(
    query: &AcceptanceQuery,
    facts: &crate::adapters::native_acceptance_read::AcceptanceFacts,
) -> AcceptanceResult {
    let checks = checks(facts);
    let blockers = checks
        .iter()
        .filter(|check| !check.ready)
        .map(|check| check.detail.clone())
        .collect();
    let independent = facts
        .current
        .as_ref()
        .is_some_and(|row| !query.same_person(&row.requested_by));
    let has_permission = query.permissions.iter().any(|value| value == "organization.manage");
    let can_submit = checks.iter().all(|check| check.ready)
        && facts.current.as_ref().is_none_or(|row| {
            matches!(row.status.as_str(), "draft" | "rejected" | "revoked")
        });
    let can_review = facts.current.as_ref().is_some_and(|row| {
        row.status == "submitted" && independent && has_permission
    });
    let can_revoke = facts.current.as_ref().is_some_and(|row| {
        row.status == "accepted" && query.same_person(&row.requested_by)
    });
    AcceptanceResult {
        company_id: query.company.clone(),
        status: facts
            .current
            .as_ref()
            .map(|row| row.status.clone())
            .unwrap_or_else(|| "draft".into()),
        version: facts.current.as_ref().map(|row| row.version).unwrap_or(0),
        checks,
        blockers,
        can_submit,
        can_review,
        can_revoke,
        requested_by: facts.current.as_ref().map(|row| row.requested_by.clone()),
        reviewed_by: facts.current.as_ref().and_then(|row| row.reviewed_by.clone()),
        reason: facts.current.as_ref().map(|row| row.reason.clone()),
        review_reason: facts.current.as_ref().and_then(|row| row.review_reason.clone()),
        updated_at: facts.current.as_ref().map(|row| row.updated_at),
        events: facts.events.clone(),
    }
}

/// Validate once at the application boundary, then execute the owner read
/// and derive the complete response. A failed or malformed native read
/// propagates as-is; there is no TypeScript fallback and no partial overlay.
pub async fn handle<R: BusinessReadinessRead + ?Sized>(
    reader: &R,
    query: &AcceptanceQuery,
    snapshot: &Value,
    software_version: &str,
) -> Result<ReadinessEnvelope, BusinessError> {
    validate_query(query)?;
    let facts = reader.read(query).await?;
    facts.validate()?;
    require_readiness_scope(query, facts.acceptance.authority)?;
    let company_acceptance = project_company_acceptance(query, &facts.acceptance);
    let release_acceptance = assemble_release_status(&facts.release, software_version)?;
    let (ledger, capabilities, scenarios) = project_snapshot(snapshot)?;
    let accepted = company_acceptance.status == "accepted";
    Ok(ReadinessEnvelope {
        data: ReadinessResult {
            scope: "workspace_simulation",
            company_sign_off: accepted,
            setup_sign_off: accepted,
            release_sign_off: release_acceptance.state == "passed",
            release_acceptance,
            company_acceptance,
            evidence_ledger_sha256: ledger,
            capabilities,
            scenarios,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::native_acceptance_read::{
        AcceptanceFacts, AcceptanceRow, CompanyRow, EventRow,
    };
    use crate::domain::native_r3_business_readiness::{ReleaseRow, ReviewRow};
    use erpx_platform_shared_server::public::FailureKind;
    use serde_json::json;

    struct Stub {
        facts: Result<ReadinessFacts, BusinessError>,
    }

    impl BusinessReadinessRead for Stub {
        fn read<'a>(&'a self, _: &'a AcceptanceQuery) -> ReadinessFuture<'a, ReadinessFacts> {
            let facts = self.facts.clone();
            Box::pin(async move { facts })
        }
    }

    fn query() -> AcceptanceQuery {
        AcceptanceQuery {
            company: "acme-co".into(),
            user: "user-1".into(),
            assignment: "assignment-1".into(),
            permissions: vec!["organization.manage".into()],
            person_ids: vec![],
            scope: "holding".into(),
            branch: None,
            department: None,
        }
    }

    fn snapshot() -> Value {
        json!({
            "evidenceLedgerSha256": "ledger-1",
            "capabilities": [
                {"id": "cap-1", "phase": 0, "scenarios": ["S01"]},
                {"id": "cap-2", "phase": 8, "scenarios": ["S02"]}
            ],
            "observations": [
                {"id": "obs-1", "capabilityIds": ["cap-1"], "scenarioIds": ["S01"]},
                {"id": "obs-2", "capabilityIds": ["cap-1", "cap-2"], "scenarioIds": ["S01", "S02"], "supersedes": "obs-1"}
            ]
        })
    }

    fn facts(accepted: bool) -> ReadinessFacts {
        ReadinessFacts {
            acceptance: AcceptanceFacts {
                company: Some(CompanyRow {
                    id: "acme-co".into(),
                    display_name: "Acme".into(),
                    status: "active".into(),
                }),
                branches: 1,
                levels: 6,
                ceo: 1,
                incomplete: 0,
                current: Some(AcceptanceRow {
                    company_id: "acme-co".into(),
                    status: if accepted { "accepted" } else { "submitted" }.into(),
                    version: 2,
                    requested_by: "requester-1".into(),
                    reviewed_by: None,
                    requested_at: 10,
                    reviewed_at: None,
                    reason: "Ready".into(),
                    review_reason: None,
                    updated_at: 11,
                }),
                events: vec![EventRow {
                    id: "event-1".into(),
                    action: if accepted { "accepted" } else { "submitted" }.into(),
                    actor_id: "requester-1".into(),
                    version: 2,
                    reason: "Ready".into(),
                    created_at: 11,
                }],
                authority: true,
            },
            release: ReleaseFacts {
                row: None,
                revision: Some(4),
                setup: Some((2, "accepted".into())),
                branches: Some(1),
                currency_compatible: Some(true),
                reviews: vec![],
            },
        }
    }

    #[tokio::test]
    async fn handler_returns_signoffs_and_snapshot_projection() {
        let envelope = handle(&Stub { facts: Ok(facts(true)) }, &query(), &snapshot(), "unbuilt")
            .await
            .unwrap();
        let value = serde_json::to_value(&envelope).unwrap();
        assert_eq!(value["data"]["scope"], "workspace_simulation");
        assert_eq!(value["data"]["companySignOff"], true);
        assert_eq!(value["data"]["setupSignOff"], true);
        assert_eq!(value["data"]["releaseSignOff"], false);
        assert_eq!(value["data"]["releaseAcceptance"]["state"], "pending");
        assert_eq!(value["data"]["releaseAcceptance"]["gates"].as_array().unwrap().len(), 15);
        assert_eq!(value["data"]["companyAcceptance"]["status"], "accepted");
        assert_eq!(value["data"]["evidenceLedgerSha256"], "ledger-1");
        assert_eq!(value["data"]["capabilities"][0]["package"], "A");
        assert_eq!(value["data"]["capabilities"][1]["package"], "I");
        // obs-1 is superseded by obs-2 and drops out of every list.
        assert_eq!(value["data"]["capabilities"][0]["observations"].as_array().unwrap().len(), 1);
        assert_eq!(value["data"]["scenarios"].as_array().unwrap().len(), 21);
        assert_eq!(value["data"]["scenarios"][0]["observationIds"], json!(["obs-2"]));
        assert_eq!(value["data"]["scenarios"][1]["capabilityIds"], json!(["cap-2"]));
    }

    #[tokio::test]
    async fn branch_scope_and_missing_authority_hit_the_readiness_gate() {
        let mut branched = query();
        branched.branch = Some("branch-1".into());
        let error = handle(&Stub { facts: Ok(facts(true)) }, &branched, &snapshot(), "unbuilt")
            .await
            .unwrap_err();
        assert_eq!(error.code, "COMPANY_READINESS_ACCESS_REQUIRED");
        assert_eq!(error.kind, FailureKind::Forbidden);
        let mut unauthorized = facts(true);
        unauthorized.acceptance.authority = false;
        let error = handle(&Stub { facts: Ok(unauthorized) }, &query(), &snapshot(), "unbuilt")
            .await
            .unwrap_err();
        assert_eq!(error.code, "COMPANY_READINESS_ACCESS_REQUIRED");
    }

    #[test]
    fn release_assembly_pending_without_row_lists_catalogue_blockers() {
        let status = assemble_release_status(&facts(false).release, "unbuilt").unwrap();
        assert_eq!(status.state, "pending");
        assert_eq!(status.release, None);
        assert!(status.blockers.iter().any(|b| b.contains("No release has been submitted")));
        assert!(status.blockers.iter().any(|b| b.contains("isolated production release build")));
        assert!(!status.blockers.iter().any(|b| b.contains("independent acceptance")));
    }

    #[test]
    fn release_assembly_passes_only_when_every_gate_currently_passes() {
        let row = ReleaseRow {
            id: "release-1".into(),
            company_id: "acme-co".into(),
            scope_version: PRODUCTION_SCOPE.into(),
            software_version: "v1".into(),
            configuration_revision: 4,
            setup_version: 2,
            evidence_sha256: "abc".into(),
            evidence_json: "[]".into(),
            requested_by: "requester-1".into(),
            version: 3,
            revoked_at: None,
            reason: "Submit".into(),
            created_at: 10,
            updated_at: 11,
        };
        let reviews = criteria_for_scope(PRODUCTION_SCOPE)
            .iter()
            .map(|criterion| ReviewRow {
                criterion_id: criterion.0.into(),
                state: "passed".into(),
                reviewer_id: "reviewer-1".into(),
                reason: "ok".into(),
                reviewed_at: 12,
                authority_current: true,
            })
            .collect();
        let facts = ReleaseFacts {
            row: Some(row),
            revision: Some(4),
            setup: Some((2, "accepted".into())),
            branches: Some(1),
            currency_compatible: Some(true),
            reviews,
        };
        let status = assemble_release_status(&facts, "v1").unwrap();
        assert_eq!(status.state, "passed");
        assert!(status.blockers.is_empty());
        assert_eq!(status.release.as_ref().unwrap().id, "release-1");
    }

    #[test]
    fn stale_review_authority_falls_back_to_pending_gate() {
        let mut input = facts(false);
        input.release.row = Some(ReleaseRow {
            id: "release-1".into(),
            company_id: "acme-co".into(),
            scope_version: PRODUCTION_SCOPE.into(),
            software_version: "v1".into(),
            configuration_revision: 4,
            setup_version: 2,
            evidence_sha256: "abc".into(),
            evidence_json: "[]".into(),
            requested_by: "requester-1".into(),
            version: 3,
            revoked_at: None,
            reason: "Submit".into(),
            created_at: 10,
            updated_at: 11,
        });
        input.release.reviews = vec![ReviewRow {
            criterion_id: "documentation".into(),
            state: "passed".into(),
            reviewer_id: "reviewer-1".into(),
            reason: "ok".into(),
            reviewed_at: 12,
            authority_current: false,
        }];
        let status = assemble_release_status(&input.release, "v1").unwrap();
        assert_eq!(status.gates[0].state, "pending");
        assert_eq!(status.gates[0].reviewer_id.as_deref(), Some("reviewer-1"));
        assert_eq!(status.state, "pending");
    }
}
