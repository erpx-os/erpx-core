//! Portable Planning package-obligation read rules.
//!
//! Native successor of the retained TypeScript
//! `manufacturingPlanningPackageObligations` scope gate and revision digest:
//! the caller supplies the already-authorized Company scope and the owning
//! serializable transaction; this module only re-checks the closed package
//! scope and shapes the report. All SQL lives in the adapter; the commercial
//! settlement caller, its source locks and its ledger stay at the composition
//! boundary. It never writes by itself.
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sha2::{Digest, Sha256};

/// Module this owner reports obligations for.
pub const MODULE_ID: &str = "planning";
/// Full-obligation Manufacturing package (`full=true` fact bind).
pub const PACKAGE_MANUFACTURING: &str = "manufacturing";
/// Advanced Manufacturing package (`full=false` fact bind).
pub const PACKAGE_MANUFACTURING_MRP: &str = "manufacturing-mrp";
/// TS scope-gate failure code (`manufacturingPlanningPackageObligations`).
pub const SCOPE_CODE: &str = "MANUFACTURING_PLANNING_PACKAGE_OBLIGATION_SCOPE_REQUIRED";
/// TS missing-lock-source failure code (retained active-transaction marker).
pub const SOURCE_CODE: &str = "MANUFACTURING_PLANNING_PACKAGE_OBLIGATION_SOURCE_REQUIRED";
/// Largest exact JS safe-integer clock retained by the TS caller.
pub const MAX_SAFE_NOW: i64 = 9_007_199_254_740_991;

pub fn scope_required() -> BusinessError {
    BusinessError::invalid(
        SCOPE_CODE,
        "Use the Manufacturing Planning package-obligation scope.",
    )
}

pub fn source_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        SOURCE_CODE,
        "Lock the Planning package-obligation sources in the active transaction first.",
    )
}

/// Packages the Planning owner participates in (TS closed list).
pub fn valid_package(package_id: &str) -> bool {
    matches!(package_id, PACKAGE_MANUFACTURING | PACKAGE_MANUFACTURING_MRP)
}

/// The `full` fact selector: only the base Manufacturing package reports the
/// full obligation set (TS `packageId==="manufacturing"`).
pub fn full_obligation(package_id: &str) -> bool {
    package_id == PACKAGE_MANUFACTURING
}

/// Re-check the caller scope inside the owner boundary. The commercial
/// wrapper already selected the Company/package, but the owner read must not
/// trust a caller label for the module, version or clock.
pub fn require_planning_package_scope(
    company_id: &str,
    package_id: &str,
    package_version: i64,
    module_id: &str,
    now: i64,
) -> Result<(), BusinessError> {
    if company_id.is_empty()
        || company_id.chars().count() > 200
        || module_id != MODULE_ID
        || !valid_package(package_id)
        || package_version != 1
        || !(0..=MAX_SAFE_NOW).contains(&now)
    {
        return Err(scope_required());
    }
    Ok(())
}

/// Closed caller input, mirroring the TS `Input` shape.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PackageObligationInput {
    pub company_id: String,
    pub package_id: String,
    pub package_version: i64,
    pub module_id: String,
    pub now: i64,
}

/// One owner fact row of the registered `package.obligations` UNION.
/// `fact` is the Postgres `fact::text` image, exactly as the TS read returns
/// it, so the revision digest covers the same bytes.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PackageObligationFact {
    pub kind: String,
    pub id: String,
    pub fact: String,
}

/// The report the TS read returns (minus its `packageVersion`, which only
/// feeds the revision digest).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PackageObligationReport {
    pub company_id: String,
    pub package_id: String,
    pub module_id: String,
    pub observed_at: i64,
    pub revision: String,
    pub outstanding: usize,
}

fn json_string(value: &str) -> String {
    serde_json::to_string(value).expect("a string always serializes")
}

/// The exact TS identity text: `JSON.stringify({companyId, packageVersion,
/// facts})` with fact keys in `kind,id,fact` column order. String escaping
/// matches `JSON.stringify` for valid UTF-8 input (no lone surrogates).
pub fn obligation_identity_json(
    company_id: &str,
    package_version: i64,
    facts: &[PackageObligationFact],
) -> String {
    let mut out = String::from("{\"companyId\":");
    out.push_str(&json_string(company_id));
    out.push_str(",\"packageVersion\":");
    out.push_str(&package_version.to_string());
    out.push_str(",\"facts\":[");
    for (index, fact) in facts.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        out.push_str("{\"kind\":");
        out.push_str(&json_string(&fact.kind));
        out.push_str(",\"id\":");
        out.push_str(&json_string(&fact.id));
        out.push_str(",\"fact\":");
        out.push_str(&json_string(&fact.fact));
        out.push('}');
    }
    out.push_str("]}");
    out
}

