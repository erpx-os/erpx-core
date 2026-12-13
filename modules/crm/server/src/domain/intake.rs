//! Command descriptors for the native CRM lead-create / qualify intake and
//! account-identity HTTP routers.
//!
//! This is the owner-local half of the retained TypeScript command contract
//! (`createCRMLead`, `changeCRMLead` qualify, `changeCRMIdentity` in
//! `adapters/leads.ts` / `adapters/identities.ts` behind
//! `withCRMPurchasedCommand` in `adapters/purchases.ts`). Composition owns
//! Account session resolution, current IAM authority, the `sales.crm`
//! purchase inspection and the Workflow ledger; it consumes one descriptor
//! per command instead of re-deriving operation, record, purpose,
//! capabilities, permissions, receipt and replay identity at the mount.
//!
//! Every builder takes an already-validated plan, so the canonical replay
//! input is the trimmed plan in retained TypeScript property order. The
//! receipt id is the Workflow record id for every command here, including
//! `link-guest`, whose retained receipt id is the contact id (the created
//! guest-link row id stays `guest-link-{key}`).
use crate::domain::accounts::{
    AccountCreatePlan, AccountLinkFinancePlan, ContactCreatePlan, GuestLinkPlan,
    GuestSharingPlan, CREATE_ACCOUNT_OPERATION, CREATE_CONTACT_OPERATION,
    GUEST_SHARING_OPERATION, LINK_FINANCE_OPERATION, LINK_GUEST_OPERATION,
    contact_record_id_for_key, record_id_for_key,
};
use crate::domain::leads_native::{
    LeadChangePlan, LeadChangeReceipt, LeadCreatePlan, canonical_lead_qualify_input,
    lead_operation, lead_record_id,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::Serialize;

pub const CREATE_LEAD_OPERATION: &str = "crm.lead.create";

/// Purchase purpose for one execution. `History` is never an execute
/// purpose: the Workflow ledger selects it on replay, exactly as the
/// TypeScript purchase boundary swaps `settle-existing`/`new-work` for
/// `history` when a receipt already exists.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CrmPurpose {
    NewWork,
    SettleExisting,
    History,
}

impl CrmPurpose {
    pub fn replay(self) -> Self {
        Self::History
    }
}

/// Retained purchase-target kind (`CRMPurchaseTarget.kind` in TS).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CrmTargetKind {
    Lead,
    Account,
    Contact,
    GuestLink,
}

impl CrmTargetKind {
    pub fn kind(self) -> &'static str {
        match self {
            Self::Lead => "lead",
            Self::Account => "account",
            Self::Contact => "contact",
            Self::GuestLink => "guest-link",
        }
    }
}

/// One owner-complete command, identified for Workflow replay and purchase
/// admission. `canonical_input` is the exact JSON text the retained writer
/// fingerprints: validated plan fields in TypeScript property order.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct IntakeDescriptor {
    pub operation: String,
    /// Workflow record id; also the receipt id.
    pub record_id: String,
    pub target: CrmTargetKind,
    /// The retained writer captures the target source before execution and
    /// compares its witness after; creation commands have no before-source.
    pub existing: bool,
    pub purpose: CrmPurpose,
    /// `sales.crm` first, then any reference-owner capabilities, mirroring
    /// the TypeScript boundary's de-duplicated list.
    pub capabilities: Vec<&'static str>,
    /// Base `commerce.read`/`commerce.sales` plus action extras. Composition
    /// requires all of them before execution and on replay.
    pub permissions: Vec<&'static str>,
    pub receipt_version: i64,
    /// Present only for qualify: `opportunity-{key}`.
    pub opportunity_id: Option<String>,
    pub canonical_input: String,
}

impl IntakeDescriptor {
    /// Retained wire receipt (`{id,version}` or the qualify triple).
    pub fn receipt(&self) -> serde_json::Value {
        match &self.opportunity_id {
            Some(opportunity_id) => serde_json::json!({
                "id": self.record_id,
                "version": self.receipt_version,
                "opportunityId": opportunity_id,
            }),
            None => serde_json::json!({
                "id": self.record_id,
                "version": self.receipt_version,
            }),
        }
    }

