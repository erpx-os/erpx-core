//! Verified-customer portal binding scope, attachment facts and withdraw proof.
//!
//! Pure domain for the native successors of the retained TypeScript
//! `portal-access.ts`, `attachments-portal-facts.ts` and
//! `attachment-withdraw-proof.ts` handlers. No SQL, no HTTP, no I/O. Actor
//! facts arrive already resolved from the verified portal session; this layer
//! never mints a session, an assignment or a Company.
use erpx_platform_shared_server::public::{BusinessError, FailureKind};

pub const TARGET_TYPE: &str = "customer_access_binding";

pub fn invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "CUSTOMER_PORTAL_BINDING_INVALID",
        "Review the portal binding scope.",
    )
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "CUSTOMER_PORTAL_BINDING_UNAVAILABLE",
        "The portal binding scope is not available.",
    )
}

/// A foreign or missing Files link is the same 404 so an external customer
/// cannot probe another Company's evidence (`ATTACHMENT_LINK_NOT_FOUND`).
pub fn link_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "ATTACHMENT_LINK_NOT_FOUND",
        "File link not found.",
    )
}

pub fn forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "CUSTOMER_PORTAL_ATTACHMENT_FORBIDDEN",
        "This customer file cannot be changed by the current sign-in.",
    )
}

pub fn changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "CUSTOMER_PORTAL_ATTACHMENT_CHANGED",
        "The original customer document or file authority changed.",
    )
}

fn bounded(value: &str, max: usize) -> bool {
    !value.is_empty() && value.chars().count() <= max && !value.contains('\0')
}

fn bounded_email(value: &str) -> bool {
    value.chars().count() <= 254 && !value.contains('\0')
}

fn normalized_email(value: &str) -> String {
    value.trim().to_ascii_lowercase()
}

/// `readCustomerPortalBindingScope` scope facts from the verified session.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BindingScopeQuery {
    pub user_id: String,
    pub email: String,
    pub binding_id: String,
    pub now: i64,
}

impl BindingScopeQuery {
    pub fn validate(self) -> Result<Self, BusinessError> {
        let email = normalized_email(&self.email);
        if !bounded(&self.user_id, 200)
            || !bounded(&self.binding_id, 200)
            || !bounded_email(&email)
            || email.is_empty()
            || !email.contains('@')
            || self.now < 0
        {
            return Err(invalid());
        }
        Ok(Self { email, ..self })
    }
}

/// One approved, unexpired binding in the verified customer's scope.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PortalBindingScope {
    pub id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub version: i64,
}

impl PortalBindingScope {
    pub fn wire(&self) -> serde_json::Value {
        serde_json::json!({
            "id": self.id,
            "company_id": self.company_id,
            "branch_id": self.branch_id,
            "department_id": self.department_id,
            "version": self.version,
        })
    }
}

/// `readPortalBinding` facts. Staff binds only `[bindingId, companyId]`;
/// external additionally binds the verified identity and expiry.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum BindingFactsQuery {
    Staff {
        binding_id: String,
        company_id: String,
    },
    External {
        user_id: String,
        email: String,
        binding_id: String,
        company_id: String,
        now: i64,
    },
}

impl BindingFactsQuery {
    pub fn validate(self) -> Result<Self, BusinessError> {
        match self {
            BindingFactsQuery::Staff {
                binding_id,
                company_id,
            } => {
                if !bounded(&binding_id, 200) || !bounded(&company_id, 200) {
                    return Err(invalid());
                }
                Ok(BindingFactsQuery::Staff {
                    binding_id,
                    company_id,
                })
            }
            BindingFactsQuery::External {
                user_id,
                email,
                binding_id,
                company_id,
                now,
            } => {
                let email = normalized_email(&email);
                if !bounded(&user_id, 200)
                    || !bounded(&binding_id, 200)
                    || !bounded(&company_id, 200)
                    || !bounded_email(&email)
                    || email.is_empty()
                    || !email.contains('@')
                    || now < 0
                {
                    return Err(invalid());
                }
                Ok(BindingFactsQuery::External {
                    user_id,
                    email,
                    binding_id,
                    company_id,
                    now,
                })
            }
        }
    }

