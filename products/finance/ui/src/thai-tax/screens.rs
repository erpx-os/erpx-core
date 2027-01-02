use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{
    Access, FinancePort, ThaiDocumentDetail, ThaiDocumentEvent, ThaiDocumentItem,
    ThaiDocumentParty,
};

use super::{
    AppPort, CSS, View, ctx_scope, fail_block, head, not_found, record_section, thb, view,
};

pub fn thai_document_denied_note(access: &Access) -> Option<String> {
    if access.read {
        None
    } else {
        Some("Your role cannot view Thai tax documents.".to_owned())
    }
}

pub fn thai_document_is(detail: &ThaiDocumentDetail, id: &str) -> bool {
    detail.document.id == id.trim()
}

pub fn thai_document_party_line(party: &ThaiDocumentParty) -> String {
    format!("{} \u{00b7} {}", party.legal_name, party.tax_id)
}

pub fn thai_document_item_line(item: &ThaiDocumentItem) -> String {
    format!(
        "{} \u{00b7} income {} \u{00b7} tax {}",
        item.description,
        thb(item.income_minor),
        thb(item.tax_minor)
    )
}

pub fn thai_document_event_line(event: &ThaiDocumentEvent) -> String {
    match &event.replacement_document_id {
        Some(replacement) => format!(
            "{} \u{00b7} {} \u{00b7} replacement {}",
            event.action, event.reason, replacement
        ),
        None => format!("{} \u{00b7} {}", event.action, event.reason),
    }
}

#[allow(non_snake_case)]
pub fn ThaiDocumentRecord(
    port: Arc<dyn FinancePort>,
    holding_slug: String,
    id: String,
) -> Element {
    let scope = ctx_scope(&holding_slug, Arc::as_ptr(&port) as *const () as usize, &id);
    rsx! {
        div { key: "{scope}",
            ThaiDocumentRecordBodyView { port: AppPort(port), holding_slug: holding_slug, id: id }
        }
    }
}

#[component]
fn ThaiDocumentRecordBodyView(port: AppPort, holding_slug: String, id: String) -> Element {
    ThaiDocumentRecordBody(port.0, holding_slug, id)
}

