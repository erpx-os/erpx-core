//! Brand executive-metric domain: pure request/response types and invariants
//! for the owner-executed `RD_METRIC_*` reads retired from
//! `executive-metric-projections.ts`. No SQL, no transport, no I/O.

use crate::adapters::native_read_sql::{
    RD_METRIC_PROFILES_BRANCH, RD_METRIC_PROFILES_LABEL, RD_METRIC_UPDATES_BRANCH,
    RD_METRIC_UPDATES_MONTH,
};
use erpx_platform_shared_server::public::BusinessError;

pub const MAX_ID_LEN: usize = 200;
pub const MAX_LABEL_LEN: usize = 512;
pub const MAX_VALUE_LEN: usize = 20;
/// One aggregate row per Branch (or one row for the configured-profiles
/// total); the month breakdown is bounded by the requested range. This cap
/// only refuses drifted responses far beyond either shape.
pub const MAX_ROWS: usize = 10_000;

/// The four registered Brand metric kinds. Wire values are the exact
/// `RD_METRIC_*` discriminators from `native_read_sql`; no other kind is
/// owner-executed here (the evidence search stays on workspace choices).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MetricKind {
    ProfilesLabel,
    ProfilesBranch,
    UpdatesMonth,
    UpdatesBranch,
}

impl MetricKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ProfilesLabel => RD_METRIC_PROFILES_LABEL,
            Self::ProfilesBranch => RD_METRIC_PROFILES_BRANCH,
            Self::UpdatesMonth => RD_METRIC_UPDATES_MONTH,
            Self::UpdatesBranch => RD_METRIC_UPDATES_BRANCH,
        }
    }

    pub fn parse(value: &str) -> Result<Self, BusinessError> {
        match value {
            RD_METRIC_PROFILES_LABEL => Ok(Self::ProfilesLabel),
            RD_METRIC_PROFILES_BRANCH => Ok(Self::ProfilesBranch),
            RD_METRIC_UPDATES_MONTH => Ok(Self::UpdatesMonth),
            RD_METRIC_UPDATES_BRANCH => Ok(Self::UpdatesBranch),
            _ => Err(invalid(
                "BRAND_METRIC_REQUEST_INVALID",
                "Use one registered Brand metric kind.",
            )),
        }
    }

    /// Update kinds carry the epoch-millis range binds; profile kinds never do.
    pub fn is_updates(self) -> bool {
        matches!(self, Self::UpdatesMonth | Self::UpdatesBranch)
    }
}

/// One bounded metric request. `branch_id: None` is the holding-wide scope
/// (`?::text IS NULL` in the registered statement); the range is present
/// exactly for the update kinds.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BrandMetricRequest {
    pub kind: MetricKind,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub from: Option<i64>,
    pub to_exclusive: Option<i64>,
}

/// One `label,value` aggregate row (`count(*)::text`), matching the retired
/// TypeScript `RawMetricRow` projection.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MetricRow {
    pub label: String,
    pub value: String,
}

fn invalid(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::invalid(code, message)
}

pub fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= MAX_ID_LEN
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.' || b == b':')
}

/// Validate the request before any bind is rendered: Company from the verified
/// context header, optional Branch scope, and a range exactly for updates.
pub fn validate(request: &BrandMetricRequest) -> Result<(), BusinessError> {
    let range_ok = if request.kind.is_updates() {
        matches!((request.from, request.to_exclusive), (Some(from), Some(to)) if from < to)
    } else {
        request.from.is_none() && request.to_exclusive.is_none()
    };
    if !valid_id(&request.company_id)
        || !request.branch_id.as_deref().map(valid_id).unwrap_or(true)
        || !range_ok
    {
        return Err(invalid(
            "BRAND_METRIC_REQUEST_INVALID",
            "Use one bounded Brand metric read.",
        ));
    }
    Ok(())
}

