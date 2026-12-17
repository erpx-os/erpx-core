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
        Ok(product) => product.map(root),
        Err(reason) => {
            #[cfg(not(target_arch = "wasm32"))]
            eprintln!("erpx launcher: {reason}");
            #[cfg(target_arch = "wasm32")]
            let _ = reason;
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
        None => {
            dioxus::native::launch_cfg(erpx_ui::FoundationScreen, vec![], vec![Box::new(config)])
        }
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
        None => {
            dioxus::native::launch_cfg(erpx_ui::FoundationScreen, vec![], vec![Box::new(config)])
        }
    }
}

#[cfg(not(feature = "blitz"))]
fn main() {
    match start() {
        Some(app) => dioxus::launch(app),
        None => dioxus::launch(erpx_ui::FoundationScreen),
    }
}
