use std::sync::Arc;

use dioxus::prelude::*;
use erpx_client::Transport;
use erpx_client::wire::{escape, valid_command_key};
use serde_json::Value;

use crate::legal_portal::{enroll_host_of, enroll_origin_of};
use crate::intent_keys::{entropy_error, mint_key};
use crate::port::{CustomerError, Fut, command_headers, map_status, scoped_headers};
use crate::view_state::{error_line, retryable};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PortalSignup {
    pub id: String,
    pub email: String,
    pub email_verified: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PortalAccept {
    pub binding_id: String,
    pub holding_slug: String,
    pub portal_url: Option<String>,
}

pub trait PortalEnrollPort: Send + Sync {
    fn signup<'a>(
        &'a self,
        token: &'a str,
        name: &'a str,
        password: &'a str,
        key: &'a str,
    ) -> Fut<'a, PortalSignup>;
    fn accept<'a>(&'a self, token: &'a str, key: &'a str) -> Fut<'a, PortalAccept>;
}

pub struct HttpPortalEnrollPort<T: Transport> {
    base: String,
    headers: Vec<(String, String)>,
    transport: T,
}

fn enroll_headers(
    headers: Vec<(String, String)>,
    origin: &str,
    authority: &str,
) -> Vec<(String, String)> {
    let mut kept: Vec<(String, String)> = headers
        .into_iter()
        .filter(|(name, _)| {
            !(name.eq_ignore_ascii_case("authorization")
                || name.eq_ignore_ascii_case("host")
                || name.eq_ignore_ascii_case("origin")
                || name.eq_ignore_ascii_case("content-type")
                || name.eq_ignore_ascii_case("idempotency-key")
                || name.to_ascii_lowercase().starts_with("x-erpx-"))
        })
        .collect();
    kept.push(("origin".to_owned(), origin.to_owned()));
    kept.push(("host".to_owned(), authority.to_owned()));
    kept
}

impl<T: Transport> HttpPortalEnrollPort<T> {
    pub fn new(
        base_url: impl Into<String>,
        headers: Vec<(String, String)>,
        transport: T,
    ) -> Self {
        match enroll_origin_of(&base_url.into()).and_then(|origin| {
            enroll_host_of(&origin).map(|authority| (origin, authority))
        }) {
            Some((origin, authority)) => {
                let kept = enroll_headers(headers, &origin, &authority);
                Self {
                    base: origin,
                    headers: kept,
                    transport,
                }
            }
            None => Self {
                base: String::new(),
                headers: Vec::new(),
                transport,
            },
        }
    }

    pub fn for_enroll(
        base_url: impl Into<String>,
        headers: Vec<(String, String)>,
        transport: T,
    ) -> Option<Self> {
        let origin = enroll_origin_of(&base_url.into())?;
        let authority = enroll_host_of(&origin)?;
        let kept = enroll_headers(headers, &origin, &authority);
        Some(Self {
            base: origin,
            headers: kept,
            transport,
        })
    }

    fn check_base(&self) -> Result<(), CustomerError> {
        if self.base.is_empty() {
            return Err(CustomerError::Invalid("portal address is required".into()));
        }
        Ok(())
    }

    fn enroll_url(&self) -> String {
        format!("{}/api/customer-portal/enroll", self.base)
    }

    fn send_headers(&self, key: &str, keep_cookie: bool) -> Vec<(String, String)> {
        let mut kept: Vec<(String, String)> = scoped_headers(&self.headers, None, None)
            .into_iter()
            .filter(|(name, _)| {
                !(name.eq_ignore_ascii_case("authorization")
                    || name.eq_ignore_ascii_case("host")
                    || name.eq_ignore_ascii_case("origin")
                    || name.eq_ignore_ascii_case("idempotency-key")
                    || name.to_ascii_lowercase().starts_with("x-erpx-")
                    || (!keep_cookie && name.eq_ignore_ascii_case("cookie")))
            })
            .collect();
        if let Some(origin) = enroll_origin_of(&self.base)
            && let Some(authority) = enroll_host_of(&origin)
        {
            kept.push(("origin".to_owned(), origin));
            kept.push(("host".to_owned(), authority));
        }
        command_headers(kept, key)
    }