/// Refuse drifted rows instead of emitting a partial metric response. `value`
/// is `count(*)::text`, so only a bounded unsigned decimal text is accepted.
pub fn project(rows: Vec<MetricRow>) -> Result<Vec<MetricRow>, BusinessError> {
    if rows.len() > MAX_ROWS {
        return Err(invalid(
            "BRAND_METRIC_RESPONSE_INVALID",
            "The native Brand metric read returned too many rows.",
        ));
    }
    for row in &rows {
        if row.label.is_empty()
            || row.label.chars().count() > MAX_LABEL_LEN
            || row.value.is_empty()
            || row.value.chars().count() > MAX_VALUE_LEN
            || !row.value.bytes().all(|b| b.is_ascii_digit())
        {
            return Err(invalid(
                "BRAND_METRIC_RESPONSE_INVALID",
                "The native Brand metric read returned an invalid row.",
            ));
        }
    }
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(kind: MetricKind) -> BrandMetricRequest {
        let updates = kind.is_updates();
        BrandMetricRequest {
            kind,
            company_id: "co-1".into(),
            branch_id: Some("br-1".into()),
            from: updates.then_some(1),
            to_exclusive: updates.then_some(2),
        }
    }

    #[test]
    fn only_the_four_registered_metric_kinds_parse() {
        for kind in [
            MetricKind::ProfilesLabel,
            MetricKind::ProfilesBranch,
            MetricKind::UpdatesMonth,
            MetricKind::UpdatesBranch,
        ] {
            assert_eq!(MetricKind::parse(kind.as_str()).unwrap(), kind);
        }
        assert_eq!(MetricKind::parse("brand_rd_evidence_search").unwrap_err().code, "BRAND_METRIC_REQUEST_INVALID");
        assert!(MetricKind::parse("brand_rd_metric_profiles_label ").is_err());
        assert!(MetricKind::parse("").is_err());
    }

    #[test]
    fn range_is_required_for_updates_and_refused_for_profiles() {
        for kind in [
            MetricKind::ProfilesLabel,
            MetricKind::ProfilesBranch,
            MetricKind::UpdatesMonth,
            MetricKind::UpdatesBranch,
        ] {
            assert!(validate(&request(kind)).is_ok(), "{kind:?}");
        }
        let mut drift = request(MetricKind::UpdatesMonth);
        drift.to_exclusive = Some(1);
        assert_eq!(validate(&drift).unwrap_err().code, "BRAND_METRIC_REQUEST_INVALID");
        let mut drift = request(MetricKind::ProfilesLabel);
        drift.from = Some(1);
        assert!(validate(&drift).is_err());
        let mut drift = request(MetricKind::ProfilesBranch);
        drift.branch_id = Some("bad id".into());
        assert!(validate(&drift).is_err());
    }

    #[test]
    fn projection_refuses_drifted_rows() {
        let row = MetricRow { label: "North".into(), value: "3".into() };
        assert_eq!(project(vec![row]).unwrap().len(), 1);
        for bad in [
            MetricRow { label: String::new(), value: "3".into() },
            MetricRow { label: "North".into(), value: String::new() },
            MetricRow { label: "North".into(), value: "-1".into() },
            MetricRow { label: "North".into(), value: "1.5".into() },
        ] {
            assert_eq!(project(vec![bad]).unwrap_err().code, "BRAND_METRIC_RESPONSE_INVALID");
        }
    }

    #[test]
    fn label_bound_counts_unicode_scalars() {
        let at_limit = MetricRow { label: "ก".repeat(MAX_LABEL_LEN), value: "3".into() };
        assert_eq!(project(vec![at_limit]).unwrap().len(), 1);
        let emoji = MetricRow { label: "😀".repeat(MAX_LABEL_LEN), value: "3".into() };
        assert_eq!(project(vec![emoji]).unwrap().len(), 1);
        let over = MetricRow { label: "ก".repeat(MAX_LABEL_LEN + 1), value: "3".into() };
        assert_eq!(project(vec![over]).unwrap_err().code, "BRAND_METRIC_RESPONSE_INVALID");
    }
}
