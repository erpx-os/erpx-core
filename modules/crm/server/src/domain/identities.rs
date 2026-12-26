use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind, TimestampMillis};
use serde::Serialize;

const ID_LIMIT: usize = 200;
const TEXT_LIMIT: usize = 2_000;
const ACCOUNTS_LIMIT: usize = 200;
const CONTACTS_LIMIT: usize = 300;
const GUEST_LINKS_LIMIT: usize = 200;
const CUSTOMERS_LIMIT: usize = 5_000;

#[derive(Clone, Debug)]
pub struct CrmIdentitiesActor {
    pub user_id: String,
    pub company_id: CompanyId,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub permissions: Vec<String>,
    pub modules: Vec<String>,
    pub crm_purchased: bool,
    pub hotel_history: bool,
    pub filtered: bool,
    pub expires_at: i64,
}

impl CrmIdentitiesActor {
    pub fn has(&self, permission: &str) -> bool {
        self.permissions.iter().any(|value| value == permission)
    }

    fn has_module(&self, module: &str) -> bool {
        self.modules.is_empty() || self.modules.iter().any(|value| value == module)
    }

    pub fn require_identities(&self, now: TimestampMillis) -> Result<(), BusinessError> {
        if !self.has("commerce.read") {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "CRM_PERMISSION_REQUIRED",
                "Your selected role does not grant CRM identities read access.",
            ));
        }
        if !self.has_module("crm") {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "CRM_MODULE_FORBIDDEN",
                "Your current role cannot access the CRM pipeline.",
            ));
        }
        if now.get() >= self.expires_at {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "WORK_CONTEXT_CHANGED",
                "Your selected work context changed. Review the current workspace and role.",
            ));
        }
        if !self.crm_purchased {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "PACKAGE_REQUIRED",
                "Sales CRM or retained history is required.",
            ));
        }
        Ok(())
    }

    pub fn guest_links_visible(&self) -> bool {
        self.has("pms.read") && self.hotel_history
    }

    pub fn can_review(&self) -> bool {
        self.has("commerce.approve")
    }

    pub fn can_create(&self) -> bool {
        self.has("commerce.sales")
    }

    pub fn can_guest_review(&self) -> bool {
        self.can_review() && self.guest_links_visible()
    }
}

pub(crate) fn source_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "CRM_IDENTITIES_SOURCE_INVALID",
        "The current CRM identities source is invalid.",
    )
}

fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.encode_utf16().count() <= ID_LIMIT
        && !value.chars().any(char::is_control)
}

fn valid_text(value: Option<&str>) -> bool {
    value.is_none_or(|text| {
        !text.chars().any(char::is_control) && text.encode_utf16().count() <= TEXT_LIMIT
    })
}

