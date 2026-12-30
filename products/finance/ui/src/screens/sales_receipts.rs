use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{FinanceError, FinancePort, SalesReceiptDetail, SalesReceiptExportData};

use super::{
    AppPort, CSS, View, ctx_scope, error_line, fail_block, head, money, not_found,
    retained_download_label, retained_download_note, sales_receipt_allocation_line,
    sales_receipt_invoice_href, sales_receipt_journal_href, sales_receipt_payment_href,
    sales_receipt_unapplied_line, sales_receipts_href, view,
};

pub(super) fn sales_receipt_export_blocked(
    want_export: bool,
    got: &Option<Result<Option<SalesReceiptExportData>, FinanceError>>,
) -> bool {
    want_export && !matches!(got, Some(Err(_)))
}

pub const SALES_RECEIPT_EXPORT_UNAVAILABLE: &str = "The retained receipt copy cannot be downloaded or printed on this connection. Open this receipt from the workspace app, then try again.";

pub const SALES_RECEIPT_PRINT_OPENING: &str = "Opening the print dialog…";

pub const SALES_RECEIPT_PRINT_REQUESTED: &str = "Print dialog requested. Confirm Print or Cancel in the browser dialog.";

fn sales_receipt_html_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

pub fn sales_receipt_export_filename(document_number: &str) -> Option<String> {
    if document_number.is_empty()
        || document_number == "."
        || document_number == ".."
        || document_number
            .chars()
            .any(|ch| ch == '/' || ch == '\\' || ch.is_control())
    {
        return None;
    }
    let filename = format!("{document_number}.html");
    if filename.len() > 255 {
        return None;
    }
    Some(filename)
}

pub fn sales_receipt_export_matches(
    detail: &SalesReceiptDetail,
    export: &SalesReceiptExportData,
) -> bool {
    !detail.document_number.is_empty()
        && export.document_number == detail.document_number
        && detail.sha256 == export.sha256
        && erpx_client::visit_download::verified(
            export.content.as_bytes(),
            export.content.len(),
            &export.sha256,
        )
        && !export.content.is_empty()
        && export.content.len() <= 10 * 1024 * 1024
        && export.content.trim_start().starts_with('<')
        && export
            .content
            .contains(&sales_receipt_html_escape(&detail.document_number))
        && sales_receipt_export_filename(&detail.document_number).is_some()
}

pub fn sales_receipt_download_script(export: &SalesReceiptExportData) -> Option<String> {
    let filename = sales_receipt_export_filename(&export.document_number)?;
    let text = serde_json::to_string(&export.content).ok()?;
    let filename = serde_json::to_string(&filename).ok()?;
    Some(format!(
        "(() => {{ const blob = new Blob([{text}], {{ type: \"text/html;charset=utf-8\" }}); const url = URL.createObjectURL(blob); const anchor = document.createElement(\"a\"); anchor.href = url; anchor.download = {filename}; document.body.appendChild(anchor); anchor.click(); anchor.remove(); setTimeout(() => URL.revokeObjectURL(url), 1000); }})();"
    ))
}

pub const SALES_RECEIPT_PRINT_CSP: &str = "default-src 'none'; script-src 'none'; style-src 'unsafe-inline'; img-src data:; font-src data:; connect-src 'none'; object-src 'none'; frame-src 'none'; form-action 'none'; base-uri 'none'";

pub(super) fn sales_receipt_print_html(content: &str) -> String {
    let meta = format!(
        "<meta http-equiv=\"Content-Security-Policy\" content=\"{SALES_RECEIPT_PRINT_CSP}\">"
    );
    let lowered = content.to_ascii_lowercase();
    for tag in ["<head", "<html"] {
        let mut from = 0;
        while let Some(found) = lowered[from..].find(tag) {
            let start = from + found;
            let after = start + tag.len();
            let boundary = lowered.as_bytes().get(after);
            if !matches!(boundary, Some(b'>' | b'/' | b' ' | b'\t' | b'\r' | b'\n')) {
                from = after;
                continue;
            }
            match content[start..].find('>') {
                Some(end) => {
                    let at = start + end + 1;
                    return format!("{}{meta}{}", &content[..at], &content[at..]);
                }
                None => break,
            }
        }
    }
    format!("{meta}{content}")
}

