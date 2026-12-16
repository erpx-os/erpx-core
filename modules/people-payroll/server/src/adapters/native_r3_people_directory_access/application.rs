//! Ports and retained gate order for the directory-access writes
//! (`invitePerson`, `retryInvitationDelivery`, `revokeInvitation`,
//! `grantPersonAccess`, `revokePersonAccess`; retained
//! identity-access application `account-access`). Owner Pg reads
//! and the invitation/reserve writes live in `postgres`; the IAM
//! grant/revoke serializable transaction, fresh-MFA control read,
//! invitation token secret and review proposal stay composition
//! ports (fail-closed impls exported — see lane report waivers).

use super::domain::{
    DirectoryActor, GrantInput, GrantRequest, OP_RESERVE, OP_RETRY, OP_REVOKE_INVITATION,
    PersonFact, assert_grant_scope, epoch_ms_of_date, err, grant_input_json, port_unavailable,
    requested, require_owner, sha256_hex,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::{future::Future, pin::Pin, sync::Arc};

pub type DirectoryFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Owner reads on the holding pool (people-payroll directory-person
/// read, lane-10 email/invitation reads, assignment version read).
pub trait DirectoryReads: Send + Sync {
    fn person<'a>(
        &'a self,
        actor: &'a DirectoryActor,
        person_id: &'a str,
    ) -> DirectoryFuture<'a, Option<PersonFact>>;
    fn email_exists<'a>(
        &'a self,
        actor: &'a DirectoryActor,
        email: &'a str,
    ) -> DirectoryFuture<'a, bool>;
    fn invitation_status<'a>(
        &'a self,
        actor: &'a DirectoryActor,
        person_id: &'a str,
        invitation_id: &'a str,
    ) -> DirectoryFuture<'a, Option<String>>;
    fn assignment_version<'a>(
        &'a self,
        actor: &'a DirectoryActor,
        user_id: Option<&'a str>,
        assignment_id: &'a str,
    ) -> DirectoryFuture<'a, Option<i64>>;
}

/// Fresh-MFA gate (`requireFreshMfa`, Control-DB read).
pub trait FreshMfaPort: Send + Sync {
    fn fresh<'a>(&'a self, actor: &'a DirectoryActor) -> DirectoryFuture<'a, ()>;
}

/// Fail-closed fresh-MFA port for compositions that cannot bind
/// the Control read yet: sensitive routes answer 503.
pub struct FailClosedFreshMfa;

impl FreshMfaPort for FailClosedFreshMfa {
    fn fresh<'a>(&'a self, _actor: &'a DirectoryActor) -> DirectoryFuture<'a, ()> {
        Box::pin(async move { Err(port_unavailable()) })
    }
}

/// IAM grant port (`grantIamAccess` serializable transaction).
pub trait GrantPort: Send + Sync {
    fn grant<'a>(
        &'a self,
        actor: &'a DirectoryActor,
        request: &'a GrantRequest,
        key: &'a str,
    ) -> DirectoryFuture<'a, Value>;
}

pub struct FailClosedGrant;

impl GrantPort for FailClosedGrant {
    fn grant<'a>(
        &'a self,
        _actor: &'a DirectoryActor,
        _request: &'a GrantRequest,
        _key: &'a str,
    ) -> DirectoryFuture<'a, Value> {
        Box::pin(async move { Err(port_unavailable()) })
    }
}

/// IAM revoke port (`revokeIamAssignment`).
pub trait RevokePort: Send + Sync {
    fn revoke<'a>(
        &'a self,
        actor: &'a DirectoryActor,
        assignment_id: &'a str,
        version: i64,
        key: &'a str,
    ) -> DirectoryFuture<'a, Value>;
}

pub struct FailClosedRevoke;

impl RevokePort for FailClosedRevoke {
    fn revoke<'a>(
        &'a self,
        _actor: &'a DirectoryActor,
        _assignment_id: &'a str,
        _version: i64,
        _key: &'a str,
    ) -> DirectoryFuture<'a, Value> {
        Box::pin(async move { Err(port_unavailable()) })
    }
}

/// Invitation token port (HMAC with the Better Auth secret).
pub trait TokenPort: Send + Sync {
    fn token<'a>(&'a self, invitation_id: &'a str) -> DirectoryFuture<'a, String>;
}

