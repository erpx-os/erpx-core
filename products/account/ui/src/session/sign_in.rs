use std::sync::Arc;
use dioxus::prelude::*;

use crate::port::{
    AccountError, AccountPort, SignInInput, SignedUser, valid_return_path,
};
use crate::shared::{
    retryable, clears_attempt, CSS, SECURE_KEY_TEXT, mint_key, sign_in_issue,
    sign_in_error_line, head,
};

pub fn signed_in_line(user: &SignedUser) -> String {
    format!("Signed in as {}.", user.name)
}

pub fn continue_href(next: Option<&str>) -> String {
    match next {
        Some(value) if valid_return_path(value) => value.to_owned(),
        _ => "/".to_owned(),
    }
}

pub fn continue_label(href: &str) -> &'static str {
    if href == "/" {
        "Open workspace"
    } else {
        "Continue"
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct SignInAttempt {
    input: SignInInput,
}

#[allow(non_snake_case)]
pub fn SignInRecord(
    port: Arc<dyn AccountPort>,
    callback_url: Option<String>,
    revision: Option<i64>,
) -> Element {
    let live = use_signal(|| port.clone());
    let attempt = use_signal(|| None::<SignInAttempt>);
    let failed = use_signal(|| None::<AccountError>);
    let user = use_signal(|| None::<SignedUser>);
    let email = use_signal(String::new);
    let password = use_signal(String::new);
    let remember = use_signal(|| true);
    if !Arc::ptr_eq(&live.read(), &port) {
        let mut l = live;
        l.set(port.clone());
        let mut a = attempt;
        a.set(None);
        let mut f = failed;
        f.set(None);
        let mut u = user;
        u.set(None);
        let mut m = email;
        m.set(String::new());
        let mut pw = password;
        pw.set(String::new());
    }
    let write = use_resource(move || {
        let p = live.read().clone();
        async move {
            let outcome = match attempt.read().clone() {
                Some(current) => Some((
                    current.input.key.clone(),
                    p.sign_in_email(&current.input).await,
                )),
                None => None,
            };
            (p, outcome)
        }
    });
    use_effect(move || {
        let Some(current) = attempt.read().clone() else {
            return;
        };
        let outcome = (*write.read())
            .clone()
            .filter(|pair| Arc::ptr_eq(&pair.0, &live.read()));
        let Some((_, Some((came_key, result)))) = outcome else {
            return;
        };
        if came_key != current.input.key {
            return;
        }
        match result {
            Ok(signed) => {
                let mut a = attempt;
                a.set(None);
                let mut u = user;
                u.set(Some(signed));
                let mut f = failed;
                f.set(None);
            }
            Err(error) => {
                if clears_attempt(&error) || matches!(error, AccountError::Unauthorized) {
                    let mut a = attempt;
                    a.set(None);
                }
                let mut f = failed;
                f.set(Some(error));
            }
        }
    });
    let failed_now = failed.read().clone();
    let busy = attempt.read().is_some() && failed_now.is_none();
    let held = attempt.read().is_some() && failed_now.as_ref().is_some_and(retryable);
    let user_now = user.read().clone();
    let email_now = email.read().clone();
    let password_now = password.read().clone();
    let remember_now = remember.read().clone();
    let submit_callback = callback_url.clone();
    let submit = Callback::new(move |_: ()| {
        if user.read().clone().is_some() || attempt.read().is_some() {
            return;
        }
        let current_email = email.read().clone();
        let current_password = password.read().clone();
        if let Some(message) = sign_in_issue(&current_email, &current_password) {
            let mut f = failed;
            f.set(Some(AccountError::Invalid(message)));
            return;
        }
        if revision.is_some_and(|value| !(0..=9_007_199_254_740_991).contains(&value)) {
            let mut f = failed;
            f.set(Some(AccountError::Invalid(
                "Review your current saved accounts.".to_owned(),
            )));
            return;
        }
        let Some(key) = mint_key("account-sign-in", &[&current_email]) else {
            let mut f = failed;
            f.set(Some(AccountError::Unavailable(SECURE_KEY_TEXT.to_owned())));
            return;
        };
        let mut a = attempt;
        a.set(Some(SignInAttempt {
            input: SignInInput {
                email: current_email,
                password: current_password,
                revision,
                callback_url: submit_callback.clone(),
                remember_me: Some(remember.read().clone()),
                key,
            },
        }));
        let mut f = failed;
        f.set(None);
    });
    let retry_write = Callback::new(move |_: ()| {
        let mut w = write;
        w.restart();
    });
    let continue_target = continue_href(callback_url.as_deref());
    let continue_text = continue_label(&continue_target);
    rsx! {
        div { class: "acc-root",
            style { "{CSS}" }
            {head("Sign in")}
            section { class: "acc-card", aria_label: "Sign in",
                if let Some(signed) = &user_now {
                    p { class: "acc-muted", role: "status", "{signed_in_line(signed)}" }
                    div { class: "acc-tools",
                        a { class: "acc-btn acc-btn-ghost", href: "{continue_target}", "{continue_text}" }
                    }
                } else {
                    p { class: "acc-muted",
                        "Enter your email and password to continue."
                    }
                    label { class: "acc-label", r#for: "acc-signin-email", "Email" }
                    input {
                        id: "acc-signin-email",
                        class: "acc-input",
                        r#type: "email",
                        autocomplete: "email",
                        maxlength: "320",
                        required: true,
                        disabled: busy || held,
                        value: "{email_now}",
                        aria_label: "Email",
                        oninput: move |e| {
                            let mut m = email;
                            m.set(e.value());
                            let mut f = failed;
                            f.set(None);
                        },
                        onkeydown: move |e| {
                            if e.key() == Key::Named(NamedKey::Enter) {
                                e.prevent_default();
                                submit.call(());
                            }
                        },
                    }
                    label { class: "acc-label", r#for: "acc-signin-password", "Password" }
                    input {
                        id: "acc-signin-password",
                        class: "acc-input",
                        r#type: "password",
                        autocomplete: "current-password",
                        maxlength: "128",
                        required: true,
                        disabled: busy || held,
                        value: "{password_now}",
                        aria_label: "Password",
                        oninput: move |e| {
                            let mut p = password;
                            p.set(e.value());
                            let mut f = failed;
                            f.set(None);
                        },
                        onkeydown: move |e| {
                            if e.key() == Key::Named(NamedKey::Enter) {
                                e.prevent_default();
                                submit.call(());
                            }
                        },
                    }
                    label { class: "acc-label", r#for: "acc-signin-remember", "Remember me" }
                    input {
                        id: "acc-signin-remember",
                        class: "acc-check",
                        r#type: "checkbox",
                        checked: remember_now,
                        disabled: busy || held,
                        aria_label: "Remember me",
                        onchange: move |_| {
                            let next = !remember.read().clone();
                            let mut r = remember;
                            r.set(next);
                            let mut f = failed;
                            f.set(None);
                        },
                    }
                    div { class: "acc-tools",
                        button {
                            class: "acc-btn",
                            disabled: busy || held,
                            onclick: move |_| submit.call(()),
                            "Sign in"
                        }
                        if held {
                            button {
                                class: "acc-btn acc-btn-ghost",
                                onclick: move |_| retry_write.call(()),
                                "Retry sign-in"
                            }
                        }
                    }
                    if busy {
                        p { class: "acc-muted", role: "status", "Working…" }
                    }
                    if let Some(error) = &failed_now {
                        p { class: "acc-error", role: "alert", "{sign_in_error_line(error)}" }
                    }
                    div { class: "acc-tools",
                        a { class: "acc-btn acc-btn-ghost", href: "/forgot-password", "Forgot password" }
                        a { class: "acc-btn acc-btn-ghost", href: "/verify-email", "Verify email" }
                        a { class: "acc-btn acc-btn-ghost", href: "/signup", "Create account" }
                    }
                }
            }
        }
    }
}