    /// Exact ledger result text. The qualify triple goes through
    /// `LeadChangeReceipt` so its field order (`id`, `version`,
    /// `opportunityId`) matches the mounted qualify result bytes;
    /// serializing the `receipt()` map would sort keys alphabetically.
    pub fn receipt_text(&self) -> String {
        match &self.opportunity_id {
            Some(opportunity_id) => {
                let mounted = LeadChangeReceipt {
                    id: self.record_id.clone(),
                    version: self.receipt_version,
                    opportunity_id: Some(opportunity_id.clone()),
                };
                serde_json::to_string(&mounted)
                    .unwrap_or_else(|_| serde_json::to_string(&self.receipt()).unwrap_or_default())
            }
            None => serde_json::to_string(&self.receipt()).unwrap_or_default(),
        }
    }

    /// `POST /crm/leads`: `crm.lead.create`, new-work. A form/campaign
    /// source additionally requires `sales.marketing`; a PMS source
    /// requires `pms.reservations` and current `pms.read` for the
    /// reservation reference check.
    pub fn lead_create(key: &str, plan: &LeadCreatePlan) -> Self {
        let mut capabilities = vec!["sales.crm"];
        if plan.campaign_id.is_some() || plan.source_kind.as_deref() == Some("form") {
            capabilities.push("sales.marketing");
        }
        let mut permissions = vec!["commerce.read", "commerce.sales"];
        if plan.source_kind.as_deref() == Some("pms") {
            capabilities.push("pms.reservations");
            permissions.push("pms.read");
        }
        Self {
            operation: CREATE_LEAD_OPERATION.into(),
            record_id: lead_record_id(key),
            target: CrmTargetKind::Lead,
            existing: false,
            purpose: CrmPurpose::NewWork,
            capabilities,
            permissions,
            receipt_version: 1,
            opportunity_id: None,
            canonical_input: canonical(plan),
        }
    }

    /// `POST /crm/leads/{lead_id}/qualification/changes`: the mounted
    /// `crm.lead.qualify` command on its own intake route. New-work, like
    /// the mounted composition purpose for qualify.
    pub fn lead_qualify(
        key: &str,
        lead_id: &str,
        plan: &LeadChangePlan,
    ) -> Result<Self, BusinessError> {
        let canonical = canonical_lead_qualify_input(plan)?;
        Ok(Self {
            operation: lead_operation("qualify"),
            record_id: lead_id.into(),
            target: CrmTargetKind::Lead,
            existing: true,
            purpose: CrmPurpose::NewWork,
            capabilities: vec!["sales.crm"],
            permissions: vec!["commerce.read", "commerce.sales"],
            receipt_version: plan
                .expected_version
                .checked_add(1)
                .ok_or_else(|| {
                    BusinessError::invalid(
                        "CRM_LEAD_INPUT_INVALID",
                        "Lead version is too large.",
                    )
                })?,
            opportunity_id: Some(format!("opportunity-{key}")),
            canonical_input: canonical_text(&canonical)?,
        })
    }

    pub fn create_account(key: &str, plan: &AccountCreatePlan) -> Self {
        Self {
            operation: CREATE_ACCOUNT_OPERATION.into(),
            record_id: record_id_for_key(key),
            target: CrmTargetKind::Account,
            existing: false,
            purpose: CrmPurpose::NewWork,
            capabilities: vec!["sales.crm"],
            permissions: vec!["commerce.read", "commerce.sales"],
            receipt_version: 1,
            opportunity_id: None,
            canonical_input: canonical(&AccountCreateCanonical::new(&plan.kind, &plan.name)),
        }
    }

