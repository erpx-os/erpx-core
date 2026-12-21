#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Product {
    Finance,
    Sales,
    Assets,
    Pos,
    Projects,
    Quality,
    Support,
    Manufacturing,
    Pms,
    Crm,
    Customer,
    Legal,
    It,
    People,
    Supply,
    Learn,
    Recruit,
    Service,
    Apps,
    Agent,
    Admin,
    Forms,
}

impl Product {
    pub fn slug(self) -> &'static str {
        match self {
            Product::Finance => "finance",
            Product::Sales => "sales",
            Product::Assets => "assets",
            Product::Pos => "pos",
            Product::Projects => "projects",
            Product::Quality => "quality",
            Product::Support => "support",
            Product::Manufacturing => "manufacturing",
            Product::Pms => "pms",
            Product::Crm => "crm",
            Product::Customer => "customer",
            Product::Legal => "legal",
            Product::It => "it",
            Product::People => "people",
            Product::Supply => "supply",
            Product::Learn => "learn",
            Product::Recruit => "recruit",
            Product::Service => "service",
            Product::Apps => "apps",
            Product::Agent => "agent",
            Product::Admin => "admin",
            Product::Forms => "forms",
        }
    }

    pub fn prefix(self) -> &'static str {
        match self {
            Product::Finance => "FINANCE",
            Product::Sales => "SALES",
            Product::Assets => "ASSETS",
            Product::Pos => "POS",
            Product::Projects => "PROJECTS",
            Product::Quality => "QUALITY",
            Product::Support => "SUPPORT",
            Product::Manufacturing => "MANUFACTURING",
            Product::Pms => "PMS",
            Product::Crm => "CRM",
            Product::Customer => "CUSTOMER",
            Product::Legal => "LEGAL",
            Product::It => "IT",
            Product::People => "PEOPLE",
            Product::Supply => "SUPPLY",
            Product::Learn => "LEARN",
            Product::Recruit => "RECRUIT",
            Product::Service => "SERVICE",
            Product::Apps => "APPS",
            Product::Agent => "AGENT",
            Product::Admin => "ADMIN",
            Product::Forms => "FORMS",
        }
    }

    pub fn from_slug(slug: &str) -> Option<Self> {
        match slug {
            "finance" => Some(Product::Finance),
            "sales" => Some(Product::Sales),
            "assets" => Some(Product::Assets),
            "pos" => Some(Product::Pos),
            "projects" => Some(Product::Projects),
            "quality" => Some(Product::Quality),
            "support" => Some(Product::Support),
            "manufacturing" => Some(Product::Manufacturing),
            "pms" => Some(Product::Pms),
            "crm" => Some(Product::Crm),
            "customer" => Some(Product::Customer),
            "legal" => Some(Product::Legal),
            "it" => Some(Product::It),
            "people" => Some(Product::People),
            "supply" => Some(Product::Supply),
            "learn" => Some(Product::Learn),
            "recruit" => Some(Product::Recruit),
            "service" => Some(Product::Service),
            "apps" => Some(Product::Apps),
            "agent" => Some(Product::Agent),
            "admin" => Some(Product::Admin),
            "forms" => Some(Product::Forms),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Selection {
    Product(Product),
    Saved(Product),
    Invalid(&'static str),
    None,
}

pub fn selected() -> Option<Product> {
    match selection() {
        Selection::Product(product) | Selection::Saved(product) => Some(product),
        Selection::Invalid(_) | Selection::None => None,
    }
}

pub fn invalid_reason(source: &str) -> String {
    format!(
        "invalid standalone selection ({source}); fix the selection or continue in the Shell below"
    )
}

fn resolve(
    explicit: Result<Option<Product>, &'static str>,
    saved: Result<Option<Product>, &'static str>,
) -> Selection {
    match explicit {
        Err(source) => Selection::Invalid(source),
        Ok(Some(product)) => Selection::Product(product),
        Ok(None) => match saved {
            Err(source) => Selection::Invalid(source),
            Ok(Some(product)) => Selection::Saved(product),
            Ok(None) => Selection::None,
        },
    }
}

pub fn selection() -> Selection {
    #[cfg(target_arch = "wasm32")]
    {
        let Some(search) = web_sys::window().and_then(|window| window.location().search().ok())
        else {
            return Selection::None;
        };
        if !search_has_product(&search) {
            let path = web_sys::window()
                .and_then(|window| window.location().pathname().ok());
            if path
                .as_deref()
                .is_some_and(crate::customer::ticket_entry_path)
            {
                return Selection::Product(Product::Customer);
            }
            if path.as_deref().is_some_and(crate::support::entry_path) {
                return Selection::Product(Product::Support);
            }
            if launcher_open_from_search(&search)
                || path.as_deref().is_some_and(applications_entry_path)
            {
                return Selection::Product(Product::Apps);
            }
            return Selection::None;
        }
        resolve(
            match product_from_search(&search) {
                Some(product) => Ok(Some(product)),
                None => Err("?product="),
            },
            Ok(None),
        )
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let args: Vec<String> = std::env::args_os()
            .skip(1)
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        let explicit = if let Some(raw) = arg_product(&args) {
            match raw.and_then(|value| Product::from_slug(&value)) {
                Some(product) => Ok(Some(product)),
                None => Err("--product"),
            }
        } else if let Some(value) = setting("ERPX_STANDALONE_PRODUCT") {
            match Product::from_slug(&value) {
                Some(product) => Ok(Some(product)),
                None => Err("ERPX_STANDALONE_PRODUCT"),
            }
        } else {
            Ok(None)
        };
        let saved = match read_saved() {
            SavedSelection::Product(product) => Ok(Some(product)),
            SavedSelection::Invalid => Err("saved selection"),
            SavedSelection::Absent => Ok(None),
        };
        resolve(explicit, saved)
    }
}

#[cfg(any(not(target_arch = "wasm32"), test))]
#[allow(dead_code)]
pub fn product_from_setting(value: &str) -> Option<Product> {
    Product::from_slug(value)
}

#[cfg(any(not(target_arch = "wasm32"), test))]
fn arg_product(args: &[String]) -> Option<Option<String>> {
    let mut index = 0;
    while index < args.len() {
        if args[index] == "--product" {
            return Some(args.get(index + 1).cloned());
        }
        if let Some(value) = args[index].strip_prefix("--product=") {
            return Some(Some(value.to_owned()));
        }
        index += 1;
    }
    None
}

#[cfg(any(not(target_arch = "wasm32"), test))]
pub fn product_from_saved(contents: &str) -> Option<Product> {
    let contents = contents
        .strip_suffix("\r\n")
        .or_else(|| contents.strip_suffix('\n'))
        .or_else(|| contents.strip_suffix('\r'))
        .unwrap_or(contents);
    Product::from_slug(contents)
}

#[cfg(any(target_arch = "wasm32", test))]
fn search_has_product(search: &str) -> bool {
    search
        .trim_start_matches('?')
        .split('&')
        .any(|pair| pair.starts_with("product="))
}

#[cfg(any(target_arch = "wasm32", test))]
pub fn product_from_search(search: &str) -> Option<Product> {
    for pair in search.trim_start_matches('?').split('&') {
        if let Some(value) = pair.strip_prefix("product=") {
            return Product::from_slug(&decode_part(value));
        }
    }
    None
}

#[cfg(any(target_arch = "wasm32", test))]
pub fn launcher_open_from_search(search: &str) -> bool {
    for pair in search.trim_start_matches('?').split('&') {
        if let Some(value) = pair.strip_prefix("launcher=") {
            return decode_part(value) == "open";
        }
    }
    false
}

#[cfg(any(target_arch = "wasm32", test))]
pub fn applications_entry_path(path: &str) -> bool {
    path == "/applications"
}

pub fn launcher_open() -> bool {
    #[cfg(target_arch = "wasm32")]
    {
        let search = web_sys::window()
            .and_then(|window| window.location().search().ok())
            .unwrap_or_default();
        let path = web_sys::window()
            .and_then(|window| window.location().pathname().ok())
            .unwrap_or_default();
        launcher_open_from_search(&search) || applications_entry_path(&path)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let args: Vec<String> = std::env::args_os()
            .skip(1)
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        launcher_open_from_args(&args)
    }
}

#[cfg(any(not(target_arch = "wasm32"), test))]
fn launcher_open_from_args(args: &[String]) -> bool {
    let mut index = 0;
    while index < args.len() {
        if args[index] == "--launcher=open" {
            return true;
        }
        if args[index] == "--launcher" && args.get(index + 1).is_some_and(|value| value == "open") {
            return true;
        }
        index += 1;
    }
    false
}

#[cfg(any(target_arch = "wasm32", test))]
pub fn catalog_from_search(search: &str) -> (Option<String>, Option<String>, Option<String>) {
    let pick = |name: &str| -> Option<String> {
        for pair in search.trim_start_matches('?').split('&') {
            if pair == name {
                return Some(String::new());
            }
            let prefix = format!("{name}=");
            if let Some(value) = pair.strip_prefix(&prefix) {
                return Some(decode_part(value));
            }
        }
        None
    };
    (
        pick("catalog_external"),
        pick("catalog_manifest"),
        pick("catalog_package_b64"),
    )
}

#[cfg(target_arch = "wasm32")]
pub fn catalog_params() -> (Option<String>, Option<String>, Option<String>) {
    match web_sys::window().and_then(|window| window.location().search().ok()) {
        Some(search) => catalog_from_search(&search),
        None => (None, None, None),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecoveryRoute {
    Forgot,
    Reset,
}

#[derive(Clone, PartialEq, Eq)]
pub struct RecoveryPage {
    pub route: RecoveryRoute,
    pub origin: Option<String>,
    pub token: Option<String>,
    pub invalid_link: bool,
}

pub const ACCOUNT_ORIGIN: &str = "https://account-dev-erpx.jesadakorn.com";

#[cfg(any(target_arch = "wasm32", test))]
pub fn recovery_route_from_path(path: &str) -> Option<RecoveryRoute> {
    match path {
        "/forgot-password" => Some(RecoveryRoute::Forgot),
        "/reset-password" => Some(RecoveryRoute::Reset),
        _ => None,
    }
}

#[cfg(any(not(target_arch = "wasm32"), test))]
fn recovery_route_from_args(args: &[String]) -> Option<RecoveryRoute> {
    for arg in args {
        match arg.as_str() {
            "--forgot-password" | "/forgot-password" => return Some(RecoveryRoute::Forgot),
            "--reset-password" | "/reset-password" => return Some(RecoveryRoute::Reset),
            _ => {}
        }
    }
    None
}

fn loopback_origin(valid: &str) -> bool {
    let Some(rest) = valid.split("://").nth(1) else {
        return false;
    };
    let host = if let Some(bracket) = rest.strip_prefix('[') {
        bracket.split(']').next().unwrap_or_default()
    } else {
        rest.split(':').next().unwrap_or_default()
    };
    matches!(host, "127.0.0.1" | "localhost" | "::1")
}

pub fn account_origin_from(value: &str) -> Option<String> {
    let valid = erpx_ui::valid_account_origin(value)?;
    if valid == ACCOUNT_ORIGIN || loopback_origin(&valid) {
        Some(valid)
    } else {
        None
    }
}

#[cfg(any(not(target_arch = "wasm32"), test))]
fn reset_token_from(value: Option<String>) -> Option<String> {
    value.filter(|item| !item.trim().is_empty())
}

pub fn recovery_route() -> Option<RecoveryRoute> {
    #[cfg(target_arch = "wasm32")]
    {
        let path = web_sys::window()?.location().pathname().ok()?;
        recovery_route_from_path(&path)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let args: Vec<String> = std::env::args_os()
            .skip(1)
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        recovery_route_from_args(&args)
    }
}

pub fn account_origin() -> Option<String> {
    #[cfg(target_arch = "wasm32")]
    {
        let origin = web_sys::window()?.location().origin().ok()?;
        account_origin_from(&origin)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        match setting("ERPX_ACCOUNT_ORIGIN") {
            Some(value) => account_origin_from(&value),
            None => Some(ACCOUNT_ORIGIN.to_owned()),
        }
    }
}

#[cfg(any(target_arch = "wasm32", test))]
fn token_count(params: &str) -> usize {
    params
        .split("&")
        .filter(|pair| !pair.is_empty())
        .filter(|pair| {
            let key = pair.split("=").next().unwrap_or(pair);
            decode_part(key).eq_ignore_ascii_case("token")
        })
        .count()
}

#[cfg(any(target_arch = "wasm32", test))]
pub fn reset_link_from(search: &str, hash: &str) -> (Option<String>, bool) {
    let combined = format!("{search}{hash}");
    let main = combined.trim_start_matches("?");
    let (query, fragment) = match main.split_once("#") {
        Some((query, fragment)) => (query, Some(fragment)),
        None => (main, None),
    };
    let mut count = token_count(query);
    if let Some(fragment) = fragment {
        let params = match fragment.split_once("?") {
            Some((_, params)) => params,
            None => fragment.strip_prefix("/").unwrap_or(fragment),
        };
        count += token_count(params);
    }
    if count > 1 {
        return (None, true);
    }
    erpx_ui::token_from_search(&combined)
}

pub fn reset_link() -> (Option<String>, bool) {
    #[cfg(target_arch = "wasm32")]
    {
        let search = web_sys::window()
            .and_then(|window| window.location().search().ok())
            .unwrap_or_default();
        let hash = web_sys::window()
            .and_then(|window| window.location().hash().ok())
            .unwrap_or_default();
        reset_link_from(&search, &hash)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        (
            reset_token_from(setting("ERPX_PASSWORD_RESET_TOKEN")),
            false,
        )
    }
}

pub fn recovery_page() -> Option<RecoveryPage> {
    let route = recovery_route()?;
    let (token, invalid_link) = match route {
        RecoveryRoute::Reset => reset_link(),
        RecoveryRoute::Forgot => (None, false),
    };
    Some(RecoveryPage {
        route,
        origin: account_origin(),
        token,
        invalid_link,
    })
}

pub fn valid_company_selector(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 200
        && !value.starts_with(' ')
        && !value.ends_with(' ')
        && value.bytes().all(|byte| (0x20..=0x7e).contains(&byte))
}

#[cfg(any(target_arch = "wasm32", test))]
fn selector_slot(raw: Option<String>) -> (Option<String>, bool) {
    match raw {
        Some(value) if valid_company_selector(&value) => (Some(value), false),
        Some(_) => (None, true),
        None => (None, false),
    }
}

#[cfg(target_arch = "wasm32")]
const COMPANY_SELECTOR_KEY: &str = "erpx:standalone-company";

#[cfg(target_arch = "wasm32")]
fn session_storage() -> Option<web_sys::wasm_bindgen::JsValue> {
    use web_sys::wasm_bindgen::JsCast;
    let storage = web_sys::js_sys::Reflect::get(
        web_sys::window()?.unchecked_ref::<web_sys::wasm_bindgen::JsValue>(),
        &web_sys::wasm_bindgen::JsValue::from("sessionStorage"),
    )
    .ok()?;
    if storage.is_null() || storage.is_undefined() {
        None
    } else {
        Some(storage)
    }
}

#[cfg(target_arch = "wasm32")]
fn storage_method(
    storage: &web_sys::wasm_bindgen::JsValue,
    name: &str,
) -> Option<web_sys::js_sys::Function> {
    use web_sys::wasm_bindgen::JsCast;
    let method =
        web_sys::js_sys::Reflect::get(storage, &web_sys::wasm_bindgen::JsValue::from(name)).ok()?;
    method.dyn_into::<web_sys::js_sys::Function>().ok()
}

#[cfg(target_arch = "wasm32")]
fn stored_value(key: &str) -> Option<String> {
    let storage = session_storage()?;
    let get_item = storage_method(&storage, "getItem")?;
    let value = get_item
        .call1(&storage, &web_sys::wasm_bindgen::JsValue::from(key))
        .ok()?;
    if value.is_null() || value.is_undefined() {
        return None;
    }
    value.as_string()
}

#[cfg(target_arch = "wasm32")]
fn remove_value(key: &str) -> bool {
    let Some(storage) = session_storage() else {
        return false;
    };
    let Some(remove_item) = storage_method(&storage, "removeItem") else {
        return false;
    };
    remove_item
        .call1(&storage, &web_sys::wasm_bindgen::JsValue::from(key))
        .is_ok()
}

#[cfg(target_arch = "wasm32")]
pub fn stored_company_selector() -> Option<String> {
    let (selector, stale) = selector_slot(stored_value(COMPANY_SELECTOR_KEY));
    if stale {
        let _ = remove_value(COMPANY_SELECTOR_KEY);
    }
    selector
}

#[cfg(target_arch = "wasm32")]
pub fn clear_company_selector() {
    let _ = remove_value(COMPANY_SELECTOR_KEY);
}

#[cfg(not(target_arch = "wasm32"))]
pub fn clear_company_selector() {}

#[cfg(any(target_arch = "wasm32", test))]
fn decode_part(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%'
            && index + 2 < bytes.len()
            && let (Some(high), Some(low)) =
                (hex_value(bytes[index + 1]), hex_value(bytes[index + 2]))
        {
            out.push(high * 16 + low);
            index += 3;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(any(target_arch = "wasm32", test))]
fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub fn setting(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|value| !value.is_empty())
}

#[cfg(target_arch = "wasm32")]
pub fn setting(_name: &str) -> Option<String> {
    None
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SavedSelection {
    Product(Product),
    Invalid,
    Absent,
}

#[cfg(not(target_arch = "wasm32"))]
pub fn selection_file() -> Option<std::path::PathBuf> {
    if let Some(file) =
        setting("ERPX_STANDALONE_SELECTION_FILE").filter(|value| header_value(value))
    {
        return Some(std::path::PathBuf::from(file));
    }
    let home = setting("HOME")?;
    #[cfg(target_os = "macos")]
    {
        let mut path = std::path::PathBuf::from(home);
        path.push("Library");
        path.push("Application Support");
        path.push("ERPX");
        path.push("standalone-product");
        Some(path)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let mut path = setting("XDG_CONFIG_HOME")
            .filter(|value| header_value(value))
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| {
                let mut path = std::path::PathBuf::from(&home);
                path.push(".config");
                path
            });
        path.push("erpx");
        path.push("standalone-product");
        Some(path)
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn read_saved() -> SavedSelection {
    let Some(path) = selection_file() else {
        return SavedSelection::Absent;
    };
    let Ok(metadata) = std::fs::metadata(&path) else {
        return SavedSelection::Absent;
    };
    if !metadata.is_file() || metadata.len() > 64 {
        return SavedSelection::Invalid;
    }
    let Ok(contents) = std::fs::read_to_string(&path) else {
        return SavedSelection::Invalid;
    };
    match product_from_saved(&contents) {
        Some(product) => SavedSelection::Product(product),
        None => SavedSelection::Invalid,
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[allow(dead_code)]
pub fn saved_selection() -> Option<Product> {
    match read_saved() {
        SavedSelection::Product(product) => Some(product),
        SavedSelection::Invalid | SavedSelection::Absent => None,
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[allow(dead_code)]
pub fn save_selection(product: Product) -> std::io::Result<()> {
    let path = selection_file().ok_or_else(|| {
        std::io::Error::new(std::io::ErrorKind::NotFound, "no saved selection location")
    })?;
    save_selection_to(&path, product)
}

#[cfg(not(target_arch = "wasm32"))]
#[allow(dead_code)]
pub fn save_selection_to(path: &std::path::Path, product: Product) -> std::io::Result<()> {
    use std::io::Write;

    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    let file_name = path
        .file_name()
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidInput, "invalid path"))?
        .to_string_lossy()
        .into_owned();
    let mut temp = path.to_path_buf();
    temp.set_file_name(format!("{file_name}.tmp-{}", std::process::id()));
    let contents = format!("{}\n", product.slug());
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;

        options.mode(0o600);
    }
    {
        let mut file = options.open(&temp)?;
        file.write_all(contents.as_bytes())?;
    }
    std::fs::rename(&temp, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&temp);
    })?;
    Ok(())
}

#[cfg(any(not(target_arch = "wasm32"), test))]
const MAX_REVISION: u64 = 9_007_199_254_740_991;

#[cfg(any(not(target_arch = "wasm32"), test))]
fn valid_slug(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_' || byte == b'-'
        })
}

#[cfg(any(not(target_arch = "wasm32"), test))]
fn normalize_slug(value: &str) -> Option<String> {
    let lowered = value.to_ascii_lowercase();
    valid_slug(&lowered).then_some(lowered)
}

#[cfg(any(not(target_arch = "wasm32"), test))]
fn label_slug(value: &str) -> bool {
    valid_slug(value)
        && value
            .bytes()
            .next()
            .is_some_and(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
        && value
            .bytes()
            .next_back()
            .is_some_and(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
        && value
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}

#[cfg(any(not(target_arch = "wasm32"), test))]
fn printable(value: &str) -> bool {
    !value.is_empty() && value.len() <= 256 && value.chars().all(|ch| (' '..='~').contains(&ch))
}

#[cfg(any(not(target_arch = "wasm32"), test))]
fn visible_ascii(value: &str) -> bool {
    !value.is_empty() && value.bytes().all(|byte| (0x21..=0x7e).contains(&byte))
}

#[cfg(any(not(target_arch = "wasm32"), test))]
fn header_value(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 8192
        && !value.starts_with(' ')
        && !value.ends_with(' ')
        && value.bytes().all(|byte| (0x20..=0x7e).contains(&byte))
}

#[cfg(any(not(target_arch = "wasm32"), test))]
fn valid_host(value: &str) -> bool {
    if value.is_empty() || value.len() > 253 || !visible_ascii(value) || value.contains("..") {
        return false;
    }
    if !value
        .bytes()
        .next()
        .is_some_and(|byte| byte.is_ascii_alphanumeric())
        || !value
            .bytes()
            .next_back()
            .is_some_and(|byte| byte.is_ascii_alphanumeric())
    {
        return false;
    }
    if !value
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_' | b':'))
    {
        return false;
    }
    let mut parts = value.split(':');
    let host = parts.next().unwrap_or_default();
    if host.is_empty() {
        return false;
    }
    match parts.next() {
        None => parts.next().is_none(),
        Some(port) => {
            parts.next().is_none()
                && !port.is_empty()
                && port.len() <= 5
                && port.bytes().all(|byte| byte.is_ascii_digit())
        }
    }
}

#[cfg(any(not(target_arch = "wasm32"), test))]
fn parse_revision(value: &str) -> Option<u64> {
    let revision: u64 = value.parse().ok()?;
    (revision <= MAX_REVISION).then_some(revision)
}

#[cfg(any(not(target_arch = "wasm32"), test))]
fn parse_version(value: &str) -> Option<u64> {
    let version: u64 = value.parse().ok()?;
    (version != 0).then_some(version)
}

#[cfg(any(not(target_arch = "wasm32"), test))]
#[allow(dead_code)]
fn identity(
    company: Option<String>,
    user: Option<String>,
    revision: Option<String>,
    version: Option<String>,
) -> Option<(String, String, u64, u64)> {
    let company = company?;
    let user = user?;
    if !printable(&company) || !printable(&user) {
        return None;
    }
    Some((
        company,
        user,
        parse_revision(&revision?)?,
        parse_version(&version?)?,
    ))
}

#[cfg(any(target_arch = "wasm32", test))]
fn slug_for_host(host: &str) -> Option<&'static str> {
    erpx_client::slug_for_host(host)
}

pub struct Stand {
    pub slug: String,
    pub base: String,
    pub headers: Vec<(String, String)>,
}

pub fn stand(prefix: &str) -> Stand {
    let slug = slug(prefix);
    Stand {
        base: base(prefix),
        headers: headers(prefix, &slug),
        slug,
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn slug(prefix: &str) -> String {
    setting(&format!("ERPX_{prefix}_SLUG"))
        .and_then(|value| normalize_slug(&value))
        .unwrap_or_default()
}

#[cfg(target_arch = "wasm32")]
fn slug(_prefix: &str) -> String {
    web_sys::window()
        .and_then(|window| window.location().hostname().ok())
        .and_then(|host| slug_for_host(&host).map(str::to_owned))
        .unwrap_or_default()
}

#[cfg(not(target_arch = "wasm32"))]
fn base(prefix: &str) -> String {
    setting(&format!("ERPX_{prefix}_BASE_URL"))
        .or_else(|| setting("ERPX_INBOX_BASE_URL"))
        .unwrap_or_else(|| "http://127.0.0.1:3100".to_owned())
}

#[cfg(target_arch = "wasm32")]
fn base(_prefix: &str) -> String {
    String::new()
}

#[cfg(not(target_arch = "wasm32"))]
fn headers(prefix: &str, slug: &str) -> Vec<(String, String)> {
    let mut headers = Vec::new();
    if let Some(cookie) = setting("ERPX_INBOX_COOKIE").filter(|value| header_value(value)) {
        headers.push(("cookie".to_owned(), cookie));
    }
    let host = setting(&format!("ERPX_{prefix}_HOST"))
        .filter(|value| valid_host(value))
        .or_else(|| label_slug(slug).then(|| format!("{slug}.erpx.localhost:3443")));
    if let Some(host) = host {
        headers.push(("host".to_owned(), host));
    }
    headers
}

#[cfg(target_arch = "wasm32")]
fn headers(_prefix: &str, _slug: &str) -> Vec<(String, String)> {
    Vec::new()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContextProblem {
    pub variable: String,
    pub missing: bool,
}

impl std::fmt::Display for ContextProblem {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.missing {
            write!(formatter, "missing {}", self.variable)
        } else {
            write!(formatter, "invalid {}", self.variable)
        }
    }
}

impl std::error::Error for ContextProblem {}

pub fn context_checked(prefix: &str) -> Result<Option<erpx_client::Context>, ContextProblem> {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = prefix;
        Ok(None)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        build_context(
            prefix,
            setting(&format!("ERPX_{prefix}_COMPANY")),
            setting(&format!("ERPX_{prefix}_USER")),
            setting(&format!("ERPX_{prefix}_REVISION")),
            setting(&format!("ERPX_{prefix}_ASSIGNMENT_VERSION")),
            setting(&format!("ERPX_{prefix}_BRANCH")),
            setting(&format!("ERPX_{prefix}_DEPARTMENT")),
        )
    }
}

pub fn context(prefix: &str) -> Option<erpx_client::Context> {
    context_checked(prefix).ok().flatten()
}

#[cfg(any(not(target_arch = "wasm32"), test))]
fn build_context(
    prefix: &str,
    company: Option<String>,
    user: Option<String>,
    revision: Option<String>,
    version: Option<String>,
    branch: Option<String>,
    department: Option<String>,
) -> Result<Option<erpx_client::Context>, ContextProblem> {
    if company.is_none()
        && user.is_none()
        && revision.is_none()
        && version.is_none()
        && branch.is_none()
        && department.is_none()
    {
        return Ok(None);
    }
    let variable = |suffix: &str| format!("ERPX_{prefix}_{suffix}");
    let problem = |suffix: &str, missing: bool| ContextProblem {
        variable: variable(suffix),
        missing,
    };
    let company = company.ok_or_else(|| problem("COMPANY", true))?;
    if !printable(&company) {
        return Err(problem("COMPANY", false));
    }
    let user = user.ok_or_else(|| problem("USER", true))?;
    if !printable(&user) {
        return Err(problem("USER", false));
    }
    let revision_raw = revision.ok_or_else(|| problem("REVISION", true))?;
    let revision = parse_revision(&revision_raw).ok_or_else(|| problem("REVISION", false))?;
    let version_raw = version.ok_or_else(|| problem("ASSIGNMENT_VERSION", true))?;
    let version =
        parse_version(&version_raw).ok_or_else(|| problem("ASSIGNMENT_VERSION", false))?;
    if branch.as_deref().is_some_and(|value| !valid_slug(value)) {
        return Err(problem("BRANCH", false));
    }
    if department
        .as_deref()
        .is_some_and(|value| !valid_slug(value))
    {
        return Err(problem("DEPARTMENT", false));
    }
    erpx_client::Context::new(company, user, revision, version, branch, department)
        .map(Some)
        .ok_or_else(|| problem("COMPANY", false))
}

#[cfg(test)]
mod tests {
    use super::{
        ContextProblem, Product, RecoveryRoute, Selection, account_origin_from,
        applications_entry_path, arg_product, build_context, catalog_from_search, header_value,
        identity, invalid_reason, label_slug, launcher_open_from_args,
        launcher_open_from_search,
        normalize_slug, product_from_saved, product_from_search, product_from_setting,
        recovery_route_from_args, recovery_route_from_path, reset_link_from, reset_token_from,
        resolve, selector_slot, slug_for_host, valid_company_selector, valid_host, valid_slug,
        visible_ascii,
    };

    #[test]
    fn launcher_open_search_needs_the_open_value() {
        assert!(launcher_open_from_search("?launcher=open"));
        assert!(launcher_open_from_search("?a=1&launcher=open&b=2"));
        assert!(launcher_open_from_search("launcher=open"));
        assert!(!launcher_open_from_search("?launcher=closed"));
        assert!(!launcher_open_from_search("?launcher="));
        assert!(!launcher_open_from_search("?product=apps"));
        assert!(!launcher_open_from_search(""));
    }

    #[test]
    fn applications_entry_path_is_exact() {
        assert!(applications_entry_path("/applications"));
        assert!(!applications_entry_path("/applications/"));
        assert!(!applications_entry_path("/"));
        assert!(!applications_entry_path("/applications/extra"));
    }

    #[test]
    fn launcher_open_args_accept_both_spellings() {
        assert!(launcher_open_from_args(&["--launcher=open".to_owned()]));
        assert!(launcher_open_from_args(&[
            "--launcher".to_owned(),
            "open".to_owned()
        ]));
        assert!(!launcher_open_from_args(&[
            "--launcher".to_owned(),
            "closed".to_owned()
        ]));
        assert!(!launcher_open_from_args(&[]));
    }

    #[test]
    fn product_from_search_accepts_whitelisted_slugs() {
        assert_eq!(
            product_from_search("?product=finance"),
            Some(Product::Finance)
        );
        assert_eq!(product_from_search("?product=pos"), Some(Product::Pos));
        assert_eq!(product_from_search("?product=apps"), Some(Product::Apps));
        assert_eq!(product_from_search("product=it"), Some(Product::It));
    }

    #[test]
    fn product_from_search_rejects_unknown_and_case_variants() {
        assert_eq!(product_from_search("?product=bogus"), None);
        assert_eq!(product_from_search("?product=Finance"), None);
        assert_eq!(product_from_search("?product="), None);
        assert_eq!(product_from_search(""), None);
        assert_eq!(product_from_search("?other=finance"), None);
    }

    #[test]
    fn product_from_search_ignores_company_and_role_params() {
        assert_eq!(
            product_from_search("?company=evil&role=admin&product=crm"),
            Some(Product::Crm)
        );
        assert_eq!(product_from_search("?company=evil&user=root"), None);
    }

    #[test]
    fn product_from_search_first_value_wins_and_decodes() {
        assert_eq!(
            product_from_search("?product=finance&product=sales"),
            Some(Product::Finance)
        );
        assert_eq!(product_from_search("?product=%70os"), Some(Product::Pos));
        assert_eq!(product_from_search("?product=%zz"), None);
    }

    #[test]
    fn catalog_from_search_reads_external_claim_and_bundle() {
        assert_eq!(
            catalog_from_search(
                "?product=finance&catalog_external=1&catalog_manifest=%7B%22schema%22%3A1%7D&catalog_package_b64=QUJD"
            ),
            (
                Some("1".to_owned()),
                Some("{\"schema\":1}".to_owned()),
                Some("QUJD".to_owned())
            )
        );
        assert_eq!(catalog_from_search("?product=finance"), (None, None, None));
        assert_eq!(
            catalog_from_search("?company=evil&role=admin&user=root"),
            (None, None, None)
        );
    }

    #[test]
    fn catalog_from_search_presence_first_wins_and_prefix_safety() {
        assert_eq!(
            catalog_from_search("?catalog_external"),
            (Some(String::new()), None, None)
        );
        assert_eq!(
            catalog_from_search("?catalog_manifest=&catalog_package_b64="),
            (None, Some(String::new()), Some(String::new()))
        );
        assert_eq!(
            catalog_from_search("?catalog_manifest=x&catalog_manifest=y"),
            (None, Some("x".to_owned()), None)
        );
        assert_eq!(
            catalog_from_search("?catalog_external_x=1&catalog_manifests=y"),
            (None, None, None)
        );
    }

    #[test]
    fn valid_company_selector_requires_identifier_shape() {
        assert!(valid_company_selector("acme-co"));
        assert!(valid_company_selector("company"));
        assert!(valid_company_selector("h003"));
        assert!(valid_company_selector("alternate-company"));
        assert!(valid_company_selector("a b"));
        assert!(valid_company_selector(&"a".repeat(200)));
        assert!(!valid_company_selector(""));
        assert!(!valid_company_selector(&"a".repeat(201)));
        assert!(!valid_company_selector(" acme"));
        assert!(!valid_company_selector("acme "));
        assert!(!valid_company_selector("acme\nco"));
        assert!(!valid_company_selector("café"));
    }

    #[test]
    fn selector_slot_clears_only_present_invalid_values() {
        assert_eq!(
            selector_slot(Some("acme-co".to_owned())),
            (Some("acme-co".to_owned()), false)
        );
        assert_eq!(selector_slot(None), (None, false));
        for stale in ["", " acme", "acme ", "acme\nco", "café"] {
            assert_eq!(
                selector_slot(Some(stale.to_owned())),
                (None, true),
                "{stale:?}"
            );
        }
        assert_eq!(selector_slot(Some("a".repeat(201))), (None, true));
    }

    #[test]
    fn slug_for_host_maps_each_registered_holding_host_to_its_slug() {
        assert_eq!(slug_for_host("acme.jesadakorn.com"), Some("acme"));
        assert_eq!(slug_for_host("northstar.jesadakorn.com"), Some("northstar"));
        assert_eq!(slug_for_host("admin.jesadakorn.com"), Some("erpx"));
        assert_eq!(slug_for_host("ezze-dev.jesadakorn.com"), Some("ezze"));
    }

    #[test]
    fn slug_for_host_maps_loopback_hosts_to_the_local_slug() {
        assert_eq!(slug_for_host("localhost"), Some("local"));
        assert_eq!(slug_for_host("127.0.0.1"), Some("local"));
        assert_eq!(slug_for_host("::1"), Some("local"));
        assert_eq!(slug_for_host("LOCALHOST"), Some("local"));
        assert_eq!(slug_for_host("127.0.0.1:443"), Some("local"));
    }

    #[test]
    fn slug_for_host_rejects_the_account_and_retired_console_hosts() {
        assert_eq!(slug_for_host("account-dev-erpx.jesadakorn.com"), None);
        assert_eq!(slug_for_host("console-dev-erpx.jesadakorn.com"), None);
    }

    #[test]
    fn slug_for_host_rejects_unknown_and_empty_hosts() {
        assert_eq!(slug_for_host("example.com"), None);
        assert_eq!(slug_for_host(""), None);
        assert_eq!(slug_for_host("acme.jesadakorn.com."), None);
        assert_eq!(slug_for_host("evil.jesadakorn.com"), None);
        assert_eq!(slug_for_host("acme.erpx.localhost"), None);
        assert_eq!(slug_for_host("localhost:8443"), None);
        assert_eq!(slug_for_host("[::1]"), None);
    }

    #[test]
    fn slug_for_host_ignores_host_case_and_the_default_https_port() {
        assert_eq!(slug_for_host("ACME.JESADAKORN.COM"), Some("acme"));
        assert_eq!(slug_for_host("acme.jesadakorn.com:443"), Some("acme"));
        assert_eq!(slug_for_host("acme.jesadakorn.com:8443"), None);
    }

    #[test]
    fn slug_for_host_matches_platform_client() {
        for host in [
            "acme.jesadakorn.com",
            "northstar.jesadakorn.com",
            "admin.jesadakorn.com",
            "ezze-dev.jesadakorn.com",
            "localhost",
            "127.0.0.1",
            "::1",
            "LOCALHOST",
            "127.0.0.1:443",
            "account-dev-erpx.jesadakorn.com",
            "console-dev-erpx.jesadakorn.com",
            "example.com",
            "",
            "acme.jesadakorn.com.",
            "evil.jesadakorn.com",
            "acme.erpx.localhost",
            "localhost:8443",
            "[::1]",
            "ACME.JESADAKORN.COM",
            "acme.jesadakorn.com:443",
            "acme.jesadakorn.com:8443",
        ] {
            assert_eq!(
                slug_for_host(host),
                erpx_client::slug_for_host(host),
                "{host:?}"
            );
        }
    }

    #[test]
    fn recovery_route_from_path_accepts_only_the_exact_account_paths() {
        assert_eq!(
            recovery_route_from_path("/forgot-password"),
            Some(RecoveryRoute::Forgot)
        );
        assert_eq!(
            recovery_route_from_path("/reset-password"),
            Some(RecoveryRoute::Reset)
        );
        for path in [
            "",
            "/",
            "/forgot-password/",
            "/reset-password/extra",
            "//reset-password",
            "/Forgot-Password",
            "/front-access/reset-password",
            "reset-password",
        ] {
            assert_eq!(recovery_route_from_path(path), None, "{path:?}");
        }
    }

    #[test]
    fn recovery_route_from_args_first_explicit_flag_wins() {
        let args = |items: &[&str]| {
            items
                .iter()
                .map(|item| item.to_string())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            recovery_route_from_args(&args(&["--forgot-password"])),
            Some(RecoveryRoute::Forgot)
        );
        assert_eq!(
            recovery_route_from_args(&args(&["--product", "finance", "/reset-password"])),
            Some(RecoveryRoute::Reset)
        );
        assert_eq!(
            recovery_route_from_args(&args(&["--reset-password", "--forgot-password"])),
            Some(RecoveryRoute::Reset)
        );
        assert_eq!(
            recovery_route_from_args(&args(&["--product=finance"])),
            None
        );
        assert_eq!(recovery_route_from_args(&args(&[])), None);
    }

    #[test]
    fn account_origin_from_accepts_only_exact_account_or_loopback() {
        assert_eq!(
            account_origin_from("https://account-dev-erpx.jesadakorn.com").as_deref(),
            Some("https://account-dev-erpx.jesadakorn.com")
        );
        assert_eq!(
            account_origin_from("https://ACCOUNT-DEV-ERPX.JESADAKORN.COM:443/").as_deref(),
            Some("https://account-dev-erpx.jesadakorn.com")
        );
        assert_eq!(
            account_origin_from("http://127.0.0.1:3101").as_deref(),
            Some("http://127.0.0.1:3101")
        );
        assert_eq!(
            account_origin_from("http://localhost:3100").as_deref(),
            Some("http://localhost:3100")
        );
        assert_eq!(
            account_origin_from("http://[::1]:3101").as_deref(),
            Some("http://[::1]:3101")
        );
        for origin in [
            "",
            "https://evil.example",
            "https://acme.jesadakorn.com",
            "http://account-dev-erpx.jesadakorn.com",
            "https://user@account-dev-erpx.jesadakorn.com",
            "https://account-dev-erpx.jesadakorn.com/path",
            "https://account-dev-erpx.jesadakorn.com?next=https://evil.example",
            "//account-dev-erpx.jesadakorn.com",
        ] {
            assert_eq!(account_origin_from(origin), None, "{origin:?}");
        }
    }

    #[test]
    fn reset_token_from_rejects_absent_and_blank_values() {
        assert_eq!(reset_token_from(None), None);
        assert_eq!(reset_token_from(Some(String::new())), None);
        assert_eq!(reset_token_from(Some("   ".to_owned())), None);
        assert_eq!(
            reset_token_from(Some("proof-value".to_owned())),
            Some("proof-value".to_owned())
        );
    }

    #[test]
    fn reset_link_from_reads_fragment_and_rejects_duplicate_tokens() {
        assert_eq!(
            reset_link_from("?token=abc", ""),
            (Some("abc".to_owned()), false)
        );
        assert_eq!(
            reset_link_from("", "#token=frag"),
            (Some("frag".to_owned()), false)
        );
        assert_eq!(
            reset_link_from("?a=1", "#token=frag&y=2"),
            (Some("frag".to_owned()), false)
        );
        assert_eq!(
            reset_link_from("?a=1", "#/reset?token=frag"),
            (Some("frag".to_owned()), false)
        );
        assert_eq!(reset_link_from("?token=", ""), (None, false));
        assert_eq!(reset_link_from("?a=1", "#section"), (None, false));
        assert_eq!(
            reset_link_from("?error=E", "#token=t"),
            (Some("t".to_owned()), true)
        );
        assert_eq!(
            reset_link_from("?tokens=a&token=b", ""),
            (Some("b".to_owned()), false)
        );
        assert_eq!(reset_link_from("?token=a&token=b", ""), (None, true));
        assert_eq!(reset_link_from("", "#token=a&token=b"), (None, true));
        assert_eq!(reset_link_from("?token=q", "#token=f"), (None, true));
        assert_eq!(reset_link_from("?TOKEN=a", "#token=b"), (None, true));
        assert_eq!(reset_link_from("?%74oken=a", "#token=b"), (None, true));
        assert_eq!(reset_link_from("?token=&token=b", ""), (None, true));
        assert_eq!(reset_link_from("?token=a", "#%74oken=b"), (None, true));
    }

    #[test]
    fn product_from_setting_accepts_only_exact_whitelisted_slugs() {
        assert_eq!(product_from_setting("finance"), Some(Product::Finance));
        assert_eq!(product_from_setting("apps"), Some(Product::Apps));
        assert_eq!(product_from_setting("Finance"), None);
        assert_eq!(product_from_setting(" finance"), None);
        assert_eq!(product_from_setting("finance "), None);
        assert_eq!(product_from_setting("finance\n"), None);
        assert_eq!(product_from_setting("%66inance"), None);
        assert_eq!(product_from_setting("bogus"), None);
        assert_eq!(product_from_setting(""), None);
    }

    #[test]
    fn arg_product_reads_explicit_native_launch_selection() {
        let args = |items: &[&str]| {
            items
                .iter()
                .map(|item| item.to_string())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            arg_product(&args(&["--product=finance"])),
            Some(Some("finance".to_owned()))
        );
        assert_eq!(
            arg_product(&args(&["--other", "--product", "pos"])),
            Some(Some("pos".to_owned()))
        );
        assert_eq!(
            arg_product(&args(&["--product=finance", "--product=sales"])),
            Some(Some("finance".to_owned()))
        );
        assert_eq!(arg_product(&args(&["--product"])), Some(None));
        assert_eq!(
            arg_product(&args(&["--product="])),
            Some(Some(String::new()))
        );
        assert_eq!(arg_product(&args(&["--window", "1"])), None);
        assert_eq!(arg_product(&args(&[])), None);
    }

    #[test]
    fn product_from_saved_accepts_one_trailing_newline_only() {
        assert_eq!(product_from_saved("finance\n"), Some(Product::Finance));
        assert_eq!(product_from_saved("pos\r\n"), Some(Product::Pos));
        assert_eq!(product_from_saved("apps\r"), Some(Product::Apps));
        assert_eq!(product_from_saved("crm"), Some(Product::Crm));
        assert_eq!(product_from_saved("Finance\n"), None);
        assert_eq!(product_from_saved(" finance\n"), None);
        assert_eq!(product_from_saved("finance \n"), None);
        assert_eq!(product_from_saved("finance\npos\n"), None);
        assert_eq!(product_from_saved("finance\n\n"), None);
        assert_eq!(product_from_saved(""), None);
        assert_eq!(product_from_saved("bogus\n"), None);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn save_selection_to_round_trips_through_saved_contents() {
        use super::save_selection_to;

        let dir = std::env::temp_dir().join(format!("erpx-select-test-{}", std::process::id()));
        let path = dir.join("standalone-product");
        let contents = save_selection_to(&path, Product::Pos)
            .and_then(|()| std::fs::read_to_string(&path))
            .ok();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(contents.as_deref(), Some("pos\n"));
        assert_eq!(
            contents.and_then(|contents| product_from_saved(&contents)),
            Some(Product::Pos)
        );
    }

    #[test]
    fn identity_requires_explicit_company_user_revision_and_version() {
        let full = || {
            (
                Some("acme-co".to_owned()),
                Some("local-dev".to_owned()),
                Some("0".to_owned()),
                Some("1".to_owned()),
            )
        };
        let (company, user, revision, version) = full();
        assert_eq!(
            identity(company, user, revision, version),
            Some(("acme-co".to_owned(), "local-dev".to_owned(), 0, 1))
        );
        let (company, user, revision, version) = full();
        assert_eq!(identity(None, user, revision, version), None);
        let (company, user, revision, version) = full();
        assert_eq!(identity(company, None, revision, version), None);
        let (company, user, revision, version) = full();
        assert_eq!(identity(company, user, None, version), None);
        let (company, user, revision, _) = full();
        assert_eq!(identity(company, user, revision, None), None);
        let (company, user, _, version) = full();
        assert_eq!(identity(company, user, Some("x".to_owned()), version), None);
        let (company, user, revision, _) = full();
        assert_eq!(
            identity(company, user, revision, Some("x".to_owned())),
            None
        );
    }

    #[test]
    fn identity_rejects_phantom_and_out_of_range_values() {
        let some = |value: &str| Some(value.to_owned());
        assert_eq!(
            identity(some("acme\nco"), some("local-dev"), some("0"), some("1")),
            None
        );
        assert_eq!(
            identity(some("acme-co"), some("café"), some("0"), some("1")),
            None
        );
        assert_eq!(
            identity(
                some(&"a".repeat(257)),
                some("local-dev"),
                some("0"),
                some("1")
            ),
            None
        );
        assert_eq!(
            identity(
                some("acme-co"),
                some("local-dev"),
                some("9007199254740992"),
                some("1")
            ),
            None
        );
        assert_eq!(
            identity(some("acme-co"), some("local-dev"), some("0"), some("0")),
            None
        );
        assert_eq!(
            identity(
                some("acme-co"),
                some("local-dev"),
                some("9007199254740991"),
                some("1")
            ),
            Some((
                "acme-co".to_owned(),
                "local-dev".to_owned(),
                9_007_199_254_740_991,
                1
            ))
        );
    }

    #[test]
    fn valid_slug_matches_client_rules() {
        assert!(valid_slug("acme"));
        assert!(valid_slug("northstar"));
        assert!(valid_slug("ezze-dev"));
        assert!(valid_slug("acme_co"));
        assert!(valid_slug("a1"));
        assert!(valid_slug("-acme"));
        assert!(valid_slug("acme-"));
        assert!(valid_slug(&"a".repeat(128)));
        assert!(!valid_slug(""));
        assert!(!valid_slug("Acme"));
        assert!(!valid_slug("acme.com"));
        assert!(!valid_slug("ac me"));
        assert!(!valid_slug("acme\r\nx"));
        assert!(!valid_slug(&"a".repeat(129)));
    }

    #[test]
    fn normalize_slug_lowercases_before_client_validation() {
        assert_eq!(normalize_slug("Acme"), Some("acme".to_owned()));
        assert_eq!(normalize_slug("NORTHSTAR"), Some("northstar".to_owned()));
        assert_eq!(normalize_slug("Ezze_Dev"), Some("ezze_dev".to_owned()));
        assert_eq!(normalize_slug("acme.com"), None);
        assert_eq!(normalize_slug("ac me"), None);
        assert_eq!(normalize_slug(""), None);
    }

    #[test]
    fn label_slug_rejects_values_unsafe_as_host_labels() {
        assert!(label_slug("acme"));
        assert!(label_slug("ezze-dev"));
        assert!(label_slug("a1"));
        assert!(!label_slug("acme_co"));
        assert!(!label_slug("-acme"));
        assert!(!label_slug("acme-"));
        assert!(!label_slug(""));
    }

    #[test]
    fn visible_ascii_rejects_header_injection() {
        assert!(visible_ascii("acme.jesadakorn.com:443"));
        assert!(visible_ascii("session=abc-123"));
        assert!(!visible_ascii(""));
        assert!(!visible_ascii("a b"));
        assert!(!visible_ascii("a\r\nb"));
        assert!(!visible_ascii("a\x7fb"));
        assert!(!visible_ascii("café"));
    }

    #[test]
    fn header_value_allows_cookie_spaces_and_rejects_controls() {
        assert!(header_value("session=abc-123"));
        assert!(header_value("a=1; b=2"));
        assert!(header_value(&"a".repeat(8192)));
        assert!(!header_value(""));
        assert!(!header_value(" a=1"));
        assert!(!header_value("a=1 "));
        assert!(!header_value("a\tb"));
        assert!(!header_value("a\r\nb"));
        assert!(!header_value("a\x7fb"));
        assert!(!header_value("café"));
        assert!(!header_value(&"a".repeat(8193)));
    }

    #[test]
    fn valid_host_accepts_hosts_and_rejects_spoofing() {
        assert!(valid_host("acme.jesadakorn.com:443"));
        assert!(valid_host("acme.erpx.localhost:3443"));
        assert!(valid_host("127.0.0.1:3100"));
        assert!(!valid_host(""));
        assert!(!valid_host("acme erpx"));
        assert!(!valid_host("acme\r\nx"));
        assert!(!valid_host("-acme.com"));
        assert!(!valid_host("acme.com-"));
        assert!(!valid_host("acme..com"));
        assert!(!valid_host("acme.com:"));
        assert!(!valid_host("acme.com:443x"));
        assert!(!valid_host("acme.com:443:1"));
        assert!(!valid_host("café.com"));
    }

    #[test]
    fn build_context_absent_is_none_and_partial_is_visible_error() {
        assert_eq!(
            build_context("POS", none(), none(), none(), none(), none(), none()),
            Ok(None)
        );
        assert_eq!(
            build_context("POS", none(), none(), none(), none(), some("bkk"), none()),
            Err(ContextProblem {
                variable: "ERPX_POS_COMPANY".to_owned(),
                missing: true,
            })
        );
        assert_eq!(
            build_context(
                "POS",
                some("acme-co"),
                some("local-dev"),
                none(),
                none(),
                none(),
                none()
            ),
            Err(ContextProblem {
                variable: "ERPX_POS_REVISION".to_owned(),
                missing: true,
            })
        );
    }

    #[test]
    fn build_context_validates_saved_values_without_defaults() {
        let context = build_context(
            "POS",
            some("acme-co"),
            some("local-dev"),
            some("7"),
            some("3"),
            some("bkk_1"),
            some("pay-roll"),
        )
        .ok()
        .flatten();
        let context = context.expect("valid saved context");
        assert_eq!(context.company(), "acme-co");
        assert_eq!(context.assignment(), "local-dev");
        assert_eq!(context.revision(), 7);
        assert_eq!(context.assignment_version(), 3);
        assert_eq!(context.branch(), Some("bkk_1"));
        assert_eq!(context.department(), Some("pay-roll"));
        assert_eq!(
            build_context(
                "POS",
                some("acme-co"),
                some("local-dev"),
                some("7"),
                some("0"),
                none(),
                none()
            ),
            Err(ContextProblem {
                variable: "ERPX_POS_ASSIGNMENT_VERSION".to_owned(),
                missing: false,
            })
        );
        assert_eq!(
            build_context(
                "POS",
                some("acme-co"),
                some("local-dev"),
                some("9007199254740992"),
                some("1"),
                none(),
                none()
            ),
            Err(ContextProblem {
                variable: "ERPX_POS_REVISION".to_owned(),
                missing: false,
            })
        );
        assert_eq!(
            build_context(
                "POS",
                some("acme-co"),
                some("local-dev"),
                some("7"),
                some("1"),
                some("Bangkok"),
                none()
            ),
            Err(ContextProblem {
                variable: "ERPX_POS_BRANCH".to_owned(),
                missing: false,
            })
        );
        assert_eq!(
            build_context(
                "POS",
                some("acme\nco"),
                some("local-dev"),
                some("7"),
                some("1"),
                none(),
                none()
            ),
            Err(ContextProblem {
                variable: "ERPX_POS_COMPANY".to_owned(),
                missing: false,
            })
        );
    }

    fn some(value: &str) -> Option<String> {
        Some(value.to_owned())
    }

    fn none() -> Option<String> {
        None
    }

    #[test]
    fn resolve_prefers_explicit_then_saved_and_keeps_invalid_visible() {
        assert_eq!(
            resolve(Ok(Some(Product::Pos)), Ok(Some(Product::Finance))),
            Selection::Product(Product::Pos)
        );
        assert_eq!(
            resolve(Err("--product"), Ok(Some(Product::Finance))),
            Selection::Invalid("--product")
        );
        assert_eq!(
            resolve(Ok(None), Ok(Some(Product::Finance))),
            Selection::Saved(Product::Finance)
        );
        assert_eq!(
            resolve(Ok(None), Err("saved selection")),
            Selection::Invalid("saved selection")
        );
        assert_eq!(resolve(Ok(None), Ok(None)), Selection::None);
        assert_eq!(
            invalid_reason("--product"),
            "invalid standalone selection (--product); fix the selection or continue in the Shell below"
        );
    }

    #[test]
    fn every_product_slug_round_trips() {
        for slug in [
            "finance",
            "sales",
            "assets",
            "pos",
            "projects",
            "quality",
            "support",
            "manufacturing",
            "pms",
            "crm",
            "customer",
            "legal",
            "it",
            "people",
            "supply",
            "learn",
            "recruit",
            "service",
            "apps",
            "agent",
            "admin",
            "forms",
        ] {
            assert_eq!(Product::from_slug(slug).map(|p| p.slug()), Some(slug));
        }
    }
}
