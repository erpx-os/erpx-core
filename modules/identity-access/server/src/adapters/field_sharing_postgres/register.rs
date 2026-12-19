use super::{FieldSharingError, PgFieldSharing};
use crate::application::field_sharing::InstallationPairRepository;
use crate::domain::field_sharing::{
    CommandIntent, FieldSharingPolicy, ProjectedField, SharingDisposition, field_not_registered,
    field_not_shareable, field_policy_ambiguous,
};
use erpx_platform_shared_server::public::{BusinessError, RecordId};

pub(crate) fn require_fields_registered(
    pair_id: &RecordId,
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
        if policy.sharing == SharingDisposition::NotShareable {
            return Err(field_not_shareable());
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
        require_fields_registered(&intent.pair_id, &intent.fields, &policies)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::field_sharing::FieldSharingKey;

    fn pair_id() -> RecordId {
        RecordId::new("pair-1").unwrap()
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
            field_class: None,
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
        require_fields_registered(
            &pair_id(),
            &[field("customer.phone"), field("customer.date_of_birth")],
            &policies,
        )
        .unwrap();
    }

    #[test]
    fn unregistered_field_is_denied() {
        let policies = vec![policy("customer.phone", SharingDisposition::Shareable)];
        let error = require_fields_registered(&pair_id(), &[field("customer.email")], &policies)
            .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_NOT_REGISTERED");
    }

    #[test]
    fn not_shareable_field_is_denied() {
        let policies = vec![policy(
            "customer.date_of_birth",
            SharingDisposition::NotShareable,
        )];
        let error =
            require_fields_registered(&pair_id(), &[field("customer.date_of_birth")], &policies)
                .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_NOT_SHAREABLE");
    }

    #[test]
    fn one_unregistered_field_denies_the_whole_intent() {
        let policies = vec![policy("customer.phone", SharingDisposition::Shareable)];
        let error = require_fields_registered(
            &pair_id(),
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
        let error =
            require_fields_registered(&pair_id(), &[field("customer.phone")], &[foreign])
                .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_NOT_REGISTERED");
    }

    #[test]
    fn duplicate_registered_policy_is_denied() {
        let policies = vec![
            policy("customer.phone", SharingDisposition::Shareable),
            policy("customer.phone", SharingDisposition::Shareable),
        ];
        let error =
            require_fields_registered(&pair_id(), &[field("customer.phone")], &policies)
                .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_POLICY_AMBIGUOUS");
    }

    #[test]
    fn invalid_registered_policy_is_denied() {
        let mut invalid = policy("customer.phone", SharingDisposition::Shareable);
        invalid.purpose = String::new();
        let error =
            require_fields_registered(&pair_id(), &[field("customer.phone")], &[invalid])
                .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_POLICY_INVALID");
    }
}
