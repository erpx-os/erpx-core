use super::{FieldSharingError, PgFieldSharing};
use crate::application::field_sharing::InstallationPairRepository;
use crate::domain::field_sharing::{
    CommandIntent, FieldSharingPolicy, ProjectedField, SharingDisposition, field_not_registered,
    field_not_shareable, field_policy_ambiguous, field_policy_stale, field_purpose_denied,
};
use erpx_platform_shared_server::public::{BusinessError, RecordId};

pub(crate) fn require_fields_registered(
    pair_id: &RecordId,
    grant_revision: &str,
    purpose: &str,
    fields: &[ProjectedField<i64>],
    policies: &[FieldSharingPolicy],
) -> Result<(), BusinessError> {
    for field in fields {
        let mut matched: Option<&FieldSharingPolicy> = None;
        for policy in policies {
            if policy.pair_id == *pair_id && policy.key() == field.key {
                if matched.is_some() {
                    return Err(field_policy_ambiguous());
                }
                matched = Some(policy);
            }
        }
        let policy = matched.ok_or_else(field_not_registered)?;
        policy.validate()?;
        match policy.field_class {
            Some(kind) if kind.is_publishable() => {}
            _ => return Err(field_not_shareable()),
        }
        if policy.grant_revision != grant_revision {
            return Err(field_policy_stale());
        }
        if policy.sharing == SharingDisposition::NotShareable {
            return Err(field_not_shareable());
        }
        if policy.purpose != purpose {
            return Err(field_purpose_denied());
        }
        if (policy.sharing == SharingDisposition::ShareableMasked) != field.masked {
            return Err(field_not_registered());
        }
    }
    Ok(())
}

