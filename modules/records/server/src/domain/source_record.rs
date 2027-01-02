//! Records source identities are owner facts, never cross-owner SQL selectors.
use erpx_platform_shared_server::public::{BusinessError, FailureKind};

pub use erpx_platform_shared_server::public::record_source_contract::{
    SourceKind, SourceRecord, SourceReference,
};

pub fn validate_reference(reference: &SourceReference) -> Result<(), BusinessError> {
    if reference.id.is_empty()
        || reference.id.chars().count() > 180
        || reference.id.contains('\0')
        || reference.expected_version.is_some_and(|v| v <= 0)
    {
        return Err(BusinessError::invalid(
            "SOURCE_RECORD_INVALID",
            "Provide a valid source record.",
        ));
    }
    Ok(())
}
pub fn require_matching_source(
    reference: &SourceReference,
    company_id: &str,
    source: &SourceRecord,
) -> Result<(), BusinessError> {
    if source.kind != reference.kind || source.id != reference.id || source.company_id != company_id
    {
        return Err(BusinessError::new(
            FailureKind::NotFound,
            "SOURCE_RECORD_NOT_FOUND",
            "Source record is unavailable in this work scope.",
        ));
    }
    if reference
        .expected_version
        .is_some_and(|version| version != source.version)
    {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "SOURCE_RECORD_CHANGED",
            "The source version changed. Reload its owning workspace before handing it off.",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reference(id: String) -> SourceReference {
        SourceReference {
            kind: SourceKind::CommerceOrder,
            id,
            expected_version: Some(1),
        }
    }

    #[test]
    fn id_bound_counts_unicode_scalars() {
        assert!(validate_reference(&reference("ก".repeat(180))).is_ok());
        assert!(validate_reference(&reference("😀".repeat(180))).is_ok());
        assert!(validate_reference(&reference("😀".repeat(181))).is_err());
        let source = SourceRecord {
            kind: SourceKind::CommerceOrder,
            id: "ก".repeat(180),
            company_id: "company".into(),
            branch_id: None,
            department_id: None,
            version: 2,
            title: "Order".into(),
            status: "open".into(),
        };
        assert_eq!(
            require_matching_source(&reference("other".into()), "company", &source)
                .unwrap_err()
                .code,
            "SOURCE_RECORD_NOT_FOUND"
        );
    }
}