/// Deterministic owner revision: lowercase hex SHA-256 of the TS identity
/// JSON, so any added, removed or changed fact advances it exactly as the
/// retained TS digest does.
pub fn obligation_revision(
    company_id: &str,
    package_version: i64,
    facts: &[PackageObligationFact],
) -> String {
    let digest = Sha256::digest(obligation_identity_json(company_id, package_version, facts).as_bytes());
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(64);
    for byte in digest.iter() {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

/// Outstanding count: every returned fact is an outstanding obligation
/// (TS `outstanding: facts.length`).
pub fn obligation_outstanding(facts: &[PackageObligationFact]) -> usize {
    facts.len()
}

/// Validate the closed scope and shape the report for one fact snapshot.
pub fn build_report(
    input: &PackageObligationInput,
    facts: &[PackageObligationFact],
) -> Result<PackageObligationReport, BusinessError> {
    require_planning_package_scope(
        &input.company_id,
        &input.package_id,
        input.package_version,
        &input.module_id,
        input.now,
    )?;
    Ok(PackageObligationReport {
        company_id: input.company_id.clone(),
        package_id: input.package_id.clone(),
        module_id: MODULE_ID.to_owned(),
        observed_at: input.now,
        revision: obligation_revision(&input.company_id, input.package_version, facts),
        outstanding: obligation_outstanding(facts),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scope(company: &str, package: &str, version: i64, module: &str, now: i64) -> bool {
        require_planning_package_scope(company, package, version, module, now).is_ok()
    }

    fn fact(kind: &str, id: &str, fact: &str) -> PackageObligationFact {
        PackageObligationFact {
            kind: kind.into(),
            id: id.into(),
            fact: fact.into(),
        }
    }

    #[test]
    fn scope_matches_the_retained_ts_gate() {
        assert!(scope("company", "manufacturing", 1, "planning", 0));
        assert!(scope("company", "manufacturing-mrp", 1, "planning", MAX_SAFE_NOW));
        assert!(!scope("", "manufacturing", 1, "planning", 0));
        assert!(!scope("company", "finance", 1, "planning", 0));
        assert!(!scope("company", "manufacturing", 2, "planning", 0));
        assert!(!scope("company", "manufacturing", 1, "manufacturing", 0));
        assert!(!scope("company", "manufacturing", 1, "planning", -1));
        assert!(!scope("company", "manufacturing", 1, "planning", MAX_SAFE_NOW + 1));
        assert!(scope(&"ก".repeat(200), "manufacturing", 1, "planning", 0));
        assert!(!scope(&"ก".repeat(201), "manufacturing", 1, "planning", 0));
        let error = require_planning_package_scope("company", "finance", 1, "planning", 0)
            .unwrap_err();
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert_eq!(error.code, SCOPE_CODE);
    }

    #[test]
    fn full_selector_matches_the_retained_ts_bind() {
        assert!(full_obligation("manufacturing"));
        assert!(!full_obligation("manufacturing-mrp"));
    }

    #[test]
    fn identity_json_is_the_ts_stringify_shape() {
        assert_eq!(
            obligation_identity_json("company-1", 1, &[]),
            "{\"companyId\":\"company-1\",\"packageVersion\":1,\"facts\":[]}"
        );
        assert_eq!(
            obligation_identity_json(
                "company-1",
                1,
                &[fact("scenario", "s1", "{\"id\":\"s1\"}")],
            ),
            "{\"companyId\":\"company-1\",\"packageVersion\":1,\"facts\":[{\"kind\":\"scenario\",\"id\":\"s1\",\"fact\":\"{\\\"id\\\":\\\"s1\\\"}\"}]}"
        );
    }

    #[test]
    fn revision_matches_the_retained_ts_digest() {
        // Known answers from node: createHash("sha256")
        //   .update(JSON.stringify({companyId, packageVersion: 1, facts}))
        assert_eq!(
            obligation_revision("company-1", 1, &[]),
            "bbcadb6f0035c89fa0b054ddc7589c8839d1b2b06c5360d2147419683bce593b"
        );
        assert_eq!(
            obligation_revision(
                "company-1",
                1,
                &[
                    fact("scenario", "s1", "{\"id\":\"s1\"}"),
                    fact("capacity", "a1", "{}"),
                ],
            ),
            "b3ba9b3b79136c4d566a1f1b8b7fbd6cd3fe44bf7c2b07816a5d18c5e8846c2d"
        );
    }

    #[test]
    fn revision_is_fact_and_company_sensitive() {
        let base = vec![fact("scenario", "s1", "{}")];
        let revision = obligation_revision("company", 1, &base);
        assert_eq!(revision.len(), 64);
        assert_eq!(revision, obligation_revision("company", 1, &base));
        assert_ne!(revision, obligation_revision("other", 1, &base));
        assert_ne!(revision, obligation_revision("company", 1, &[]));
        assert_ne!(
            revision,
            obligation_revision("company", 1, &[fact("scenario", "s1", "{\"x\":1}")])
        );
    }

    #[test]
    fn report_carries_scope_and_outstanding_count() {
        let input = PackageObligationInput {
            company_id: "company".into(),
            package_id: "manufacturing-mrp".into(),
            package_version: 1,
            module_id: "planning".into(),
            now: 42,
        };
        let facts = vec![fact("scenario", "s1", "{}"), fact("capacity", "a1", "{}")];
        let report = build_report(&input, &facts).expect("report");
        assert_eq!(report.company_id, "company");
        assert_eq!(report.package_id, "manufacturing-mrp");
        assert_eq!(report.module_id, "planning");
        assert_eq!(report.observed_at, 42);
        assert_eq!(report.outstanding, 2);
        assert_eq!(report.revision.len(), 64);
        let bad = PackageObligationInput {
            module_id: "finance".into(),
            ..input
        };
        assert_eq!(build_report(&bad, &facts).unwrap_err().code, SCOPE_CODE);
    }
}
