//! Account-switcher backend use cases over the domain facts in
//! `domain::account_switcher`. Composition bound ports (identity session,
//! launcher enumeration, native work roles, V13 provider context, product
//! origins) feed raw facts in; these functions apply the TS adapter rules
//! for session-user shape, Front selection freshness, selection-command
//! inputs and product handoff URLs.
use crate::adapters::account_switcher_http::{SwitcherRoles, SwitcherUser};
use crate::domain::account_switcher::{
    FrontRoleOption, SessionActor, form_encode, front_roles, query_pairs, safe_product_return_path,
    split_path_query, unwrap_launch_next,
};
use erpx_identity_access_server::public::provider_context::{
    ProviderContextChoice, ProviderContextSeed, ProviderContextSelection,
    provider_context_selection,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};

fn session_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "SESSION_INVALID",
        "Sign in again.",
    )
}

/// `session_user` leg: validate the identity session facts before they reach
/// the wire. Bounds mirror the role-selection `accountKey` (1..128) and a
/// plain mailbox shape; authority itself was verified by the session port.
pub fn session_user(actor: &SessionActor) -> Result<SwitcherUser, BusinessError> {
    let id_len = actor.id.chars().count();
    let email_ok = actor.email.chars().count() <= 254
        && actor.email.split_once('@').is_some_and(|(local, domain)| {
            !local.is_empty()
                && !domain.is_empty()
                && !actor
                    .email
                    .chars()
                    .any(|ch| ch.is_whitespace() || ch.is_control())
        });
    if !(1..=128).contains(&id_len)
        || actor.id.chars().any(char::is_control)
        || actor.name.chars().count() > 256
        || actor.name.chars().any(char::is_control)
        || !email_ok
    {
        return Err(session_invalid());
    }
    Ok(SwitcherUser {
        id: actor.id.clone(),
        name: actor.name.clone(),
        email: actor.email.clone(),
    })
}

/// Current Front selection row (TS `readWorkSelection` facts).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FrontSelection {
    pub assignment_id: String,
    pub assignment_version: i64,
    pub revision: i64,
    pub expires_at: i64,
}

/// `front_role_state` leg mapping (`front-app.ts:36-40`): a selection only
/// marks an option selected while unexpired and version-matched; the
/// revision still reports the stored row (or 0 when absent).
pub fn front_role_state(
    options: &[FrontRoleOption],
    selection: Option<&FrontSelection>,
    now: i64,
) -> SwitcherRoles {
    let selected_id = selection
        .filter(|row| row.expires_at > now)
        .filter(|row| {
            options.iter().any(|option| {
                option.id == row.assignment_id && option.version == Some(row.assignment_version)
            })
        })
        .map(|row| row.assignment_id.as_str());
    let revision = selection.map(|row| row.revision).unwrap_or(0);
    front_roles(options, selected_id, revision)
}

/// Selection command input for the Front leg (TS `account-switcher.ts:100`:
/// user/session/company from the access facts, assignment + revision from
/// the validated option, session expiry from the access facts).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FrontRoleSelection {
    pub user_id: String,
    pub session_id: String,
    pub company_id: String,
    pub assignment_id: String,
    pub assignment_version: i64,
    pub revision: i64,
    pub expires_at: i64,
}

pub fn front_role_selection(
    user_id: &str,
    session_id: &str,
    company_id: &str,
    assignment_id: &str,
    assignment_version: i64,
    revision: i64,
    expires_at: i64,
) -> Result<FrontRoleSelection, BusinessError> {
    if user_id.is_empty()
        || session_id.is_empty()
        || company_id.is_empty()
        || assignment_id.is_empty()
        || assignment_version <= 0
        || revision < 0
    {
        return Err(BusinessError::invalid(
            "VALIDATION_FAILED",
            "Select a current assigned role.",
        ));
    }
    Ok(FrontRoleSelection {
        user_id: user_id.to_owned(),
        session_id: session_id.to_owned(),
        company_id: company_id.to_owned(),
        assignment_id: assignment_id.to_owned(),
        assignment_version,
        revision,
        expires_at,
    })
}

