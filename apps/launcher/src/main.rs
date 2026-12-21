mod admin;
mod agent;
mod apps;
mod assets;
mod catalog;
mod crm;
mod customer;
mod example;
mod finance;
mod forms;
mod it;
mod learn;
mod legal;
mod manufacturing;
mod people;
mod pms;
mod pos;
mod projects;
mod quality;
mod recruit;
mod role_choice;
#[cfg(not(target_arch = "wasm32"))]
mod run_mode;
mod sales;
mod select;
mod service;
mod supply;
mod support;
mod workspace_choice;

use dioxus::prelude::*;

const CSS: &str = include_str!("../../../platform/ui/src/foundation.css");

static DENIED: std::sync::OnceLock<String> = std::sync::OnceLock::new();
static RECOVERY: std::sync::OnceLock<select::RecoveryPage> = std::sync::OnceLock::new();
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

#[cfg(target_arch = "wasm32")]
fn scrub_url(url: &str) -> bool {
    use web_sys::wasm_bindgen::JsCast;
    let Some(window) = web_sys::window() else {
        return false;
    };
    let window_value = window.unchecked_ref::<web_sys::wasm_bindgen::JsValue>();
    let Ok(history) = web_sys::js_sys::Reflect::get(
        &window_value,
        &web_sys::wasm_bindgen::JsValue::from("history"),
    ) else {
        return false;
    };
    if history.is_null() || history.is_undefined() {
        return false;
    }
    let Ok(method) = web_sys::js_sys::Reflect::get(
        &history,
        &web_sys::wasm_bindgen::JsValue::from("replaceState"),
    ) else {
        return false;
    };
    let Ok(method) = method.dyn_into::<web_sys::js_sys::Function>() else {
        return false;
    };
    method
        .call3(
            &history,
            &web_sys::wasm_bindgen::JsValue::NULL,
            &web_sys::wasm_bindgen::JsValue::from(""),
            &web_sys::wasm_bindgen::JsValue::from(url),
        )
        .is_ok()
}

#[cfg(target_arch = "wasm32")]
fn scrub_link() -> bool {
    let Some(window) = web_sys::window() else {
        return false;
    };
    let location = window.location();
    let combined = format!(
        "{}{}",
        location.search().unwrap_or_default(),
        location.hash().unwrap_or_default()
    );
    let scrubbed = erpx_ui::scrubbed_search(&combined);
    if scrubbed == combined {
        return true;
    }
    let url = format!("{}{}", location.pathname().unwrap_or_default(), scrubbed);
    scrub_url(&url)
}

#[cfg(not(target_arch = "wasm32"))]
fn scrub_link() -> bool {
    true
}

#[cfg(not(target_arch = "wasm32"))]
fn local_client_path(home: &str) -> std::path::PathBuf {
    std::path::PathBuf::from(home).join("Library/Application Support/ERPX Local/client.json")
}

#[cfg(not(target_arch = "wasm32"))]
fn usable_client_file(path: &std::path::Path) -> bool {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return false;
    };
    if meta.file_type().is_symlink() || !meta.is_file() || meta.len() > 32 * 1024 {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if meta.permissions().mode() & 0o077 != 0 {
            return false;
        }
    }
    true
}

#[cfg(all(unix, not(target_arch = "wasm32")))]
fn discover_local_client() {
    use std::os::unix::process::CommandExt;
    if std::env::var_os("ERPX_CLIENT_CONFIG").is_some_and(|value| !value.is_empty()) {
        return;
    }
    let Some(home) = std::env::var_os("HOME").filter(|value| !value.is_empty()) else {
        return;
    };
    let path = local_client_path(&home.to_string_lossy());
    if !usable_client_file(&path) {
        return;
    }
    if let Ok(exe) = std::env::current_exe() {
        let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
        let _ = std::process::Command::new(exe)
            .args(args)
            .env("ERPX_CLIENT_CONFIG", path.as_os_str())
            .exec();
    }
}

#[cfg(all(not(unix), not(target_arch = "wasm32")))]
fn discover_local_client() {}

#[cfg(not(target_arch = "wasm32"))]
fn run_mode_denied() -> bool {
    match run_mode::apply() {
        Ok(()) => false,
        Err(reason) => {
            eprintln!("erpx launcher: {reason}");
            let _ = DENIED.set(reason);
            true
        }
    }
}