    pub fn link_finance(plan: &AccountLinkFinancePlan) -> Self {
        Self {
            operation: LINK_FINANCE_OPERATION.into(),
            record_id: plan.account_id.clone(),
            target: CrmTargetKind::Account,
            existing: true,
            purpose: CrmPurpose::SettleExisting,
            capabilities: vec!["sales.crm"],
            permissions: vec!["commerce.read", "commerce.sales", "commerce.approve"],
            receipt_version: plan.expected_version + 1,
            opportunity_id: None,
            canonical_input: canonical(&LinkFinanceCanonical::new(
                &plan.account_id,
                &plan.customer_id,
                plan.expected_version,
                &plan.evidence,
            )),
        }
    }

    pub fn create_contact(key: &str, plan: &ContactCreatePlan) -> Self {
        Self {
            operation: CREATE_CONTACT_OPERATION.into(),
            record_id: contact_record_id_for_key(key),
            target: CrmTargetKind::Contact,
            existing: false,
            purpose: CrmPurpose::NewWork,
            capabilities: vec!["sales.crm"],
            permissions: vec!["commerce.read", "commerce.sales"],
            receipt_version: 1,
            opportunity_id: None,
            canonical_input: canonical(&ContactCreateCanonical::new(
                &plan.account_id,
                &plan.name,
                &plan.detail,
            )),
        }
    }

    /// Retained identity quirk: the Workflow record and receipt id are the
    /// contact id, while the created row is `guest-link-{key}`. Purpose is
    /// new-work for every link-guest, granted or pending, matching the
    /// retained boundary.
    pub fn link_guest(_key: &str, plan: &GuestLinkPlan) -> Self {
        Self {
            operation: LINK_GUEST_OPERATION.into(),
            record_id: plan.contact_id.clone(),
            target: CrmTargetKind::Contact,
            existing: true,
            purpose: CrmPurpose::NewWork,
            capabilities: vec!["sales.crm", "pms.reservations"],
            permissions: vec![
                "commerce.read",
                "commerce.sales",
                "commerce.approve",
                "pms.read",
            ],
            receipt_version: 1,
            opportunity_id: None,
            canonical_input: canonical(&GuestLinkCanonical::new(
                &plan.contact_id,
                &plan.guest_id,
                &plan.property_id,
                &plan.evidence,
                plan.sharing_evidence.as_deref(),
            )),
        }
    }

    pub fn guest_sharing(plan: &GuestSharingPlan) -> Self {
        Self {
            operation: GUEST_SHARING_OPERATION.into(),
            record_id: plan.link_id.clone(),
            target: CrmTargetKind::GuestLink,
            existing: true,
            purpose: if plan.state == "granted" {
                CrmPurpose::NewWork
            } else {
                CrmPurpose::SettleExisting
            },
            capabilities: vec!["sales.crm", "pms.reservations"],
            permissions: vec![
                "commerce.read",
                "commerce.sales",
                "commerce.approve",
                "pms.read",
            ],
            receipt_version: plan.version,
            opportunity_id: None,
            canonical_input: canonical(&GuestSharingCanonical::new(
                &plan.link_id,
                plan.expected_version,
                &plan.state,
                &plan.evidence,
            )),
        }
    }
}

#[derive(Serialize)]
struct AccountCreateCanonical<'a> {
    action: &'static str,
    kind: &'a str,
    name: &'a str,
}

impl<'a> AccountCreateCanonical<'a> {
    fn new(kind: &'a str, name: &'a str) -> Self {
        Self {
            action: "create-account",
            kind,
            name,
        }
    }
}

#[derive(Serialize)]
struct LinkFinanceCanonical<'a> {
    action: &'static str,
    #[serde(rename = "accountId")]
    account_id: &'a str,
    #[serde(rename = "customerId")]
    customer_id: &'a str,
    #[serde(rename = "expectedVersion")]
    expected_version: i64,
    evidence: &'a str,
}

impl<'a> LinkFinanceCanonical<'a> {
    fn new(
        account_id: &'a str,
        customer_id: &'a str,
        expected_version: i64,
        evidence: &'a str,
    ) -> Self {
        Self {
            action: "link-finance",
            account_id,
            customer_id,
            expected_version,
            evidence,
        }
    }
}

#[derive(Serialize)]
struct ContactCreateCanonical<'a> {
    action: &'static str,
    #[serde(rename = "accountId")]
    account_id: &'a str,
    name: &'a str,
    detail: &'a str,
}