    fn post_sync(
        &self,
        body: &str,
        key: &str,
        keep_cookie: bool,
    ) -> Result<String, CustomerError> {
        let headers = self.send_headers(key, keep_cookie);
        let reply = self
            .transport
            .post(&self.enroll_url(), &headers, body)
            .map_err(CustomerError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply.body);
        }
        Err(map_status(reply.status, &reply.body))
    }

    fn check_key(key: &str) -> Result<(), CustomerError> {
        if valid_command_key(key) {
            Ok(())
        } else {
            Err(CustomerError::Invalid(
                "Use a valid Idempotency-Key for this action.".into(),
            ))
        }
    }

    fn signup_sync(
        &self,
        token: &str,
        name: &str,
        password: &str,
        key: &str,
    ) -> Result<PortalSignup, CustomerError> {
        self.check_base()?;
        Self::check_key(key)?;
        let name = name.trim();
        if !valid_signup_inputs(token, name, password) {
            return Err(CustomerError::Invalid(
                "Check the invitation link, your name, and your password, then try again.".into(),
            ));
        }
        let body = serde_json::json!({
            "action": "signup",
            "token": token,
            "name": name,
            "password": password
        })
        .to_string();
        let reply = self.post_sync(&body, key, false)?;
        signup_of(&reply)
    }

    fn accept_sync(&self, token: &str, key: &str) -> Result<PortalAccept, CustomerError> {
        self.check_base()?;
        Self::check_key(key)?;
        if !token_ok(token) {
            return Err(CustomerError::Invalid(
                "Check the invitation link, then try again.".into(),
            ));
        }
        let body = serde_json::json!({
            "action": "accept",
            "token": token
        })
        .to_string();
        let reply = self.post_sync(&body, key, true)?;
        let expected_origin = enroll_origin_of(&self.base).ok_or_else(bad_reply)?;
        accept_of(&reply, &expected_origin)
    }
}

impl<T: Transport + Send + Sync> PortalEnrollPort for HttpPortalEnrollPort<T> {
    fn signup<'a>(
        &'a self,
        token: &'a str,
        name: &'a str,
        password: &'a str,
        key: &'a str,
    ) -> Fut<'a, PortalSignup> {
        Box::pin(async move { self.signup_sync(token, name, password, key) })
    }

    fn accept<'a>(&'a self, token: &'a str, key: &'a str) -> Fut<'a, PortalAccept> {
        Box::pin(async move { self.accept_sync(token, key) })
    }
}

pub fn token_ok(token: &str) -> bool {
    !token.is_empty()
        && token.chars().count() <= 2048
        && !token.chars().any(char::is_control)
}

pub fn valid_signup_inputs(token: &str, name: &str, password: &str) -> bool {
    token_ok(token)
        && (1..=100).contains(&name.trim().chars().count())
        && (12..=200).contains(&password.chars().count())
}

pub fn valid_accept_inputs(token: &str, key: &str) -> bool {
    token_ok(token) && valid_command_key(key)
}

pub fn signup_name_error(name: &str) -> Option<String> {
    let name = name.trim();
    if name.is_empty() {
        Some("Enter your name.".to_owned())
    } else if name.chars().count() > 100 || name.chars().any(char::is_control) {
        Some("Record a name of at most 100 characters.".to_owned())
    } else {
        None
    }
}

pub fn signup_password_error(password: &str) -> Option<String> {
    let units = password.chars().count();
    if units < 12 {
        Some("Choose a password of at least 12 characters.".to_owned())
    } else if units > 200 {
        Some("Record a password of at most 200 characters.".to_owned())
    } else {
        None
    }
}

pub fn signup_key() -> Option<String> {
    mint_key("penroll")
}

pub fn accept_key() -> Option<String> {
    mint_key("penroll")
}

fn bad_reply() -> CustomerError {
    CustomerError::Unavailable("invalid enrollment reply".into())
}

fn exact_keys(row: &Value, want: &[&str]) -> bool {
    let Some(object) = row.as_object() else {
        return false;
    };
    if object.len() != want.len() {
        return false;
    }
    let mut got: Vec<&str> = object.keys().map(String::as_str).collect();
    let mut want_sorted: Vec<&str> = want.to_vec();
    got.sort_unstable();
    want_sorted.sort_unstable();
    got == want_sorted
}

