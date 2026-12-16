mod finance;
mod sales;
mod assets;
mod pos;
mod projects;
mod support;
mod manufacturing;
mod pms;
mod crm;
mod customer;
mod legal;
mod it;
mod people;
mod supply;
mod learn;
mod recruit;
mod service;
mod apps;

#[cfg(all(feature = "blitz", target_arch = "wasm32"))]
fn main() {
    let font = include_bytes!("../../../public/fonts/NotoSansThai.ttf");
    let config = dioxus::native::Config::default()
        .with_font_ctx(dioxus::native::build_single_font_ctx(font));
    if finance::selected() {
        dioxus::native::launch_cfg(finance::FinanceStandalone, vec![], vec![Box::new(config)]);
    } else if sales::selected() {
        dioxus::native::launch_cfg(sales::SalesStandalone, vec![], vec![Box::new(config)]);
    } else if assets::selected() {
        dioxus::native::launch_cfg(assets::AssetsStandalone, vec![], vec![Box::new(config)]);
    } else if pos::selected() {
        dioxus::native::launch_cfg(pos::PosStandalone, vec![], vec![Box::new(config)]);
    } else if projects::selected() {
        dioxus::native::launch_cfg(projects::ProjectsStandalone, vec![], vec![Box::new(config)]);
    } else if support::selected() {
        dioxus::native::launch_cfg(support::SupportStandalone, vec![], vec![Box::new(config)]);
    } else if manufacturing::selected() {
        dioxus::native::launch_cfg(manufacturing::ManufacturingStandalone, vec![], vec![Box::new(config)]);
    } else if pms::selected() {
        dioxus::native::launch_cfg(pms::PmsStandalone, vec![], vec![Box::new(config)]);
    } else if crm::selected() {
        dioxus::native::launch_cfg(crm::CrmStandalone, vec![], vec![Box::new(config)]);
    } else if customer::selected() {
        dioxus::native::launch_cfg(customer::CustomerStandalone, vec![], vec![Box::new(config)]);
    } else if legal::selected() {
        dioxus::native::launch_cfg(legal::LegalStandalone, vec![], vec![Box::new(config)]);
    } else if it::selected() {
        dioxus::native::launch_cfg(it::ItStandalone, vec![], vec![Box::new(config)]);
    } else if people::selected() {
        dioxus::native::launch_cfg(people::PeopleStandalone, vec![], vec![Box::new(config)]);
    } else if supply::selected() {
        dioxus::native::launch_cfg(supply::SupplyStandalone, vec![], vec![Box::new(config)]);
    } else if learn::selected() {
        dioxus::native::launch_cfg(learn::LearnStandalone, vec![], vec![Box::new(config)]);
    } else if recruit::selected() {
        dioxus::native::launch_cfg(recruit::RecruitStandalone, vec![], vec![Box::new(config)]);
    } else if service::selected() {
        dioxus::native::launch_cfg(service::ServiceStandalone, vec![], vec![Box::new(config)]);
    } else if apps::selected() {
        dioxus::native::launch_cfg(apps::AppsStandalone, vec![], vec![Box::new(config)]);
    } else {
        dioxus::native::launch_cfg(erpx_ui::FoundationScreen, vec![], vec![Box::new(config)]);
    }
}

