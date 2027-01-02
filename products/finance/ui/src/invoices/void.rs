use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{FinanceError, FinancePort, InvoiceDetail, Voided, command_key};

use super::error_line;

#[derive(Clone)]
pub(super) struct VoidPort(pub(super) Arc<dyn FinancePort>);

impl PartialEq for VoidPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

fn void_shape(detail: &InvoiceDetail) -> bool {
    detail.invoice.state == "draft"
        && (1..=9_007_199_254_740_990).contains(&detail.version)
        && detail.kind == "receivable"
        && detail.source_type == "standalone"
}

pub fn can_void(detail: &InvoiceDetail) -> bool {
    void_shape(detail) && detail.access.can_write()
}

pub fn void_note(detail: &InvoiceDetail) -> Option<String> {
    if detail.invoice.state == "voided" {
        Some("This invoice was voided.".to_owned())
    } else if void_shape(detail) && !detail.access.can_write() {
        Some(
            "Your role can view this invoice but cannot void it. Voiding needs the finance.write permission."
                .to_owned(),
        )
    } else if detail.invoice.state == "draft" && !can_void(detail) {
        Some("Only standalone draft sales invoices can be voided here.".to_owned())
    } else {
        None
    }
}

pub fn void_notice(voided: &Voided) -> String {
    format!(
        "Voided — server confirms {} (version {}).",
        voided.status, voided.version
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Attempt {
    id: String,
    version: i64,
    key: String,
}

#[component]
pub(super) fn InvoiceVoidView(
    port: VoidPort,
    detail: InvoiceDetail,
    done: Callback<()>,
) -> Element {
    InvoiceVoid(port.0, detail, done)
}

#[allow(non_snake_case)]
fn InvoiceVoid(port: Arc<dyn FinancePort>, detail: InvoiceDetail, done: Callback<()>) -> Element {
    let attempt = use_signal(|| None::<Attempt>);
    let nonce = use_signal(|| 0u64);
    let failed = use_signal(|| None::<(String, FinanceError)>);
    let notice = use_signal(|| None::<(String, String)>);
    let mut confirm = use_signal(|| false);
    let third = port.clone();
    let action = use_resource(move || {
        let p = third.clone();
        async move {
            let _run = nonce.read();
            let a = attempt.read().clone();
            match a {
                Some(a) => Some((
                    a.key.clone(),
                    p.void_invoice(&a.id, a.version, &a.key).await,
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let current = attempt.read().clone();
        let Some(current) = current else {
            return;
        };
        let outcome = (*action.read()).clone().flatten();
        let Some((came_key, result)) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        let mut a = attempt;
        a.set(None);
        match result {
            Ok(voided) => {
                let mut m = notice;
                m.set(Some((voided.id.clone(), void_notice(&voided))));
                let mut c = confirm;
                c.set(false);
                done.call(());
            }
            Err(error) => {
                let mut f = failed;
                f.set(Some((current.id, error)));
            }
        }
    });
    let current_id = detail.invoice.id.clone();
    let busy = match &*attempt.read() {
        Some(a) => a.id == current_id,
        None => false,
    };
    let fail = failed
        .read()
        .clone()
        .filter(|(id, _)| id == &current_id)
        .map(|(_, error)| error);
    let text = notice
        .read()
        .clone()
        .filter(|(id, _)| id == &current_id)
        .map(|(_, message)| message);
    let asking = *confirm.read();
    let version = detail.version;
    let submit = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        let id = current_id.clone();
        let mut a = attempt;
        a.set(Some(Attempt {
            version,
            key: command_key(&id, version),
            id,
        }));
        let mut n = nonce;
        n.set(*nonce.read() + 1);
        let mut f = failed;
        f.set(None);
        let mut m = notice;
        m.set(None);
    });
    let refresh = Callback::new(move |_: ()| {
        let mut f = failed;
        f.set(None);
        let mut c = confirm;
        c.set(false);
        done.call(());
    });
    if can_void(&detail) {
        rsx! {
            div { class: "fin-void",
                p { class: "fin-void-title", "Void this invoice" }
                if asking {
                    p { class: "fin-muted", "Voiding sets this draft to voided and clears its outstanding amount. The server checks your finance.write permission." }
                    div { class: "fin-void-actions",
                        button {
                            class: "fin-btn fin-btn-danger",
                            disabled: busy,
                            onclick: move |_| submit.call(()),
                            if busy { "Voiding…" } else { "Void invoice" }
                        }
                        button {
                            class: "fin-btn fin-btn-ghost",
                            disabled: busy,
                            onclick: move |_| confirm.set(false),
                            "Keep draft"
                        }
                    }
                } else {
                    button {
                        class: "fin-btn fin-btn-danger",
                        disabled: busy,
                        onclick: move |_| confirm.set(true),
                        "Void invoice"
                    }
                }
                if busy {
                    p { class: "fin-muted", role: "status", aria_live: "polite", "Sending void request…" }
                }
                if let Some(message) = &text {
                    p { class: "fin-balance-ok", role: "status", "{message}" }
                }
                if let Some(error) = &fail {
                    div { class: "fin-void-fail",
                        p { class: "fin-error", role: "alert", "{error_line(error)}" }
                        div { class: "fin-void-actions",
                            if *error == FinanceError::Unauthorized {
                                button {
                                    class: "fin-btn fin-btn-ghost",
                                    onclick: move |_| refresh.call(()),
                                    "Try again"
                                }
                            } else {
                                button {
                                    class: "fin-btn fin-btn-ghost",
                                    onclick: move |_| submit.call(()),
                                    "Try again"
                                }
                                button {
                                    class: "fin-btn fin-btn-ghost",
                                    onclick: move |_| refresh.call(()),
                                    "Refresh invoice"
                                }
                            }
                        }
                    }
                }
            }
        }
    } else if let Some(note) = void_note(&detail) {
        rsx! {
            div { class: "fin-void",
                p { class: "fin-muted", "{note}" }
            }
        }
    } else {
        rsx! {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::port::{Access, Invoice};

    fn detail(version: i64) -> InvoiceDetail {
        InvoiceDetail {
            invoice: Invoice {
                id: "inv1".to_owned(),
                number: "INV-1".to_owned(),
                counterparty: "Acme".to_owned(),
                total_minor: 500,
                currency: "THB".to_owned(),
                state: "draft".to_owned(),
                due_date: None,
                outstanding_minor: None,
            },
            version,
            kind: "receivable".to_owned(),
            source_type: "standalone".to_owned(),
            access: Access {
                read: true,
                write: true,
                approve: true,
                pay: false,
                role: Some("accountant".to_owned()),
            },
        }
    }

    #[test]
    fn void_version_bounds_are_inclusive() {
        assert!(can_void(&detail(1)));
        assert!(can_void(&detail(9_007_199_254_740_990)));
        assert!(!can_void(&detail(0)));
        assert!(!can_void(&detail(-1)));
        assert!(!can_void(&detail(9_007_199_254_740_991)));
    }
}