fn valid_origin(origin: &str) -> bool {
    (origin.starts_with("https://") || origin.starts_with("http://"))
        && origin.chars().count() > 8
        && !origin.ends_with('/')
        && !origin
            .chars()
            .any(|ch| ch.is_whitespace() || ch.is_control())
}

/// `product_handoff` leg, non-holding branch of `configuredProductHandoff`
/// (`product-hosts.ts:77-83`): no configured origin means no handoff; the
/// account key lands on its origin, every other key re-enters via SSO.
pub fn product_handoff(origin: Option<&str>, key: &str, next: &str) -> Option<String> {
    let origin = origin.filter(|value| valid_origin(value))?;
    let target = safe_product_return_path(Some(next));
    if key == "account" {
        Some(format!("{origin}{target}"))
    } else {
        Some(format!("{origin}/sso/start?next={}", form_encode(&target)))
    }
}

/// Holding-branch launch rewrite (`product-hosts.ts:67-70`): given the
/// already-mapped origin for the destination product, rebuild the launch
/// entry with `app=<key>`, the nested launch parameters (minus the old
/// `next`) and the unwrapped final target as `next`.
pub fn launch_handoff(origin: &str, key: &str, next: &str) -> String {
    let target = unwrap_launch_next(next);
    let (_, search) = split_path_query(next);
    let mut params: Vec<(String, String)> = vec![("app".into(), key.to_owned())];
    params.extend(
        query_pairs(&search)
            .into_iter()
            .filter(|(name, _)| name != "next"),
    );
    params.push(("next".into(), target));
    let query = params
        .iter()
        .map(|(name, value)| format!("{}={}", form_encode(name), form_encode(value)))
        .collect::<Vec<_>>()
        .join("&");
    let entry = if key == "admin" {
        "/admin/launch"
    } else {
        "/launch"
    };
    format!("{origin}{entry}?{query}")
}

/// V13 provider seed to switcher wire context (identical seed fields).
pub fn provider_context(
    seed: &ProviderContextSeed,
) -> crate::adapters::account_switcher_http::ProviderContext {
    use crate::adapters::account_switcher_http::{ProviderChoice, ProviderContext};
    ProviderContext {
        account_key: seed.account_key.clone(),
        context_key: seed.context_key.clone(),
        selected_id: seed.selected_id.clone(),
        revision: seed.revision,
        choices: seed
            .choices
            .iter()
            .map(|choice: &ProviderContextChoice| ProviderChoice {
                id: choice.id.clone(),
                label: choice.label.clone(),
                version: choice.version.clone(),
            })
            .collect(),
    }
}