pub fn sales_receipt_print_script(export: &SalesReceiptExportData) -> Option<String> {
    let text = serde_json::to_string(&sales_receipt_print_html(&export.content)).ok()?;
    Some(format!(
        "await new Promise((resolve) => {{ const frame = document.createElement(\"iframe\"); frame.setAttribute(\"sandbox\", \"allow-same-origin allow-modals\"); frame.srcdoc = {text}; frame.setAttribute(\"aria-hidden\", \"true\"); frame.style.cssText = \"position:fixed;inset:0;width:100%;height:100%;border:0;opacity:0;pointer-events:none\"; let done = false; let printed = false; let cleaned = false; let win = null; let safety = null; let limit = null; const cleanup = () => {{ if (cleaned) return; cleaned = true; if (safety !== null) clearTimeout(safety); if (limit !== null) clearTimeout(limit); try {{ win?.removeEventListener(\"afterprint\", onAfterPrint); }} catch {{}} window.removeEventListener(\"afterprint\", onAfterPrint); frame.remove(); }}; const finish = (ok) => {{ if (done) return; done = true; if (safety !== null) clearTimeout(safety); if (ok) {{ if (!cleaned) limit = setTimeout(cleanup, 120000); resolve(true); return; }} cleanup(); resolve(false); }}; const onAfterPrint = () => {{ if (printed) cleanup(); }}; frame.addEventListener(\"error\", () => {{ if (!printed) finish(false); }}, {{ once: true }}); frame.addEventListener(\"load\", () => {{ if (printed || done) return; try {{ win = frame.contentWindow; if (!win || typeof win.print !== \"function\" || win.document == null) throw new Error(\"unavailable\"); win.addEventListener(\"afterprint\", onAfterPrint, {{ once: true }}); }} catch {{ finish(false); return; }} window.addEventListener(\"afterprint\", onAfterPrint, {{ once: true }}); printed = true; try {{ win.print(); }} catch {{ finish(false); return; }} finish(true); }}, {{ once: true }}); try {{ safety = setTimeout(() => finish(false), 120000); document.body.appendChild(frame); }} catch {{ finish(false); }} }});"
    ))
}

pub fn sales_receipt_download_supported() -> bool {
    cfg!(target_arch = "wasm32")
        || cfg!(all(not(target_arch = "wasm32"), target_os = "macos"))
}

pub fn sales_receipt_print_supported() -> bool {
    cfg!(target_arch = "wasm32")
}

#[cfg(target_arch = "wasm32")]
fn save_sales_receipt_download(export: &SalesReceiptExportData) -> Option<String> {
    let script = sales_receipt_download_script(export)?;
    document::eval(&script);
    Some(String::new())
}

#[cfg(all(not(target_arch = "wasm32"), target_os = "macos"))]
fn save_sales_receipt_download(export: &SalesReceiptExportData) -> Option<String> {
    let name = sales_receipt_export_filename(&export.document_number)?;
    erpx_client::visit_download::save_bytes(&name, export.content.as_bytes())
}

#[cfg(all(not(target_arch = "wasm32"), not(target_os = "macos")))]
fn save_sales_receipt_download(_export: &SalesReceiptExportData) -> Option<String> {
    None
}

#[cfg(target_arch = "wasm32")]
async fn print_sales_receipt(export: &SalesReceiptExportData) -> bool {
    let Some(script) = sales_receipt_print_script(export) else {
        return false;
    };
    matches!(document::eval(&script).join::<bool>().await, Ok(true))
}

#[cfg(not(target_arch = "wasm32"))]
async fn print_sales_receipt(_export: &SalesReceiptExportData) -> bool {
    false
}

#[allow(non_snake_case)]
pub fn SalesReceiptRecord(
    port: Arc<dyn FinancePort>,
    holding_slug: String,
    id: String,
) -> Element {
    let scope = ctx_scope(&holding_slug, Arc::as_ptr(&port) as *const () as usize, &id);
    rsx! {
        div { key: "{scope}",
            SalesReceiptRecordBodyView { port: AppPort(port), holding_slug: holding_slug, id: id }
        }
    }
}

#[component]
fn SalesReceiptRecordBodyView(port: AppPort, holding_slug: String, id: String) -> Element {
    SalesReceiptRecordBody(port.0, holding_slug, id)
}