impl<'a> ContactCreateCanonical<'a> {
    fn new(account_id: &'a str, name: &'a str, detail: &'a str) -> Self {
        Self {
            action: "create-contact",
            account_id,
            name,
            detail,
        }
    }
}

#[derive(Serialize)]
struct GuestLinkCanonical<'a> {
    action: &'static str,
    #[serde(rename = "contactId")]
    contact_id: &'a str,
    #[serde(rename = "guestId")]
    guest_id: &'a str,
    #[serde(rename = "propertyId")]
    property_id: &'a str,
    evidence: &'a str,
    #[serde(rename = "sharingEvidence", skip_serializing_if = "Option::is_none")]
    sharing_evidence: Option<&'a str>,
}

impl<'a> GuestLinkCanonical<'a> {
    fn new(
        contact_id: &'a str,
        guest_id: &'a str,
        property_id: &'a str,
        evidence: &'a str,
        sharing_evidence: Option<&'a str>,
    ) -> Self {
        Self {
            action: "link-guest",
            contact_id,
            guest_id,
            property_id,
            evidence,
            sharing_evidence,
        }
    }
}

#[derive(Serialize)]
struct GuestSharingCanonical<'a> {
    action: &'static str,
    #[serde(rename = "linkId")]
    link_id: &'a str,
    #[serde(rename = "expectedVersion")]
    expected_version: i64,
    state: &'a str,
    evidence: &'a str,
}

impl<'a> GuestSharingCanonical<'a> {
    fn new(link_id: &'a str, expected_version: i64, state: &'a str, evidence: &'a str) -> Self {
        Self {
            action: "guest-sharing",
            link_id,
            expected_version,
            state,
            evidence,
        }
    }
}

fn canonical<T: Serialize>(value: &T) -> String {
    // These DTOs contain only strings, integers and absent optionals, so
    // serialization cannot fail; fall back to an empty object rather than
    // panicking in a descriptor builder.
    serde_json::to_string(value).unwrap_or_else(|_| "{}".into())
}

fn canonical_text<T: Serialize>(value: &T) -> Result<String, BusinessError> {
    serde_json::to_string(value).map_err(|_| {
        BusinessError::invalid("CRM_LEAD_INPUT_INVALID", "Use a qualification command.")
    })
}