/// V13 `provider_context_selection` delegation: composition builds its
/// select input here instead of re-deriving seed fields.
pub fn provider_selection(
    seed: &ProviderContextSeed,
    assignment_id: &str,
) -> Result<ProviderContextSelection, BusinessError> {
    provider_context_selection(seed, assignment_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actor() -> SessionActor {
        SessionActor {
            id: "user-1".into(),
            name: "Ada".into(),
            email: "ada@example.test".into(),
        }
    }

    #[test]
    fn session_user_validation() {
        let user = session_user(&actor()).unwrap();
        assert_eq!(user.id, "user-1");
        let mut bad = actor();
        bad.id = String::new();
        assert_eq!(session_user(&bad).unwrap_err().code, "SESSION_INVALID");
        let mut bad = actor();
        bad.email = "not-an-email".into();
        assert!(session_user(&bad).is_err());
        let mut bad = actor();
        bad.email = "a@b@c.test".into();
        // One '@' split still yields nonempty sides; whitespace is the gate.
        assert!(session_user(&bad).is_ok());
        let mut bad = actor();
        bad.name = "x".repeat(257);
        assert!(session_user(&bad).is_err());
    }

    #[test]
    fn front_role_state_expiry_and_version() {
        let options = vec![
            FrontRoleOption {
                id: "a1".into(),
                label: None,
                role: "cashier".into(),
                version: Some(2),
            },
            FrontRoleOption {
                id: "a2".into(),
                label: None,
                role: "manager".into(),
                version: Some(1),
            },
        ];
        let selection = FrontSelection {
            assignment_id: "a1".into(),
            assignment_version: 2,
            revision: 4,
            expires_at: 100,
        };
        let live = front_role_state(&options, Some(&selection), 99);
        assert!(live.roles[0].selected);
        assert_eq!(live.revision, 4);

        let expired = front_role_state(&options, Some(&selection), 100);
        assert!(!expired.roles.iter().any(|role| role.selected));
        assert_eq!(expired.revision, 4);

        let stale_version = FrontSelection {
            assignment_version: 99,
            ..selection.clone()
        };
        let stale = front_role_state(&options, Some(&stale_version), 0);
        assert!(!stale.roles.iter().any(|role| role.selected));

        let none = front_role_state(&options, None, 0);
        assert_eq!(none.revision, 0);
        assert!(!none.roles.iter().any(|role| role.selected));
    }

    #[test]
    fn front_role_selection_builder_validation() {
        let built = front_role_selection("u1", "s1", "c1", "a1", 2, 3, 100).unwrap();
        assert_eq!(built.assignment_version, 2);
        assert_eq!(built.expires_at, 100);
        assert!(front_role_selection("", "s1", "c1", "a1", 2, 3, 100).is_err());
        assert!(front_role_selection("u1", "s1", "c1", "a1", 0, 3, 100).is_err());
        assert!(front_role_selection("u1", "s1", "c1", "a1", 2, -1, 100).is_err());
    }

    #[test]
    fn product_handoff_rules() {
        assert_eq!(product_handoff(None, "sales", "/holdings/acme/home"), None);
        assert_eq!(
            product_handoff(Some("https://sales.test/"), "sales", "/holdings/acme/home"),
            None
        );
        assert_eq!(
            product_handoff(Some("https://sales.test"), "account", "/holdings/acme/home")
                .as_deref(),
            Some("https://sales.test/holdings/acme/home")
        );
        assert_eq!(
            product_handoff(Some("https://sales.test"), "sales", "/holdings/acme/home").as_deref(),
            Some("https://sales.test/sso/start?next=%2Fholdings%2Facme%2Fhome")
        );
        assert_eq!(
            product_handoff(Some("https://sales.test"), "sales", "https://evil.test/x").as_deref(),
            Some("https://sales.test/sso/start?next=%2F")
        );
    }

    #[test]
    fn launch_handoff_rewrite() {
        assert_eq!(
            launch_handoff(
                "https://admin.test",
                "admin",
                "/launch?companyId=c1&next=%2Fholdings%2Facme%2Fadministration"
            ),
            "https://admin.test/admin/launch?app=admin&companyId=c1&next=%2Fholdings%2Facme%2Fadministration"
        );
        assert_eq!(
            launch_handoff(
                "https://sales.test",
                "sales",
                "/launch?next=%2Fholdings%2Facme%2Fsales%2Forders"
            ),
            "https://sales.test/launch?app=sales&next=%2Fholdings%2Facme%2Fsales%2Forders"
        );
    }

    #[test]
    fn provider_mapping_and_selection() {
        let seed = ProviderContextSeed {
            account_key: "user-1".into(),
            context_key: "ctx".into(),
            selected_id: "p1".into(),
            revision: 3,
            choices: vec![
                ProviderContextChoice {
                    id: "p1".into(),
                    label: "One".into(),
                    version: "v1".into(),
                },
                ProviderContextChoice {
                    id: "p2".into(),
                    label: "Two".into(),
                    version: "v2".into(),
                },
            ],
        };
        let context = provider_context(&seed);
        assert_eq!(context.selected_id, "p1");
        assert_eq!(context.choices.len(), 2);
        assert_eq!(context.choices[1].version, "v2");

        let selection = provider_selection(&seed, "p2").unwrap();
        assert_eq!(selection.expected_context, "ctx");
        assert_eq!(selection.expected_revision, 3);
        assert_eq!(selection.choice_version, "v2");
        assert_eq!(
            provider_selection(&seed, "missing").unwrap_err().code,
            "PROVIDER_CONTEXT_CHANGED"
        );
    }
}