/// Real HMAC-SHA256 token port bound with the deployment secret
/// (`createHmac('sha256', secret).update('invitation:' + id)`).
pub struct HmacTokenPort {
    secret: String,
}

impl HmacTokenPort {
    pub fn new(secret: String) -> Self {
        Self { secret }
    }
}

impl TokenPort for HmacTokenPort {
    fn token<'a>(&'a self, invitation_id: &'a str) -> DirectoryFuture<'a, String> {
        let secret = self.secret.clone();
        let invitation_id = invitation_id.to_owned();
        Box::pin(async move {
            Ok(super::domain::hmac_sha256_hex(
                &secret,
                &format!("invitation:{invitation_id}"),
            ))
        })
    }
}

pub struct FailClosedToken;

impl TokenPort for FailClosedToken {
    fn token<'a>(&'a self, _invitation_id: &'a str) -> DirectoryFuture<'a, String> {
        Box::pin(async move { Err(port_unavailable()) })
    }
}

/// Review-proposal port (`validateIamGrant` + `proposeIamReview`).
pub trait ProposePort: Send + Sync {
    fn propose<'a>(
        &'a self,
        actor: &'a DirectoryActor,
        invitation_id: &'a str,
        request: &'a GrantRequest,
    ) -> DirectoryFuture<'a, String>;
}

pub struct FailClosedPropose;

impl ProposePort for FailClosedPropose {
    fn propose<'a>(
        &'a self,
        _actor: &'a DirectoryActor,
        _invitation_id: &'a str,
        _request: &'a GrantRequest,
    ) -> DirectoryFuture<'a, String> {
        Box::pin(async move { Err(port_unavailable()) })
    }
}

/// Invitation writes on the holding pool: IAM receipt reservation
/// plus the retained `w_*` invitation/delivery statements.
pub trait DirectoryStore: Send + Sync {
    fn reserve<'a>(
        &'a self,
        actor: &'a DirectoryActor,
        key: &'a str,
        operation: &'a str,
        payload_json: &'a str,
        record_id: &'a str,
        now_ms: i64,
    ) -> DirectoryFuture<'a, ()>;
    fn store_invitation<'a>(
        &'a self,
        actor: &'a DirectoryActor,
        person: &'a PersonFact,
        input: &'a GrantInput,
        invitation_id: &'a str,
        token_hash: &'a str,
        expiry: i64,
        now_ms: i64,
    ) -> DirectoryFuture<'a, ()>;
    fn retry_delivery<'a>(
        &'a self,
        actor: &'a DirectoryActor,
        person_id: &'a str,
        invitation_id: &'a str,
        now_ms: i64,
    ) -> DirectoryFuture<'a, bool>;
    fn revoke_invitation_row<'a>(
        &'a self,
        actor: &'a DirectoryActor,
        person_id: &'a str,
        invitation_id: &'a str,
    ) -> DirectoryFuture<'a, bool>;
    fn cancel_delivery<'a>(
        &'a self,
        invitation_id: &'a str,
        now_ms: i64,
    ) -> DirectoryFuture<'a, ()>;
}

pub struct DirectoryPorts {
    pub reads: Arc<dyn DirectoryReads>,
    pub store: Arc<dyn DirectoryStore>,
    pub fresh: Arc<dyn FreshMfaPort>,
    pub grant: Arc<dyn GrantPort>,
    pub revoke: Arc<dyn RevokePort>,
    pub token: Arc<dyn TokenPort>,
    pub propose: Arc<dyn ProposePort>,
}

fn not_found(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::NotFound, code, message)
}

fn conflict(code: &'static str, message: &'static str) -> BusinessError {
    err(FailureKind::Conflict, code, message.to_owned())
}

/// Retained `ports.person` = `directoryPerson` (404 when absent).
async fn person_or_404(
    ports: &DirectoryPorts,
    actor: &DirectoryActor,
    person_id: &str,
) -> Result<PersonFact, BusinessError> {
    ports
        .reads
        .person(actor, person_id)
        .await?
        .ok_or_else(|| not_found("PERSON_NOT_FOUND", "Person not found in this workspace."))
}