fn identifier(value: &Value, max: usize) -> Option<String> {
    let value = value.as_str()?;
    if value.is_empty()
        || value.chars().count() > max
        || value.contains(['/', '\\'])
        || value.chars().any(char::is_control)
    {
        return None;
    }
    Some(value.to_owned())
}

fn bounded_text(value: &Value, max: usize) -> Option<String> {
    let value = value.as_str()?;
    if value.is_empty() || value.chars().count() > max || value.chars().any(char::is_control) {
        return None;
    }
    Some(value.to_owned())
}

fn valid_email(value: &str) -> bool {
    value.chars().count() <= 254
        && value == value.to_lowercase()
        && value.split('@').count() == 2
        && value.split('@').next().is_some_and(|local| !local.is_empty())
        && value
            .split('@')
            .nth(1)
            .is_some_and(|domain| domain.contains('.'))
        && !value.chars().any(|ch| ch.is_whitespace() || ch.is_control())
}

fn root_of(body: &str) -> Result<Value, CustomerError> {
    serde_json::from_str(body).map_err(|_| bad_reply())
}

fn signup_of(body: &str) -> Result<PortalSignup, CustomerError> {
    let root = root_of(body)?;
    if !exact_keys(&root, &["token", "user"]) || !root["token"].is_null() {
        return Err(bad_reply());
    }
    let user = &root["user"];
    if !exact_keys(
        user,
        &[
            "id",
            "name",
            "email",
            "emailVerified",
            "image",
            "createdAt",
            "updatedAt",
        ],
    ) {
        return Err(bad_reply());
    }
    let id = identifier(&user["id"], 200).ok_or_else(bad_reply)?;
    let name = user["name"].as_str().ok_or_else(bad_reply)?;
    if name.is_empty() || name.chars().count() > 100 || name.chars().any(char::is_control) {
        return Err(bad_reply());
    }
    let email = user["email"].as_str().ok_or_else(bad_reply)?;
    if !valid_email(email) {
        return Err(bad_reply());
    }
    let email_verified = user["emailVerified"].as_bool().ok_or_else(bad_reply)?;
    match &user["image"] {
        Value::Null => {}
        Value::String(_) => {
            bounded_text(&user["image"], 1024).ok_or_else(bad_reply)?;
        }
        _ => return Err(bad_reply()),
    }
    bounded_text(&user["createdAt"], 64).ok_or_else(bad_reply)?;
    bounded_text(&user["updatedAt"], 64).ok_or_else(bad_reply)?;
    Ok(PortalSignup {
        id,
        email: email.to_owned(),
        email_verified,
    })
}

fn portal_url_of(
    value: &Value,
    slug: &str,
    expected_origin: &str,
) -> Result<Option<String>, CustomerError> {
    match value {
        Value::String(url) => {
            if portal_url_ok(url, slug, expected_origin) {
                Ok(Some(url.clone()))
            } else {
                Err(bad_reply())
            }
        }
        _ => Err(bad_reply()),
    }
}

fn portal_url_ok(url: &str, slug: &str, expected_origin: &str) -> bool {
    if url.is_empty()
        || url.chars().count() > 1024
        || url.contains('\\')
        || url.chars().any(|ch| ch.is_whitespace() || ch.is_control())
    {
        return false;
    }
    let path = format!("/customer-portal/{}", escape(slug));
    if url == path || url == format!("{expected_origin}{path}") {
        return true;
    }
    let Some(origin) = url.strip_suffix(&path) else {
        return false;
    };
    origin.starts_with("https://") && enroll_origin_of(origin).as_deref() == Some(origin)
}

fn accept_of(body: &str, expected_origin: &str) -> Result<PortalAccept, CustomerError> {
    let root = root_of(body)?;
    if !exact_keys(&root, &["data"]) {
        return Err(bad_reply());
    }
    let data = &root["data"];
    let with_url = exact_keys(data, &["bindingId", "holdingSlug", "accepted", "portalUrl"]);
    if !with_url && !exact_keys(data, &["bindingId", "holdingSlug", "accepted"]) {
        return Err(bad_reply());
    }
    let binding_id = identifier(&data["bindingId"], 200).ok_or_else(bad_reply)?;
    let holding_slug = identifier(&data["holdingSlug"], 100).ok_or_else(bad_reply)?;
    if data["accepted"].as_bool() != Some(true) {
        return Err(bad_reply());
    }
    let portal_url = if with_url {
        portal_url_of(&data["portalUrl"], &holding_slug, expected_origin)?
    } else {
        None
    };
    Ok(PortalAccept {
        binding_id,
        holding_slug,
        portal_url,
    })
}

