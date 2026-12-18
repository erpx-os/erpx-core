use std::sync::Arc;

use dioxus::prelude::*;
use erpx_people_product_ui::{
    BenefitRecord, BenefitsList, HttpPeoplePort, LeaveList, MyBenefitsList, OvertimeList,
    PayslipList, PayslipRecord, PeopleHome, PeoplePort, PersonList, PersonRecord, RunList,
    RunPayslipList, RunRecord,
};

#[derive(Clone)]
struct Port(Arc<dyn PeoplePort>);

impl PartialEq for Port {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Screen {
    Home,
    People,
    Person,
    Runs,
    Run,
    Leave,
    Overtime,
    Payslips,
    RunPayslips,
    Payslip,
    Benefits,
    MyBenefits,
    Benefit,
}

impl Screen {
    fn all() -> [Screen; 13] {
        [
            Screen::Home,
            Screen::People,
            Screen::Person,
            Screen::Runs,
            Screen::Run,
            Screen::Leave,
            Screen::Overtime,
            Screen::Payslips,
            Screen::RunPayslips,
            Screen::Payslip,
            Screen::Benefits,
            Screen::MyBenefits,
            Screen::Benefit,
        ]
    }

    fn key(self) -> &'static str {
        match self {
            Screen::Home => "people-home",
            Screen::People => "people-list",
            Screen::Person => "people-person",
            Screen::Runs => "people-runs",
            Screen::Run => "people-run",
            Screen::Leave => "people-leave",
            Screen::Overtime => "people-overtime",
            Screen::Payslips => "people-payslips",
            Screen::RunPayslips => "people-run-payslips",
            Screen::Payslip => "people-payslip",
            Screen::Benefits => "people-benefits",
            Screen::MyBenefits => "people-my-benefits",
            Screen::Benefit => "people-benefit",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Screen::Home => "Home",
            Screen::People => "People",
            Screen::Person => "Person",
            Screen::Runs => "Payroll runs",
            Screen::Run => "Payroll run",
            Screen::Leave => "Leave",
            Screen::Overtime => "Overtime",
            Screen::Payslips => "Payslips",
            Screen::RunPayslips => "Run payslips",
            Screen::Payslip => "Payslip",
            Screen::Benefits => "Benefits",
            Screen::MyBenefits => "My benefits",
            Screen::Benefit => "Benefit",
        }
    }
}

fn ready(text: &str) -> bool {
    !text.trim().is_empty()
}

#[component]
fn HomeView(port: Port, slug: String) -> Element {
    PeopleHome(port.0, slug)
}

#[component]
fn PeopleView(port: Port, slug: String) -> Element {
    PersonList(port.0, slug)
}

#[component]
fn PersonView(port: Port, slug: String, id: String) -> Element {
    PersonRecord(port.0, slug, id)
}

#[component]
fn RunsView(port: Port, slug: String) -> Element {
    RunList(port.0, slug)
}

#[component]
fn RunView(port: Port, slug: String, id: String) -> Element {
    RunRecord(port.0, slug, id)
}

#[component]
fn LeaveView(port: Port, slug: String) -> Element {
    LeaveList(port.0, slug)
}

#[component]
fn OvertimeView(port: Port, slug: String) -> Element {
    OvertimeList(port.0, slug)
}

#[component]
fn PayslipsView(port: Port, slug: String) -> Element {
    PayslipList(port.0, slug)
}

#[component]
fn RunPayslipsView(port: Port, slug: String, run_id: String) -> Element {
    RunPayslipList(port.0, slug, run_id)
}

#[component]
fn PayslipView(port: Port, slug: String, id: String) -> Element {
    PayslipRecord(port.0, slug, id)
}

#[component]
fn BenefitsView(port: Port, slug: String) -> Element {
    BenefitsList(port.0, slug)
}

#[component]
fn MyBenefitsView(port: Port, slug: String) -> Element {
    MyBenefitsList(port.0, slug)
}

#[component]
fn BenefitView(port: Port, slug: String, id: String) -> Element {
    BenefitRecord(port.0, slug, id)
}

fn lookup(
    title: &str,
    placeholder: &str,
    mut text: Signal<String>,
    mut opened: Signal<Option<String>>,
) -> Element {
    let value = text.read().clone();
    rsx! {
        div { class: "ppl-root",
            section { class: "ppl-card", aria_label: "{title}",
                h2 { class: "ppl-h", "{title}" }
                div { class: "ppl-form-actions",
                    input {
                        class: "ppl-input",
                        type: "text",
                        value: "{value}",
                        placeholder: "{placeholder}",
                        aria_label: "{placeholder}",
                        oninput: move |evt| text.set(evt.value()),
                        onkeydown: move |event| {
                            if event.key() == Key::Named(NamedKey::Enter) {
                                let query = text.read().trim().to_owned();
                                if ready(&query) {
                                    opened.set(Some(query));
                                }
                            }
                        },
                    }
                    button {
                        class: "ppl-btn ppl-btn-ghost",
                        type: "button",
                        disabled: !ready(&value),
                        onclick: move |_| {
                            let query = text.read().trim().to_owned();
                            if ready(&query) {
                                opened.set(Some(query));
                            }
                        },
                        "Open"
                    }
                }
            }
        }
    }
}