#[component]
fn CatalogDenied() -> Element {
    let mut reason = use_signal(|| DENIED.get().cloned().unwrap_or_default());
    let mut denied_scoped = use_signal(|| None::<String>);
    let current = reason.read().clone();
    let retry = move |_| {
        if let select::Selection::Invalid(source) = select::selection() {
            reason.set(select::invalid_reason(source));
            return;
        }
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
        div { class: "fx-root",
            section { class: "fx-card", role: "alert", aria_label: "Launch denied",
                h1 { "Product launch denied" }
                p { "{current}" }
                p { "Choose your authorized company context in ERPX below, then retry verification. The product opens only after the server verifies the catalog bundle for that context." }
                button { class: "fx-btn fx-btn-primary", onclick: retry, "Retry verification" }
            }
            { erpx_ui::FoundationScreen() }
        }
    }
}

#[component]
fn RecoveryRoot() -> Element {
    let page = RECOVERY.get();
    let port = page
        .and_then(|page| page.origin.as_deref())
        .and_then(|origin| erpx_ui::live_recovery(origin));
    let body = match (page, port) {
        (Some(page), Some(port)) => match page.route {
            select::RecoveryRoute::Forgot => rsx! {
                erpx_ui::ForgotPasswordForm { port: port, redirect_to: None, sign_in_href: None }
            },
            select::RecoveryRoute::Reset => rsx! {
                erpx_ui::ResetPasswordForm {
                    port: port,
                    token: page.token.clone(),
                    invalid_link: Some(page.invalid_link),
                    forgot_href: None,
                    sign_in_href: None,
                }
            },
        },
        _ => rsx! {
            section { class: "fx-card", role: "alert", aria_label: "Password recovery",
                p { class: "fx-error", "{erpx_ui::error_copy(erpx_ui::RecoveryError::WrongHost)}" }
            }
        },
    };
    rsx! {
        div { class: "fx-root",
            style { "{CSS}" }
            { body }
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
        select::Product::Quality => quality::QualityStandalone,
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
        select::Product::Agent => agent::AgentStandalone,
        select::Product::Admin => admin::AdminStandalone,
        select::Product::Forms => forms::FormsStandalone,
    }
}

fn start() -> Option<fn() -> dioxus::prelude::Element> {
    if let Some(page) = select::recovery_page() {
        if !scrub_link() {
            let _ = DENIED.set(
                "password reset link could not be secured; request a new password reset link"
                    .to_owned(),
            );
            return None;
        }
        let _ = RECOVERY.set(page);
        return Some(RecoveryRoot);
    }
    if example::requested() {
        return Some(example::ExampleRoot);
    }
    match select::selection() {
        select::Selection::Product(product) => match catalog::open(Some(product)) {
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
        },
        select::Selection::Saved(product) => match catalog::open(Some(product)) {
            Ok(Some(product)) => {
                let _ = PRODUCT_APP.set(root(product));
                Some(ProductRoot)
            }
            Ok(None) => None,
            Err(reason) => {
                #[cfg(target_arch = "wasm32")]
                let _ = &reason;
                #[cfg(not(target_arch = "wasm32"))]
                eprintln!("erpx launcher: {reason}");
                None
            }
        },
        select::Selection::Invalid(source) => {
            #[cfg(not(target_arch = "wasm32"))]
            eprintln!("erpx launcher: {}", select::invalid_reason(source));
            let _ = DENIED.set(select::invalid_reason(source));
            None
        }
        select::Selection::None => None,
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
    discover_local_client();
    let window = dioxus::native::WindowAttributes::default()
        .with_title("ERPX · My inbox")
        .with_surface_size(dioxus::native::LogicalSize::new(1180.0, 840.0));
    let config = dioxus::native::Config::default().with_window_attributes(window);
    if run_mode_denied() {
        dioxus::native::launch_cfg(DeniedRoot, vec![], vec![Box::new(config)]);
        return;
    }
    match start() {
        Some(app) => dioxus::native::launch_cfg(app, vec![], vec![Box::new(config)]),
        None if DENIED.get().is_some() => {
            dioxus::native::launch_cfg(DeniedRoot, vec![], vec![Box::new(config)])
        }
        None => dioxus::native::launch_cfg(ShellRoot, vec![], vec![Box::new(config)]),
    }
}

#[cfg(all(not(feature = "blitz"), target_arch = "wasm32"))]
fn launch_web(app: fn() -> dioxus::prelude::Element) {
    let history = std::rc::Rc::new(dioxus::web::WebHistory::new(
        Some(String::new()),
        true,
    ));
    dioxus::LaunchBuilder::web()
        .with_cfg(dioxus::web::Config::default().history(history))
        .launch(app);
}

#[cfg(all(not(feature = "blitz"), not(target_arch = "wasm32")))]
fn launch_web(app: fn() -> dioxus::prelude::Element) {
    dioxus::launch(app);
}

#[cfg(not(feature = "blitz"))]
fn main() {
    #[cfg(not(target_arch = "wasm32"))]
    discover_local_client();
    #[cfg(not(target_arch = "wasm32"))]
    if run_mode_denied() {
        launch_web(DeniedRoot);
        return;
    }
    match start() {
        Some(app) => launch_web(app),
        None if DENIED.get().is_some() => launch_web(DeniedRoot),
        None => launch_web(ShellRoot),
    }
}

#[cfg(test)]
mod tests {
    fn part<'a>(source: &'a str, start: &str, end: &str) -> &'a str {
        let from = source.find(start).expect(start);
        let to = source[from..].find(end).expect(end) + from;
        &source[from..to]
    }

    #[test]
    fn denied_section_sits_inside_foundation_root_with_classes() {
        let source = include_str!("main.rs");
        let denied = part(source, "fn CatalogDenied", "fn RecoveryRoot");
        let root = denied.find("class: \"fx-root\"").expect("fx-root");
        let section = denied
            .find("section { class: \"fx-card\"")
            .expect("fx-card section");
        let retry = denied
            .find("button { class: \"fx-btn fx-btn-primary\"")
            .expect("retry button");
        assert!(root < section && section < retry);
        assert!(!denied.contains("button { onclick:"));
    }

    #[test]
    fn recovery_root_renders_foundation_stylesheet_inside_root() {
        let source = include_str!("main.rs");
        assert!(
            source.contains("include_str!(\"../../../platform/ui/src/foundation.css\")")
        );
        let recovery = part(source, "fn RecoveryRoot", "fn ProductRoot");
        assert!(recovery.contains("div { class: \"fx-root\""));
        let style = recovery.find("style { \"{CSS}\" }").expect("foundation stylesheet");
        let body = recovery.find("{ body }").expect("wrapped body");
        assert!(style < body);
        assert!(recovery.contains("section { class: \"fx-card\""));
        assert!(recovery.contains("class: \"fx-error\""));
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn temp_client_file(name: &str) -> std::path::PathBuf {
        static SERIAL: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let serial = SERIAL.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "erpx-launcher-test-{}-{serial}-{name}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("client.json")
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn local_client_path_is_the_default_data_home_client_file() {
        assert_eq!(
            super::local_client_path("/Users/test"),
            std::path::PathBuf::from(
                "/Users/test/Library/Application Support/ERPX Local/client.json"
            )
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn usable_client_file_accepts_an_owner_only_regular_file() {
        let path = temp_client_file("ok");
        std::fs::write(&path, "{}").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        }
        assert!(super::usable_client_file(&path));
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[cfg(all(unix, not(target_arch = "wasm32")))]
    #[test]
    fn usable_client_file_rejects_group_readable_and_symlink_paths() {
        use std::os::unix::fs::PermissionsExt;
        let path = temp_client_file("group");
        std::fs::write(&path, "{}").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o640)).unwrap();
        assert!(!super::usable_client_file(&path));
        let link = path.parent().unwrap().join("linked.json");
        std::os::unix::fs::symlink(&path, &link).unwrap();
        assert!(!super::usable_client_file(&link));
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn usable_client_file_rejects_missing_and_oversize_paths() {
        let path = temp_client_file("big");
        assert!(!super::usable_client_file(&path));
        std::fs::write(&path, vec![b'x'; 32 * 1024 + 1]).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        }
        assert!(!super::usable_client_file(&path));
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn native_mains_gate_run_mode_before_start_and_web_main_does_not() {
        let source = include_str!("main.rs");
        assert!(source.contains("#[cfg(not(target_arch = \"wasm32\"))]\nmod run_mode;"));
        let web = part(
            source,
            "#[cfg(all(feature = \"blitz\", target_arch = \"wasm32\"))]",
            "#[cfg(all(feature = \"blitz\", not(target_arch = \"wasm32\")))]",
        );
        assert!(!web.contains("run_mode"));
        let native = part(
            source,
            "#[cfg(all(feature = \"blitz\", not(target_arch = \"wasm32\")))]",
            "#[cfg(all(not(feature = \"blitz\"), target_arch = \"wasm32\"))]",
        );
        let gate = native
            .find("run_mode_denied()")
            .expect("native run mode gate");
        let start = native.find("match start()").expect("native start");
        assert!(gate < start);
        let plain = part(
            source,
            "#[cfg(not(feature = \"blitz\"))]\nfn main()",
            "#[cfg(test)]",
        );
        let gate = plain.find("run_mode_denied()").expect("run mode gate");
        let start = plain.find("match start()").expect("start");
        assert!(gate < start);
    }
}