#[allow(non_snake_case)]
fn SalesReceiptRecordBody(
    port: Arc<dyn FinancePort>,
    holding_slug: String,
    id: String,
) -> Element {
    let first = port.clone();
    let receipt_id = id.clone();
    let detail_res = use_resource(move || {
        let p = first.clone();
        let target = receipt_id.trim().to_owned();
        async move {
            if target.is_empty() {
                Ok(None)
            } else {
                p.get_sales_receipt(&target).await
            }
        }
    });
    let mut want_export = use_signal(|| false);
    let mut export_action_error = use_signal(|| None::<String>);
    let mut export_action_note = use_signal(|| None::<String>);
    let export_sig = want_export;
    let second = port.clone();
    let export_id = id.clone();
    let export_res = use_resource(move || {
        let p = second.clone();
        let target = export_id.clone();
        async move {
            if export_sig.read().clone() {
                p.export_sales_receipt(&target).await
            } else {
                Ok(None)
            }
        }
    });
    let retry = Callback::new(move |_: ()| {
        let mut r = detail_res;
        r.restart();
    });
    let load_export = Callback::new(move |_: ()| {
        if sales_receipt_export_blocked(*want_export.read(), &export_res.read().clone()) {
            return;
        }
        export_action_error.set(None);
        export_action_note.set(None);
        want_export.set(true);
        let mut r = export_res;
        r.restart();
    });
    let got = detail_res.read();
    match view((*got).as_ref()) {
        View::Ready(maybe) => match maybe.clone() {
            Some(detail) => {
                let export_got = export_res.read();
                let (export_data, export_error) = match view((*export_got).as_ref()) {
                    View::Ready(found) => (found.clone(), None),
                    View::Fail(err) => (None, Some(err.clone())),
                    View::Wait => (None, None),
                };
                let validated_export = export_data
                    .as_ref()
                    .filter(|export| sales_receipt_export_matches(&detail, export))
                    .cloned();
                let export_mismatch = export_data.is_some() && validated_export.is_none();
                let export_missing = *want_export.read()
                    && export_error.is_none()
                    && matches!((*export_got).as_ref(), Some(Ok(None)));
                let export_blocked =
                    sales_receipt_export_blocked(*want_export.read(), &(*export_got).clone());
                let download_export = validated_export.clone();
                let download = Callback::new(move |_: ()| {
                    let Some(export) = download_export.clone() else {
                        return;
                    };
                    export_action_error.set(None);
                    export_action_note.set(None);
                    match save_sales_receipt_download(&export) {
                        Some(destination) => export_action_note
                            .set(Some(retained_download_note(&destination))),
                        None => export_action_error
                            .set(Some(SALES_RECEIPT_EXPORT_UNAVAILABLE.to_owned())),
                    }
                });
                let print_export = validated_export.clone();
                let print = Callback::new(move |_: ()| {
                    let Some(export) = print_export.clone() else {
                        return;
                    };
                    export_action_error.set(None);
                    export_action_note
                        .set(Some(SALES_RECEIPT_PRINT_OPENING.to_owned()));
                    spawn(async move {
                        if print_sales_receipt(&export).await {
                            export_action_note
                                .set(Some(SALES_RECEIPT_PRINT_REQUESTED.to_owned()));
                        } else {
                            export_action_note.set(None);
                            export_action_error
                                .set(Some(SALES_RECEIPT_EXPORT_UNAVAILABLE.to_owned()));
                        }
                    });
                });
                let action_error_now = export_action_error.read().clone();
                let action_note_now = export_action_note.read().clone();
                let receipts_href = sales_receipts_href(&holding_slug);
                let payment_href = sales_receipt_payment_href(&holding_slug, &detail.payment_id);
                let journal_href = sales_receipt_journal_href(&holding_slug, &detail.journal_id);
                rsx! {
                    div { class: "fin-root",
                        style { "{CSS}" }
                        { head("Customer receipt", &holding_slug) }
                        article { class: "fin-card", aria_label: "Customer receipt",
                            if detail.status == "cancelled" {
                                p { class: "fin-error", role: "alert", "Cancelled — the source customer payment was reversed. This original issued receipt is retained for the audit history." }
                            }
                            if let Some(receipts_href) = &receipts_href {
                                p { class: "fin-muted",
                                    a { href: "{receipts_href}", "Back to receipts" }
                                }
                            }
                            h2 { class: "fin-h2", "{detail.company_name}" }
                            p { class: "fin-muted", "Received from {detail.customer_name} ({detail.customer_code})" }
                            h3 { class: "fin-h2", "Receipt {detail.document_number}" }
                            p { class: "fin-muted", "{detail.snapshot_date} · {detail.status}" }
                            h4 { class: "fin-h2", "Allocations" }
                            for allocation in detail.allocations.clone() {
                                p { class: "fin-muted", key: "{allocation.invoice_id}",
                                    if let Some(invoice_href) = sales_receipt_invoice_href(&holding_slug, &allocation.invoice_id) {
                                        a { href: "{invoice_href}", "{sales_receipt_allocation_line(&allocation, &detail.currency)}" }
                                    }
                                    if sales_receipt_invoice_href(&holding_slug, &allocation.invoice_id).is_none() {
                                        "{sales_receipt_allocation_line(&allocation, &detail.currency)}"
                                    }
                                }
                            }
                            if let Some(line) = sales_receipt_unapplied_line(&detail) {
                                p { class: "fin-muted", "{line}" }
                            }
                            p { class: "fin-muted", "Received {money(detail.amount_minor, &detail.currency)}" }
                            p { class: "fin-muted", "Payment reference: {detail.bank_reference}" }
                            p { class: "fin-muted", "VAT documents are issued separately from this receipt." }
                            details {
                                summary { class: "fin-muted", "Accounting & audit details" }
                                p { class: "fin-muted",
                                    "Source payment "
                                    if let Some(payment_href) = &payment_href {
                                        a { href: "{payment_href}", "{detail.payment_id}" }
                                    }
                                    if payment_href.is_none() {
                                        "{detail.payment_id}"
                                    }
                                    " · Posted journal "
                                    if let Some(journal_href) = &journal_href {
                                        a { href: "{journal_href}", "{detail.journal_id}" }
                                    }
                                    if journal_href.is_none() {
                                        "{detail.journal_id}"
                                    }
                                }
                                p { class: "fin-muted", "Issued payment version {detail.payment_version} · Export SHA256 {detail.sha256}" }
                                p { class: "fin-muted", "Issued by {detail.issued_by} · Receipt date {detail.receipt_date}" }
                            }
                            if let Some(export) = &validated_export {
                                div { class: "fin-void-actions",
                                    if sales_receipt_download_supported() {
                                        button { class: "fin-btn", onclick: move |_| download.call(()), "{retained_download_label()}" }
                                    }
                                    if sales_receipt_print_supported() {
                                        button { class: "fin-btn fin-btn-ghost", onclick: move |_| print.call(()), "Print retained copy" }
                                    }
                                }
                                p { class: "fin-muted", "{export.document_number} · SHA256 {export.sha256} · {export.content.len()} bytes" }
                            } else {
                                div { class: "fin-void-actions",
                                    button { class: "fin-btn fin-btn-ghost", disabled: export_blocked, onclick: move |_| load_export.call(()), "Open retained issued copy" }
                                }
                            }
                            if let Some(message) = &action_error_now {
                                p { class: "fin-error", role: "alert", "{message}" }
                            }
                            if let Some(message) = &action_note_now {
                                p { class: "fin-balance-ok", role: "status", "{message}" }
                            }
                            if let Some(error) = &export_error {
                                p { class: "fin-error", role: "alert", "{error_line(error)}" }
                            }
                            if export_mismatch {
                                p { class: "fin-error", role: "alert", "The retained copy does not match this receipt. Refresh the receipt, then open the retained copy again." }
                            }
                            if export_missing {
                                p { class: "fin-error", role: "alert", "No retained issued copy is available for this receipt." }
                            }
                        }
                    }
                }
            }
            None => not_found("Customer receipt"),
        },
        View::Fail(error) => rsx! {
            div { class: "fin-root",
                style { "{CSS}" }
                { head("Customer receipt", &holding_slug) }
                { fail_block(error, retry) }
            }
        },
        View::Wait => rsx! {
            div { class: "fin-root",
                style { "{CSS}" }
                { head("Customer receipt", &holding_slug) }
                p { class: "fin-muted", "Loading…" }
            }
        },
    }
}