#[component]
pub fn PeopleStandalone() -> Element {
    let stand = crate::select::stand("PEOPLE");
    let mut http = HttpPeoplePort::new(
        stand.base,
        stand.slug.clone(),
        stand.headers,
        erpx_ui::live_transport(),
    );
    if let Some(context) = crate::select::context("PEOPLE") {
        http = http.with_context(context);
    }
    let port: Arc<dyn PeoplePort> = Arc::new(http);
    let slug = stand.slug;
    let mut screen = use_signal(|| Screen::Home);
    let mut person_text = use_signal(String::new);
    let mut person_id = use_signal(|| None::<String>);
    let mut run_text = use_signal(String::new);
    let mut run_id = use_signal(|| None::<String>);
    let mut run_payslips_text = use_signal(String::new);
    let mut run_payslips_id = use_signal(|| None::<String>);
    let mut payslip_text = use_signal(String::new);
    let mut payslip_id = use_signal(|| None::<String>);
    let mut benefit_text = use_signal(String::new);
    let mut benefit_id = use_signal(|| None::<String>);
    let active = *screen.read();
    let open_person = person_id.read().clone();
    let open_run = run_id.read().clone();
    let open_run_payslips = run_payslips_id.read().clone();
    let open_payslip = payslip_id.read().clone();
    let open_benefit = benefit_id.read().clone();
    let view = Port(port.clone());
    let body = match active {
        Screen::Home => rsx! {
            div { key: "{active.key()}",
                HomeView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::People => rsx! {
            div { key: "{active.key()}",
                PeopleView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Person => rsx! {
            { lookup("Person", "Person ID", person_text, person_id) }
            if let Some(id) = &open_person {
                div { key: "people-person-{id}",
                    PersonView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Runs => rsx! {
            div { key: "{active.key()}",
                RunsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Run => rsx! {
            { lookup("Payroll run", "Run ID", run_text, run_id) }
            if let Some(id) = &open_run {
                div { key: "people-run-{id}",
                    RunView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Leave => rsx! {
            div { key: "{active.key()}",
                LeaveView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Overtime => rsx! {
            div { key: "{active.key()}",
                OvertimeView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Payslips => rsx! {
            div { key: "{active.key()}",
                PayslipsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::RunPayslips => rsx! {
            { lookup("Run payslips", "Run ID", run_payslips_text, run_payslips_id) }
            if let Some(id) = &open_run_payslips {
                div { key: "people-run-payslips-{id}",
                    RunPayslipsView { port: view.clone(), slug: slug.clone(), run_id: id.clone() }
                }
            }
        },
        Screen::Payslip => rsx! {
            { lookup("Payslip", "Payslip ID", payslip_text, payslip_id) }
            if let Some(id) = &open_payslip {
                div { key: "people-payslip-{id}",
                    PayslipView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Benefits => rsx! {
            div { key: "{active.key()}",
                BenefitsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::MyBenefits => rsx! {
            div { key: "{active.key()}",
                MyBenefitsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Benefit => rsx! {
            { lookup("Benefit", "Benefit election ID", benefit_text, benefit_id) }
            if let Some(id) = &open_benefit {
                div { key: "people-benefit-{id}",
                    BenefitView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
    };
    rsx! {
        nav { class: "ppl-form-actions", aria_label: "People screens",
            for tab in Screen::all() {
                button {
                    key: "{tab.key()}",
                    class: if tab == active { "ppl-btn" } else { "ppl-btn ppl-btn-ghost" },
                    type: "button",
                    aria_pressed: if tab == active { "true" } else { "false" },
                    onclick: move |_| screen.set(tab),
                    "{tab.label()}"
                }
            }
        }
        { body }
    }
}

#[cfg(test)]
mod tests {
    use super::{Screen, ready};

    #[test]
    fn every_screen_has_unique_key_and_label() {
        let all = Screen::all();
        assert_eq!(all.len(), 13);
        for (index, tab) in all.iter().enumerate() {
            assert!(!tab.label().is_empty());
            assert!(!all[..index].iter().any(|seen| seen.key() == tab.key()));
            assert!(!all[..index].iter().any(|seen| seen.label() == tab.label()));
        }
    }

    #[test]
    fn lookup_open_requires_a_nonblank_id() {
        assert!(!ready(""));
        assert!(!ready("   "));
        assert!(ready("person-1"));
        assert!(ready("  person-1  "));
    }
}
