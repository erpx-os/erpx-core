use std::sync::Arc;

use dioxus::prelude::*;
use erpx_pms_product_ui::{
    Cashier, GuestAccounts, Guests, Housekeeping, HttpPmsPort, NightAudit, PmsHome, PmsPort,
    ReservationRecord, Reservations, RoomList, RoomRecord, StayList, StayRecord, Today,
};

#[derive(Clone)]
struct Port(Arc<dyn PmsPort>);

impl PartialEq for Port {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Screen {
    Home,
    Today,
    Rooms,
    Room,
    Stays,
    Stay,
    Reservations,
    Reservation,
    Accounts,
    Guests,
    Housekeeping,
    NightAudit,
    Cashier,
}

impl Screen {
    fn all() -> [Screen; 13] {
        [
            Screen::Home,
            Screen::Today,
            Screen::Rooms,
            Screen::Room,
            Screen::Stays,
            Screen::Stay,
            Screen::Reservations,
            Screen::Reservation,
            Screen::Accounts,
            Screen::Guests,
            Screen::Housekeeping,
            Screen::NightAudit,
            Screen::Cashier,
        ]
    }

    fn key(self) -> &'static str {
        match self {
            Screen::Home => "pms-home",
            Screen::Today => "pms-today",
            Screen::Rooms => "pms-rooms",
            Screen::Room => "pms-room",
            Screen::Stays => "pms-stays",
            Screen::Stay => "pms-stay",
            Screen::Reservations => "pms-reservations",
            Screen::Reservation => "pms-reservation",
            Screen::Accounts => "pms-accounts",
            Screen::Guests => "pms-guests",
            Screen::Housekeeping => "pms-housekeeping",
            Screen::NightAudit => "pms-night-audit",
            Screen::Cashier => "pms-cashier",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Screen::Home => "Home",
            Screen::Today => "Today",
            Screen::Rooms => "Rooms",
            Screen::Room => "Room",
            Screen::Stays => "Stays",
            Screen::Stay => "Stay",
            Screen::Reservations => "Reservations",
            Screen::Reservation => "Reservation",
            Screen::Accounts => "Guest accounts",
            Screen::Guests => "Guests",
            Screen::Housekeeping => "Housekeeping",
            Screen::NightAudit => "Night audit",
            Screen::Cashier => "Cashier",
        }
    }
}

fn ready(text: &str) -> bool {
    let text = text.trim();
    !text.is_empty() && text.chars().count() <= 100
}

fn lookup(
    title: &'static str,
    open: &'static str,
    mut text: Signal<String>,
    mut picked: Signal<Option<String>>,
) -> Element {
    let value = text.read().clone();
    rsx! {
        div { class: "pms-root",
            section { class: "pms-card", aria_label: "{title}",
                h2 { class: "pms-h2", "{title}" }
                input {
                    class: "pms-input",
                    type: "text",
                    value: "{value}",
                    placeholder: "{title} number or ID",
                    aria_label: "{title} number or ID",
                    oninput: move |evt| text.set(evt.value()),
                    onkeydown: move |event| {
                        if event.key() == Key::Named(NamedKey::Enter) {
                            let query = text.read().trim().to_owned();
                            if ready(&query) {
                                picked.set(Some(query));
                            }
                        }
                    },
                }
                button {
                    class: "pms-btn pms-btn-ghost",
                    type: "button",
                    disabled: !ready(&value),
                    onclick: move |_| {
                        let query = text.read().trim().to_owned();
                        if ready(&query) {
                            picked.set(Some(query));
                        }
                    },
                    "{open}"
                }
            }
        }
    }
}

#[component]
fn HomeView(port: Port, slug: String) -> Element {
    PmsHome(port.0, slug)
}

#[component]
fn TodayView(port: Port, slug: String) -> Element {
    Today(port.0, slug)
}

#[component]
fn RoomsView(port: Port, slug: String) -> Element {
    RoomList(port.0, slug)
}

#[component]
fn RoomView(port: Port, slug: String, id: String) -> Element {
    RoomRecord(port.0, slug, id)
}