impl PgFieldSharing<'_> {
    pub(crate) async fn require_intent_fields_registered(
        &mut self,
        intent: &CommandIntent,
    ) -> Result<(), FieldSharingError> {
        self.ready().await?;
        let policies =
            <Self as InstallationPairRepository>::load_policies(self, intent.pair_id.as_str())
                .await?;
        require_fields_registered(
            &intent.pair_id,
            &intent.grant_revision,
            &intent.purpose,
            &intent.fields,
            &policies,
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::field_sharing::{FieldClass, FieldSharingKey};

    fn pair_id() -> RecordId {
        RecordId::new("pair-1").unwrap()
    }

    fn revision() -> String {
        "a".repeat(64)
    }

    fn key(field_id: &str) -> FieldSharingKey {
        FieldSharingKey {
            app_id: "crm".to_owned(),
            module_id: "crm".to_owned(),
            record_type: "customer".to_owned(),
            field_id: field_id.to_owned(),
        }
    }

    fn policy(field_id: &str, sharing: SharingDisposition) -> FieldSharingPolicy {
        FieldSharingPolicy {
            pair_id: pair_id(),
            app_id: "crm".to_owned(),
            module_id: "crm".to_owned(),
            record_type: "customer".to_owned(),
            field_id: field_id.to_owned(),
            sharing,
            purpose: "contact".to_owned(),
            approver_person_id: "person-approver".to_owned(),
            effective_at: 100,
            grant_revision: "a".repeat(64),
            version: 1,
            field_class: Some(FieldClass::Normal),
            fresh_until: Some(200),
        }
    }

    fn field(field_id: &str) -> ProjectedField<i64> {
        ProjectedField {
            key: key(field_id),
            value: 42,
            masked: false,
        }
    }

    #[test]
    fn registered_shareable_and_masked_fields_pass() {
        let policies = vec![
            policy("customer.phone", SharingDisposition::Shareable),
            policy("customer.date_of_birth", SharingDisposition::ShareableMasked),
        ];
        let mut masked = field("customer.date_of_birth");
        masked.masked = true;
        require_fields_registered(
            &pair_id(),
            &revision(),
            &"contact",
            &[field("customer.phone"), masked],
            &policies,
        )
        .unwrap();
    }

    #[test]
    fn unregistered_field_is_denied() {
        let policies = vec![policy("customer.phone", SharingDisposition::Shareable)];
        let error = require_fields_registered(
            &pair_id(),
            &revision(),
            &"contact",
            &[field("customer.email")],
            &policies,
        )
        .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_NOT_REGISTERED");
    }

    #[test]
    fn not_shareable_field_is_denied() {
        let policies = vec![policy(
            "customer.date_of_birth",
            SharingDisposition::NotShareable,
        )];
        let error = require_fields_registered(
            &pair_id(),
            &revision(),
            &"contact",
            &[field("customer.date_of_birth")],
            &policies,
        )
        .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_NOT_SHAREABLE");
    }

    #[test]
    fn one_unregistered_field_denies_the_whole_intent() {
        let policies = vec![policy("customer.phone", SharingDisposition::Shareable)];
        let error = require_fields_registered(
            &pair_id(),
            &revision(),
            &"contact",
            &[field("customer.phone"), field("customer.email")],
            &policies,
        )
        .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_NOT_REGISTERED");
    }

    #[test]
    fn policy_for_another_pair_does_not_register_the_field() {
        let mut foreign = policy("customer.phone", SharingDisposition::Shareable);
        foreign.pair_id = RecordId::new("pair-2").unwrap();
        let error = require_fields_registered(
            &pair_id(),
            &revision(),
            &"contact",
            &[field("customer.phone")],
            &[foreign],
        )
        .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_NOT_REGISTERED");
    }

    #[test]
    fn duplicate_registered_policy_is_denied() {
        let policies = vec![
            policy("customer.phone", SharingDisposition::Shareable),
            policy("customer.phone", SharingDisposition::Shareable),
        ];
        let error = require_fields_registered(
            &pair_id(),
            &revision(),
            &"contact",
            &[field("customer.phone")],
            &policies,
        )
        .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_POLICY_AMBIGUOUS");
    }

    #[test]
    fn invalid_registered_policy_is_denied() {
        let mut invalid = policy("customer.phone", SharingDisposition::Shareable);
        invalid.purpose = String::new();
        let error = require_fields_registered(
            &pair_id(),
            &revision(),
            &"contact",
            &[field("customer.phone")],
            &[invalid],
        )
        .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_POLICY_INVALID");
    }

    #[test]
    fn stale_revision_policy_is_denied() {
        let mut stale = policy("customer.phone", SharingDisposition::Shareable);
        stale.grant_revision = "b".repeat(64);
        let error = require_fields_registered(
            &pair_id(),
            &revision(),
            &"contact",
            &[field("customer.phone")],
            &[stale],
        )
        .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_POLICY_STALE");
    }

    #[test]
    fn duplicate_registration_across_revisions_is_denied() {
        let mut revised = policy("customer.phone", SharingDisposition::Shareable);
        revised.grant_revision = "b".repeat(64);
        let policies = vec![
            policy("customer.phone", SharingDisposition::Shareable),
            revised,
        ];
        let error = require_fields_registered(
            &pair_id(),
            &revision(),
            &"contact",
            &[field("customer.phone")],
            &policies,
        )
        .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_POLICY_AMBIGUOUS");
    }

    #[test]
    fn replacement_for_another_app_does_not_reuse_obsolete_grant() {
        let mut replacement = policy("customer.phone", SharingDisposition::Shareable);
        replacement.app_id = "pos".to_owned();
        replacement.module_id = "pos".to_owned();
        let error = require_fields_registered(
            &pair_id(),
            &revision(),
            &"contact",
            &[field("customer.phone")],
            &[replacement.clone()],
        )
        .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_NOT_REGISTERED");
        let mut obsolete = policy("customer.phone", SharingDisposition::Shareable);
        obsolete.grant_revision = "b".repeat(64);
        let error = require_fields_registered(
            &pair_id(),
            &revision(),
            &"contact",
            &[field("customer.phone")],
            &[replacement, obsolete],
        )
        .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_POLICY_STALE");
    }

    #[test]
    fn retry_with_reclassified_policy_is_denied() {
        for class in [None, Some(FieldClass::Core), Some(FieldClass::Private)] {
            let mut row = policy("customer.phone", SharingDisposition::Shareable);
            row.field_class = class;
            let error = require_fields_registered(
                &pair_id(),
                &revision(),
                &"contact",
                &[field("customer.phone")],
                &[row],
            )
            .unwrap_err();
            assert_eq!(error.code, "FIELD_SHARING_NOT_SHAREABLE");
        }
    }

    #[test]
    fn retry_with_flipped_sharing_is_denied() {
        let error = require_fields_registered(
            &pair_id(),
            &revision(),
            &"contact",
            &[field("customer.phone")],
            &[policy("customer.phone", SharingDisposition::ShareableMasked)],
        )
        .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_NOT_REGISTERED");
        let mut masked = field("customer.phone");
        masked.masked = true;
        let error = require_fields_registered(
            &pair_id(),
            &revision(),
            &"contact",
            &[masked],
            &[policy("customer.phone", SharingDisposition::Shareable)],
        )
        .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_NOT_REGISTERED");
    }

    #[test]
    fn retry_with_different_purpose_is_denied() {
        let mut row = policy("customer.phone", SharingDisposition::Shareable);
        row.purpose = "billing".to_owned();
        let error = require_fields_registered(
            &pair_id(),
            &revision(),
            &"contact",
            &[field("customer.phone")],
            &[row],
        )
        .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_PURPOSE_DENIED");
    }
}
