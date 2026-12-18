use std::sync::Arc;

use dioxus::prelude::*;
use erpx_crm_product_ui::{
    ActivityChangePanel, ActivityList, ActivityRecord, CrmHome, CrmPort, HttpCrmPort, LeadCapture,
    LeadList, LeadRecord, OpportunityPanel,
};

#[derive(Clone)]
struct Port(Arc<dyn CrmPort>);

impl PartialEq for Port {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Screen {
    Home,
    Leads,
    Capture,
    Lead,
    Opportunity,
    Activities,
    Activity,
    ActivityChange,
}

impl Screen {
    fn all() -> [Screen; 8] {
        [
            Screen::Home,
            Screen::Leads,
            Screen::Capture,
            Screen::Lead,
            Screen::Opportunity,
            Screen::Activities,
            Screen::Activity,
            Screen::ActivityChange,
        ]
    }

    fn key(self) -> &'static str {
        match self {
            Screen::Home => "crm-home",
            Screen::Leads => "crm-leads",
            Screen::Capture => "crm-capture",
            Screen::Lead => "crm-lead",
            Screen::Opportunity => "crm-opportunity",
            Screen::Activities => "crm-activities",
            Screen::Activity => "crm-activity",
            Screen::ActivityChange => "crm-activity-change",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Screen::Home => "Home",
            Screen::Leads => "Leads",
            Screen::Capture => "Capture lead",
            Screen::Lead => "Lead record",
            Screen::Opportunity => "Opportunity",
            Screen::Activities => "Activities",
            Screen::Activity => "Activity record",
            Screen::ActivityChange => "Activity change",
        }
    }

    fn lead_lookup(self) -> bool {
        matches!(self, Screen::Lead | Screen::Opportunity | Screen::Activities)
    }

    fn activity_lookup(self) -> bool {
        matches!(self, Screen::Activity | Screen::ActivityChange)
    }
}

fn lookup_ready(value: &str) -> bool {
    let trimmed = value.trim();
    !trimmed.is_empty()
        && trimmed.chars().count() <= 200
        && !trimmed.chars().any(char::is_control)
}

#[component]
fn HomeView(port: Port, slug: String) -> Element {
    CrmHome(port.0, slug)
}

#[component]
fn LeadsView(port: Port, slug: String) -> Element {
    LeadList(port.0, slug)
}

#[component]
fn CaptureView(port: Port, slug: String, on_created: Callback<String>) -> Element {
    LeadCapture(port.0, slug, on_created)
}

#[component]
fn LeadView(port: Port, slug: String, id: String) -> Element {
    LeadRecord(port.0, slug, id)
}

#[component]
fn OpportunityView(port: Port, slug: String, lead_id: String) -> Element {
    OpportunityPanel(port.0, slug, lead_id)
}

#[component]
fn ActivitiesView(port: Port, slug: String, lead_id: String) -> Element {
    ActivityList(port.0, slug, lead_id)
}

#[component]
fn ActivityView(port: Port, slug: String, id: String) -> Element {
    ActivityRecord(port.0, slug, id)
}

#[component]
fn ActivityChangeView(port: Port, slug: String, activity_id: String) -> Element {
    ActivityChangePanel(port.0, slug, activity_id)
}