    pub fn external(&self) -> bool {
        matches!(self, BindingFactsQuery::External { .. })
    }

    /// Normalized email for the external shape; empty for staff.
    pub fn email(&self) -> &str {
        match self {
            BindingFactsQuery::External { email, .. } => email,
            BindingFactsQuery::Staff { .. } => "",
        }
    }
}

/// The closed binding facts a Files caller needs for one target.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PortalBindingFacts {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub version: i64,
}

impl PortalBindingFacts {
    pub fn wire(&self) -> serde_json::Value {
        serde_json::json!({
            "company_id": self.company_id,
            "branch_id": self.branch_id,
            "department_id": self.department_id,
            "version": self.version,
        })
    }
}

/// Capability purposes of the retained `customerPortalPurchaseAllowed` gate.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PortalPurchasePurpose {
    History,
    SettleExisting,
    NewWork,
}

impl PortalPurchasePurpose {
    /// The allow-listed owner read kind for this purpose.
    pub fn kind(self) -> &'static str {
        match self {
            PortalPurchasePurpose::History => "customer_authority_rd_portal_purchase_history",
            PortalPurchasePurpose::SettleExisting => {
                "customer_authority_rd_portal_purchase_settle_existing"
            }
            PortalPurchasePurpose::NewWork => "customer_authority_rd_portal_purchase_new_work",
        }
    }
}

/// Enforcement mode supplied by composition, never by the wire.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PortalPurchaseMode {
    Disabled,
    Shadow,
    Enforced,
}

/// Verified external-customer actor facts for a Files withdraw.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WithdrawActor {
    pub user_id: String,
    pub email: String,
    pub holding_id: String,
    pub company_id: String,
    pub assignment_id: String,
    pub role: String,
}

impl WithdrawActor {
    pub fn validate(&self) -> Result<(), BusinessError> {
        if !bounded(&self.user_id, 200)
            || !bounded(&self.holding_id, 200)
            || !bounded(&self.company_id, 200)
            || !bounded(&self.assignment_id, 500)
            || !bounded(&self.role, 200)
            || !bounded_email(&self.email)
        {
            return Err(invalid());
        }
        Ok(())
    }
}

/// Files link scope resolved for one Company (`rd_portal_withdraw_link`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WithdrawLink {
    pub set_id: String,
    pub company_id: String,
    pub binding_id: String,
}

/// Exact `requireOwner` successor: a mismatched Company, role, email or empty
/// owner columns are a changed source; a wrong assignment is forbidden.
pub fn require_owner(actor: &WithdrawActor, row: &WithdrawLink) -> Result<String, BusinessError> {
    if actor.role != "external_customer"
        || actor.email.is_empty()
        || row.company_id != actor.company_id
        || row.set_id.is_empty()
        || row.binding_id.is_empty()
    {
        return Err(changed());
    }
    let assignment_id = format!("customer-portal:{}", row.binding_id);
    if actor.assignment_id != assignment_id {
        return Err(forbidden());
    }
    Ok(assignment_id)
}

/// Stable owner scope a native Files withdraw consumes instead of trusting a
/// header, a request label or the submitted email.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PortalAttachmentWithdrawProof {
    pub user_id: String,
    pub email: String,
    pub holding_id: String,
    pub company_id: String,
    pub assignment_id: String,
    pub binding_id: String,
    pub link_id: String,
    pub set_id: String,
    pub target_type: String,
    pub target_id: String,
}

impl PortalAttachmentWithdrawProof {
    pub fn wire(&self) -> serde_json::Value {
        serde_json::json!({
            "kind": "customer-portal",
            "userId": self.user_id,
            "email": self.email,
            "holdingId": self.holding_id,
            "companyId": self.company_id,
            "assignmentId": self.assignment_id,
            "bindingId": self.binding_id,
            "linkId": self.link_id,
            "setId": self.set_id,
            "targetType": self.target_type,
            "targetId": self.target_id,
        })
    }
}