#[derive(Clone, PartialEq, Eq)]
pub struct SignupIntent {
    pub token: String,
    pub name: String,
    pub password: String,
    pub key: String,
}

impl std::fmt::Debug for SignupIntent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SignupIntent")
            .field("token", &"***")
            .field("name", &self.name)
            .field("password", &"***")
            .field("key", &"***")
            .finish()
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct AcceptIntent {
    pub token: String,
    pub key: String,
}

impl std::fmt::Debug for AcceptIntent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AcceptIntent")
            .field("token", &"***")
            .field("key", &"***")
            .finish()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SignupView {
    Idle,
    Sending,
    Created(PortalSignup),
    Failed(CustomerError),
}

pub fn signup_view_for(
    intent: Option<&SignupIntent>,
    result: Option<&Result<Option<PortalSignup>, CustomerError>>,
) -> SignupView {
    let Some(_) = intent else {
        return SignupView::Idle;
    };
    match result {
        None => SignupView::Sending,
        Some(Ok(Some(created))) => SignupView::Created(created.clone()),
        Some(Ok(None)) => SignupView::Sending,
        Some(Err(error)) => SignupView::Failed(error.clone()),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AcceptView {
    Idle,
    Sending,
    Accepted(PortalAccept),
    Failed(CustomerError),
}

pub fn accept_view_for(
    intent: Option<&AcceptIntent>,
    result: Option<&Result<Option<PortalAccept>, CustomerError>>,
) -> AcceptView {
    let Some(_) = intent else {
        return AcceptView::Idle;
    };
    match result {
        None => AcceptView::Sending,
        Some(Ok(Some(accepted))) => AcceptView::Accepted(accepted.clone()),
        Some(Ok(None)) => AcceptView::Sending,
        Some(Err(error)) => AcceptView::Failed(error.clone()),
    }
}

const CSS: &str = include_str!("customer.css");

fn enroll_head() -> Element {
    rsx! {
        div { class: "cus-head",
            p { class: "cus-eyebrow", "Customer portal" }
            h1 { class: "cus-title", "Accept your Customer Portal invitation" }
        }
    }
}

fn fail_block(error: &CustomerError, retry: Callback<()>) -> Element {
    rsx! {
        div { class: "cus-load-error",
            p { class: "cus-error", role: "alert", "{error_line(error)}" }
            if retryable(error) {
                button {
                    class: "cus-btn cus-btn-ghost",
                    type: "button",
                    onclick: move |_| retry.call(()),
                    "Try again"
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn PortalEnrollForm(port: Arc<dyn PortalEnrollPort>, token: String) -> Element {
    let mut name = use_signal(String::new);
    let mut password = use_signal(String::new);
    let mut signup_intent = use_signal(|| None::<SignupIntent>);
    let mut accept_intent = use_signal(|| None::<AcceptIntent>);
    let mut signup_local = use_signal(|| None::<CustomerError>);
    let mut accept_local = use_signal(|| None::<CustomerError>);
    let signup_first = port.clone();
    let signup_submit = use_resource(move || {
        let p = signup_first.clone();
        async move {
            match signup_intent.read().clone() {
                None => Ok(None),
                Some(current) => {
                    let outcome = p
                        .signup(&current.token, &current.name, &current.password, &current.key)
                        .await?;
                    Ok(Some(outcome))
                }
            }
        }
    });
    let accept_first = port.clone();
    let accept_submit = use_resource(move || {
        let p = accept_first.clone();
        async move {
            match accept_intent.read().clone() {
                None => Ok(None),
                Some(current) => {
                    let outcome = p.accept(&current.token, &current.key).await?;
                    Ok(Some(outcome))
                }
            }
        }
    });
    let signup_view = signup_view_for(
        signup_intent.read().as_ref(),
        signup_submit.read().as_ref(),
    );
    let accept_view = accept_view_for(
        accept_intent.read().as_ref(),
        accept_submit.read().as_ref(),
    );
    let name_error = signup_name_error(&name.read());
    let password_error = signup_password_error(&password.read());
    let armed = valid_signup_inputs(&token, &name.read(), &password.read());
    let token_for_signup = token.clone();
    let signup_handle = signup_submit;
    let on_signup = Callback::new(move |_: ()| {
        let candidate_token = token_for_signup.clone();
        let candidate_name = name.read().trim().to_owned();
        let candidate_password = password.read().clone();
        if !valid_signup_inputs(&candidate_token, &candidate_name, &candidate_password) {
            return;
        }
        match signup_key() {
            Some(key) => {
                signup_intent.set(Some(SignupIntent {
                    token: candidate_token,
                    name: candidate_name,
                    password: candidate_password,
                    key,
                }));
                password.set(String::new());
                signup_local.set(None);
                let mut current = signup_handle;
                current.restart();
            }
            None => signup_local.set(Some(entropy_error())),
        }
    });
    let token_for_accept = token.clone();
    let accept_handle = accept_submit;
    let on_accept = Callback::new(move |_: ()| {
        if !token_ok(&token_for_accept) {
            return;
        }
        match accept_key() {
            Some(key) => {
                accept_intent.set(Some(AcceptIntent {
                    token: token_for_accept.clone(),
                    key,
                }));
                accept_local.set(None);
                let mut current = accept_handle;
                current.restart();
            }
            None => accept_local.set(Some(entropy_error())),
        }
    });
    let retry_signup = Callback::new(move |_: ()| {
        let mut current = signup_submit;
        current.restart();
    });
    let retry_accept = Callback::new(move |_: ()| {
        let mut current = accept_submit;
        current.restart();
    });
    let signup_local_error = signup_local.read().clone();
    let accept_local_error = accept_local.read().clone();
    rsx! {
        div { class: "cus-root",
            style { "{CSS}" }
            {enroll_head()}
            if token.is_empty() {
                div { class: "cus-empty", role: "alert",
                    p { class: "cus-empty-title", "Invitation link required" }
                    p { class: "cus-muted", "Open the complete invitation link from your email, then continue here. The link is removed from the address bar after it is read." }
                }
            } else {
                p { class: "cus-muted", "This invitation is for one approved customer document. Verify the invited email address, then accept it while signed in to that exact account." }
                section { class: "cus-card", aria_label: "Create the invited account",
                    h2 { class: "cus-h2", "Create the invited account" }
                    match &signup_view {
                        SignupView::Created(created) => rsx! {
                            div { class: "cus-ack", role: "status",
                                p { class: "cus-empty-title", "Account created" }
                                p { class: "cus-muted", "Check the invited email address ({created.email}) and verify your account. Then reopen this invitation link and sign in to accept it." }
                            }
                        },
                        SignupView::Sending => rsx! {
                            form {
                                onsubmit: move |event| event.prevent_default(),
                                label { class: "cus-support-label", r#for: "portal-signup-name", "Your name" }
                                input {
                                    id: "portal-signup-name",
                                    class: "cus-input",
                                    value: "",
                                    disabled: true,
                                }
                                label { class: "cus-support-label", r#for: "portal-signup-password", "Choose a password" }
                                input {
                                    id: "portal-signup-password",
                                    class: "cus-input",
                                    type: "password",
                                    value: "",
                                    disabled: true,
                                }
                                div { class: "cus-ack-actions",
                                    button {
                                        class: "cus-btn",
                                        type: "button",
                                        disabled: true,
                                        "Sending verification…"
                                    }
                                }
                            }
                        },
                        SignupView::Idle | SignupView::Failed(_) => rsx! {
                            p { class: "cus-muted", "The account email is fixed to the address that received this invitation. After email verification, reopen the invitation and sign in before accepting." }
                            if let Some(error) = &signup_local_error {
                                {fail_block(error, retry_signup)}
                            }
                            if let SignupView::Failed(error) = &signup_view {
                                {fail_block(error, retry_signup)}
                            }
                            form {
                                onsubmit: move |event| event.prevent_default(),
                                label { class: "cus-support-label", r#for: "portal-signup-name", "Your name" }
                                input {
                                    id: "portal-signup-name",
                                    class: "cus-input",
                                    autocomplete: "name",
                                    maxlength: "100",
                                    value: "{name.read()}",
                                    oninput: move |event| name.set(event.value()),
                                }
                                if let Some(message) = &name_error {
                                    if !name.read().trim().is_empty() {
                                        p { class: "cus-error", role: "alert", "{message}" }
                                    }
                                }
                                label { class: "cus-support-label", r#for: "portal-signup-password", "Choose a password" }
                                input {
                                    id: "portal-signup-password",
                                    class: "cus-input",
                                    type: "password",
                                    autocomplete: "new-password",
                                    value: "{password.read()}",
                                    oninput: move |event| password.set(event.value()),
                                }
                                if let Some(message) = &password_error {
                                    if !password.read().is_empty() {
                                        p { class: "cus-error", role: "alert", "{message}" }
                                    }
                                }
                                div { class: "cus-ack-actions",
                                    button {
                                        class: "cus-btn",
                                        type: "button",
                                        disabled: !armed,
                                        onclick: move |_| on_signup.call(()),
                                        "Create invited account"
                                    }
                                }
                            }
                        },
                    }
                }
                section { class: "cus-card", aria_label: "Already have an account",
                    h2 { class: "cus-h2", "Already have an account?" }
                    match &accept_view {
                        AcceptView::Accepted(accepted) => rsx! {
                            div { class: "cus-ack", role: "status",
                                p { class: "cus-empty-title", "Invitation accepted" }
                                p { class: "cus-muted", "You can now open the Customer Portal for this approved document." }
                                if let Some(url) = &accepted.portal_url {
                                    div { class: "cus-ack-actions",
                                        a { class: "cus-btn", href: "{url}", "Open Customer Portal" }
                                    }
                                }
                            }
                        },
                        AcceptView::Sending => rsx! {
                            p { class: "cus-muted", "Sign in with the invited email address, then accept this invitation." }
                            div { class: "cus-ack-actions",
                                button {
                                    class: "cus-btn",
                                    type: "button",
                                    disabled: true,
                                    "Accepting…"
                                }
                            }
                        },
                        AcceptView::Idle | AcceptView::Failed(_) => rsx! {
                            p { class: "cus-muted", "Sign in with the invited email address, then accept this invitation." }
                            if let Some(error) = &accept_local_error {
                                {fail_block(error, retry_accept)}
                            }
                            if let AcceptView::Failed(error) = &accept_view {
                                {fail_block(error, retry_accept)}
                            }
                            div { class: "cus-ack-actions",
                                button {
                                    class: "cus-btn",
                                    type: "button",
                                    disabled: !token_ok(&token),
                                    onclick: move |_| on_accept.call(()),
                                    "Accept while signed in"
                                }
                            }
                        },
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn intents_keep_credentials_out_of_debug() {
        let signup = SignupIntent {
            token: "enroll-secret".into(),
            name: "Ada".into(),
            password: "password-secret".into(),
            key: "key-secret".into(),
        };
        let rendered = format!("{signup:?}");
        assert!(!rendered.contains("enroll-secret"), "{rendered}");
        assert!(!rendered.contains("password-secret"), "{rendered}");
        assert!(!rendered.contains("key-secret"), "{rendered}");
        let accept = AcceptIntent {
            token: "enroll-secret".into(),
            key: "key-secret".into(),
        };
        let rendered = format!("{accept:?}");
        assert!(!rendered.contains("enroll-secret"), "{rendered}");
        assert!(!rendered.contains("key-secret"), "{rendered}");
        assert_eq!(signup.token, "enroll-secret");
        assert_eq!(accept.token, "enroll-secret");
    }

    #[derive(Clone)]
    struct Rec {
        status: u16,
        body: String,
        calls: Arc<std::sync::Mutex<Vec<(String, Vec<(String, String)>)>>>,
    }

    impl Rec {
        fn new(body: &str) -> Self {
            Self {
                status: 200,
                body: body.to_owned(),
                calls: Arc::new(std::sync::Mutex::new(Vec::new())),
            }
        }

        fn calls(&self) -> Vec<(String, Vec<(String, String)>)> {
            self.calls.lock().expect("calls").clone()
        }
    }

    impl erpx_client::Transport for Rec {
        fn get(
            &self,
            _url: &str,
            _headers: &[(String, String)],
        ) -> Result<erpx_client::TransportResponse, String> {
            Err("unused".into())
        }

        fn post(
            &self,
            url: &str,
            headers: &[(String, String)],
            _body: &str,
        ) -> Result<erpx_client::TransportResponse, String> {
            self.calls
                .lock()
                .expect("calls")
                .push((url.to_owned(), headers.to_vec()));
            Ok(erpx_client::TransportResponse {
                status: self.status,
                body: self.body.clone(),
            })
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<erpx_client::TransportResponse, String> {
            Err("unused".into())
        }
    }

    fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
        headers
            .iter()
            .find(|(entry, _)| entry.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    fn header_count(headers: &[(String, String)], name: &str) -> usize {
        headers
            .iter()
            .filter(|(entry, _)| entry.eq_ignore_ascii_case(name))
            .count()
    }

    fn stale_port(rec: Rec) -> HttpPortalEnrollPort<Rec> {
        HttpPortalEnrollPort::new(
            "https://account.example.test/",
            vec![
                (
                    "cookie".to_owned(),
                    "erpx-account.session_token=session-secret".to_owned(),
                ),
                ("authorization".to_owned(), "Bearer secret".to_owned()),
                ("host".to_owned(), "stale.example.test".to_owned()),
                ("origin".to_owned(), "https://evil.example.test".to_owned()),
                ("x-erpx-context-company".to_owned(), "co1".to_owned()),
            ],
            rec,
        )
    }

    #[test]
    fn new_canonicalizes_enroll_origin_and_headers() {
        let key = "penroll0123456789abcdef0123456789abcdef";
        let rec = Rec::new(
            r#"{"token":null,"user":{"id":"u1","name":"Ada","email":"ada@example.test","emailVerified":false,"image":null,"createdAt":"2026-01-01T00:00:00.000Z","updatedAt":"2026-01-01T00:00:00.000Z"}}"#,
        );
        let created = stale_port(rec.clone())
            .signup_sync("invite-secret", "Ada", "password-password", key)
            .expect("signup");
        assert_eq!(created.email, "ada@example.test");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(
            calls[0].0,
            "https://account.example.test/api/customer-portal/enroll"
        );
        assert!(!calls[0].0.contains("invite-secret"));
        assert_eq!(header(&calls[0].1, "cookie"), None);
        assert_eq!(header(&calls[0].1, "authorization"), None);
        assert_eq!(header(&calls[0].1, "x-erpx-context-company"), None);
        assert_eq!(header_count(&calls[0].1, "origin"), 1);
        assert_eq!(
            header(&calls[0].1, "origin"),
            Some("https://account.example.test")
        );
        assert_eq!(header_count(&calls[0].1, "host"), 1);
        assert_eq!(header(&calls[0].1, "host"), Some("account.example.test"));
        assert_eq!(header(&calls[0].1, "content-type"), Some("application/json"));
        assert_eq!(header(&calls[0].1, "idempotency-key"), Some(key));

        let rec = Rec::new(
            r#"{"data":{"bindingId":"bind-1","holdingSlug":"acme","accepted":true,"portalUrl":"/customer-portal/acme"}}"#,
        );
        let accepted = stale_port(rec.clone())
            .accept_sync("invite-secret", key)
            .expect("accept");
        assert_eq!(accepted.portal_url.as_deref(), Some("/customer-portal/acme"));
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(
            header(&calls[0].1, "cookie"),
            Some("erpx-account.session_token=session-secret")
        );
        assert_eq!(header(&calls[0].1, "authorization"), None);
        assert_eq!(header_count(&calls[0].1, "origin"), 1);
        assert_eq!(
            header(&calls[0].1, "origin"),
            Some("https://account.example.test")
        );
        assert_eq!(header(&calls[0].1, "host"), Some("account.example.test"));
    }

    #[test]
    fn new_with_invalid_base_fails_closed_without_call() {
        let key = "penroll0123456789abcdef0123456789abcdef";
        let want = CustomerError::Invalid("portal address is required".into());
        for base in [
            "",
            "not-a-url",
            "http://account.example.test",
            "https://account.example.test/path",
            "https://account.example.test?x=1",
        ] {
            let rec = Rec::new("{}");
            let port = HttpPortalEnrollPort::new(base, Vec::new(), rec.clone());
            assert_eq!(
                port.signup_sync("invite-secret", "Ada", "password-password", key),
                Err(want.clone()),
                "{base}"
            );
            assert_eq!(
                port.accept_sync("invite-secret", key),
                Err(want.clone()),
                "{base}"
            );
            assert!(rec.calls().is_empty(), "{base}");
        }
    }
}
