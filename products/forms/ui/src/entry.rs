use dioxus::prelude::*;

use crate::presentation::CSS;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryView {
    Guidance,
    NotFound,
}

pub fn entry_view(host_key: Option<&str>) -> EntryView {
    match host_key {
        Some("forms") => EntryView::Guidance,
        _ => EntryView::NotFound,
    }
}

pub fn entry_text(view: EntryView) -> Option<(&'static str, &'static str)> {
    match view {
        EntryView::Guidance => Some((
            "Forms",
            "Use the published form link supplied by the company.",
        )),
        EntryView::NotFound => None,
    }
}

pub(crate) fn not_found_element() -> Element {
    rsx! {
        div { class: "frm-root",
            style { "{CSS}" }
            main { class: "frm-card", aria_label: "Forms", role: "alert",
                h1 { class: "frm-title", "Not found" }
                p { class: "frm-muted", "This page is not available." }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn FormsEntry(host_key: Option<String>) -> Element {
    match entry_text(entry_view(host_key.as_deref())) {
        Some((title, message)) => rsx! {
            div { class: "frm-root",
                style { "{CSS}" }
                main { class: "frm-card", aria_label: "Forms",
                    h1 { class: "frm-title", "{title}" }
                    p { class: "frm-muted", "{message}" }
                }
            }
        },
        None => not_found_element(),
    }
}