/// Selected-branch guard for lead create. The retained writer stamps the
/// selected department on the lead and its purchase source then requires
/// the input branch to be the selected branch; a mismatch is the generic
/// scoped-source 404, never a broader grant. A holding-wide selection
/// (`None`) imposes no branch constraint.
pub fn require_selected_branch(
    selected_branch_id: Option<&str>,
    branch_id: &str,
) -> Result<(), BusinessError> {
    if selected_branch_id.is_some_and(|selected| selected != branch_id) {
        return Err(BusinessError::new(
            FailureKind::NotFound,
            "CRM_SOURCE_NOT_FOUND",
            "The original CRM source is unavailable in this workspace.",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::accounts::{
        validate_account_create, validate_account_link_finance, validate_contact_create,
        validate_guest_link, validate_guest_sharing, AccountLinkFinanceActor,
        AccountLinkFinanceInput, ContactCreateInput, GuestLinkInput, GuestSharingInput,
    };
    use crate::domain::leads_native::{
        LeadActor, LeadChangeInput, LeadChangeReceipt, validate_lead_change, validate_lead_create,
    };

    fn actor() -> LeadActor {
        LeadActor {
            user_id: "owner".into(),
            company_id: "company".into(),
            can_read: true,
            can_sales: true,
            can_manage: true,
            can_pms: true,
            can_support: false,
            same_person_ids: vec![],
        }
    }

    fn parse<T: serde::de::DeserializeOwned>(value: serde_json::Value) -> T {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn lead_create_descriptor_matches_retained_boundary() {
        let plan = validate_lead_create(
            &actor(),
            &parse(serde_json::json!({
                "branchId":"branch-1","title":"Office installation",
                "contactName":"Synthetic contact","contactDetail":"contact@example.test",
                "source":"referral","brief":"Install office","dueDate":"2026-11-20"
            })),
        )
        .unwrap();
        let d = IntakeDescriptor::lead_create("key-1", &plan);
        assert_eq!(d.operation, "crm.lead.create");
        assert_eq!(d.record_id, "lead-key-1");
        assert_eq!(d.target, CrmTargetKind::Lead);
        assert!(!d.existing);
        assert_eq!(d.purpose, CrmPurpose::NewWork);
        assert_eq!(d.purpose.replay(), CrmPurpose::History);
        assert_eq!(d.capabilities, ["sales.crm"]);
        assert_eq!(d.permissions, ["commerce.read", "commerce.sales"]);
        assert_eq!(
            d.receipt(),
            serde_json::json!({"id":"lead-key-1","version":1})
        );
        assert_eq!(
            d.canonical_input,
            r#"{"branchId":"branch-1","title":"Office installation","contactName":"Synthetic contact","contactDetail":"contact@example.test","source":"referral","brief":"Install office","dueDate":"2026-11-20"}"#
        );
    }

    #[test]
    fn lead_create_descriptor_adds_reference_capabilities() {
        let base = serde_json::json!({
            "branchId":"branch-1","title":"Office installation",
            "contactName":"Synthetic contact","contactDetail":"contact@example.test",
            "source":"referral","brief":"Install office","dueDate":"2026-11-20"
        });
        for (value, capabilities, permissions) in [
            (
                base.clone(),
                vec!["sales.crm"],
                vec!["commerce.read", "commerce.sales"],
            ),
            (
                {
                    let mut v = base.clone();
                    v["campaignId"] = "campaign-1".into();
                    v
                },
                vec!["sales.crm", "sales.marketing"],
                vec!["commerce.read", "commerce.sales"],
            ),
            (
                {
                    let mut v = base.clone();
                    v["sourceKind"] = "form".into();
                    v["sourceId"] = "candidate-1".into();
                    v
                },
                vec!["sales.crm", "sales.marketing"],
                vec!["commerce.read", "commerce.sales"],
            ),
            (
                {
                    let mut v = base.clone();
                    v["sourceKind"] = "pms".into();
                    v["sourceId"] = "reservation-1".into();
                    v
                },
                vec!["sales.crm", "pms.reservations"],
                vec!["commerce.read", "commerce.sales", "pms.read"],
            ),
        ] {
            let plan = validate_lead_create(&actor(), &parse(value.clone())).unwrap();
            let d = IntakeDescriptor::lead_create("key-1", &plan);
            assert_eq!(d.capabilities, capabilities, "{value}");
            assert_eq!(d.permissions, permissions, "{value}");
        }
    }

    #[test]
    fn qualify_descriptor_matches_mounted_command() {
        let plan = validate_lead_change(
            &actor(),
            &parse(serde_json::json!({
                "action":"qualify","expectedVersion":3,"customerId":"customer-1",
                "expectedValue":"100.00","closeDate":"2026-12-01","reason":"Reviewed customer"
            })),
        )
        .unwrap();
        let d = IntakeDescriptor::lead_qualify("key-q", "lead-1", &plan).unwrap();
        assert_eq!(d.operation, "crm.lead.qualify");
        assert_eq!(d.record_id, "lead-1");
        assert!(d.existing);
        assert_eq!(d.purpose, CrmPurpose::NewWork);
        assert_eq!(
            d.receipt(),
            serde_json::json!({"id":"lead-1","version":4,"opportunityId":"opportunity-key-q"})
        );
        assert_eq!(
            d.canonical_input,
            r#"{"action":"qualify","expectedVersion":3,"customerId":"customer-1","expectedValue":"100.00","closeDate":"2026-12-01","reason":"Reviewed customer"}"#
        );
        let mut other = plan.clone();
        other.action = "disqualify".into();
        assert!(IntakeDescriptor::lead_qualify("key-q", "lead-1", &other).is_err());
    }

    // D1 pin: the mounted qualify ledger fingerprints the raw
    // `LeadChangeInput` (null optionals kept, `reason` third), while the
    // intake descriptor fingerprints the trimmed canonical qualify input.
    // Same key/operation/record on both routes therefore conflicts until
    // the lead picks one identity; the intake route has never executed.
    #[test]
    fn qualify_canonical_input_diverges_from_mounted_raw_input() {
        let value = serde_json::json!({
            "action":"qualify","expectedVersion":3,"customerId":"customer-1",
            "expectedValue":"100.00","closeDate":"2026-12-01","reason":"Reviewed customer"
        });
        let plan = validate_lead_change(&actor(), &parse(value.clone())).unwrap();
        let d = IntakeDescriptor::lead_qualify("key-q", "lead-1", &plan).unwrap();
        let raw: LeadChangeInput = parse(value);
        let mounted = serde_json::to_string(&raw).unwrap();
        assert_eq!(
            mounted,
            r#"{"action":"qualify","expectedVersion":3,"ownerId":null,"dueDate":null,"reason":"Reviewed customer","customerId":"customer-1","expectedValue":"100.00","closeDate":"2026-12-01"}"#
        );
        assert_ne!(mounted, d.canonical_input);
    }

    // D2 pin: `receipt_text()` bytes equal the mounted
    // `LeadChangeReceipt` bytes for qualify (the plain `receipt()` map
    // sorts keys), so the reply envelope needs no new shape once D1
    // picks the canonical input.
    #[test]
    fn qualify_receipt_matches_mounted_receipt_bytes() {
        let plan = validate_lead_change(
            &actor(),
            &parse(serde_json::json!({
                "action":"qualify","expectedVersion":3,"customerId":"customer-1",
                "expectedValue":"100.00","closeDate":"2026-12-01","reason":"Reviewed customer"
            })),
        )
        .unwrap();
        let d = IntakeDescriptor::lead_qualify("key-q", "lead-1", &plan).unwrap();
        let mounted = LeadChangeReceipt {
            id: "lead-1".into(),
            version: 4,
            opportunity_id: Some("opportunity-key-q".into()),
        };
        assert_eq!(serde_json::to_string(&mounted).unwrap(), d.receipt_text());
        assert_eq!(
            d.receipt_text(),
            r#"{"id":"lead-1","version":4,"opportunityId":"opportunity-key-q"}"#
        );
        assert_eq!(
            serde_json::to_string(&d.receipt()).unwrap(),
            r#"{"id":"lead-1","opportunityId":"opportunity-key-q","version":4}"#
        );
    }

    #[test]
    fn identity_descriptors_match_retained_boundary() {
        let account = IntakeDescriptor::create_account(
            "key-a",
            &validate_account_create(&parse(serde_json::json!({
                "action":"create-account","kind":"business","name":"  Acme Pty Ltd  "
            })))
            .unwrap(),
        );
        assert_eq!(account.operation, "crm.identity.create-account");
        assert_eq!(account.record_id, "account-key-a");
        assert_eq!(account.target, CrmTargetKind::Account);
        assert!(!account.existing);
        assert_eq!(account.purpose, CrmPurpose::NewWork);
        assert_eq!(
            account.canonical_input,
            r#"{"action":"create-account","kind":"business","name":"Acme Pty Ltd"}"#
        );
        assert_eq!(
            account.receipt(),
            serde_json::json!({"id":"account-key-a","version":1})
        );

        let reviewer = AccountLinkFinanceActor {
            user_id: "reviewer".into(),
            company_id: "company".into(),
            branch_id: Some("branch".into()),
            department_id: None,
            can_review: true,
        };
        let link = IntakeDescriptor::link_finance(
            &validate_account_link_finance(
                &reviewer,
                &parse::<AccountLinkFinanceInput>(serde_json::json!({
                    "action":"link-finance","accountId":"account-1","customerId":"customer-1",
                    "expectedVersion":2,"evidence":"  Independent review  "
                })),
            )
            .unwrap(),
        );
        assert_eq!(link.operation, "crm.identity.link-finance");
        assert_eq!(link.record_id, "account-1");
        assert!(link.existing);
        assert_eq!(link.purpose, CrmPurpose::SettleExisting);
        assert_eq!(
            link.permissions,
            ["commerce.read", "commerce.sales", "commerce.approve"]
        );
        assert_eq!(link.receipt_version, 3);
        assert_eq!(
            link.canonical_input,
            r#"{"action":"link-finance","accountId":"account-1","customerId":"customer-1","expectedVersion":2,"evidence":"Independent review"}"#
        );

        let contact = IntakeDescriptor::create_contact(
            "key-c",
            &validate_contact_create(&parse::<ContactCreateInput>(serde_json::json!({
                "action":"create-contact","accountId":"account-1",
                "name":"  Front Desk  ","detail":"  Reception contact  "
            })))
            .unwrap(),
        );
        assert_eq!(contact.operation, "crm.identity.create-contact");
        assert_eq!(contact.record_id, "contact-key-c");
        assert_eq!(contact.target, CrmTargetKind::Contact);
        assert!(!contact.existing);
        assert_eq!(contact.purpose, CrmPurpose::NewWork);
        assert_eq!(
            contact.canonical_input,
            r#"{"action":"create-contact","accountId":"account-1","name":"Front Desk","detail":"Reception contact"}"#
        );

        let guest = IntakeDescriptor::link_guest(
            "key-g",
            &validate_guest_link(&parse::<GuestLinkInput>(serde_json::json!({
                "action":"link-guest","contactId":"contact-1","guestId":"guest-1",
                "propertyId":"property-1","evidence":"  Confirmed stay  "
            })))
            .unwrap(),
        );
        assert_eq!(guest.operation, "crm.identity.link-guest");
        // Retained receipt/record identity is the contact, not the link row.
        assert_eq!(guest.record_id, "contact-1");
        assert_eq!(guest.target, CrmTargetKind::Contact);
        assert!(guest.existing);
        assert_eq!(guest.purpose, CrmPurpose::NewWork);
        assert_eq!(guest.capabilities, ["sales.crm", "pms.reservations"]);
        assert_eq!(
            guest.permissions,
            [
                "commerce.read",
                "commerce.sales",
                "commerce.approve",
                "pms.read"
            ]
        );
        assert_eq!(
            guest.canonical_input,
            r#"{"action":"link-guest","contactId":"contact-1","guestId":"guest-1","propertyId":"property-1","evidence":"Confirmed stay"}"#
        );

        for (state, purpose) in [
            ("granted", CrmPurpose::NewWork),
            ("revoked", CrmPurpose::SettleExisting),
        ] {
            let sharing = IntakeDescriptor::guest_sharing(
                &validate_guest_sharing(&parse::<GuestSharingInput>(serde_json::json!({
                    "action":"guest-sharing","linkId":"guest-link-1","expectedVersion":1,
                    "state":state,"evidence":"  Review completed  "
                })))
                .unwrap(),
            );
            assert_eq!(sharing.operation, "crm.identity.guest-sharing");
            assert_eq!(sharing.record_id, "guest-link-1");
            assert_eq!(sharing.target, CrmTargetKind::GuestLink);
            assert!(sharing.existing);
            assert_eq!(sharing.purpose, purpose, "{state}");
            assert_eq!(sharing.receipt_version, 2);
            assert_eq!(
                sharing.canonical_input,
                format!(
                    r#"{{"action":"guest-sharing","linkId":"guest-link-1","expectedVersion":1,"state":"{state}","evidence":"Review completed"}}"#
                )
            );
        }
    }

    #[test]
    fn selected_branch_scope_is_exact_or_holding_wide() {
        assert!(require_selected_branch(None, "branch-1").is_ok());
        assert!(require_selected_branch(Some("branch-1"), "branch-1").is_ok());
        let err = require_selected_branch(Some("branch-2"), "branch-1").unwrap_err();
        assert_eq!(err.code, "CRM_SOURCE_NOT_FOUND");
        assert_eq!(err.kind, FailureKind::NotFound);
    }
}