/// Retained `grantPersonAccess` order: person, self fence, scope
/// fence, linked/active gates, grant port. (The retained flow has
/// no pre-gate: `iam.manage` is enforced inside `grantIamAccess`.)
pub async fn grant_person(
    ports: &DirectoryPorts,
    actor: &DirectoryActor,
    person_id: &str,
    input: &GrantInput,
    key: &str,
) -> Result<Value, BusinessError> {
    let person = person_or_404(ports, actor, person_id).await?;
    if person.user_id.as_deref() == Some(actor.user_id.as_str()) {
        return Err(err(
            FailureKind::Forbidden,
            "SELF_ACCESS_CHANGE",
            "Another administrator must change your access.".to_owned(),
        ));
    }
    assert_grant_scope(actor, input, &person)?;
    let Some(user_id) = person.user_id.clone() else {
        return Err(conflict(
            "INVITE_REQUIRED",
            "Invite and activate this account first.",
        ));
    };
    if person.status != "active" || person.engagement_status != "active" {
        return Err(conflict(
            "PERSON_INACTIVE",
            "Activate the employee before granting access.",
        ));
    }
    let request = requested(
        &person,
        input,
        &user_id,
        "Reviewed access requested from employee profile",
    );
    let mut result = ports.grant.grant(actor, &request, key).await?;
    if let Some(object) = result.as_object_mut() {
        object.insert("personId".to_owned(), Value::String(person_id.to_owned()));
    }
    Ok(result)
}

/// Retained `revokePersonAccess` order: person, target version
/// read (404), revoke port.
pub async fn revoke_person(
    ports: &DirectoryPorts,
    actor: &DirectoryActor,
    person_id: &str,
    assignment_id: &str,
    key: &str,
) -> Result<Value, BusinessError> {
    let person = person_or_404(ports, actor, person_id).await?;
    let version = ports
        .reads
        .assignment_version(actor, person.user_id.as_deref(), assignment_id)
        .await?
        .ok_or_else(|| {
            not_found(
                "ASSIGNMENT_NOT_FOUND",
                "Assignment not found for this employee.",
            )
        })?;
    let mut result = ports
        .revoke
        .revoke(actor, assignment_id, version, key)
        .await?;
    if let Some(object) = result.as_object_mut() {
        object.insert("personId".to_owned(), Value::String(person_id.to_owned()));
    }
    Ok(result)
}

/// Retained `invitePerson` order: owner, person, scope fence,
/// linked/ready/email/expiry gates, fresh MFA, deterministic id,
/// IAM reserve, token, store, review proposal.
pub async fn invite_person(
    ports: &DirectoryPorts,
    actor: &DirectoryActor,
    person_id: &str,
    input: &GrantInput,
    key: &str,
    now_ms: i64,
) -> Result<Value, BusinessError> {
    require_owner(actor)?;
    let person = person_or_404(ports, actor, person_id).await?;
    assert_grant_scope(actor, input, &person)?;
    if person.user_id.is_some() {
        return Err(conflict(
            "ACCOUNT_ALREADY_LINKED",
            "This employee already has a login account.",
        ));
    }
    if person.email.is_none() || person.status != "active" || person.engagement_status != "active" {
        return Err(err(
            FailureKind::InvalidInput,
            "PERSON_NOT_READY",
            "An active employee with a work email is required.".to_owned(),
        ));
    }
    let email = person.email.clone().unwrap_or_default();
    if ports.reads.email_exists(actor, &email).await? {
        return Err(conflict(
            "ACCOUNT_EXISTS",
            "That email already has an account. Existing-account linking requires identity verification.",
        ));
    }
    let expiry = epoch_ms_of_date(&input.expires_at).unwrap_or(0) + 86_400_000;
    if expiry <= now_ms {
        return Err(err(
            FailureKind::InvalidInput,
            "EXPIRY_INVALID",
            "Choose a future access expiry.".to_owned(),
        ));
    }
    ports.fresh.fresh(actor).await?;
    let id = format!(
        "invite-{}",
        sha256_hex(&format!("{}:{}:{key}", actor.company_id, actor.user_id))
            .chars()
            .take(40)
            .collect::<String>()
    );
    let payload = format!(
        "{{\"personId\":{},\"role\":{},\"scope\":{},\"expiresAt\":{}}}",
        serde_json::to_string(person_id).unwrap_or_default(),
        serde_json::to_string(&input.role).unwrap_or_default(),
        serde_json::to_string(&input.scope).unwrap_or_default(),
        serde_json::to_string(&input.expires_at).unwrap_or_default(),
    );
    ports
        .store
        .reserve(actor, key, OP_RESERVE, &payload, &id, now_ms)
        .await?;
    let token = ports.token.token(&id).await?;
    let token_hash = sha256_hex(&token);
    ports
        .store
        .store_invitation(actor, &person, input, &id, &token_hash, expiry, now_ms)
        .await?;
    let proposal_request = requested(
        &person,
        input,
        &format!("usr_invite_{id}"),
        "Invite employee with explicitly reviewed access",
    );
    let review_id = ports.propose.propose(actor, &id, &proposal_request).await?;
    Ok(serde_json::json!({
        "id": id,
        "token": token,
        "reviewId": review_id,
        "deliveryState": "awaiting_approval",
        "message": "Invitation prepared. Independent approval is required before email delivery.",
        "expiresAt": now_ms + 48 * 3_600_000,
    }))
}