#[allow(non_snake_case)]
fn ThaiDocumentRecordBody(port: Arc<dyn FinancePort>, holding_slug: String, id: String) -> Element {
    let first = port.clone();
    let want = id.trim().to_owned();
    let detail_res = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move {
            if want.is_empty() {
                Ok(None)
            } else {
                p.get_thai_document_detail(&want).await
            }
        }
    });
    let got = detail_res.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = detail_res;
        r.restart();
    });
    rsx! {
        div { class: "fin-root",
            style { "{CSS}" }
            {head("Thai tax document", &holding_slug)}
            section { class: "fin-card", aria_label: "Thai tax document record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "fin-muted", "Loading\u{2026}" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(detail)) => match (thai_document_is(detail, &id), thai_document_denied_note(&detail.access)) {
                        (false, _) => rsx! {
                            p { class: "fin-muted", role: "status", aria_live: "polite", "Loading\u{2026}" }
                        },
                        (true, Some(note)) => rsx! { p { class: "fin-error", role: "alert", "{note}" } },
                        (true, None) => rsx! { {ThaiDocumentDetailView(detail.clone())} },
                    },
                    View::Ready(None) => not_found("Thai tax document not found"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
fn ThaiDocumentDetailView(detail: ThaiDocumentDetail) -> Element {
    let document = &detail.document;
    let snapshot = &detail.snapshot;
    let kind_line = match &snapshot.form_kind {
        Some(form) => format!("{} \u{00b7} {} \u{00b7} retained edition {}", snapshot.kind, form, document.edition),
        None => format!("{} \u{00b7} retained edition {}", snapshot.kind, document.edition),
    };
    let issued_line = match &snapshot.payment_date {
        Some(paid) => format!("Issued {} \u{00b7} paid {}", snapshot.issue_date, paid),
        None => format!("Issued {}", snapshot.issue_date),
    };
    let reason_line = (!snapshot.reason.trim().is_empty())
        .then(|| format!("Reason \u{00b7} {}", snapshot.reason));
    let previous_line = snapshot
        .previous_document_number
        .as_ref()
        .map(|previous| format!("Previous edition \u{00b7} {previous}"));
    let payment_line = document
        .payment_id
        .as_ref()
        .map(|payment| format!("Source payment \u{00b7} {payment}"));
    let invoice_line = document
        .invoice_id
        .as_ref()
        .map(|invoice| format!("Source invoice \u{00b7} {invoice}"));
    rsx! {
        div {
            h2 { class: "fin-h2", "{document.document_number}" }
            p { class: "fin-muted", "{kind_line}" }
            p { class: "fin-muted", key: "payer", "Payer \u{00b7} {thai_document_party_line(&snapshot.payer)}" }
            p { class: "fin-muted", key: "payee", "Payee \u{00b7} {thai_document_party_line(&snapshot.payee)}" }
            p { class: "fin-muted", key: "issued", "{issued_line}" }
            p { class: "fin-muted", key: "totals", "Income {thb(snapshot.income_minor)} \u{00b7} tax {thb(snapshot.tax_minor)} \u{00b7} gross source {thb(snapshot.gross_minor)}" }
            if reason_line.is_some() {
                p { class: "fin-muted", "{reason_line.as_deref().unwrap_or_default()}" }
            }
            if previous_line.is_some() {
                p { class: "fin-muted", "{previous_line.as_deref().unwrap_or_default()}" }
            }
            if payment_line.is_some() {
                p { class: "fin-muted", "{payment_line.as_deref().unwrap_or_default()}" }
            }
            if invoice_line.is_some() {
                p { class: "fin-muted", "{invoice_line.as_deref().unwrap_or_default()}" }
            }
            p { class: "fin-muted", key: "sha256", "SHA256 {document.export_sha256}" }
            h2 { class: "fin-h2", "Items" }
            if snapshot.items.is_empty() {
                p { class: "fin-muted", "No items were retained on this document." }
            }
            for (index, item) in snapshot.items.clone().into_iter().enumerate() {
                p { class: "fin-muted", key: "{index}", "{thai_document_item_line(&item)}" }
            }
            h2 { class: "fin-h2", "Document history" }
            if detail.events.is_empty() {
                p { class: "fin-muted", "No history was retained for this document." }
            }
            for event in detail.events.clone() {
                p { class: "fin-muted", key: "{event.id}", "{thai_document_event_line(&event)}" }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn ThaiDocumentRecordSection(
    port: Arc<dyn FinancePort>,
    holding_slug: String,
    id: String,
    section: Option<String>,
) -> Element {
    if record_section(section.as_deref()).is_none() {
        rsx! {
            div { class: "fin-root",
                style { "{CSS}" }
                {head("Thai tax document", &holding_slug)}
                section { class: "fin-card", aria_label: "Thai tax document record",
                    {not_found("Thai tax document not found")}
                }
            }
        }
    } else {
        ThaiDocumentRecord(port, holding_slug, id)
    }
}

#[allow(non_snake_case)]
pub fn ThaiDocumentRecordPane(
    port: Arc<dyn FinancePort>,
    holding_slug: String,
    id: String,
) -> Element {
    ThaiDocumentRecord(port, holding_slug, id)
}

#[allow(non_snake_case)]
pub fn ThaiDocumentRecordPaneSection(
    port: Arc<dyn FinancePort>,
    holding_slug: String,
    id: String,
    section: Option<String>,
) -> Element {
    if record_section(section.as_deref()).is_none() {
        rsx! {
            div { class: "fin-root",
                style { "{CSS}" }
                {head("Thai tax document", &holding_slug)}
                section { class: "fin-card", aria_label: "Thai tax document record",
                    {not_found("Thai tax document not found")}
                }
            }
        }
    } else {
        ThaiDocumentRecordPane(port, holding_slug, id)
    }
}

#[allow(non_snake_case)]
pub fn ThaiTax(port: Arc<dyn FinancePort>, holding_slug: String) -> Element {
    let scope = ctx_scope(&holding_slug, Arc::as_ptr(&port) as *const () as usize, "");
    rsx! {
        div { key: "{scope}",
            ThaiTaxBodyView { port: AppPort(port), holding_slug: holding_slug }
        }
    }
}

#[component]
fn ThaiTaxBodyView(port: AppPort, holding_slug: String) -> Element {
    ThaiTaxBody(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn ThaiTaxBody(port: Arc<dyn FinancePort>, holding_slug: String) -> Element {
    let first = port.clone();
    let identities_res = use_resource(move || {
        let p = first.clone();
        async move { p.get_thai_tax_identity_workspace().await }
    });
    let second = port.clone();
    let withholding_res = use_resource(move || {
        let p = second.clone();
        async move { p.get_withholding_workspace(None).await }
    });
    let identities_got = identities_res.read();
    let withholding_got = withholding_res.read();
    let retry = Callback::new(move |_: ()| {
        let mut a = identities_res;
        a.restart();
        let mut b = withholding_res;
        b.restart();
    });
    rsx! {
        div { class: "fin-root",
            style { "{CSS}" }
            {head("Thai statutory identities", &holding_slug)}
            section { class: "fin-card", aria_label: "Thai statutory identities",
                match view((*identities_got).as_ref()) {
                    View::Wait => rsx! { p { class: "fin-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(identities) => {
                        if !identities.access.read {
                            rsx! { p { class: "fin-error", role: "alert", "Your role cannot view Thai tax identities." } }
                        } else {
                            rsx! {
                                if identities.identities.is_empty() {
                                    p { class: "fin-muted", "No Thai tax identities yet." }
                                }
                                for identity in &identities.identities {
                                    p { class: "fin-muted", key: "{identity.id}",
                                        "{identity.legal_name} · {identity.tax_id} · {identity.status}"
                                    }
                                }
                                match view((*withholding_got).as_ref()) {
                                    View::Wait => rsx! { p { class: "fin-muted", "Loading…" } },
                                    View::Fail(error) => fail_block(error, retry),
                                    View::Ready(withholding) => {
                                        if !withholding.access.read {
                                            rsx! { p { class: "fin-error", role: "alert", "Your role cannot view supplier withholding." } }
                                        } else {
                                            rsx! {
                                                h2 { class: "fin-h2", "Supplier withholding work" }
                                                if withholding.assessments.is_empty() {
                                                    p { class: "fin-muted", "No withholding assessments." }
                                                }
                                                for assessment in &withholding.assessments {
                                                    p { class: "fin-muted", key: "{assessment.id}",
                                                        "{assessment.payment_number} · {assessment.status} · {assessment.form_kind}"
                                                    }
                                                }
                                                h2 { class: "fin-h2", "Retained issued documents" }
                                                if withholding.documents.is_empty() {
                                                    p { class: "fin-muted", "No Thai tax documents have been issued in this Company." }
                                                }
                                                for document in &withholding.documents {
                                                    p { class: "fin-muted", key: "{document.id}",
                                                        "{document.document_number} · {document.issue_date} · edition {document.edition}"
                                                    }
                                                }
                                            }
                                        }
                                    },
                                }
                            }
                        }
                    },
                }
            }
        }
    }
}

#[cfg(test)]
mod thai_document_tests {
    use super::*;

    #[test]
    fn thai_document_denial_matches_read_access_and_section_guard() {
        let mut denied = Access::none();
        denied.read = false;
        assert_eq!(
            thai_document_denied_note(&denied).as_deref(),
            Some("Your role cannot view Thai tax documents.")
        );
        denied.read = true;
        assert_eq!(thai_document_denied_note(&denied), None);
        assert_eq!(record_section(None), Some("overview"));
        assert_eq!(record_section(Some("overview")), Some("overview"));
        assert_eq!(record_section(Some("history")), None);
    }

    #[test]
    fn thai_document_lines_bind_party_items_history_and_identity() {
        let payer = ThaiDocumentParty {
            id: "party-payer".to_owned(),
            legal_name: "Payer Co., Ltd.".to_owned(),
            tax_id: "0105559000001".to_owned(),
            address: "Bangkok".to_owned(),
            branch_code: "00000".to_owned(),
            signer_name: None,
        };
        assert_eq!(thai_document_party_line(&payer), "Payer Co., Ltd. \u{00b7} 0105559000001");
        let item = ThaiDocumentItem {
            description: "Service fee".to_owned(),
            quantity: None,
            unit_price_minor: None,
            income_minor: 100000,
            tax_minor: 7000,
            section: None,
            category: None,
            rate_bps: None,
        };
        assert_eq!(
            thai_document_item_line(&item),
            "Service fee \u{00b7} income 1,000.00 THB \u{00b7} tax 70.00 THB"
        );
        let event = ThaiDocumentEvent {
            id: "event-1".to_owned(),
            company_id: "company-1".to_owned(),
            document_id: "doc-1".to_owned(),
            action: "issued".to_owned(),
            replacement_document_id: Some("doc-2".to_owned()),
            reason: "first issue".to_owned(),
            actor_id: "user-1".to_owned(),
            created_at: 0,
        };
        assert_eq!(
            thai_document_event_line(&event),
            "issued \u{00b7} first issue \u{00b7} replacement doc-2"
        );
        let detail = ThaiDocumentDetail {
            document: crate::port::ThaiDocument {
                id: "doc-1".to_owned(),
                company_id: "company-1".to_owned(),
                kind: "withholding_certificate".to_owned(),
                document_number: "WT-2026-1".to_owned(),
                issue_date: "2026-09-30".to_owned(),
                payment_id: None,
                invoice_id: None,
                assessment_id: None,
                previous_document_id: None,
                edition: 1,
                payer_identity_id: "identity-payer".to_owned(),
                payee_identity_id: "identity-payee".to_owned(),
                source_fingerprint: "fingerprint".to_owned(),
                export_sha256: "0".repeat(64),
                reason: String::new(),
                issued_by: "user-1".to_owned(),
                created_at: 0,
            },
            snapshot: crate::port::ThaiDocumentSnapshot {
                kind: "withholding_certificate".to_owned(),
                document_number: "WT-2026-1".to_owned(),
                issue_date: "2026-09-30".to_owned(),
                payment_date: None,
                form_kind: Some("50".to_owned()),
                payer: payer.clone(),
                payee: payer,
                income_minor: 100000,
                tax_minor: 7000,
                gross_minor: 107000,
                items: vec![item],
                edition: 1,
                reason: String::new(),
                previous_document_number: None,
            },
            source_party_id: None,
            events: vec![event],
            changes: Vec::new(),
            identities: Vec::new(),
            access: Access::none(),
            viewer_id: None,
        };
        assert!(thai_document_is(&detail, " doc-1 "));
        assert!(!thai_document_is(&detail, "doc-2"));
    }
}
