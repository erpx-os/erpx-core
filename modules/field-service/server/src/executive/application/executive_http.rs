//! Application query for the native Field executive read.
//!
//! A query is read-only, owns no transaction and accepts no SQL, labels or
//! branch/department authority from the wire: scope selection stays with the
//! composition backend, which executes the existing owner Postgres candidates
//! (`read_field_executive_candidates` / `read_field_evidence_candidates` in
//! [`crate::executive::adapters::executive`]) under the current session. This layer only
//! delegates the closed query admission to the domain policy and projects the
//! already-executed read into the exact retained payload.
use crate::executive::domain::executive::FieldExecutiveQuery;
use crate::executive::domain::executive_http::FieldExecutiveReadbackWitness;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;

fn source_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "FIELD_REPORT_SOURCE_INVALID",
        "The current Field report is unavailable.",
    )
}

/// Closed query admission; the domain policy owns every bound.
pub fn validate(query: &FieldExecutiveQuery) -> Result<(), BusinessError> {
    query.validate()
}

fn query_invalid() -> BusinessError {
    BusinessError::invalid(
        "INVALID_FIELD_REPORT_QUERY",
        "Use a registered Field report and date interval.",
    )
}

fn percent_decode(value: &str) -> Result<String, BusinessError> {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => out.push(b' '),
            b'%' => {
                let hex = value.get(index + 1..index + 3).ok_or_else(query_invalid)?;
                let byte = u8::from_str_radix(hex, 16).map_err(|_| query_invalid())?;
                out.push(byte);
                index += 2;
            }
            byte => out.push(byte),
        }
        index += 1;
    }
    String::from_utf8(out).map_err(|_| query_invalid())
}

fn parse<T: std::str::FromStr>(raw: &str) -> Result<T, BusinessError> {
    raw.parse::<T>().map_err(|_| query_invalid())
}

/// Parse the retained executive query string. Only the registered keys are
/// admitted, each at most once; every bound is then re-checked by the domain
/// policy. Absent optional keys keep their domain defaults.
pub fn parse_query(raw: Option<&str>) -> Result<FieldExecutiveQuery, BusinessError> {
    use crate::executive::domain::executive::{FieldBreakdown, FieldMetric};
    let mut parsed = FieldExecutiveQuery {
        access_only: false,
        metric: FieldMetric::Open,
        breakdown: FieldBreakdown::Default,
        from_at: 0,
        to_at: 0,
        query: String::new(),
        before_at: None,
        before_id: None,
        evidence_limit: None,
    };
    let mut seen_metric = false;
    let mut seen_from = false;
    let mut seen_to = false;
    let raw = raw
        .filter(|value| !value.is_empty())
        .ok_or_else(query_invalid)?;
    let mut seen: Vec<&str> = Vec::new();
    for pair in raw.split('&') {
        let (key, value) = pair.split_once('=').ok_or_else(query_invalid)?;
        if seen.contains(&key) {
            return Err(query_invalid());
        }
        seen.push(key);
        let value = percent_decode(value)?;
        match key {
            "accessOnly" => parsed.access_only = parse(&value)?,
            "metric" => {
                seen_metric = true;
                parsed.metric = match value.as_str() {
                    "open-service-orders" => FieldMetric::Open,
                    "service-billing-releases" => FieldMetric::Billing,
                    "field-visit-completion" => FieldMetric::Completion,
                    _ => return Err(query_invalid()),
                }
            }
            "breakdown" => {
                parsed.breakdown = match value.as_str() {
                    "default" => FieldBreakdown::Default,
                    "status" => FieldBreakdown::Status,
                    "branch" => FieldBreakdown::Branch,
                    "department" => FieldBreakdown::Department,
                    "month" => FieldBreakdown::Month,
                    "technician" => FieldBreakdown::Technician,
                    _ => return Err(query_invalid()),
                }
            }
            "fromAt" => {
                seen_from = true;
                parsed.from_at = parse(&value)?;
            }
            "toAt" => {
                seen_to = true;
                parsed.to_at = parse(&value)?;
            }
            "query" => parsed.query = value,
            "beforeAt" => parsed.before_at = Some(parse(&value)?),
            "beforeId" => parsed.before_id = Some(value),
            "evidenceLimit" => parsed.evidence_limit = Some(parse(&value)?),
            _ => return Err(query_invalid()),
        }
    }
    if !seen_metric || !seen_from || !seen_to {
        return Err(query_invalid());
    }
    validate(&parsed)?;
    Ok(parsed)
}

/// Return the exact executive object; the wire must not reshape the envelope
/// or substitute a different data kind for the admitted query.
pub fn project(value: Value, query: &FieldExecutiveQuery) -> Result<Value, BusinessError> {
    let witness = FieldExecutiveReadbackWitness { value: &value };
    if !witness.is_valid() {
        return Err(source_invalid());
    }
    let data = &value["data"];
    // accessOnly probes answer `available`; evidence pages answer `evidence`;
    // aggregate reads answer `raw`/`sources`. A swapped kind means the
    // backend read a different query than the admitted one.
    let kind_matches = if query.access_only {
        data.get("available").is_some()
    } else if query.evidence_limit.is_some() {
        data.get("evidence").is_some()
    } else {
        data.get("raw").is_some()
    };
    if !kind_matches {
        return Err(source_invalid());
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::executive::domain::executive::{FieldBreakdown, FieldMetric};
    use serde_json::json;

    fn query() -> FieldExecutiveQuery {
        FieldExecutiveQuery {
            access_only: false,
            metric: FieldMetric::Open,
            breakdown: FieldBreakdown::Default,
            from_at: 0,
            to_at: 86_400_000,
            query: String::new(),
            before_at: None,
            before_id: None,
            evidence_limit: None,
        }
    }

    #[test]
    fn validation_delegates_to_domain_bounds() {
        assert!(validate(&query()).is_ok());
        let mut bad = query();
        bad.to_at = -86_400_000;
        assert!(validate(&bad).is_err());
    }

    #[test]
    fn query_parser_admits_only_registered_keys_once() {
        let parsed = parse_query(Some(
            "metric=field-visit-completion&fromAt=0&toAt=86400000&breakdown=status&query=a+b",
        ))
        .unwrap();
        assert_eq!(parsed.metric, FieldMetric::Completion);
        assert_eq!(parsed.breakdown, FieldBreakdown::Status);
        assert_eq!(parsed.query, "a b");
        assert!(parse_query(Some("metric=open-service-orders&fromAt=0")).is_err());
        assert!(
            parse_query(Some(
                "metric=open-service-orders&fromAt=0&toAt=86400000&fromAt=0"
            ))
            .is_err()
        );
        assert!(
            parse_query(Some(
                "metric=open-service-orders&fromAt=0&toAt=86400000&sql=select"
            ))
            .is_err()
        );
        assert!(
            parse_query(Some(
                "metric=field-visit-completion&fromAt=0&toAt=86400000&evidenceLimit=0"
            ))
            .is_err()
        );
        assert!(parse_query(None).is_err());
    }

    #[test]
    fn projection_pins_data_kind_to_query() {
        let aggregate = json!({"data": {"raw": [], "sources": []}, "context": {}});
        assert!(project(aggregate.clone(), &query()).is_ok());
        let mut probe = query();
        probe.access_only = true;
        assert!(project(aggregate, &probe).is_err());
        let evidence = json!({"data": {"evidence": []}, "context": {}});
        let mut page = query();
        page.metric = FieldMetric::Completion;
        page.evidence_limit = Some(25);
        assert!(project(evidence, &page).is_ok());
    }
}