#[cfg(all(feature = "blitz", not(target_arch = "wasm32")))]
fn main() {
    let window = dioxus::native::WindowAttributes::default()
        .with_title("ERPX · My inbox")
        .with_surface_size(dioxus::native::LogicalSize::new(1180.0, 840.0));
    let config = dioxus::native::Config::default().with_window_attributes(window);
    if finance::selected() {
        dioxus::native::launch_cfg(finance::FinanceStandalone, vec![], vec![Box::new(config)]);
    } else if sales::selected() {
        dioxus::native::launch_cfg(sales::SalesStandalone, vec![], vec![Box::new(config)]);
    } else if assets::selected() {
        dioxus::native::launch_cfg(assets::AssetsStandalone, vec![], vec![Box::new(config)]);
    } else if pos::selected() {
        dioxus::native::launch_cfg(pos::PosStandalone, vec![], vec![Box::new(config)]);
    } else if projects::selected() {
        dioxus::native::launch_cfg(projects::ProjectsStandalone, vec![], vec![Box::new(config)]);
    } else if support::selected() {
        dioxus::native::launch_cfg(support::SupportStandalone, vec![], vec![Box::new(config)]);
    } else if manufacturing::selected() {
        dioxus::native::launch_cfg(manufacturing::ManufacturingStandalone, vec![], vec![Box::new(config)]);
    } else if pms::selected() {
        dioxus::native::launch_cfg(pms::PmsStandalone, vec![], vec![Box::new(config)]);
    } else if crm::selected() {
        dioxus::native::launch_cfg(crm::CrmStandalone, vec![], vec![Box::new(config)]);
    } else if customer::selected() {
        dioxus::native::launch_cfg(customer::CustomerStandalone, vec![], vec![Box::new(config)]);
    } else if legal::selected() {
        dioxus::native::launch_cfg(legal::LegalStandalone, vec![], vec![Box::new(config)]);
    } else if it::selected() {
        dioxus::native::launch_cfg(it::ItStandalone, vec![], vec![Box::new(config)]);
    } else if people::selected() {
        dioxus::native::launch_cfg(people::PeopleStandalone, vec![], vec![Box::new(config)]);
    } else if supply::selected() {
        dioxus::native::launch_cfg(supply::SupplyStandalone, vec![], vec![Box::new(config)]);
    } else if learn::selected() {
        dioxus::native::launch_cfg(learn::LearnStandalone, vec![], vec![Box::new(config)]);
    } else if recruit::selected() {
        dioxus::native::launch_cfg(recruit::RecruitStandalone, vec![], vec![Box::new(config)]);
    } else if service::selected() {
        dioxus::native::launch_cfg(service::ServiceStandalone, vec![], vec![Box::new(config)]);
    } else if apps::selected() {
        dioxus::native::launch_cfg(apps::AppsStandalone, vec![], vec![Box::new(config)]);
    } else {
        dioxus::native::launch_cfg(erpx_ui::FoundationScreen, vec![], vec![Box::new(config)]);
    }
}

#[cfg(not(feature = "blitz"))]
fn main() {
    if finance::selected() {
        dioxus::launch(finance::FinanceStandalone);
    } else if sales::selected() {
        dioxus::launch(sales::SalesStandalone);
    } else if assets::selected() {
        dioxus::launch(assets::AssetsStandalone);
    } else if pos::selected() {
        dioxus::launch(pos::PosStandalone);
    } else if projects::selected() {
        dioxus::launch(projects::ProjectsStandalone);
    } else if support::selected() {
        dioxus::launch(support::SupportStandalone);
    } else if manufacturing::selected() {
        dioxus::launch(manufacturing::ManufacturingStandalone);
    } else if pms::selected() {
        dioxus::launch(pms::PmsStandalone);
    } else if crm::selected() {
        dioxus::launch(crm::CrmStandalone);
    } else if customer::selected() {
        dioxus::launch(customer::CustomerStandalone);
    } else if legal::selected() {
        dioxus::launch(legal::LegalStandalone);
    } else if it::selected() {
        dioxus::launch(it::ItStandalone);
    } else if people::selected() {
        dioxus::launch(people::PeopleStandalone);
    } else if supply::selected() {
        dioxus::launch(supply::SupplyStandalone);
    } else if learn::selected() {
        dioxus::launch(learn::LearnStandalone);
    } else if recruit::selected() {
        dioxus::launch(recruit::RecruitStandalone);
    } else if service::selected() {
        dioxus::launch(service::ServiceStandalone);
    } else if apps::selected() {
        dioxus::launch(apps::AppsStandalone);
    } else {
        dioxus::launch(erpx_ui::FoundationScreen);
    }
}