#[component]
pub fn CrmStandalone() -> Element {
    let stand = crate::select::stand("CRM");
    let mut http = HttpCrmPort::new(
        stand.base,
        stand.slug.clone(),
        stand.headers,
        erpx_ui::live_transport(),
    );
    if let Some(context) = crate::select::context("CRM") {
        http = http.with_context(context);
    }
    let port: Arc<dyn CrmPort> = Arc::new(http);
    let slug = stand.slug;
    let mut screen = use_signal(|| Screen::Home);
    let mut lead_text = use_signal(String::new);
    let mut lead_id = use_signal(|| None::<String>);
    let mut activity_text = use_signal(String::new);
    let mut activity_id = use_signal(|| None::<String>);
    let active = *screen.read();
    let lead_value = lead_text.read().clone();
    let open_lead = lead_id.read().clone();
    let activity_value = activity_text.read().clone();
    let open_activity = activity_id.read().clone();
    let view = Port(port.clone());
    let created = Callback::new(move |id: String| {
        lead_text.set(id.clone());
        lead_id.set(Some(id));
        screen.set(Screen::Lead);
    });
    let body = match active {
        Screen::Home => rsx! {
            div { key: "{active.key()}",
                HomeView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Leads => rsx! {
            div { key: "{active.key()}",
                LeadsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Capture => rsx! {
            div { key: "{active.key()}",
                CaptureView { port: view.clone(), slug: slug.clone(), on_created: created }
            }
        },
        Screen::Lead => {
            if let Some(id) = &open_lead {
                rsx! {
                    div { key: "crm-lead-{id}",
                        LeadView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                    }
                }
            } else {
                rsx! {}
            }
        }
        Screen::Opportunity => {
            if let Some(id) = &open_lead {
                rsx! {
                    div { key: "crm-opportunity-{id}",
                        OpportunityView { port: view.clone(), slug: slug.clone(), lead_id: id.clone() }
                    }
                }
            } else {
                rsx! {}
            }
        }
        Screen::Activities => {
            if let Some(id) = &open_lead {
                rsx! {
                    div { key: "crm-activities-{id}",
                        ActivitiesView { port: view.clone(), slug: slug.clone(), lead_id: id.clone() }
                    }
                }
            } else {
                rsx! {}
            }
        }
        Screen::Activity => {
            if let Some(id) = &open_activity {
                rsx! {
                    div { key: "crm-activity-{id}",
                        ActivityView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                    }
                }
            } else {
                rsx! {}
            }
        }
        Screen::ActivityChange => {
            if let Some(id) = &open_activity {
                rsx! {
                    div { key: "crm-activity-change-{id}",
                        ActivityChangeView { port: view.clone(), slug: slug.clone(), activity_id: id.clone() }
                    }
                }
            } else {
                rsx! {}
            }
        }
    };
    rsx! {
        nav { class: "crm-actions", aria_label: "CRM screens",
            for tab in Screen::all() {
                button {
                    key: "{tab.key()}",
                    class: if tab == active { "crm-btn" } else { "crm-btn crm-btn-ghost" },
                    type: "button",
                    aria_pressed: if tab == active { "true" } else { "false" },
                    onclick: move |_| screen.set(tab),
                    "{tab.label()}"
                }
            }
        }
        if active.lead_lookup() {
            div { class: "crm-root",
                section { class: "crm-card", aria_label: "Lead lookup",
                    h2 { class: "crm-h2", "{active.label()}" }
                    label { class: "crm-form-label", r#for: "crm-lookup-lead",
                        "Lead ID"
                        input {
                            id: "crm-lookup-lead",
                            class: "crm-input",
                            type: "text",
                            value: "{lead_value}",
                            placeholder: "Lead ID",
                            aria_label: "Lead ID",
                            oninput: move |evt| lead_text.set(evt.value()),
                            onkeydown: move |event| {
                                if event.key() == Key::Named(NamedKey::Enter) {
                                    let query = lead_text.read().trim().to_owned();
                                    if lookup_ready(&query) {
                                        lead_id.set(Some(query));
                                    }
                                }
                            },
                        }
                    }
                    button {
                        class: "crm-btn",
                        type: "button",
                        disabled: !lookup_ready(&lead_value),
                        onclick: move |_| {
                            let query = lead_text.read().trim().to_owned();
                            if lookup_ready(&query) {
                                lead_id.set(Some(query));
                            }
                        },
                        "Open lead"
                    }
                }
            }
        }
        if active.activity_lookup() {
            div { class: "crm-root",
                section { class: "crm-card", aria_label: "Activity lookup",
                    h2 { class: "crm-h2", "{active.label()}" }
                    label { class: "crm-form-label", r#for: "crm-lookup-activity",
                        "Activity ID"
                        input {
                            id: "crm-lookup-activity",
                            class: "crm-input",
                            type: "text",
                            value: "{activity_value}",
                            placeholder: "Activity ID",
                            aria_label: "Activity ID",
                            oninput: move |evt| activity_text.set(evt.value()),
                            onkeydown: move |event| {
                                if event.key() == Key::Named(NamedKey::Enter) {
                                    let query = activity_text.read().trim().to_owned();
                                    if lookup_ready(&query) {
                                        activity_id.set(Some(query));
                                    }
                                }
                            },
                        }
                    }
                    button {
                        class: "crm-btn",
                        type: "button",
                        disabled: !lookup_ready(&activity_value),
                        onclick: move |_| {
                            let query = activity_text.read().trim().to_owned();
                            if lookup_ready(&query) {
                                activity_id.set(Some(query));
                            }
                        },
                        "Open activity"
                    }
                }
            }
        }
        { body }
    }
}

#[cfg(test)]
mod tests {
    use super::{Screen, lookup_ready};

    #[test]
    fn every_screen_has_unique_key_and_label() {
        let all = Screen::all();
        assert_eq!(all.len(), 8);
        for (index, tab) in all.iter().enumerate() {
            assert!(!tab.label().is_empty());
            assert!(!all[..index].iter().any(|seen| seen.key() == tab.key()));
            assert!(!all[..index].iter().any(|seen| seen.label() == tab.label()));
        }
    }

    #[test]
    fn lookup_needs_bounded_nonblank_id() {
        assert!(lookup_ready("lead-1"));
        assert!(lookup_ready("  lead-1  "));
        assert!(!lookup_ready(""));
        assert!(!lookup_ready("   "));
        assert!(!lookup_ready("lead\n1"));
        assert!(!lookup_ready(&"x".repeat(201)));
        assert!(lookup_ready(&"x".repeat(200)));
    }
}