#[component]
fn StaysView(port: Port, slug: String) -> Element {
    StayList(port.0, slug)
}

#[component]
fn StayView(port: Port, slug: String, id: String) -> Element {
    StayRecord(port.0, slug, id)
}

#[component]
fn ReservationsView(port: Port, slug: String) -> Element {
    Reservations(port.0, slug)
}

#[component]
fn ReservationView(port: Port, slug: String, id: String) -> Element {
    ReservationRecord(port.0, slug, id)
}

#[component]
fn AccountsView(port: Port, slug: String) -> Element {
    GuestAccounts(port.0, slug)
}

#[component]
fn GuestsView(port: Port, slug: String) -> Element {
    Guests(port.0, slug)
}

#[component]
fn HousekeepingView(port: Port, slug: String) -> Element {
    Housekeeping(port.0, slug)
}

#[component]
fn NightAuditView(port: Port, slug: String) -> Element {
    NightAudit(port.0, slug)
}

#[component]
fn CashierView(port: Port, slug: String) -> Element {
    Cashier(port.0, slug)
}

#[component]
pub fn PmsStandalone() -> Element {
    let stand = crate::select::stand("PMS");
    let mut http = HttpPmsPort::new(
        stand.base,
        stand.slug.clone(),
        stand.headers,
        erpx_ui::live_transport(),
    );
    if let Some(context) = crate::select::context("PMS") {
        http = http.with_context(context);
    }
    let port: Arc<dyn PmsPort> = Arc::new(http);
    let slug = stand.slug;
    let mut screen = use_signal(|| Screen::Home);
    let room_text = use_signal(String::new);
    let room_id = use_signal(|| None::<String>);
    let stay_text = use_signal(String::new);
    let stay_id = use_signal(|| None::<String>);
    let reservation_text = use_signal(String::new);
    let reservation_id = use_signal(|| None::<String>);
    let active = *screen.read();
    let open_room = room_id.read().clone();
    let open_stay = stay_id.read().clone();
    let open_reservation = reservation_id.read().clone();
    let view = Port(port.clone());
    let body = match active {
        Screen::Home => rsx! {
            div { key: "{active.key()}",
                HomeView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Today => rsx! {
            div { key: "{active.key()}",
                TodayView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Rooms => rsx! {
            div { key: "{active.key()}",
                RoomsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Room => rsx! {
            { lookup("Room", "Open room", room_text, room_id) }
            if let Some(id) = &open_room {
                div { key: "pms-room-{id}",
                    RoomView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Stays => rsx! {
            div { key: "{active.key()}",
                StaysView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Stay => rsx! {
            { lookup("Stay", "Open stay", stay_text, stay_id) }
            if let Some(id) = &open_stay {
                div { key: "pms-stay-{id}",
                    StayView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Reservations => rsx! {
            div { key: "{active.key()}",
                ReservationsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Reservation => rsx! {
            { lookup("Reservation", "Open reservation", reservation_text, reservation_id) }
            if let Some(id) = &open_reservation {
                div { key: "pms-reservation-{id}",
                    ReservationView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Accounts => rsx! {
            div { key: "{active.key()}",
                AccountsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Guests => rsx! {
            div { key: "{active.key()}",
                GuestsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Housekeeping => rsx! {
            div { key: "{active.key()}",
                HousekeepingView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::NightAudit => rsx! {
            div { key: "{active.key()}",
                NightAuditView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Cashier => rsx! {
            div { key: "{active.key()}",
                CashierView { port: view.clone(), slug: slug.clone() }
            }
        },
    };
    rsx! {
        nav { class: "pms-nav", aria_label: "PMS screens",
            for tab in Screen::all() {
                button {
                    key: "{tab.key()}",
                    class: if tab == active { "pms-btn" } else { "pms-btn pms-btn-ghost" },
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
mod screen_tests {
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
    fn lookup_ready_needs_short_nonblank_text() {
        assert!(ready("101"));
        assert!(ready("  res-1  "));
        assert!(!ready(""));
        assert!(!ready("   "));
        assert!(!ready(&"x".repeat(101)));
    }
}
