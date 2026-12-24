mod admin;
mod agent;
mod apps;
mod assets;
mod booking;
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
const SKIP_ONCE: &str = "ERPX_SKIP_LOCAL_DISCOVERY_ONCE";

#[cfg(all(unix, not(target_arch = "wasm32")))]
fn discovery_blocked(
    explicit: Option<&std::ffi::OsStr>,
    skip: Option<&std::ffi::OsStr>,
) -> bool {
    explicit.is_some_and(|value| !value.is_empty()) || skip.is_some_and(|value| value == "1")
}

#[cfg(all(unix, not(target_arch = "wasm32")))]
fn discover_local_client() {
    use std::os::unix::process::CommandExt;
    if discovery_blocked(
        std::env::var_os("ERPX_CLIENT_CONFIG").as_deref(),
        std::env::var_os(SKIP_ONCE).as_deref(),
    ) {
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

#[cfg(target_arch = "wasm32")]
fn document_cookies(document: &web_sys::Document) -> String {
    web_sys::js_sys::Reflect::get(document.as_ref(), &"cookie".into())
        .ok()
        .and_then(|value| value.as_string())
        .unwrap_or_default()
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
        select::Product::Booking => booking::BookingStandalone,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Entry {
    Workspace,
    Standalone(select::Product),
    Invalid(&'static str),
    Denied,
}

fn shared_entry(path: &str) -> bool {
    matches!(path, "/" | "/product-entry")
}

fn authorized_host(host: &str) -> bool {
    erpx_client::slug_for_host(host).is_some()
}

fn entry(path: &str, host: Option<&str>, selection: select::Selection) -> Entry {
    if host.is_some_and(|host| !authorized_host(host)) {
        return Entry::Denied;
    }
    match selection {
        select::Selection::Invalid(source) => Entry::Invalid(source),
        select::Selection::Product(product) => Entry::Standalone(product),
        select::Selection::Saved(product) => {
            if product == select::Product::Booking || !shared_entry(path) {
                Entry::Standalone(product)
            } else {
                Entry::Workspace
            }
        }
        select::Selection::None => Entry::Workspace,
    }
}

fn restored_workspace(
    product: select::Product,
    choices: &[workspace_choice::WorkspaceChoice],
    restored: &workspace_choice::WorkspaceChoice,
    work: Option<&erpx_client::WorkContext>,
) -> bool {
    let Some(work) = work else {
        return false;
    };
    let Some(scope) = workspace_choice::window_scope(work) else {
        return false;
    };
    let Some(token) = workspace_choice::scoped_key(restored, &scope) else {
        return false;
    };
    restored.product == product.slug()
        && workspace_choice::kept_path(choices, &token, &scope).is_some()
}

fn live_restored(product: select::Product) -> bool {
    let stand = select::stand("APPS");
    let (_, work, denied) = select::live_window_context(&stand.base, &stand.slug, &stand.headers);
    if denied {
        return false;
    }
    let port = workspace_choice::HttpChoicePort::new(
        stand.base.clone(),
        stand.headers.clone(),
        erpx_ui::live_transport(),
    );
    let Ok(entry) = workspace_choice::ChoicePort::entry(&port) else {
        return false;
    };
    let Some(restored) = entry.workspace.as_ref() else {
        return false;
    };
    restored_workspace(product, &entry.choices, restored, work.as_ref())
}

#[cfg(target_arch = "wasm32")]
fn entry_path_host() -> (String, Option<String>) {
    let window = web_sys::window();
    let path = window
        .as_ref()
        .and_then(|window| window.location().pathname().ok())
        .unwrap_or_default();
    let host = window
        .and_then(|window| {
            let location = window.location();
            select::host_from_parts(location.host().ok(), location.hostname().ok())
        })
        .filter(|host| !host.is_empty());
    (path, host)
}

#[cfg(not(target_arch = "wasm32"))]
fn entry_path_host() -> (String, Option<String>) {
    (String::new(), None)
}

fn foreign_pos_front(path: &str, host: Option<&str>) -> bool {
    let Some(slug) = host.and_then(erpx_client::slug_for_host) else {
        return false;
    };
    let mut parts = path.split('/');
    matches!(
        (parts.next(), parts.next(), parts.next(), parts.next(), parts.next()),
        (Some(""), Some("front"), Some(holding), Some(_), Some("pos")) if holding != slug
    )
}

#[component]
fn PosSignInRoot() -> Element {
    let Some(port) = erpx_ui::live_front_access(select::ACCOUNT_ORIGIN) else {
        return rsx! { DeniedRoot {} };
    };
    rsx! {
        div { class: "fx-root",
            style { "{CSS}" }
            erpx_ui::Login {
                port,
                scope: None,
                session_expired: None,
            }
        }
    }
}

#[test]
fn pos_front_rejects_a_foreign_holding_before_workspace_bootstrap() {
    let path = "/front/acme/co-acme/pos/branches/main/departments/ops/front-desk";
    assert!(foreign_pos_front(path, Some("northstar.jesadakorn.com")));
    assert!(!foreign_pos_front(path, Some("acme.jesadakorn.com")));
    assert!(!foreign_pos_front("/front/acme/co-acme/pms/holding", Some("localhost")));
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
    let (path, host) = entry_path_host();
    if foreign_pos_front(&path, host.as_deref()) {
        return Some(PosSignInRoot);
    }
    let selection = select::selection();
    match entry(&path, host.as_deref(), selection) {
        Entry::Denied => {
            let _ = DENIED.set(
                "this host is not an authorized ERPX workspace host; open ERPX from your authorized company host"
                    .to_owned(),
            );
            None
        }
        Entry::Workspace => None,
        Entry::Invalid(source) => {
            #[cfg(not(target_arch = "wasm32"))]
            eprintln!("erpx launcher: {}", select::invalid_reason(source));
            let _ = DENIED.set(select::invalid_reason(source));
            None
        }
        Entry::Standalone(product) => {
            if matches!(selection, select::Selection::Saved(saved) if saved == product)
                && !live_restored(product)
            {
                None
            } else {
                match catalog::open(Some(product)) {
                    Ok(Some(product)) => {
                        let _ = PRODUCT_APP.set(root(product));
                        Some(ProductRoot)
                    }
                    Ok(None) => {
                        let _ = DENIED.set(
                            "the selected product is no longer available; choose a product to launch"
                                .to_owned(),
                        );
                        None
                    }
                    Err(reason) => {
                        #[cfg(not(target_arch = "wasm32"))]
                        eprintln!("erpx launcher: {reason}");
                        let _ = DENIED.set(reason);
                        None
                    }
                }
            }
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
    use super::select;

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

    #[cfg(all(unix, not(target_arch = "wasm32")))]
    #[test]
    fn stale_restart_skip_once_blocks_rediscovery_and_preserves_explicit_config() {
        use std::ffi::OsStr;
        assert!(!super::discovery_blocked(None, None));
        assert!(!super::discovery_blocked(None, Some(OsStr::new("0"))));
        assert!(!super::discovery_blocked(Some(OsStr::new("")), None));
        assert!(super::discovery_blocked(None, Some(OsStr::new("1"))));
        assert!(super::discovery_blocked(
            Some(OsStr::new("/explicit/client.json")),
            None
        ));
        assert!(super::discovery_blocked(
            Some(OsStr::new("/explicit/client.json")),
            Some(OsStr::new("1"))
        ));
        let source = include_str!("main.rs");
        let discover = part(
            source,
            "fn discover_local_client()",
            "fn discover_local_client() {}",
        );
        assert!(source.contains("\"ERPX_SKIP_LOCAL_DISCOVERY_ONCE\""));
        assert!(discover.contains("var_os(SKIP_ONCE)"));
        assert!(discover.contains("discovery_blocked("));
        assert!(!discover.contains("set_var"));
        assert!(!discover.contains("remove_var"));
        let gate = discover.find("discovery_blocked(").expect("skip gate");
        let exec = discover.find(".exec()").expect("discovery exec");
        assert!(gate < exec);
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

    #[test]
    fn entry_authorized_host_accepts_registered_hosts_only() {
        for host in [
            "acme.jesadakorn.com",
            "northstar.jesadakorn.com",
            "admin.jesadakorn.com",
            "ezze-dev.jesadakorn.com",
            "localhost",
            "127.0.0.1",
            "ACME.jesadakorn.com:443",
        ] {
            assert!(super::authorized_host(host), "{host}");
        }
        for host in [
            "evil.example",
            "account-dev-erpx.jesadakorn.com",
            "console-dev-erpx.jesadakorn.com",
            "acme.jesadakorn.com.",
            "acme.jesadakorn.com:8443",
            "",
        ] {
            assert!(!super::authorized_host(host), "{host}");
        }
    }

    #[test]
    fn entry_shared_paths_dispatch_identically() {
        let selections = [
            select::Selection::None,
            select::Selection::Product(select::Product::Finance),
            select::Selection::Saved(select::Product::Finance),
            select::Selection::Invalid("?product="),
        ];
        for host in [Some("acme.jesadakorn.com"), Some("evil.example"), None] {
            for selection in selections {
                assert_eq!(
                    super::entry("/", host, selection),
                    super::entry("/product-entry", host, selection)
                );
            }
        }
        assert!(super::shared_entry("/"));
        assert!(super::shared_entry("/product-entry"));
        assert!(!super::shared_entry("/product-entry/"));
        assert!(!super::shared_entry("/finance/documents"));
    }

    #[test]
    fn entry_denies_foreign_hosts_on_every_path() {
        let selections = [
            select::Selection::None,
            select::Selection::Product(select::Product::Finance),
            select::Selection::Saved(select::Product::Finance),
            select::Selection::Invalid("?product="),
        ];
        for path in ["/", "/product-entry", "/finance/documents", "/applications"] {
            for selection in selections {
                assert_eq!(
                    super::entry(path, Some("evil.example"), selection),
                    super::Entry::Denied
                );
                assert_eq!(
                    super::entry(path, Some("account-dev-erpx.jesadakorn.com"), selection),
                    super::Entry::Denied
                );
            }
        }
    }

    #[test]
    fn entry_shared_none_and_stale_saved_use_workspace_startup() {
        for path in ["/", "/product-entry"] {
            assert_eq!(
                super::entry(path, Some("acme.jesadakorn.com"), select::Selection::None),
                super::Entry::Workspace
            );
            assert_eq!(
                super::entry(
                    path,
                    Some("acme.jesadakorn.com"),
                    select::Selection::Saved(select::Product::Finance)
                ),
                super::Entry::Workspace
            );
            assert_eq!(
                super::entry(
                    path,
                    Some("acme.jesadakorn.com"),
                    select::Selection::Invalid("?product=")
                ),
                super::Entry::Invalid("?product=")
            );
        }
    }

    #[test]
    fn entry_preserves_standalone_deep_links_on_authorized_hosts() {
        assert_eq!(
            super::entry(
                "/finance/documents",
                Some("acme.jesadakorn.com"),
                select::Selection::Product(select::Product::Finance)
            ),
            super::Entry::Standalone(select::Product::Finance)
        );
        assert_eq!(
            super::entry(
                "/finance/documents",
                Some("acme.jesadakorn.com"),
                select::Selection::Saved(select::Product::Finance)
            ),
            super::Entry::Standalone(select::Product::Finance)
        );
        assert_eq!(
            super::entry(
                "/",
                Some("acme.jesadakorn.com"),
                select::Selection::Product(select::Product::Finance)
            ),
            super::Entry::Standalone(select::Product::Finance)
        );
        assert_eq!(
            super::entry("", None, select::Selection::Product(select::Product::Finance)),
            super::Entry::Standalone(select::Product::Finance)
        );
    }

    #[test]
    fn entry_start_denies_catalog_failures_and_keeps_recovery_first() {
        let source = include_str!("main.rs");
        let start = part(source, "fn start()", "fn main()");
        let recovery = start.find("recovery_page()").expect("recovery first");
        let dispatch = start.find("entry(&path").expect("entry dispatch");
        assert!(recovery < dispatch);
        assert!(start.contains("Entry::Workspace => None"));
        let failure = start.find("Err(reason)").expect("catalog failure arm");
        assert!(start[failure..].contains("DENIED.set(reason)"));
        assert!(start.contains("the selected product is no longer available"));
        assert!(!start.contains("let _ = &reason"));
    }

    #[test]
    fn booking_root_dispatches_to_booking_standalone() {
        let expected: fn() -> dioxus::prelude::Element = super::booking::BookingStandalone;
        assert_eq!(super::root(select::Product::Booking), expected);
        assert_ne!(
            super::root(select::Product::Booking),
            super::root(select::Product::Finance)
        );
    }

    #[test]
    fn entry_denies_booking_on_foreign_hosts() {
        let selections = [
            select::Selection::Product(select::Product::Booking),
            select::Selection::Saved(select::Product::Booking),
        ];
        for path in ["/", "/product-entry", "/booking", "/applications"] {
            for selection in selections {
                for host in ["evil.example", "account-dev-erpx.jesadakorn.com"] {
                    assert_eq!(
                        super::entry(path, Some(host), selection),
                        super::Entry::Denied
                    );
                }
            }
        }
    }

    #[test]
    fn entry_dispatches_booking_standalone_on_authorized_hosts() {
        for path in ["/", "/product-entry", "/booking"] {
            assert_eq!(
                super::entry(
                    path,
                    Some("acme.jesadakorn.com"),
                    select::Selection::Product(select::Product::Booking)
                ),
                super::Entry::Standalone(select::Product::Booking)
            );
        }
        assert_eq!(
            super::entry(
                "/booking",
                Some("acme.jesadakorn.com"),
                select::Selection::Saved(select::Product::Booking)
            ),
            super::Entry::Standalone(select::Product::Booking)
        );
        for path in ["/", "/product-entry"] {
            assert_eq!(
                super::entry(
                    path,
                    Some("acme.jesadakorn.com"),
                    select::Selection::Saved(select::Product::Booking)
                ),
                super::Entry::Standalone(select::Product::Booking)
            );
        }
    }

    #[test]
    fn entry_does_not_claim_generic_holding_root_for_booking() {
        for path in ["/", "/product-entry"] {
            assert_eq!(
                super::entry(path, Some("acme.jesadakorn.com"), select::Selection::None),
                super::Entry::Workspace
            );
            assert_eq!(
                super::entry(
                    path,
                    Some("acme.jesadakorn.com"),
                    select::Selection::Saved(select::Product::Finance)
                ),
                super::Entry::Workspace
            );
            assert_eq!(
                super::entry(
                    path,
                    Some("acme.jesadakorn.com"),
                    select::Selection::Product(select::Product::Finance)
                ),
                super::Entry::Standalone(select::Product::Finance)
            );
            assert_eq!(
                super::entry(
                    path,
                    Some("acme.jesadakorn.com"),
                    select::Selection::Invalid("?product=booking")
                ),
                super::Entry::Invalid("?product=booking")
            );
            for host in [
                "account-dev-erpx.jesadakorn.com",
                "console-dev-erpx.jesadakorn.com",
            ] {
                assert_eq!(
                    super::entry(
                        path,
                        Some(host),
                        select::Selection::Saved(select::Product::Booking)
                    ),
                    super::Entry::Denied
                );
            }
        }
    }

    fn restored_choice(
        product: &str,
        company: &str,
        scope: &str,
        target: &str,
    ) -> super::workspace_choice::WorkspaceChoice {
        super::workspace_choice::WorkspaceChoice {
            key: format!("key-{product}-{company}"),
            label: product.to_owned(),
            kind: "work".to_owned(),
            holding: "Acme".to_owned(),
            company: "Acme Co".to_owned(),
            workspace: "Acme Co".to_owned(),
            branch: None,
            product: product.to_owned(),
            company_id: company.to_owned(),
            target: target.to_owned(),
            scope: scope.to_owned(),
        }
    }

    fn window_work(
        company: &str,
        branch: Option<&str>,
        role: Option<&str>,
    ) -> erpx_client::WorkContext {
        erpx_client::WorkContext::new(
            true,
            Vec::new(),
            Vec::new(),
            role.map(str::to_owned),
            branch.map(str::to_owned),
            None,
            None,
        )
        .with_user_id(Some("u-1".to_owned()))
        .with_company(Some(company.to_owned()), None, None)
    }

    #[test]
    fn restored_workspace_keeps_only_matching_company_branch_role_and_product() {
        let row = restored_choice(
            "sales",
            "co-acme",
            "branch:acme:bangkok:",
            "/holdings/acme/sales",
        );
        let choices = vec![row.clone()];
        let work = window_work("co-acme", Some("bangkok"), Some("manager"));
        assert!(super::restored_workspace(
            select::Product::Sales,
            &choices,
            &row,
            Some(&work)
        ));
        let holding = restored_choice(
            "sales",
            "co-acme",
            "holding:acme::",
            "/holdings/acme/sales",
        );
        let north = window_work("co-acme", Some("north"), Some("manager"));
        assert!(super::restored_workspace(
            select::Product::Sales,
            &[holding.clone()],
            &holding,
            Some(&north)
        ));
        assert!(!super::restored_workspace(
            select::Product::Sales,
            &choices,
            &row,
            Some(&window_work("co-other", Some("bangkok"), Some("manager")))
        ));
        assert!(!super::restored_workspace(
            select::Product::Sales,
            &choices,
            &row,
            Some(&north)
        ));
        assert!(!super::restored_workspace(
            select::Product::Sales,
            &choices,
            &row,
            Some(&window_work("co-acme", None, Some("manager")))
        ));
        assert!(!super::restored_workspace(
            select::Product::Sales,
            &choices,
            &row,
            Some(&window_work("co-acme", Some("bangkok"), None))
        ));
        assert!(!super::restored_workspace(
            select::Product::Sales,
            &choices,
            &row,
            Some(&window_work("co-acme", Some("bangkok"), Some("  ")))
        ));
        assert!(!super::restored_workspace(
            select::Product::Finance,
            &choices,
            &row,
            Some(&work)
        ));
        assert!(!super::restored_workspace(
            select::Product::Sales,
            &[],
            &row,
            Some(&work)
        ));
        assert!(!super::restored_workspace(
            select::Product::Sales,
            &choices,
            &row,
            None
        ));
        let evil = restored_choice(
            "sales",
            "co-acme",
            "branch:acme:bangkok:",
            "//evil.example/x",
        );
        assert!(!super::restored_workspace(
            select::Product::Sales,
            &[evil.clone()],
            &evil,
            Some(&work)
        ));
    }

    #[test]
    fn start_gates_saved_restore_before_catalog_open() {
        let source = include_str!("main.rs");
        let start = part(source, "fn start()", "fn main()");
        let gate = start
            .find("Selection::Saved(saved)")
            .expect("saved restore gate");
        let live = start.find("live_restored(product)").expect("live restore");
        let catalog = start.find("catalog::open").expect("catalog open");
        assert!(gate < live && live < catalog);
        assert!(start.contains("let selection = select::selection();"));
    }
}
