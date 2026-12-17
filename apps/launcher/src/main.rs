mod apps;
mod assets;
mod catalog;
mod crm;
mod customer;
mod finance;
mod it;
mod learn;
mod legal;
mod manufacturing;
mod people;
mod pms;
mod pos;
mod projects;
mod recruit;
mod sales;
mod select;
mod service;
mod supply;
mod support;

use dioxus::prelude::*;

static DENIED: std::sync::OnceLock<String> = std::sync::OnceLock::new();
static PRODUCT_APP: std::sync::OnceLock<fn() -> dioxus::prelude::Element> =
    std::sync::OnceLock::new();

#[cfg(target_arch = "wasm32")]
fn reconnect(mut reason: Signal<String>) {
    let message = "verification passed, but the launcher could not reload to open the product";
    match web_sys::window() {
        Some(window) => {
            if window.location().reload().is_err() {
                reason.set(message.to_owned());
            }
        }
        None => reason.set(message.to_owned()),
    }
}

#[cfg(all(not(target_arch = "wasm32"), unix))]
fn reconnect(mut reason: Signal<String>) {
    use std::os::unix::process::CommandExt;
    let message = "verification passed, but the launcher could not restart to open the product";
    match std::env::current_exe() {
        Ok(exe) => {
            let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
            let error = std::process::Command::new(exe).args(args).exec();
            reason.set(format!("{message}: {error}"));
        }
        Err(error) => reason.set(format!("{message}: {error}")),
    }
}

#[cfg(all(not(target_arch = "wasm32"), not(unix)))]
fn reconnect(mut reason: Signal<String>) {
    reason.set("verification passed; restart the launcher to open the product".to_owned());
}

#[component]
fn CatalogDenied() -> Element {
    let mut reason = use_signal(|| DENIED.get().cloned().unwrap_or_default());
    let mut denied_scoped = use_signal(|| None::<String>);
    let current = reason.read().clone();
    let retry = move |_| {
        let scoped = erpx_ui::company_selector();
        let effective = match &scoped {
            Some(value) if denied_scoped.read().as_ref() == Some(value) => None,
            _ => scoped.clone(),
        };
        match catalog::open_scoped(select::selected(), effective) {
            Ok(Some(_product)) => reconnect(reason),
            Ok(None) => reason.set("no product is selected; choose a product to launch".to_owned()),
            Err(error) => {
                #[cfg(not(target_arch = "wasm32"))]
                eprintln!("erpx launcher: {error}");
                if catalog::context_required(&error) {
                    select::clear_company_selector();
                    if scoped.is_some() {
                        denied_scoped.set(scoped);
                    }
                }
                reason.set(error);
            }
        }
    };
    rsx! {
        div {
            section { role: "alert", aria_label: "Launch denied",
                h1 { "Product launch denied" }
                p { "{current}" }
                p { "Choose your authorized company context in ERPX below, then retry verification. The product opens only after the server verifies the catalog bundle for that context." }
                button { onclick: retry, "Retry verification" }
            }
            { erpx_ui::FoundationScreen() }
        }
    }
}

#[component]
fn ProductRoot() -> Element {
    let _selector = erpx_ui::provide_company_selector();
    match PRODUCT_APP.get().copied() {
        Some(app) => rsx! {
            { app() }
        },
        None => rsx! {
            { erpx_ui::FoundationScreen() }
        },
    }
}

#[component]
fn DeniedRoot() -> Element {
    let _selector = erpx_ui::provide_company_selector();
    rsx! {
        { CatalogDenied() }
    }
}

#[component]
fn ShellRoot() -> Element {
    let _selector = erpx_ui::provide_company_selector();
    rsx! {
        { erpx_ui::FoundationScreen() }
    }
}

fn root(product: select::Product) -> fn() -> dioxus::prelude::Element {
    match product {
        select::Product::Finance => finance::FinanceStandalone,
        select::Product::Sales => sales::SalesStandalone,
        select::Product::Assets => assets::AssetsStandalone,
        select::Product::Pos => pos::PosStandalone,
        select::Product::Projects => projects::ProjectsStandalone,
        select::Product::Support => support::SupportStandalone,
        select::Product::Manufacturing => manufacturing::ManufacturingStandalone,
        select::Product::Pms => pms::PmsStandalone,
        select::Product::Crm => crm::CrmStandalone,
        select::Product::Customer => customer::CustomerStandalone,
        select::Product::Legal => legal::LegalStandalone,
        select::Product::It => it::ItStandalone,
        select::Product::People => people::PeopleStandalone,
        select::Product::Supply => supply::SupplyStandalone,
        select::Product::Learn => learn::LearnStandalone,
        select::Product::Recruit => recruit::RecruitStandalone,
        select::Product::Service => service::ServiceStandalone,
        select::Product::Apps => apps::AppsStandalone,
    }
}

fn start() -> Option<fn() -> dioxus::prelude::Element> {
    match catalog::open(select::selected()) {
        Ok(Some(product)) => {
            let _ = PRODUCT_APP.set(root(product));
            Some(ProductRoot)
        }
        Ok(None) => None,
        Err(reason) => {
            #[cfg(not(target_arch = "wasm32"))]
            eprintln!("erpx launcher: {reason}");
            let _ = DENIED.set(reason);
            None
        }
    }
}

#[cfg(all(feature = "blitz", target_arch = "wasm32"))]
fn main() {
    let font = include_bytes!("../../../public/fonts/NotoSansThai.ttf");
    let config = dioxus::native::Config::default()
        .with_font_ctx(dioxus::native::build_single_font_ctx(font));
    match start() {
        Some(app) => dioxus::native::launch_cfg(app, vec![], vec![Box::new(config)]),
        None if DENIED.get().is_some() => {
            dioxus::native::launch_cfg(DeniedRoot, vec![], vec![Box::new(config)])
        }
        None => dioxus::native::launch_cfg(ShellRoot, vec![], vec![Box::new(config)]),
    }
}

#[cfg(all(feature = "blitz", not(target_arch = "wasm32")))]
fn main() {
    let window = dioxus::native::WindowAttributes::default()
        .with_title("ERPX · My inbox")
        .with_surface_size(dioxus::native::LogicalSize::new(1180.0, 840.0));
    let config = dioxus::native::Config::default().with_window_attributes(window);
    match start() {
        Some(app) => dioxus::native::launch_cfg(app, vec![], vec![Box::new(config)]),
        None if DENIED.get().is_some() => {
            dioxus::native::launch_cfg(DeniedRoot, vec![], vec![Box::new(config)])
        }
        None => dioxus::native::launch_cfg(ShellRoot, vec![], vec![Box::new(config)]),
    }
}

#[cfg(not(feature = "blitz"))]
fn main() {
    match start() {
        Some(app) => dioxus::launch(app),
        None if DENIED.get().is_some() => dioxus::launch(DeniedRoot),
        None => dioxus::launch(ShellRoot),
    }
}