pub fn validate_company(company_id: &str) -> Result<(), BusinessError> {
    if !bounded(company_id, 200) {
        return Err(invalid());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actor() -> WithdrawActor {
        WithdrawActor {
            user_id: "customer-1".into(),
            email: "Customer@Example.Invalid".into(),
            holding_id: "holding-1".into(),
            company_id: "company-1".into(),
            assignment_id: "customer-portal:binding-1".into(),
            role: "external_customer".into(),
        }
    }

    fn link() -> WithdrawLink {
        WithdrawLink {
            set_id: "set-1".into(),
            company_id: "company-1".into(),
            binding_id: "binding-1".into(),
        }
    }

    #[test]
    fn scope_query_normalizes_email_and_rejects_bad_facts() {
        let q = BindingScopeQuery {
            user_id: "customer-1".into(),
            email: " Customer@Example.Invalid ".into(),
            binding_id: "binding-1".into(),
            now: 1000,
        }
        .validate()
        .unwrap();
        assert_eq!(q.email, "customer@example.invalid");
        assert_eq!(
            BindingScopeQuery {
                now: -1,
                ..q.clone()
            }
            .validate()
            .unwrap_err()
            .code,
            "CUSTOMER_PORTAL_BINDING_INVALID"
        );
        assert!(
            BindingScopeQuery {
                email: "not-an-email".into(),
                ..q
            }
            .validate()
            .is_err()
        );
    }

    #[test]
    fn facts_query_validates_both_shapes() {
        assert!(
            BindingFactsQuery::Staff {
                binding_id: "binding-1".into(),
                company_id: "company-1".into(),
            }
            .validate()
            .is_ok()
        );
        assert!(
            BindingFactsQuery::Staff {
                binding_id: String::new(),
                company_id: "company-1".into(),
            }
            .validate()
            .is_err()
        );
        let external = BindingFactsQuery::External {
            user_id: "customer-1".into(),
            email: "Customer@Example.Invalid".into(),
            binding_id: "binding-1".into(),
            company_id: "company-1".into(),
            now: 0,
        }
        .validate()
        .unwrap();
        assert!(external.external());
        assert_eq!(external.email(), "customer@example.invalid");
    }

    #[test]
    fn require_owner_mirrors_retained_changes_and_forbidden() {
        assert_eq!(
            require_owner(&actor(), &link()).unwrap(),
            "customer-portal:binding-1"
        );
        let mut staff = actor();
        staff.role = "staff".into();
        assert_eq!(
            require_owner(&staff, &link()).unwrap_err().code,
            "CUSTOMER_PORTAL_ATTACHMENT_CHANGED"
        );
        let mut foreign = link();
        foreign.company_id = "company-2".into();
        assert_eq!(
            require_owner(&actor(), &foreign).unwrap_err().code,
            "CUSTOMER_PORTAL_ATTACHMENT_CHANGED"
        );
        let mut other_assignment = actor();
        other_assignment.assignment_id = "customer-portal:binding-2".into();
        assert_eq!(
            require_owner(&other_assignment, &link()).unwrap_err().code,
            "CUSTOMER_PORTAL_ATTACHMENT_FORBIDDEN"
        );
    }

    #[test]
    fn purchase_purpose_kinds_are_the_closed_owner_reads() {
        assert_eq!(
            PortalPurchasePurpose::History.kind(),
            "customer_authority_rd_portal_purchase_history"
        );
        assert_eq!(
            PortalPurchasePurpose::SettleExisting.kind(),
            "customer_authority_rd_portal_purchase_settle_existing"
        );
        assert_eq!(
            PortalPurchasePurpose::NewWork.kind(),
            "customer_authority_rd_portal_purchase_new_work"
        );
    }

    #[test]
    fn bounds_count_unicode_scalars() {
        assert!(bounded(&"ก".repeat(200), 200));
        assert!(bounded(&"😀".repeat(200), 200));
        assert!(!bounded(&"ก".repeat(201), 200));
        assert!(bounded_email(&"ก".repeat(254)));
        assert!(!bounded_email(&"ก".repeat(255)));
    }
}