/// Retained `retryInvitationDelivery` order: owner, person, fresh,
/// reserve, retry statement (409 when not retryable).
pub async fn retry_invitation(
    ports: &DirectoryPorts,
    actor: &DirectoryActor,
    person_id: &str,
    invitation_id: &str,
    key: &str,
    now_ms: i64,
) -> Result<Value, BusinessError> {
    require_owner(actor)?;
    person_or_404(ports, actor, person_id).await?;
    ports.fresh.fresh(actor).await?;
    let payload = format!(
        "{{\"personId\":{},\"invitationId\":{}}}",
        serde_json::to_string(person_id).unwrap_or_default(),
        serde_json::to_string(invitation_id).unwrap_or_default(),
    );
    ports
        .store
        .reserve(actor, key, OP_RETRY, &payload, invitation_id, now_ms)
        .await?;
    if !ports
        .store
        .retry_delivery(actor, person_id, invitation_id, now_ms)
        .await?
    {
        return Err(conflict(
            "INVITATION_DELIVERY_NOT_RETRYABLE",
            "Only a failed, current invitation can be retried.",
        ));
    }
    Ok(serde_json::json!({"id": invitation_id, "status": "queued"}))
}

/// Retained `revokeInvitation` order: owner, person, fresh,
/// reserve, revoke statement, status re-read fence, cancel
/// delivery.
pub async fn revoke_invitation(
    ports: &DirectoryPorts,
    actor: &DirectoryActor,
    person_id: &str,
    invitation_id: &str,
    key: &str,
    now_ms: i64,
) -> Result<Value, BusinessError> {
    require_owner(actor)?;
    person_or_404(ports, actor, person_id).await?;
    ports.fresh.fresh(actor).await?;
    let payload = format!(
        "{{\"personId\":{},\"invitationId\":{}}}",
        serde_json::to_string(person_id).unwrap_or_default(),
        serde_json::to_string(invitation_id).unwrap_or_default(),
    );
    ports
        .store
        .reserve(
            actor,
            key,
            OP_REVOKE_INVITATION,
            &payload,
            invitation_id,
            now_ms,
        )
        .await?;
    let revoked = ports
        .store
        .revoke_invitation_row(actor, person_id, invitation_id)
        .await?;
    if !revoked
        && ports
            .reads
            .invitation_status(actor, person_id, invitation_id)
            .await?
            .as_deref()
            != Some("revoked")
    {
        return Err(conflict(
            "INVITATION_CHANGED",
            "Only a pending invitation can be revoked.",
        ));
    }
    ports.store.cancel_delivery(invitation_id, now_ms).await?;
    Ok(serde_json::json!({"id": invitation_id, "status": "revoked"}))
}

#[cfg(test)]
mod tests {
    use super::super::domain::GrantInput;
    use super::*;
    use serde_json::json;

    struct FakeReads {
        person: Option<PersonFact>,
        email_exists: bool,
        status: Option<String>,
        version: Option<i64>,
    }