fn valid_optional_id(value: Option<&str>) -> bool {
    value.is_none_or(valid_id)
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct IdentityAccountRow {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub finance_party_id: Option<String>,
    pub review_evidence: Option<String>,
    pub version: i64,
    pub finance_customer_name: Option<String>,
}

impl IdentityAccountRow {
    pub fn validate(&self) -> Result<(), BusinessError> {
        let valid = valid_id(&self.id)
            && matches!(self.kind.as_str(), "business" | "individual")
            && valid_text(Some(&self.name))
            && valid_optional_id(self.finance_party_id.as_deref())
            && valid_text(self.review_evidence.as_deref())
            && valid_text(self.finance_customer_name.as_deref());
        if valid { Ok(()) } else { Err(source_invalid()) }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct IdentityContactRow {
    pub id: String,
    pub account_id: String,
    pub name: String,
    pub detail: Option<String>,
    pub version: i64,
}

impl IdentityContactRow {
    pub fn validate(&self) -> Result<(), BusinessError> {
        let valid = valid_id(&self.id)
            && valid_id(&self.account_id)
            && valid_text(Some(&self.name))
            && valid_text(self.detail.as_deref());
        if valid { Ok(()) } else { Err(source_invalid()) }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct IdentityCustomerRow {
    pub id: String,
    pub name: String,
}

impl IdentityCustomerRow {
    pub fn validate(&self) -> Result<(), BusinessError> {
        let valid = valid_id(&self.id) && valid_text(Some(&self.name));
        if valid { Ok(()) } else { Err(source_invalid()) }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct IdentityGuestLinkRow {
    pub id: String,
    pub contact_id: String,
    pub guest_id: String,
    pub property_id: String,
    pub sharing_state: String,
    pub sharing_evidence: Option<String>,
    pub version: i64,
    pub property_name: Option<String>,
}

impl IdentityGuestLinkRow {
    pub fn validate(&self) -> Result<(), BusinessError> {
        let valid = valid_id(&self.id)
            && valid_id(&self.contact_id)
            && valid_id(&self.guest_id)
            && valid_id(&self.property_id)
            && matches!(self.sharing_state.as_str(), "granted" | "revoked")
            && valid_text(self.sharing_evidence.as_deref())
            && valid_text(self.property_name.as_deref());
        if valid { Ok(()) } else { Err(source_invalid()) }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CrmIdentitiesSource {
    pub accounts: Vec<IdentityAccountRow>,
    pub contacts: Vec<IdentityContactRow>,
    pub customers: Vec<IdentityCustomerRow>,
    pub guest_links: Vec<IdentityGuestLinkRow>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct CrmIdentitiesView {
    pub accounts: Vec<IdentityAccountRow>,
    pub contacts: Vec<IdentityContactRow>,
    pub customers: Vec<IdentityCustomerRow>,
    #[serde(rename = "guestLinks")]
    pub guest_links: Vec<IdentityGuestLinkRow>,
    #[serde(rename = "canReview")]
    pub can_review: bool,
    #[serde(rename = "canCreate")]
    pub can_create: bool,
    #[serde(rename = "canGuestReview")]
    pub can_guest_review: bool,
}

pub fn validate_identities(
    actor: &CrmIdentitiesActor,
    source: CrmIdentitiesSource,
) -> Result<CrmIdentitiesView, BusinessError> {
    if source.accounts.len() > ACCOUNTS_LIMIT
        || source.contacts.len() > CONTACTS_LIMIT
        || source.guest_links.len() > GUEST_LINKS_LIMIT
        || source.customers.len() > CUSTOMERS_LIMIT
    {
        return Err(source_invalid());
    }
    for row in &source.accounts {
        row.validate()?;
    }
    for row in &source.contacts {
        row.validate()?;
    }
    for row in &source.customers {
        row.validate()?;
    }
    for row in &source.guest_links {
        row.validate()?;
    }
    let CrmIdentitiesSource {
        accounts,
        contacts,
        customers,
        guest_links,
    } = source;
    Ok(CrmIdentitiesView {
        accounts,
        contacts,
        customers,
        guest_links,
        can_review: actor.can_review(),
        can_create: actor.can_create(),
        can_guest_review: actor.can_guest_review(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actor() -> CrmIdentitiesActor {
        CrmIdentitiesActor {
            user_id: "user-1".to_owned(),
            company_id: CompanyId::new("company").expect("company"),
            branch_id: Some("branch-1".to_owned()),
            department_id: Some("dept-1".to_owned()),
            permissions: vec![
                "commerce.read".to_owned(),
                "commerce.sales".to_owned(),
                "commerce.approve".to_owned(),
                "pms.read".to_owned(),
            ],
            modules: vec!["crm".to_owned()],
            crm_purchased: true,
            hotel_history: true,
            filtered: true,
            expires_at: 500,
        }
    }

    fn account() -> IdentityAccountRow {
        IdentityAccountRow {
            id: "account-1".to_owned(),
            kind: "business".to_owned(),
            name: "Acme".to_owned(),
            finance_party_id: Some("customer-1".to_owned()),
            review_evidence: Some("Reviewed evidence".to_owned()),
            version: 2,
            finance_customer_name: Some("Acme Customer".to_owned()),
        }
    }

    fn contact() -> IdentityContactRow {
        IdentityContactRow {
            id: "contact-1".to_owned(),
            account_id: "account-1".to_owned(),
            name: "Ada".to_owned(),
            detail: Some("ada@example.com".to_owned()),
            version: 1,
        }
    }

    fn guest_link() -> IdentityGuestLinkRow {
        IdentityGuestLinkRow {
            id: "link-1".to_owned(),
            contact_id: "contact-1".to_owned(),
            guest_id: "guest-1".to_owned(),
            property_id: "property-1".to_owned(),
            sharing_state: "granted".to_owned(),
            sharing_evidence: Some("Guest consented".to_owned()),
            version: 3,
            property_name: Some("Hotel One".to_owned()),
        }
    }

    fn source() -> CrmIdentitiesSource {
        CrmIdentitiesSource {
            accounts: vec![account()],
            contacts: vec![contact()],
            customers: vec![IdentityCustomerRow {
                id: "customer-1".to_owned(),
                name: "Acme Customer".to_owned(),
            }],
            guest_links: vec![guest_link()],
        }
    }

    #[test]
    fn identities_read_requires_read_module_context_and_purchase() {
        let now = TimestampMillis::new(100);
        assert!(actor().require_identities(now).is_ok());

        let mut missing = actor();
        missing.permissions = vec!["commerce.sales".to_owned()];
        assert_eq!(
            missing.require_identities(now).unwrap_err().code,
            "CRM_PERMISSION_REQUIRED"
        );

        let mut module = actor();
        module.modules = vec!["marketing".to_owned()];
        assert_eq!(
            module.require_identities(now).unwrap_err().code,
            "CRM_MODULE_FORBIDDEN"
        );

        assert_eq!(
            actor()
                .require_identities(TimestampMillis::new(500))
                .unwrap_err()
                .code,
            "WORK_CONTEXT_CHANGED"
        );

        let mut unpurchased = actor();
        unpurchased.crm_purchased = false;
        assert_eq!(
            unpurchased.require_identities(now).unwrap_err().code,
            "PACKAGE_REQUIRED"
        );
    }

    #[test]
    fn guest_visibility_and_flags_follow_current_authority_and_hotel_history() {
        assert!(actor().guest_links_visible());
        assert!(actor().can_guest_review());

        let mut no_hotel = actor();
        no_hotel.hotel_history = false;
        assert!(!no_hotel.guest_links_visible());
        assert!(!no_hotel.can_guest_review());
        assert!(no_hotel.can_review());
        assert!(no_hotel.can_create());

        let mut no_pms = actor();
        no_pms.permissions.retain(|value| value != "pms.read");
        assert!(!no_pms.guest_links_visible());
        assert!(!no_pms.can_guest_review());
    }

    #[test]
    fn validation_preserves_the_workspace_payload_and_flags() {
        let view = validate_identities(&actor(), source()).expect("view");
        assert_eq!(view.accounts.len(), 1);
        assert_eq!(view.contacts[0].account_id, "account-1");
        assert_eq!(view.customers[0].id, "customer-1");
        assert_eq!(view.guest_links[0].sharing_state, "granted");
        assert!(view.can_review);
        assert!(view.can_create);
        assert!(view.can_guest_review);
        let value = serde_json::to_value(&view).expect("serialize");
        assert_eq!(value["guestLinks"][0]["property_name"], "Hotel One");
        assert_eq!(value["canGuestReview"], true);
        assert_eq!(value["accounts"][0]["finance_party_id"], "customer-1");
        assert_eq!(value["accounts"][0]["finance_customer_name"], "Acme Customer");
    }

    #[test]
    fn validation_rejects_oversized_and_malformed_rows() {
        let mut oversized = source();
        oversized.accounts = (0..201).map(|_| account()).collect();
        assert_eq!(
            validate_identities(&actor(), oversized).unwrap_err().code,
            "CRM_IDENTITIES_SOURCE_INVALID"
        );

        let mut bad_kind = source();
        bad_kind.accounts[0].kind = "other".to_owned();
        assert_eq!(
            validate_identities(&actor(), bad_kind).unwrap_err().code,
            "CRM_IDENTITIES_SOURCE_INVALID"
        );

        let mut bad_state = source();
        bad_state.guest_links[0].sharing_state = "pending".to_owned();
        assert_eq!(
            validate_identities(&actor(), bad_state).unwrap_err().code,
            "CRM_IDENTITIES_SOURCE_INVALID"
        );

        let mut bad_id = source();
        bad_id.contacts[0].id = String::new();
        assert_eq!(
            validate_identities(&actor(), bad_id).unwrap_err().code,
            "CRM_IDENTITIES_SOURCE_INVALID"
        );
    }
}