    impl DirectoryReads for FakeReads {
        fn person<'a>(
            &'a self,
            _actor: &'a DirectoryActor,
            _person_id: &'a str,
        ) -> DirectoryFuture<'a, Option<PersonFact>> {
            let value = self.person.clone();
            Box::pin(async move { Ok(value) })
        }
        fn email_exists<'a>(
            &'a self,
            _actor: &'a DirectoryActor,
            _email: &'a str,
        ) -> DirectoryFuture<'a, bool> {
            let value = self.email_exists;
            Box::pin(async move { Ok(value) })
        }
        fn invitation_status<'a>(
            &'a self,
            _actor: &'a DirectoryActor,
            _person_id: &'a str,
            _invitation_id: &'a str,
        ) -> DirectoryFuture<'a, Option<String>> {
            let value = self.status.clone();
            Box::pin(async move { Ok(value) })
        }
        fn assignment_version<'a>(
            &'a self,
            _actor: &'a DirectoryActor,
            _user_id: Option<&'a str>,
            _assignment_id: &'a str,
        ) -> DirectoryFuture<'a, Option<i64>> {
            let value = self.version;
            Box::pin(async move { Ok(value) })
        }
    }

    struct FakeStore;

    impl DirectoryStore for FakeStore {
        fn reserve<'a>(
            &'a self,
            _actor: &'a DirectoryActor,
            _key: &'a str,
            _operation: &'a str,
            _payload_json: &'a str,
            _record_id: &'a str,
            _now_ms: i64,
        ) -> DirectoryFuture<'a, ()> {
            Box::pin(async move { Ok(()) })
        }
        fn store_invitation<'a>(
            &'a self,
            _actor: &'a DirectoryActor,
            _person: &'a PersonFact,
            _input: &'a GrantInput,
            _invitation_id: &'a str,
            _token_hash: &'a str,
            _expiry: i64,
            _now_ms: i64,
        ) -> DirectoryFuture<'a, ()> {
            Box::pin(async move { Ok(()) })
        }
        fn retry_delivery<'a>(
            &'a self,
            _actor: &'a DirectoryActor,
            _person_id: &'a str,
            _invitation_id: &'a str,
            _now_ms: i64,
        ) -> DirectoryFuture<'a, bool> {
            Box::pin(async move { Ok(true) })
        }
        fn revoke_invitation_row<'a>(
            &'a self,
            _actor: &'a DirectoryActor,
            _person_id: &'a str,
            _invitation_id: &'a str,
        ) -> DirectoryFuture<'a, bool> {
            Box::pin(async move { Ok(true) })
        }
        fn cancel_delivery<'a>(
            &'a self,
            _invitation_id: &'a str,
            _now_ms: i64,
        ) -> DirectoryFuture<'a, ()> {
            Box::pin(async move { Ok(()) })
        }
    }

    struct FakeFresh;
    impl FreshMfaPort for FakeFresh {
        fn fresh<'a>(&'a self, _actor: &'a DirectoryActor) -> DirectoryFuture<'a, ()> {
            Box::pin(async move { Ok(()) })
        }
    }
    struct FakeGrant;
    impl GrantPort for FakeGrant {
        fn grant<'a>(
            &'a self,
            _actor: &'a DirectoryActor,
            _request: &'a GrantRequest,
            _key: &'a str,
        ) -> DirectoryFuture<'a, Value> {
            Box::pin(async move { Ok(json!({"id": "assign-9", "version": 1})) })
        }
    }
    struct FakeRevoke;
    impl RevokePort for FakeRevoke {
        fn revoke<'a>(
            &'a self,
            _actor: &'a DirectoryActor,
            _assignment_id: &'a str,
            _version: i64,
            _key: &'a str,
        ) -> DirectoryFuture<'a, Value> {
            Box::pin(async move { Ok(json!({"id": "assign-9", "version": 2})) })
        }
    }
    struct FakePropose;
    impl ProposePort for FakePropose {
        fn propose<'a>(
            &'a self,
            _actor: &'a DirectoryActor,
            _invitation_id: &'a str,
            _request: &'a GrantRequest,
        ) -> DirectoryFuture<'a, String> {
            Box::pin(async move { Ok("review-1".to_owned()) })
        }
    }

    fn person(user_id: Option<&str>) -> PersonFact {
        PersonFact {
            id: "person-1".into(),
            user_id: user_id.map(ToOwned::to_owned),
            status: "active".into(),
            engagement_status: "active".into(),
            email: Some("person@example.test".into()),
            legal_name: "Person One".into(),
            branch_id: Some("branch-1".into()),
            department_id: Some("dept-1".into()),
        }
    }

    fn actor(permissions: &[&str]) -> DirectoryActor {
        DirectoryActor {
            holding_id: "holding-1".into(),
            company_id: "acme-co".into(),
            user_id: "admin-1".into(),
            assignment_id: "assign-1".into(),
            permissions: permissions.iter().map(|value| value.to_string()).collect(),
            branch_id: None,
            department_id: None,
            assignment_scope: "holding".into(),
        }
    }

    fn ports(reads: FakeReads) -> DirectoryPorts {
        DirectoryPorts {
            reads: Arc::new(reads),
            store: Arc::new(FakeStore),
            fresh: Arc::new(FakeFresh),
            grant: Arc::new(FakeGrant),
            revoke: Arc::new(FakeRevoke),
            token: Arc::new(HmacTokenPort::new("test-secret".into())),
            propose: Arc::new(FakePropose),
        }
    }

    fn input() -> GrantInput {
        GrantInput {
            role: "employee".into(),
            scope: "branch".into(),
            expires_at: "2026-06-01".into(),
        }
    }

    #[tokio::test]
    async fn grant_and_revoke_gates_match_retained_codes() {
        let now: i64 = 1_700_000_000_000;
        // Unlinked person needs an invitation first.
        let reads = FakeReads {
            person: Some(person(None)),
            email_exists: false,
            status: None,
            version: None,
        };
        let error = grant_person(&ports(reads), &actor(&[]), "person-1", &input(), "key-0001")
            .await
            .unwrap_err();
        assert_eq!(error.code, "INVITE_REQUIRED");
        // Happy grant spreads the port result plus personId.
        let reads = FakeReads {
            person: Some(person(Some("user-2"))),
            email_exists: false,
            status: None,
            version: Some(1),
        };
        let result = grant_person(
            &ports(FakeReads {
                person: Some(person(Some("user-2"))),
                email_exists: false,
                status: None,
                version: Some(1),
            }),
            &actor(&[]),
            "person-1",
            &input(),
            "key-0001",
        )
        .await
        .unwrap();
        assert_eq!(result["personId"], "person-1");
        let _ = reads;
        let _ = now;
        // Missing assignment version → 404 on revoke.
        let reads = FakeReads {
            person: Some(person(Some("user-2"))),
            email_exists: false,
            status: None,
            version: None,
        };
        let error = revoke_person(
            &ports(reads),
            &actor(&[]),
            "person-1",
            "assign-x",
            "key-0002",
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "ASSIGNMENT_NOT_FOUND");
    }

    #[tokio::test]
    async fn invite_flow_and_owner_gate() {
        let now: i64 = 1_700_000_000_000;
        let reads = FakeReads {
            person: Some(person(None)),
            email_exists: false,
            status: None,
            version: None,
        };
        // Without iam.manage the owner gate fires first.
        let error = invite_person(
            &ports(FakeReads {
                person: Some(person(None)),
                email_exists: false,
                status: None,
                version: None,
            }),
            &actor(&[]),
            "person-1",
            &input(),
            "key-0009",
            now,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "PERMISSION_REQUIRED");
        let result = invite_person(
            &ports(reads),
            &actor(&["iam.manage"]),
            "person-1",
            &input(),
            "key-0009",
            now,
        )
        .await
        .unwrap();
        assert!(result["id"].as_str().unwrap().starts_with("invite-"));
        assert_eq!(result["deliveryState"], "awaiting_approval");
        assert_eq!(result["reviewId"], "review-1");
        assert_eq!(result["expiresAt"], now + 48 * 3_600_000);
        // grant_input_json is the parsed-schema fingerprint shape.
        assert_eq!(
            grant_input_json(&input()),
            "{\"role\":\"employee\",\"scope\":\"branch\",\"expiresAt\":\"2026-06-01\"}"
        );
    }
}
