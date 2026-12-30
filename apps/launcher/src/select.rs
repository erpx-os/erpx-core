#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Product {
    Account,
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
    Booking,
    Operations,
}

impl Product {
    pub fn slug(self) -> &'static str {
        match self {
            Product::Account => "account",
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
            Product::Booking => "booking",
            Product::Operations => "operations",
        }
    }

    pub fn prefix(self) -> &'static str {
        match self {
            Product::Account => "ACCOUNT",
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
            Product::Booking => "BOOKING",
            Product::Operations => "OPERATIONS",
        }
    }

    pub fn from_slug(slug: &str) -> Option<Self> {
        match slug {
            "account" => Some(Product::Account),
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
            "booking" => Some(Product::Booking),
            "operations" => Some(Product::Operations),
            _ => None,
        }
    }

    pub fn from_section(section: &str) -> Option<Self> {
        match section {
            "finance" => Some(Product::Finance),
            "sales" => Some(Product::Sales),
            "crm" => Some(Product::Crm),
            "support" => Some(Product::Support),
            "procurement" => Some(Product::Supply),
            "quality" => Some(Product::Quality),
            "legal" => Some(Product::Legal),
            "identity_access" => Some(Product::It),
            "customer_360" => Some(Product::Customer),
            "assets" => Some(Product::Assets),
            "manufacturing" => Some(Product::Manufacturing),
            "projects" => Some(Product::Projects),
            "learning" => Some(Product::Learn),
            "talent" => Some(Product::Recruit),
            "field_service" => Some(Product::Service),
            "agent" => Some(Product::Agent),
            "collaboration" => Some(Product::Apps),
            "pms" => Some(Product::Pms),
            "pos" => Some(Product::Pos),
            "benefits" => Some(Product::People),
            "customer_authority" => Some(Product::Sales),
            "marketing" => Some(Product::Sales),
            "manage_erpx" => Some(Product::Admin),
            "backup_recovery" => Some(Product::Admin),
            "ecommerce" => Some(Product::Sales),
            "inventory" => Some(Product::Supply),
            "maintenance" => Some(Product::Assets),
            "planning" => Some(Product::Manufacturing),
            "brand" => Some(Product::Admin),
            "commercial" => Some(Product::Admin),
            "platform_administration" => Some(Product::Admin),
            "organization" => Some(Product::Admin),
            "operations" => Some(Product::Admin),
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
        let path = web_sys::window().and_then(|window| window.location().pathname().ok());
        let host = web_sys::window()
            .and_then(|window| {
                let location = window.location();
                host_from_parts(location.host().ok(), location.hostname().ok())
            })
            .filter(|host| !host.is_empty());
        selection_from_search_path(&search, path.as_deref(), host.as_deref())
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let args: Vec<String> = std::env::args_os()
            .skip(1)
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        let explicit = if let Some(raw) = arg_product(&args) {
            match raw.and_then(|value| product_from_name(&value)) {
                Some(product) => Ok(Some(product)),
                None => Err("--product"),
            }
        } else if let Some(value) = setting("ERPX_STANDALONE_PRODUCT") {
            match product_from_name(&value) {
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
fn product_from_name(value: &str) -> Option<Product> {
    Product::from_section(value).or_else(|| Product::from_slug(value))
}

#[cfg(any(not(target_arch = "wasm32"), test))]
#[allow(dead_code)]
pub fn product_from_setting(value: &str) -> Option<Product> {
    product_from_name(value)
}

#[cfg(any(not(target_arch = "wasm32"), test))]
pub fn section_route(product: Product, name: &str) -> Option<String> {
    let destination = matches!(
        (product, name),
        (Product::People, "benefits")
            | (Product::Sales, "customer_authority" | "marketing" | "ecommerce")
            | (Product::Supply, "inventory")
            | (Product::Assets, "maintenance")
            | (Product::Manufacturing, "planning")
            | (
                Product::Admin,
                "manage_erpx" | "brand" | "commercial" | "platform_administration"
                    | "organization" | "operations" | "backup_recovery"
            )
    );
    if destination {
        Some(format!("/?product={name}"))
    } else {
        None
    }
}

#[cfg(any(not(target_arch = "wasm32"), test))]
fn section_route_from(product: Product, args: &[String], value: Option<&str>) -> Option<String> {
    if let Some(raw) = arg_product(args) {
        return raw.and_then(|name| section_route(product, &name));
    }
    value.and_then(|name| section_route(product, name))
}

#[cfg(any(not(target_arch = "wasm32"), test))]
pub fn standalone_section_route(product: Product) -> Option<String> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let args: Vec<String> = std::env::args_os()
            .skip(1)
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        section_route_from(product, &args, setting("ERPX_STANDALONE_PRODUCT").as_deref())
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = product;
        None
    }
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
    search.trim_start_matches('?').split('&').any(|pair| {
        let key = pair.split_once('=').map(|(key, _)| key).unwrap_or(pair);
        pair == "product"
            || pair.starts_with("product=")
            || decode_part(key).as_deref() == Some("product")
    })
}

#[cfg(any(target_arch = "wasm32", test))]
pub fn section_from_search(search: &str) -> Option<String> {
    let mut count = 0;
    let mut section = None;
    for pair in search.trim_start_matches('?').split('&') {
        if pair == "product" {
            count += 1;
            section = None;
        } else if let Some(value) = pair.strip_prefix("product=") {
            count += 1;
            section = decode_part(value);
        } else if decode_part(pair.split_once('=').map(|(key, _)| key).unwrap_or(pair))
            .as_deref()
            == Some("product")
        {
            count += 1;
            section = None;
        }
    }
    if count == 1 {
        section
    } else {
        None
    }
}

#[cfg(any(target_arch = "wasm32", test))]
pub fn product_from_search(search: &str) -> Option<Product> {
    section_from_search(search).and_then(|value| {
        Product::from_section(&value).or_else(|| Product::from_slug(&value))
    })
}

#[cfg(any(target_arch = "wasm32", test))]
pub fn launcher_open_from_search(search: &str) -> bool {
    for pair in search.trim_start_matches('?').split('&') {
        if let Some(value) = pair.strip_prefix("launcher=") {
            return decode_part(value).as_deref() == Some("open");
        }
    }
    false
}

#[cfg(any(target_arch = "wasm32", test))]
pub fn applications_entry_path(path: &str) -> bool {
    path == "/applications"
}

pub fn account_host(host: &str) -> bool {
    let lowered = host.to_ascii_lowercase();
    let host = lowered.strip_suffix(":443").unwrap_or(&lowered);
    matches!(
        host,
        "account-dev-erpx.jesadakorn.com" | "account.erpxbrowser.test:3102"
    )
}

#[cfg(any(target_arch = "wasm32", test))]
fn account_host_ok(host: Option<&str>) -> bool {
    host.is_none_or(account_host)
}

#[cfg(any(target_arch = "wasm32", test))]
pub fn account_entry_path(path: &str) -> bool {
    matches!(
        booking_stripped_path(path),
        "/login"
            | "/sso/authorize"
            | "/activate"
            | "/forgot-password"
            | "/reset-password"
            | "/verify-email"
            | "/signup"
            | "/join"
            | "/onboarding"
            | "/my-profile"
            | "/my-access"
            | "/my-access/assignment"
            | "/access-reviews"
            | "/security"
            | "/account/launch"
            | "/account/device-return"
            | "/work-role"
            | "/work-context"
            | "/legal-portal/enroll"
    )
}

#[cfg(any(target_arch = "wasm32", test))]
fn account_root_path(path: &str) -> bool {
    matches!(booking_stripped_path(path), "" | "/" | "/product-entry")
}

#[cfg(any(target_arch = "wasm32", test))]
fn booking_stripped_path(path: &str) -> &str {
    for base in ["/dom", "/blitz"] {
        if let Some(rest) = path.strip_prefix(base) {
            if rest.is_empty() {
                return "/";
            }
            if rest.starts_with('/') || rest.starts_with('?') || rest.starts_with('#') {
                return rest;
            }
        }
    }
    path
}

#[cfg(any(target_arch = "wasm32", test))]
fn booking_host_ok(host: Option<&str>) -> bool {
    host.is_none_or(|host| slug_for_host(host).is_some())
}

#[cfg(any(target_arch = "wasm32", test))]
pub fn booking_directory_path(path: &str) -> bool {
    booking_stripped_path(path) == "/product-entry"
}

pub(crate) fn holding_slug_ok(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_' || byte == b'-'
        })
}

pub(crate) fn holding_scope_ok(scope: &[&str], people: bool) -> bool {
    let core = match scope.last() {
        Some(&"@record") => &scope[..scope.len() - 1],
        _ => scope,
    };
    let id_ok = |id: &str| {
        if people {
            decode_part(id).is_some_and(|value| {
                !value.is_empty()
                    && value.len() <= 180
                    && value.trim() == value
                    && value != "."
                    && value != ".."
                    && value.bytes().all(|byte| {
                        byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':')
                    })
            })
        } else {
            holding_slug_ok(id)
        }
    };
    match core {
        [] => true,
        ["branches", id] => id_ok(id),
        ["departments", id] => id_ok(id),
        ["branches", branch, "departments", department] => id_ok(branch) && id_ok(department),
        _ => false,
    }
}

#[cfg(any(target_arch = "wasm32", test))]
fn sales_duplicate_entry_path(path: &str, raw: &str) -> bool {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 4 || parts[0] != "" || parts[1] != "holdings" || !holding_slug_ok(parts[2])
    {
        return false;
    }
    let Some(root) = (3..parts.len()).find(|&index| {
        parts[index] == "customers-sales" && holding_scope_ok(&parts[3..index], false)
    }) else {
        return false;
    };
    let tail = &parts[root + 1..];
    if tail.len() < 4
        || tail.len() > 5
        || tail[0] != "customers"
        || tail[1] != "reviews"
        || tail[2] != "duplicates"
        || (tail.len() == 5 && tail[4] != "overview")
    {
        return false;
    }
    let id = tail[3];
    if id.is_empty()
        || matches!(id, "." | "..")
        || id.contains('%')
        || id.trim() != id
        || id.chars().count() > 200
        || id.contains('\\')
        || id.chars().any(|ch| ch.is_control() || ch.is_whitespace())
    {
        return false;
    }
    let rest = raw.strip_prefix(path).unwrap_or_default();
    !rest.split(['?', '#', '&', ';']).any(|pair| {
        let key = pair.split('=').next().unwrap_or_default();
        decode_part(key).is_none_or(|key| key.eq_ignore_ascii_case("recordsection"))
    })
}

#[cfg(any(target_arch = "wasm32", test))]
fn sales_access_entry_path(path: &str, raw: &str) -> bool {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 4 || parts[0] != "" || parts[1] != "holdings" || !holding_slug_ok(parts[2])
    {
        return false;
    }
    let Some(root) = (3..parts.len()).find(|&index| {
        parts[index] == "customers-sales" && holding_scope_ok(&parts[3..index], false)
    }) else {
        return false;
    };
    let tail = &parts[root + 1..];
    if tail.len() < 4
        || tail.len() > 5
        || tail[0] != "customers"
        || tail[1] != "reviews"
        || tail[2] != "access"
        || (tail.len() == 5 && tail[4] != "overview")
    {
        return false;
    }
    let id = tail[3];
    if id.is_empty()
        || matches!(id, "." | "..")
        || id.contains('%')
        || id.trim() != id
        || id.chars().count() > 200
        || id.contains('\\')
        || id.chars().any(|ch| ch.is_control() || ch.is_whitespace())
    {
        return false;
    }
    let rest = raw.strip_prefix(path).unwrap_or_default();
    !rest.split(['?', '#', '&', ';']).any(|pair| {
        let key = pair.split('=').next().unwrap_or_default();
        decode_part(key).is_none_or(|key| key.eq_ignore_ascii_case("recordsection"))
    })
}

#[cfg(any(target_arch = "wasm32", test))]
fn sales_identity_reviews_entry_path(path: &str, raw: &str) -> bool {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 4 || parts[0] != "" || parts[1] != "holdings" || !holding_slug_ok(parts[2])
    {
        return false;
    }
    let Some(root) = (3..parts.len()).find(|&index| {
        parts[index] == "customers-sales" && holding_scope_ok(&parts[3..index], false)
    }) else {
        return false;
    };
    if root > 3 && parts[root - 1] == "@record" {
        return false;
    }
    let tail = &parts[root + 1..];
    if tail.len() != 3 || tail[0] != "customers" || tail[1] != "reviews" || tail[2] != "identity"
    {
        return false;
    }
    let rest = raw.strip_prefix(path).unwrap_or_default();
    !rest.split(['?', '#', '&', ';']).any(|pair| {
        let key = pair.split('=').next().unwrap_or_default();
        decode_part(key).is_none_or(|key| key.eq_ignore_ascii_case("recordsection"))
    })
}

#[cfg(any(target_arch = "wasm32", test))]
fn people_move_review_entry_path(path: &str, raw: &str) -> bool {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 4 || parts[0] != "" || parts[1] != "holdings" || !holding_slug_ok(parts[2])
    {
        return false;
    }
    let Some(org) = parts
        .iter()
        .rposition(|part| *part == "people-organization")
        .filter(|org| *org >= 3)
    else {
        return false;
    };
    if parts.len() != org + 4
        || parts[org + 1] != "people"
        || parts[org + 2] != "move"
        || parts[org + 3] != "review"
        || !holding_scope_ok(&parts[3..org], true)
        || !record_section_query_ok(raw, &["overview"])
    {
        return false;
    }
    people_move_review_params_ok(raw)
}

#[cfg(any(target_arch = "wasm32", test))]
fn people_move_review_params_ok(raw: &str) -> bool {
    let bare = raw.split('#').next().unwrap_or_default();
    let Some(query) = bare.split_once('?').map(|(_, query)| query) else {
        return false;
    };
    let mut kind = None;
    let mut id = None;
    let mut target_kind = None;
    let mut target_id = None;
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (key_raw, value_raw) = pair.split_once('=').unwrap_or((pair, ""));
        let (Some(key), Some(value)) = (decode_part(key_raw), decode_part(value_raw)) else {
            return false;
        };
        let slot = match key.as_str() {
            "kind" => &mut kind,
            "id" => &mut id,
            "targetKind" => &mut target_kind,
            "targetId" => &mut target_id,
            _ => continue,
        };
        if slot.is_some() {
            return false;
        }
        slot.replace(value);
    }
    let (Some(kind), Some(id), Some(target_kind), Some(target_id)) =
        (kind, id, target_kind, target_id)
    else {
        return false;
    };
    let id_ok = |value: &str| {
        !value.is_empty()
            && value.len() <= 180
            && value.bytes().all(|byte| {
                byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':')
            })
    };
    kind.trim() == kind
        && id.trim() == id
        && target_kind.trim() == target_kind
        && target_id.trim() == target_id
        && id_ok(&kind)
        && id_ok(&id)
        && id_ok(&target_kind)
        && id_ok(&target_id)
        && erpx_people_product_ui::move_review_supported(&kind, &target_kind)
}

#[cfg(any(target_arch = "wasm32", test))]
fn people_payroll_task_entry_path(path: &str, raw: &str) -> bool {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 6 || parts[0] != "" || parts[1] != "holdings" || !holding_slug_ok(parts[2])
    {
        return false;
    }
    let Some(tasks) = (3..parts.len()).find(|&index| {
        parts[index] == "tasks" && holding_scope_ok(&parts[3..index], true)
    }) else {
        return false;
    };
    let tail = &parts[tasks + 1..];
    if tail.len() < 2
        || tail.len() > 3
        || tail[0] != "people_payroll"
        || (tail.len() == 3 && tail[2] != "overview")
    {
        return false;
    }
    let id = tail[1];
    if id.is_empty()
        || matches!(id, "." | ".." | "new")
        || id.contains('%')
        || id.trim() != id
        || id.chars().count() > 200
        || id.contains('\\')
        || id.chars().any(|ch| ch.is_control() || ch.is_whitespace())
    {
        return false;
    }
    record_section_query_ok(raw, &["overview"])
}

#[cfg(any(target_arch = "wasm32", test))]
fn people_leave_entry_path(path: &str, raw: &str) -> bool {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 4
        || parts.len() > 5
        || parts[0] != ""
        || parts[1] != "holdings"
        || !holding_slug_ok(parts[2])
        || parts[3] != "leave"
        || (parts.len() == 5 && parts[4] != "new")
    {
        return false;
    }
    record_section_query_ok(raw, &["overview"])
}

#[cfg(any(target_arch = "wasm32", test))]
fn people_overtime_entry_path(path: &str, raw: &str) -> bool {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 5 || parts[0] != "" || parts[1] != "holdings" || !holding_slug_ok(parts[2]) {
        return false;
    }
    let tail: &[&str] = match &parts[3..] {
        ["overtime", tail @ ..] => tail,
        ["@record", "overtime", tail @ ..] => tail,
        _ => return false,
    };
    let id = match tail {
        [id] => *id,
        [id, "overview"] => *id,
        _ => return false,
    };
    let Some(id) = decode_part(id) else {
        return false;
    };
    if id.is_empty()
        || id.len() > 180
        || id.trim() != id
        || matches!(id.as_str(), "." | "..")
        || !id.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':')
        })
    {
        return false;
    }
    if !record_section_query_ok(raw, &["overview"]) {
        return false;
    }
    let bare = raw.split('#').next().unwrap_or_default();
    let Some(query) = bare.split_once('?').map(|(_, query)| query) else {
        return true;
    };
    !query.split('&').any(|pair| {
        let key = pair.split_once('=').unwrap_or((pair, "")).0;
        decode_part(key).is_some_and(|key| key == "shift")
    })
}

#[cfg(any(target_arch = "wasm32", test))]
fn people_benefits_entry_path(path: &str, raw: &str) -> bool {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 5 || parts[0] != "" || parts[1] != "holdings" || !holding_slug_ok(parts[2]) {
        return false;
    }
    let Some(org) = parts
        .iter()
        .rposition(|part| *part == "people-organization")
        .filter(|org| *org >= 3)
    else {
        return false;
    };
    if parts.get(org + 1) != Some(&"benefits") || !holding_scope_ok(&parts[3..org], true) {
        return false;
    }
    if !record_section_query_ok(raw, &["overview"]) {
        return false;
    }
    let segment_ok = |segment: &str, reserved: &[&str]| {
        decode_part(segment).is_some_and(|value| {
            !value.is_empty()
                && value.len() <= 180
                && value.trim() == value
                && !matches!(value.as_str(), "." | "..")
                && !reserved.contains(&value.as_str())
                && value.bytes().all(|byte| {
                    byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':')
                })
        })
    };
    match &parts[org + 2..] {
        [] | ["plans"] | ["enrollments"] | ["mine"] => true,
        ["records", "benefit_plan", id] => segment_ok(id, &[]),
        ["records", "benefit_plan", id, "overview"] => segment_ok(id, &[]),
        [id] => segment_ok(id, &["enrollments", "mine", "plans", "records"]),
        [id, "overview"] => segment_ok(id, &["enrollments", "mine", "plans", "records"]),
        _ => false,
    }
}

#[cfg(any(target_arch = "wasm32", test))]
fn registered_holding_slug(slug: &str) -> bool {
    [
        "acme.jesadakorn.com",
        "northstar.jesadakorn.com",
        "admin.jesadakorn.com",
        "ezze-dev.jesadakorn.com",
    ]
    .iter()
    .any(|host| slug_for_host(host) == Some(slug))
}

#[cfg(any(target_arch = "wasm32", test))]
fn forms_entry_path(path: &str, host: Option<&str>) -> bool {
    let host_slug = host.and_then(slug_for_host);
    let form_ok = |form: &str| {
        erpx_forms_product_ui::valid_id(form) && !registered_holding_slug(form)
    };
    match booking_stripped_path(path).split('/').collect::<Vec<_>>().as_slice() {
        ["", "forms", form] => host_slug.is_some() && form_ok(form),
        ["", "forms", holding, form] => {
            host_slug == Some(*holding)
                && erpx_forms_product_ui::valid_slug(holding)
                && form_ok(form)
        }
        _ => false,
    }
}

#[cfg(any(target_arch = "wasm32", test))]
fn operations_entry_path(path: &str, host: Option<&str>) -> bool {
    fn id_ok(value: &str) -> bool {
        !value.is_empty()
            && value.len() <= 200
            && value.trim() == value
            && value
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':'))
    }
    let parts: Vec<&str> = booking_stripped_path(path).split('/').collect();
    if parts.get(1) != Some(&"holdings")
        || !parts.get(2).is_some_and(|slug| holding_slug_ok(slug))
        || host.and_then(slug_for_host) != parts.get(2).copied()
    {
        return false;
    }
    let at = if parts.get(3) == Some(&"@record") { 4 } else { 3 };
    if parts.get(at) != Some(&"operations") {
        return false;
    }
    match (
        parts.get(at + 1).copied(),
        parts.get(at + 2).copied(),
        parts.len() - at,
    ) {
        (None, _, 1) | (Some(""), _, 2) => true,
        (Some("escalations"), None, 2) => true,
        (Some("escalations"), Some(""), 3) => true,
        (Some("escalations"), Some(id), 3) => id_ok(id),
        (Some(id), None, 2) => id_ok(id),
        _ => false,
    }
}

#[cfg(any(target_arch = "wasm32", test))]
fn supply_purchasing_entry_path(path: &str, raw: &str, host: Option<&str>) -> bool {
    fn id_ok(value: &str) -> bool {
        !value.is_empty()
            && value.len() <= 200
            && value.trim() == value
            && value
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':'))
    }
    let parts: Vec<&str> = booking_stripped_path(path).split('/').collect();
    if parts.first() != Some(&"")
        || parts.get(1) != Some(&"holdings")
        || !parts.get(2).is_some_and(|slug| holding_slug_ok(slug))
        || host.and_then(slug_for_host) != parts.get(2).copied()
    {
        return false;
    }
    let at = if parts.get(3) == Some(&"@record") { 4 } else { 3 };
    if parts.get(at) != Some(&"purchasing") {
        return false;
    }
    let query_ok = record_section_query_ok(raw, &["overview"])
        && !crate::supply::section_key_ambiguous(raw);
    match parts.get(at + 1).copied() {
        Some("orders") => match parts.len() - at {
            2 => true,
            3 => id_ok(parts[at + 2]) && query_ok,
            4 => id_ok(parts[at + 2]) && parts[at + 3] == "overview" && query_ok,
            _ => false,
        },
        Some("requisitions") => {
            parts.len() == at + 4
                && id_ok(parts[at + 2])
                && parts[at + 3] == "progress"
                && query_ok
        }
        _ => false,
    }
}

#[cfg(any(target_arch = "wasm32", test))]
fn finance_receipt_entry_path(path: &str, raw: &str, host: Option<&str>) -> bool {
    let parts: Vec<&str> = booking_stripped_path(path).split('/').collect();
    let holding = match parts.get(1).copied() {
        Some("holdings") | Some("finance") => {
            parts.get(2).copied().filter(|slug| holding_slug_ok(*slug))
        }
        _ => None,
    };
    let Some(holding) = holding else {
        return false;
    };
    if host.and_then(slug_for_host) != Some(holding) {
        return false;
    }
    let Some(route) = crate::finance::receipt_route(raw, holding) else {
        return false;
    };
    route.form() != erpx_finance_product_ui::ReceiptRouteForm::ShortDocuments
}

#[cfg(any(target_arch = "wasm32", test))]
fn finance_reports_entry_path(path: &str, raw: &str, host: Option<&str>) -> bool {
    let parts: Vec<&str> = booking_stripped_path(path).split('/').collect();
    if parts.first() != Some(&"")
        || parts.get(1) != Some(&"holdings")
        || !parts.get(2).is_some_and(|slug| holding_slug_ok(slug))
        || host.and_then(slug_for_host) != parts.get(2).copied()
    {
        return false;
    }
    let Some(at) = (3..parts.len()).find(|&index| {
        parts[index] == "finance"
            && parts.get(index + 1) == Some(&"reports")
            && holding_scope_ok(&parts[3..index], false)
    }) else {
        return false;
    };
    if parts.len() == at + 3 {
        if parts[at + 2] != "company" {
            return false;
        }
    } else if parts.len() != at + 2 {
        return false;
    }
    finance_reports_query_ok(raw)
}

pub(crate) fn finance_reports_query_ok(raw: &str) -> bool {
    raw.split(['?', '#', '&', ';']).all(|pair| {
        if pair.is_empty() {
            return true;
        }
        let key = pair.split('=').next().unwrap_or_default();
        let Some(key) = decode_part(&key.replace('+', " ")) else {
            return false;
        };
        let normalized: String = key
            .bytes()
            .filter(|byte| byte.is_ascii_alphanumeric())
            .map(|byte| byte.to_ascii_lowercase() as char)
            .collect();
        normalized != "recordsection"
    })
}

#[cfg(any(target_arch = "wasm32", test))]
fn assets_detail_entry_path(path: &str, raw: &str, host: Option<&str>) -> bool {
    fn id_ok(value: &str) -> bool {
        !value.is_empty()
            && value.chars().count() <= 180
            && value.trim() == value
            && !matches!(value, "." | "..")
            && value
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':'))
    }
    let parts: Vec<&str> = booking_stripped_path(path).split('/').collect();
    if parts.len() == 5
        && parts[0] == ""
        && parts[1] == "assets"
        && holding_slug_ok(parts[2])
        && host.and_then(slug_for_host) == Some(parts[2])
    {
        return match parts[3] {
            "asset" | "work" | "plan" => {
                id_ok(parts[4]) && record_section_query_ok(raw, &["overview"])
            }
            "financial-asset" => id_ok(parts[4]),
            _ => false,
        };
    }
    if parts.get(1) != Some(&"holdings")
        || !parts.get(2).is_some_and(|slug| holding_slug_ok(slug))
        || host.and_then(slug_for_host) != parts.get(2).copied()
    {
        return false;
    }
    let Some(at) = (3..parts.len().saturating_sub(1)).find(|&index| {
        parts[index] == "services"
            && parts.get(index + 1) == Some(&"assets")
            && holding_scope_ok(&parts[3..index], false)
    }) else {
        return false;
    };
    match &parts[at + 2..] {
        ["register", id] | ["register", id, "overview"] => {
            id_ok(id) && record_section_query_ok(raw, &["overview"])
        }
        ["maintenance", id] if !(*id).starts_with("blocked") => {
            id_ok(id) && record_section_query_ok(raw, &["overview"])
        }
        ["maintenance", id, "overview"] if !(*id).starts_with("blocked") => {
            id_ok(id) && record_section_query_ok(raw, &["overview"])
        }
        ["plans", id] | ["plans", id, "overview"] => {
            id_ok(id) && record_section_query_ok(raw, &["overview"])
        }
        ["accounting", id] => id_ok(id),
        _ => false,
    }
}

#[cfg(any(target_arch = "wasm32", test))]
fn assets_maintenance_entry_path(path: &str, raw: &str, host: Option<&str>) -> bool {
    let parts: Vec<&str> = booking_stripped_path(path).split('/').collect();
    if parts.first() != Some(&"")
        || parts.get(1) != Some(&"holdings")
        || !parts.get(2).is_some_and(|slug| holding_slug_ok(slug))
        || host.and_then(slug_for_host) != parts.get(2).copied()
    {
        return false;
    }
    let Some(root) = (3..parts.len()).find(|&index| {
        (parts[index] == "services"
            && parts.get(index + 1) == Some(&"assets")
            && holding_scope_ok(&parts[3..index], false))
            || (parts[index] == "maintenance" && holding_scope_ok(&parts[3..index], false))
    }) else {
        return false;
    };
    let tail: &[&str] = if parts[root] == "services" {
        &parts[root + 2..]
    } else {
        &parts[root..]
    };
    let blocked = match tail {
        ["maintenance"] => false,
        ["maintenance", "blocked"] => true,
        _ => return false,
    };
    let record_scoped = parts[3..root].last() == Some(&"@record");
    if record_scoped && !blocked {
        return false;
    }
    if !erpx_ui::valid_return_path(raw) {
        return false;
    }
    let nav_ok = decode_part(raw).is_some_and(|decoded| {
        if record_scoped && blocked {
            match decoded.split_once("/@record/") {
                Some((head, tail)) => erpx_ui::safe_nav_href(&format!("{head}/{tail}")),
                None => false,
            }
        } else {
            erpx_ui::safe_nav_href(&decoded)
        }
    });
    if !nav_ok {
        return false;
    }
    if !blocked {
        return true;
    }
    let Some(query) = raw
        .split('#')
        .next()
        .unwrap_or_default()
        .split_once('?')
        .map(|(_, query)| query)
    else {
        return true;
    };
    let mut seen = false;
    for pair in query.split('&') {
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        if decode_part(&key.replace('+', " ")).as_deref() == Some("status") {
            if seen || decode_part(value).as_deref() != Some("blocked") {
                return false;
            }
            seen = true;
        }
    }
    true
}

#[cfg(any(target_arch = "wasm32", test))]
fn assets_register_entry_path(path: &str, raw: &str, host: Option<&str>) -> bool {
    let parts: Vec<&str> = booking_stripped_path(path).split('/').collect();
    if parts.first() != Some(&"")
        || parts.get(1) != Some(&"holdings")
        || !parts.get(2).is_some_and(|slug| holding_slug_ok(slug))
        || host.and_then(slug_for_host) != parts.get(2).copied()
    {
        return false;
    }
    let Some(root) = (3..parts.len().saturating_sub(1)).find(|&index| {
        parts[index] == "services"
            && parts.get(index + 1) == Some(&"assets")
            && holding_scope_ok(&parts[3..index], false)
    }) else {
        return false;
    };
    if parts[3..root].last() == Some(&"@record") {
        return false;
    }
    if &parts[root + 2..] != ["register"] {
        return false;
    }
    erpx_ui::valid_return_path(raw)
        && decode_part(raw).is_some_and(|decoded| erpx_ui::safe_nav_href(&decoded))
        && record_section_query_ok(raw, &["overview"])
}

#[cfg(any(target_arch = "wasm32", test))]
fn sales_marketing_entry_path(path: &str, raw: &str) -> bool {
    let parts: Vec<&str> = booking_stripped_path(path).split('/').collect();
    if parts.len() < 4 || parts[0] != "" || parts[1] != "holdings" || !holding_slug_ok(parts[2])
    {
        return false;
    }
    let Some(root) = (3..parts.len()).find(|&index| {
        parts[index] == "customers-sales" && holding_scope_ok(&parts[3..index], false)
    }) else {
        return false;
    };
    if root > 3 && parts[root - 1] == "@record" {
        return false;
    }
    if parts[root + 1..] != ["marketing"] {
        return false;
    }
    let rest = raw.strip_prefix(path).unwrap_or_default();
    !rest.split(['?', '#', '&', ';']).any(|pair| {
        let key = pair.split('=').next().unwrap_or_default();
        decode_part(key).is_none_or(|key| key.eq_ignore_ascii_case("recordsection"))
    })
}

#[cfg(any(target_arch = "wasm32", test))]
fn sales_marketing_campaign_sources_entry_path(path: &str, raw: &str) -> bool {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 4 || parts[0] != "" || parts[1] != "holdings" || !holding_slug_ok(parts[2])
    {
        return false;
    }
    let Some(root) = (3..parts.len()).find(|&index| {
        parts[index] == "customers-sales" && holding_scope_ok(&parts[3..index], false)
    }) else {
        return false;
    };
    if root <= 3 || parts[root - 1] != "@record" {
        return false;
    }
    let tail = &parts[root + 1..];
    if tail.len() < 4
        || tail.len() > 5
        || tail[0] != "marketing"
        || tail[1] != "records"
        || tail[2] != "marketing_campaign_sources"
        || (tail.len() == 5 && tail[4] != "overview")
    {
        return false;
    }
    let id = tail[3];
    if id.is_empty()
        || matches!(id, "." | "..")
        || id.contains('%')
        || id.trim() != id
        || id.chars().count() > 200
        || id.contains('\\')
        || id.chars().any(|ch| ch.is_control() || ch.is_whitespace())
    {
        return false;
    }
    let rest = raw.strip_prefix(path).unwrap_or_default();
    if rest.split(['?', '#', '&', ';']).any(|pair| {
        let key = pair.split('=').next().unwrap_or_default();
        decode_part(key).is_none_or(|key| key.eq_ignore_ascii_case("recordsection"))
    }) {
        return false;
    }
    let query = rest.split('#').next().unwrap_or_default();
    let query = query.strip_prefix('?').unwrap_or(query);
    if query.is_empty() {
        return true;
    }
    let mut seen_source = false;
    for pair in query.split('&') {
        let (raw_key, raw_value) = pair.split_once('=').unwrap_or((pair, ""));
        let Some(key) = decode_part(raw_key) else {
            return false;
        };
        if !key.eq_ignore_ascii_case("source") {
            continue;
        }
        if key != "source" || seen_source {
            return false;
        }
        seen_source = true;
        let Some(value) = decode_part(raw_value) else {
            return false;
        };
        if value.chars().count() > 180 || value.chars().any(char::is_control) {
            return false;
        }
    }
    true
}

#[cfg(any(target_arch = "wasm32", test))]
fn apps_posts_entry_path(path: &str, raw: &str) -> bool {
    if !erpx_ui::valid_return_path(raw) || !erpx_ui::safe_nav_href(raw) {
        return false;
    }
    match path.split('/').collect::<Vec<_>>().as_slice() {
        ["", "holdings", slug, "posts"] | ["", "holdings", slug, "posts", ""] => {
            holding_slug_ok(slug)
        }
        ["", "holdings", slug, "posts", id] => {
            let id = *id;
            holding_slug_ok(slug)
                && id.trim() == id
                && !id.is_empty()
                && !matches!(id, "." | "..")
                && id.chars().count() <= 100
                && !id.contains('\\')
                && !id.contains('%')
                && !id.chars().any(|ch| ch.is_control() || ch.is_whitespace())
        }
        _ => false,
    }
}

#[cfg(any(target_arch = "wasm32", test))]
fn organization_id_ok(text: &str) -> bool {
    text.trim() == text
        && !text.is_empty()
        && text.len() <= 180
        && text.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':')
        })
}

#[cfg(any(target_arch = "wasm32", test))]
fn admin_organization_entry_path(path: &str, raw: &str) -> bool {
    if !erpx_ui::valid_return_path(raw) || !erpx_ui::safe_nav_href(raw) {
        return false;
    }
    let parts: Vec<&str> = booking_stripped_path(path).split('/').collect();
    if parts.first() != Some(&"")
        || parts.get(1) != Some(&"holdings")
        || !parts.get(2).is_some_and(|slug| holding_slug_ok(slug))
    {
        return false;
    }
    let mut rest = &parts[3..];
    if rest.first() == Some(&"branches") {
        if !rest.get(1).is_some_and(|id| organization_id_ok(id)) {
            return false;
        }
        rest = &rest[2..];
        if rest.first() == Some(&"departments") {
            if !rest.get(1).is_some_and(|id| organization_id_ok(id)) {
                return false;
            }
            rest = &rest[2..];
        }
    } else if rest.first() == Some(&"departments") {
        if !rest.get(1).is_some_and(|id| organization_id_ok(id)) {
            return false;
        }
        rest = &rest[2..];
    }
    if rest.len() != 5 && rest.len() != 6 {
        return false;
    }
    if rest[0] != "administration" || rest[1] != "technology" || rest[2] != "organization" {
        return false;
    }
    if !matches!(
        rest[3],
        "position" | "company" | "branch" | "level" | "person" | "team"
    ) {
        return false;
    }
    if !organization_id_ok(rest[4]) {
        return false;
    }
    rest.len() == 5 || matches!(rest[5], "policies" | "directory" | "delivery")
}

#[cfg(any(target_arch = "wasm32", test))]
fn admin_organization_index_path(path: &str, raw: &str) -> bool {
    if !erpx_ui::valid_return_path(raw) || !erpx_ui::safe_nav_href(raw) {
        return false;
    }
    let parts: Vec<&str> = booking_stripped_path(path).split('/').collect();
    if parts.first() != Some(&"")
        || parts.get(1) != Some(&"holdings")
        || !parts.get(2).is_some_and(|slug| holding_slug_ok(slug))
    {
        return false;
    }
    let mut rest = &parts[3..];
    if rest.first() == Some(&"branches") {
        if !rest.get(1).is_some_and(|id| organization_id_ok(id)) {
            return false;
        }
        rest = &rest[2..];
        if rest.first() == Some(&"departments") {
            if !rest.get(1).is_some_and(|id| organization_id_ok(id)) {
                return false;
            }
            rest = &rest[2..];
        }
    } else if rest.first() == Some(&"departments") {
        if !rest.get(1).is_some_and(|id| organization_id_ok(id)) {
            return false;
        }
        rest = &rest[2..];
    }
    if rest.len() != 3 && rest.len() != 4 {
        return false;
    }
    if rest[0] != "administration" || rest[1] != "technology" || rest[2] != "organization" {
        return false;
    }
    rest.len() == 3
        || matches!(
            rest[3],
            "position" | "company" | "department" | "branch" | "level" | "person" | "team"
        )
}

#[cfg(any(target_arch = "wasm32", test))]
fn search_product_is_organization(search: &str) -> bool {
    section_from_search(search).as_deref() == Some("organization")
}

#[cfg(any(target_arch = "wasm32", test))]
fn admin_manage_erpx_entry_path(path: &str) -> bool {
    matches!(
        path.split('/').collect::<Vec<_>>().as_slice(),
        ["", "holdings", "erpx", "erpx-management"]
            | ["", "holdings", "erpx", "erpx-management", "operations"]
    )
}

#[cfg(any(target_arch = "wasm32", test))]
fn admin_manage_erpx_operations_entry_path(path: &str) -> bool {
    matches!(
        path.split('/').collect::<Vec<_>>().as_slice(),
        ["", "holdings", "erpx", "erpx-management", "operations"]
    )
}

#[cfg(any(target_arch = "wasm32", test))]
fn admin_backup_recovery_entry_path(path: &str) -> bool {
    matches!(
        path.split('/').collect::<Vec<_>>().as_slice(),
        ["", "holdings", "erpx", "erpx-management", "backup-recovery"]
            | [
                "",
                "holdings",
                "erpx",
                "erpx-management",
                "backup-recovery",
                ""
            ]
    )
}

#[cfg(any(target_arch = "wasm32", test))]
fn admin_section_root_path(path: &str) -> bool {
    matches!(booking_stripped_path(path), "" | "/" | "/product-entry")
}

#[cfg(any(target_arch = "wasm32", test))]
fn record_catch_all_path(path: &str) -> bool {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.first() != Some(&"")
        || parts.get(1) != Some(&"holdings")
        || !parts.get(2).is_some_and(|&slug| holding_slug_ok(slug))
    {
        return false;
    }
    let Some(record_at) = parts.iter().position(|part| *part == "@record") else {
        return false;
    };
    matches!(record_at, 3 | 5 | 7) && holding_scope_ok(&parts[3..record_at], true)
}

#[cfg(any(target_arch = "wasm32", test))]
fn projects_dom_rest(path: &str) -> Option<&str> {
    let rest = path.strip_prefix("/dom")?;
    rest.starts_with('/').then_some(rest)
}

#[cfg(any(target_arch = "wasm32", test))]
fn scoped_launch_holding(path: &str) -> Option<&str> {
    let stripped = booking_stripped_path(path);
    if stripped.contains('%') || stripped.contains(['?', '#', '\\']) || stripped.contains("//") {
        return None;
    }
    let parts: Vec<&str> = stripped.split('/').collect();
    match parts.as_slice() {
        ["", "holdings", slug, "launch"] if holding_slug_ok(slug) => Some(slug),
        ["", "holdings", slug, "branches", branch, "launch"]
            if holding_slug_ok(slug) && holding_slug_ok(branch) =>
        {
            Some(slug)
        }
        ["", "holdings", slug, "departments", department, "launch"]
            if holding_slug_ok(slug) && holding_slug_ok(department) =>
        {
            Some(slug)
        }
        ["", "holdings", slug, "branches", branch, "departments", department, "launch"]
            if holding_slug_ok(slug) && holding_slug_ok(branch) && holding_slug_ok(department) =>
        {
            Some(slug)
        }
        _ => None,
    }
}

#[cfg(any(target_arch = "wasm32", test))]
fn scoped_role_holding(path: &str) -> Option<Option<&str>> {
    if path == "/choose-work-role" {
        return Some(None);
    }
    let parts: Vec<&str> = path.split('/').collect();
    match parts.as_slice() {
        ["", "holdings", slug, "choose-work-role"] if holding_slug_ok(slug) => Some(Some(slug)),
        ["", "holdings", slug, "branches", branch, "choose-work-role"]
            if holding_slug_ok(slug) && holding_slug_ok(branch) =>
        {
            Some(Some(slug))
        }
        ["", "holdings", slug, "departments", department, "choose-work-role"]
            if holding_slug_ok(slug) && holding_slug_ok(department) =>
        {
            Some(Some(slug))
        }
        ["", "holdings", slug, "branches", branch, "departments", department, "choose-work-role"]
            if holding_slug_ok(slug) && holding_slug_ok(branch) && holding_slug_ok(department) =>
        {
            Some(Some(slug))
        }
        _ => None,
    }
}

#[cfg(any(target_arch = "wasm32", test))]
fn launch_next_holding_ok(next: &str, slug: &str) -> bool {
    let stripped = booking_stripped_path(next);
    let path_part = stripped.split(['?', '#']).next().unwrap_or_default();
    if path_part.contains('%') || path_part.contains("//") {
        return false;
    }
    if let Some(role_holding) = scoped_role_holding(path_part) {
        if role_holding.is_some_and(|holding| holding != slug) {
            return false;
        }
        let query = stripped.split_once('?').map(|(_, query)| query);
        return query
            .and_then(chooser_next_value)
            .is_some_and(|inner| launch_next_holding_ok(&inner, slug));
    }
    let parts: Vec<&str> = path_part.split('/').collect();
    matches!(parts.as_slice(), ["", "holdings", holding, ..] if *holding == slug)
}

#[cfg(any(target_arch = "wasm32", test))]
fn scoped_launch_customer_ok(path: &str, raw: &str) -> bool {
    let Some(slug) = scoped_launch_holding(path) else {
        return false;
    };
    if raw.contains('#') || !crate::customer::customer_entry_path(raw) {
        return false;
    }
    let Some((raw_path, query)) = raw.split_once('?') else {
        return false;
    };
    if raw_path != path {
        return false;
    }
    let mut next = None;
    for pair in query.split('&') {
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        if decode_part(key).as_deref() == Some("next") {
            if next.is_some() {
                return false;
            }
            let Some(value) = decode_part(value) else {
                return false;
            };
            next = Some(value);
        }
    }
    next.is_some_and(|next| launch_next_holding_ok(&next, slug))
}

#[cfg(any(target_arch = "wasm32", test))]
fn customer_entry_ok(path: &str, raw: &str) -> bool {
    let stripped_path = booking_stripped_path(path);
    let is_continue = stripped_path == "/legal-portal/continue"
        || decode_part(stripped_path.split(['?', '#']).next().unwrap_or_default())
            .as_deref()
            == Some("/legal-portal/continue");
    if !is_continue {
        if scoped_launch_holding(path).is_some() {
            return scoped_launch_customer_ok(path, raw);
        }
        if crate::customer::customer_entry_path(path) {
            return true;
        }
        return matches!(booking_stripped_path(path), "/launch" | "/choose-work-role")
            && crate::customer::customer_entry_path(raw);
    }
    let stripped = booking_stripped_path(raw);
    let cleaned = match stripped.split_once('?') {
        Some((head, query)) => {
            let kept: Vec<&str> = query
                .split('&')
                .filter(|pair| {
                    let key = pair.split('=').next().unwrap_or_default();
                    decode_part(key).is_none_or(|key| key != "product")
                })
                .collect();
            if kept.is_empty() {
                head.to_owned()
            } else {
                format!("{head}?{}", kept.join("&"))
            }
        }
        None => stripped.to_owned(),
    };
    matches!(
        erpx_customer_product_ui::PublicRoute::parse(&cleaned),
        Ok(erpx_customer_product_ui::PublicRoute::LegalContinue { .. })
    )
}

#[cfg(any(target_arch = "wasm32", test))]
fn chooser_args_fail_closed(path: &str, search: &str) -> bool {
    if !matches!(booking_stripped_path(path), "/launch" | "/choose-work-role") {
        return false;
    }
    let query = search
        .trim_start_matches('?')
        .split('#')
        .next()
        .unwrap_or_default();
    let mut company = false;
    let mut next = false;
    let mut notice = false;
    let mut next_value: Option<String> = None;
    for pair in query.split('&') {
        if pair.is_empty() {
            return true;
        }
        let Some((key, value)) = pair.split_once('=') else {
            return true;
        };
        let Some(key) = decode_part(key) else {
            return true;
        };
        let seen = match key.as_str() {
            "companyId" => &mut company,
            "next" => &mut next,
            "notice" => &mut notice,
            _ => continue,
        };
        if *seen {
            return true;
        }
        *seen = true;
        let Some(value) = decode_part(value) else {
            return true;
        };
        if key == "next" {
            next_value = Some(value.clone());
            let nested_path = value.split(['?', '#']).next().unwrap_or_default();
            if matches!(
                booking_stripped_path(nested_path),
                "/launch" | "/choose-work-role"
            ) {
                let nested_search = value.split_once('?').map(|(_, query)| query).unwrap_or_default();
                if chooser_args_fail_closed(nested_path, nested_search) {
                    return true;
                }
            }
        }
    }
    let Some(next) = next_value else {
        return false;
    };
    let raw = if search.is_empty() || search.starts_with(['?', '#']) {
        format!("{path}{search}")
    } else {
        format!("{path}?{search}")
    };
    !(customer_entry_ok(path, &raw) || chooser_support_target(&next))
}

#[cfg(any(target_arch = "wasm32", test))]
fn chooser_next_value(query: &str) -> Option<String> {
    for pair in query.split('#').next().unwrap_or_default().split('&') {
        let (key, value) = pair.split_once('=')?;
        if decode_part(key).as_deref() == Some("next") {
            return decode_part(value);
        }
    }
    None
}

#[cfg(any(target_arch = "wasm32", test))]
fn chooser_support_target(next: &str) -> bool {
    let path_part = next.split(['?', '#']).next().unwrap_or_default();
    if matches!(
        booking_stripped_path(path_part),
        "/launch" | "/choose-work-role"
    ) {
        let query = next
            .split_once('?')
            .map(|(_, query)| query)
            .unwrap_or_default();
        if chooser_args_fail_closed(path_part, query) {
            return false;
        }
        return chooser_next_value(query).is_some_and(|inner| chooser_support_target(&inner));
    }
    crate::support::entry_path(next) || holdings_home_ok(next)
}

#[cfg(any(target_arch = "wasm32", test))]
fn holdings_home_ok(next: &str) -> bool {
    let path_part = next.split(['?', '#']).next().unwrap_or_default();
    let parts: Vec<&str> = booking_stripped_path(path_part).split('/').collect();
    parts.len() >= 4
        && parts[0] == ""
        && parts[1] == "holdings"
        && holding_slug_ok(parts[2])
        && parts.last() == Some(&"home")
        && holding_scope_ok(&parts[3..parts.len() - 1], false)
}

#[cfg(any(target_arch = "wasm32", test))]
fn selection_from_search_path(search: &str, path: Option<&str>, host: Option<&str>) -> Selection {
    if path.is_some_and(booking_entry_path) {
        return match booking_host_ok(host) {
            true => Selection::Product(Product::Booking),
            false => Selection::None,
        };
    }
    let account_match = path.is_some_and(account_entry_path) && account_host_ok(host)
        || path.is_some_and(account_root_path) && host.is_some_and(account_host);
    if account_match {
        if search_has_product(search)
            && product_from_search(search) != Some(Product::Account)
        {
            return Selection::Invalid("?product=");
        }
        return Selection::Product(Product::Account);
    }
    if host.is_some_and(|host| slug_for_host(host).is_none()) {
        return Selection::None;
    }
    if path.is_some_and(|path| chooser_args_fail_closed(path, search)) {
        return Selection::None;
    }
    let raw = path.map(|path| {
        if search.is_empty() || search.starts_with(['?', '#']) {
            format!("{path}{search}")
        } else {
            format!("{path}?{search}")
        }
    });
    let deep_link = if path.is_some_and(crate::customer::ticket_entry_path) {
        Some(Product::Customer)
    } else if path.is_some_and(crate::customer::launch_entry_path) {
        Some(Product::Customer)
    } else if path.is_some_and(|path| {
        raw.as_deref()
            .is_some_and(|raw| customer_entry_ok(path, raw))
    }) {
        Some(Product::Customer)
    } else if raw.as_deref().is_some_and(crate::support::entry_path) {
        Some(Product::Support)
    } else if raw.as_deref().is_some_and(crate::legal::entry_path) {
        Some(Product::Legal)
    } else if path.is_some_and(|path| {
        raw.as_deref()
            .is_some_and(|raw| sales_duplicate_entry_path(path, raw))
    }) {
        Some(Product::Sales)
    } else if path.is_some_and(|path| {
        raw.as_deref()
            .is_some_and(|raw| sales_access_entry_path(path, raw))
    }) {
        Some(Product::Sales)
    } else if path.is_some_and(|path| {
        raw.as_deref()
            .is_some_and(|raw| sales_identity_reviews_entry_path(path, raw))
    }) {
        Some(Product::Sales)
    } else if path.is_some_and(|path| {
        raw.as_deref()
            .is_some_and(|raw| people_move_review_entry_path(path, raw))
    }) {
        Some(Product::People)
    } else if path.is_some_and(|path| {
        raw.as_deref()
            .is_some_and(|raw| people_payroll_task_entry_path(path, raw))
    }) {
        Some(Product::People)
    } else if path.is_some_and(|path| {
        raw.as_deref()
            .is_some_and(|raw| sales_marketing_campaign_sources_entry_path(path, raw))
    }) {
        Some(Product::Sales)
    } else if path.is_some_and(|path| {
        raw.as_deref()
            .is_some_and(|raw| sales_marketing_entry_path(path, raw))
    }) {
        Some(Product::Sales)
    } else if path.is_some_and(|path| {
        raw.as_deref()
            .is_some_and(|raw| people_leave_entry_path(path, raw))
    }) {
        Some(Product::People)
    } else if path.is_some_and(|path| {
        raw.as_deref()
            .is_some_and(|raw| people_overtime_entry_path(path, raw))
    }) {
        Some(Product::People)
    } else if path.is_some_and(|path| {
        raw.as_deref()
            .is_some_and(|raw| people_benefits_entry_path(path, raw))
    }) {
        Some(Product::People)
    } else if path.is_some_and(|path| {
        raw.as_deref()
            .is_some_and(|raw| apps_posts_entry_path(path, raw))
    }) {
        Some(Product::Apps)
    } else if path.is_some_and(|path| forms_entry_path(path, host)) {
        Some(Product::Forms)
    } else if path.is_some_and(|path| operations_entry_path(path, host)) {
        Some(Product::Operations)
    } else if path.is_some_and(|path| {
        raw.as_deref()
            .is_some_and(|raw| supply_purchasing_entry_path(path, raw, host))
    }) {
        Some(Product::Supply)
    } else if path.is_some_and(|path| {
        raw.as_deref()
            .is_some_and(|raw| admin_organization_entry_path(path, raw))
    }) {
        Some(Product::Admin)
    } else if path.is_some_and(|path| {
        raw.as_deref()
            .is_some_and(|raw| admin_organization_index_path(path, raw))
    }) {
        Some(Product::Admin)
    } else if path.is_some_and(|path| {
        raw.as_deref().is_some_and(|raw| {
            crate::assets::bare_maintenance_entry_path(raw)
                && host.is_some_and(|host| slug_for_host(host).is_some())
                && booking_stripped_path(path) == "/assets/maintenance"
        })
    }) {
        Some(Product::Assets)
    } else if path.is_some_and(|path| {
        raw.as_deref().is_some_and(|raw| {
            crate::assets::bare_blocked_work_entry_path(raw)
                && host.is_some_and(|host| slug_for_host(host).is_some())
                && booking_stripped_path(path) == "/assets/maintenance/blocked"
        })
    }) {
        Some(Product::Assets)
    } else if path.is_some_and(|path| {
        raw.as_deref().is_some_and(|raw| {
            crate::assets::bare_accounting_entry_path(raw)
                && host.is_some_and(|host| slug_for_host(host).is_some())
                && booking_stripped_path(path) == "/assets/accounting"
        })
    }) {
        Some(Product::Assets)
    } else if path.is_some_and(|path| {
        raw.as_deref().is_some_and(|raw| {
            crate::assets::bare_accounting_entry_id(raw).is_some()
                && host.is_some_and(|host| slug_for_host(host).is_some())
                && booking_stripped_path(path).starts_with("/assets/accounting/")
        })
    }) {
        Some(Product::Assets)
    } else if path.is_some_and(|path| {
        raw.as_deref().is_some_and(|raw| {
            crate::assets::bare_register_entry_path(raw)
                && host.is_some_and(|host| slug_for_host(host).is_some())
                && booking_stripped_path(path) == "/assets/register"
                && erpx_ui::valid_return_path(raw)
                && decode_part(raw).is_some_and(|decoded| erpx_ui::safe_nav_href(&decoded))
                && record_section_query_ok(raw, &["overview"])
        })
    }) {
        Some(Product::Assets)
    } else if path.is_some_and(|path| {
        raw.as_deref()
            .is_some_and(|raw| assets_register_entry_path(path, raw, host))
    }) {
        Some(Product::Assets)
    } else if path.is_some_and(|path| {
        raw.as_deref()
            .is_some_and(|raw| assets_maintenance_entry_path(path, raw, host))
    }) {
        Some(Product::Assets)
    } else if path.is_some_and(|path| {
        raw.as_deref()
            .is_some_and(|raw| assets_detail_entry_path(path, raw, host))
    }) {
        Some(Product::Assets)
    } else if path.is_some_and(|path| {
        raw.as_deref()
            .is_some_and(|raw| finance_receipt_entry_path(path, raw, host))
    }) {
        Some(Product::Finance)
    } else if path.is_some_and(|path| {
        raw.as_deref()
            .is_some_and(|raw| finance_reports_entry_path(path, raw, host))
    }) {
        Some(Product::Finance)
    } else if path.is_some_and(admin_manage_erpx_entry_path) {
        Some(Product::Admin)
    } else if path.is_some_and(admin_backup_recovery_entry_path) {
        Some(Product::Admin)
    } else {
        None
    };
    if deep_link.is_none()
        && search_has_product(search)
        && product_from_search(search).is_some_and(|product| {
            product != Product::Finance && product != Product::Projects
        })
        && path.is_some_and(record_catch_all_path)
    {
        return Selection::None;
    }
    if deep_link.is_none()
        && search_has_product(search)
        && product_from_search(search).is_some_and(|product| {
            product != Product::Finance && product != Product::Projects
        })
        && path.is_some_and(|path| projects_dom_rest(path).is_some_and(record_catch_all_path))
    {
        return Selection::None;
    }
    if !search_has_product(search) {
        if let Some(product) = deep_link {
            return Selection::Product(product);
        }
        if path.is_some_and(booking_directory_path)
            && host.is_some_and(|host| slug_for_host(host).is_some())
        {
            return Selection::Product(Product::Booking);
        }
        if launcher_open_from_search(search)
            || path.is_some_and(applications_entry_path)
        {
            return Selection::Product(Product::Apps);
        }
        return Selection::None;
    }
    if deep_link.is_some_and(|product| {
        product_from_search(search) != Some(product)
            && !(product == Product::Admin && search_product_is_organization(search))
            && !(product == Product::Operations
                && section_from_search(search).as_deref() == Some("operations"))
    }) {
        return Selection::Invalid("?product=");
    }
    if deep_link == Some(Product::Admin)
        && search_product_is_organization(search)
        && path.is_some_and(|path| {
            raw.as_deref().is_some_and(|raw| {
                admin_organization_entry_path(path, raw)
                    || admin_organization_index_path(path, raw)
            })
        })
    {
        return Selection::Product(Product::Admin);
    }
    if deep_link == Some(Product::Operations)
        && section_from_search(search).as_deref() == Some("operations")
        && path.is_some_and(|path| operations_entry_path(path, host))
    {
        return Selection::Product(Product::Operations);
    }
    let benefits_root = matches!(path, Some("" | "/"))
        && raw
            .as_deref()
            .is_some_and(|raw| record_section_query_ok(raw, &["overview"]));
    if section_from_search(search).as_deref() == Some("benefits")
        && !benefits_root
        && !path.is_some_and(|path| {
            raw.as_deref()
                .is_some_and(|raw| people_benefits_entry_path(path, raw))
        })
    {
        return Selection::Invalid("?product=");
    }
    if section_from_search(search).as_deref() == Some("marketing")
        && !matches!(path, Some("" | "/"))
        && !path.is_some_and(|path| {
            raw.as_deref().is_some_and(|raw| {
                sales_marketing_entry_path(path, raw)
                    || sales_marketing_campaign_sources_entry_path(path, raw)
            })
        })
    {
        return Selection::Invalid("?product=");
    }
    if section_from_search(search).as_deref() == Some("organization")
        && !matches!(path, Some("" | "/" | "/product-entry"))
        && !path.is_some_and(|path| {
            raw.as_deref().is_some_and(|raw| {
                admin_organization_entry_path(path, raw)
                    || admin_organization_index_path(path, raw)
            })
        })
    {
        return Selection::Invalid("?product=");
    }
    if section_from_search(search).as_deref() == Some("operations")
        && !matches!(path, Some("" | "/" | "/product-entry"))
        && !path.is_some_and(admin_manage_erpx_operations_entry_path)
    {
        return Selection::Invalid("?product=");
    }
    if section_from_search(search).as_deref() == Some("backup_recovery")
        && !path.is_some_and(admin_section_root_path)
        && !path.is_some_and(admin_backup_recovery_entry_path)
    {
        return Selection::Invalid("?product=");
    }
    resolve(
        match product_from_search(search) {
            Some(product) => Ok(Some(product)),
            None => Err("?product="),
        },
        Ok(None),
    )
}

#[cfg(any(target_arch = "wasm32", test))]
pub fn booking_entry_path(path: &str) -> bool {
    fn slug_ok(slug: &str) -> bool {
        slug != "." && slug != ".." && erpx_client::wire::booking::valid_token(slug)
    }
    match booking_stripped_path(path).split('/').collect::<Vec<_>>().as_slice() {
        ["", "book", holding] => slug_ok(holding),
        ["", "book", holding, tail] => {
            slug_ok(holding)
                && (*tail == "manage"
                    || erpx_client::wire::booking::valid_property_id(tail))
        }
        _ => false,
    }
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
                return decode_part(value);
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
        "/reset-password" | "/front-access/reset-password" => Some(RecoveryRoute::Reset),
        _ => None,
    }
}

#[cfg(any(not(target_arch = "wasm32"), test))]
fn recovery_route_from_args(args: &[String]) -> Option<RecoveryRoute> {
    for arg in args {
        if matches!(arg.as_str(), "--forgot-password" | "/forgot-password") {
            return Some(RecoveryRoute::Forgot);
        }
        if reset_arg_link(arg).is_some() {
            return Some(RecoveryRoute::Reset);
        }
    }
    None
}

#[cfg(any(not(target_arch = "wasm32"), test))]
fn reset_search_hash(rest: &str) -> (String, String) {
    match rest.split_once('#') {
        Some((search, fragment)) => (search.to_owned(), format!("#{fragment}")),
        None => {
            if rest.starts_with('?') {
                (rest.to_owned(), String::new())
            } else {
                (String::new(), rest.to_owned())
            }
        }
    }
}

#[cfg(any(not(target_arch = "wasm32"), test))]
fn reset_parsed(rest: &str) -> Option<(Option<String>, bool)> {
    let (search, hash) = reset_search_hash(rest);
    if search.is_empty() && hash.is_empty() {
        None
    } else {
        Some(reset_link_from(&search, &hash))
    }
}

#[cfg(any(not(target_arch = "wasm32"), test))]
fn reset_arg_link(arg: &str) -> Option<Result<Option<(Option<String>, bool)>, ()>> {
    if let Some(rest) = arg.strip_prefix("--reset-password") {
        if rest.is_empty() {
            return Some(Ok(None));
        }
        if rest.starts_with('?') || rest.starts_with('#') {
            return Some(Ok(reset_parsed(rest)));
        }
        return None;
    }
    if let Some(rest) = arg
        .strip_prefix("/reset-password")
        .or_else(|| arg.strip_prefix("/front-access/reset-password"))
    {
        if rest.is_empty() {
            return Some(Ok(None));
        }
        if rest.starts_with('?') || rest.starts_with('#') {
            return Some(Ok(reset_parsed(rest)));
        }
        return None;
    }
    if let Some((scheme, tail)) = arg.split_once("://") {
        let authority_end = tail.find(['/', '?', '#']).unwrap_or(tail.len());
        let (authority, after) = tail.split_at(authority_end);
        let Some(path_rest) = after
            .strip_prefix("/reset-password")
            .or_else(|| after.strip_prefix("/front-access/reset-password"))
        else {
            return None;
        };
        if !(path_rest.is_empty() || path_rest.starts_with('?') || path_rest.starts_with('#')) {
            return None;
        }
        if account_origin_from(&format!("{scheme}://{authority}")).is_none() {
            return Some(Err(()));
        }
        return Some(Ok(reset_parsed(path_rest)));
    }
    if let Some(tail) = arg.strip_prefix("//") {
        let authority_end = tail.find(['/', '?', '#']).unwrap_or(tail.len());
        let after = &tail[authority_end..];
        if after
            .strip_prefix("/reset-password")
            .or_else(|| after.strip_prefix("/front-access/reset-password"))
            .is_some_and(|rest| {
                rest.is_empty() || rest.starts_with('?') || rest.starts_with('#')
            })
        {
            return Some(Err(()));
        }
    }
    None
}

fn loopback_origin(valid: &str) -> bool {
    let Some(rest) = valid.split("://").nth(1) else {
        return false;
    };
    if rest == "account.erpxbrowser.test:3102" {
        return true;
    }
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

fn token_count(params: &str) -> usize {
    params
        .split("&")
        .filter(|pair| !pair.is_empty())
        .filter(|pair| {
            let key = pair.split("=").next().unwrap_or(pair);
            decode_part(key).is_some_and(|key| key.eq_ignore_ascii_case("token"))
        })
        .count()
}

fn token_value_invalid(params: &str) -> bool {
    params.split("&").filter(|pair| !pair.is_empty()).any(|pair| {
        let (key, value) = pair.split_once("=").unwrap_or((pair, ""));
        decode_part(key).is_some_and(|key| key.eq_ignore_ascii_case("token"))
            && !value.is_empty()
            && decode_part(value).is_none()
    })
}

pub fn reset_link_from(search: &str, hash: &str) -> (Option<String>, bool) {
    let combined = format!("{search}{hash}");
    let main = combined.trim_start_matches("?");
    let (query, fragment) = match main.split_once("#") {
        Some((query, fragment)) => (query, Some(fragment)),
        None => (main, None),
    };
    let mut count = token_count(query);
    let mut invalid = token_value_invalid(query);
    if let Some(fragment) = fragment {
        let params = match fragment.split_once("?") {
            Some((_, params)) => params,
            None => fragment.strip_prefix("/").unwrap_or(fragment),
        };
        count += token_count(params);
        invalid = invalid || token_value_invalid(params);
    }
    if count > 1 || invalid {
        return (None, true);
    }
    erpx_ui::token_from_search(&combined)
}

#[cfg(any(not(target_arch = "wasm32"), test))]
fn reset_link_from_args(args: &[String], env_token: Option<String>) -> (Option<String>, bool) {
    let mut link: Option<(Option<String>, bool)> = None;
    for arg in args {
        match reset_arg_link(arg) {
            Some(Ok(Some(parsed))) => {
                if link.is_some() {
                    return (None, true);
                }
                link = Some(parsed);
            }
            Some(Ok(None)) => {}
            Some(Err(())) => return (None, true),
            None => {}
        }
    }
    if let Some(parsed) = link {
        return parsed;
    }
    (reset_token_from(env_token), false)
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
        let args: Vec<String> = std::env::args_os()
            .skip(1)
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        reset_link_from_args(&args, setting("ERPX_PASSWORD_RESET_TOKEN"))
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

#[cfg(not(target_arch = "wasm32"))]
static NATIVE_COMPANY_SELECTOR: dioxus::prelude::GlobalSignal<Option<String>> =
    dioxus::prelude::Signal::global(|| None::<String>);

#[cfg(not(target_arch = "wasm32"))]
static PENDING_COMPANY_SELECTOR: std::sync::Mutex<Option<Option<String>>> =
    std::sync::Mutex::new(None);

#[cfg(any(not(target_arch = "wasm32"), test))]
pub(crate) fn bound_company_selector(value: Option<String>, verified: bool) -> Option<String> {
    if verified {
        value.filter(|value| valid_company_selector(value))
    } else {
        None
    }
}

#[cfg(any(not(target_arch = "wasm32"), test))]
pub(crate) fn visible_company_selector(
    has_runtime: bool,
    signal: Option<String>,
    pending: Option<Option<String>>,
) -> Option<String> {
    if !has_runtime {
        return pending.flatten().filter(|value| valid_company_selector(value));
    }
    match pending {
        Some(pending) => pending.filter(|value| valid_company_selector(value)),
        None => signal.filter(|value| valid_company_selector(value)),
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn record_pending_company_selector(value: Option<String>) -> Option<String> {
    if let Ok(mut pending) = PENDING_COMPANY_SELECTOR.lock() {
        *pending = Some(value.clone());
    }
    value
}

#[cfg(not(target_arch = "wasm32"))]
fn pending_company_selector() -> Option<Option<String>> {
    PENDING_COMPANY_SELECTOR.lock().map(|pending| pending.clone()).unwrap_or(None)
}

pub fn bind_company_selector(value: Option<String>) {
    #[cfg(not(target_arch = "wasm32"))]
    {
        use dioxus::prelude::WritableExt;
        let bound = record_pending_company_selector(bound_company_selector(value, true));
        if dioxus::dioxus_vdom::Runtime::try_current().is_some() {
            let mut selector = NATIVE_COMPANY_SELECTOR.resolve();
            selector.set(bound);
        }
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = value;
    }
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
pub fn clear_company_selector() {
    use dioxus::prelude::WritableExt;
    record_pending_company_selector(None);
    if dioxus::dioxus_vdom::Runtime::try_current().is_some() {
        let mut selector = NATIVE_COMPANY_SELECTOR.resolve();
        selector.set(None);
    }
}

fn decode_part(value: &str) -> Option<String> {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let high = bytes.get(index + 1).copied().and_then(hex_value)?;
            let low = bytes.get(index + 2).copied().and_then(hex_value)?;
            out.push(high * 16 + low);
            index += 3;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

#[allow(dead_code)]
pub fn record_section_from_raw(raw: &str, allowed: &[&str]) -> Result<Option<String>, ()> {
    let bare = raw.split('#').next().unwrap_or_default();
    let Some(query) = bare.split_once('?').map(|(_, query)| query) else {
        return Ok(None);
    };
    let mut section = None;
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        let key = decode_part(key).ok_or(())?;
        if key != "recordSection" && key != "section" {
            continue;
        }
        if section.is_some() {
            return Err(());
        }
        let value = decode_part(value).ok_or(())?;
        if !allowed.contains(&value.as_str()) {
            return Err(());
        }
        section = Some(value);
    }
    Ok(section)
}

#[allow(dead_code)]
pub fn record_section_query_ok(raw: &str, allowed: &[&str]) -> bool {
    record_section_from_raw(raw, allowed).is_ok()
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

pub(crate) fn browser_test_authority(host: &str) -> bool {
    let name = match host.rsplit_once(':') {
        Some((name, port))
            if !port.is_empty() && port.bytes().all(|byte| byte.is_ascii_digit()) =>
        {
            name
        }
        _ => host,
    };
    name.to_ascii_lowercase().ends_with(".erpxbrowser.test")
}

pub(crate) fn host_from_parts(host: Option<String>, hostname: Option<String>) -> Option<String> {
    match host {
        Some(host) if browser_test_authority(&host) => Some(host),
        _ => hostname,
    }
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
        .and_then(|window| {
            let location = window.location();
            host_from_parts(location.host().ok(), location.hostname().ok())
        })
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

pub fn resolve_context(
    live: Option<erpx_client::Context>,
    fallback: Option<erpx_client::Context>,
    denied: bool,
) -> Result<Option<erpx_client::Context>, ()> {
    if denied {
        return Err(());
    }
    let (Some(live), Some(fallback)) = (&live, &fallback) else {
        return Ok(live.or(fallback));
    };
    if live.company() != fallback.company()
        || live.assignment() != fallback.assignment()
        || live.revision() != fallback.revision()
        || matches!((live.branch(), fallback.branch()), (Some(a), Some(b)) if a != b)
        || matches!(
            (live.department(), fallback.department()),
            (Some(a), Some(b)) if a != b
        )
        || matches!((live.module(), fallback.module()), (Some(a), Some(b)) if a != b)
        || matches!(
            (live.destination(), fallback.destination()),
            (Some(a), Some(b)) if a != b
        )
        || matches!((live.proof(), fallback.proof()), (Some(a), Some(b)) if a != b)
    {
        return Err(());
    }
    let branch = live.branch().or(fallback.branch());
    let department = live.department().or(fallback.department());
    let filled = (live.branch().is_none() && fallback.branch().is_some())
        || (live.department().is_none() && fallback.department().is_some())
        || (live.module().is_none() && fallback.module().is_some())
        || (live.destination().is_none() && fallback.destination().is_some())
        || (live.proof().is_none() && fallback.proof().is_some());
    if live.assignment_version() != fallback.assignment_version() && !filled {
        return Err(());
    }
    if !filled {
        return Ok(Some(live.clone()));
    }
    let Some(merged) = erpx_client::Context::new(
        live.company().to_owned(),
        live.assignment().to_owned(),
        live.revision(),
        live.assignment_version(),
        branch.map(str::to_owned),
        department.map(str::to_owned),
    ) else {
        return Err(());
    };
    let merged = match live.module().or(fallback.module()) {
        Some(module) => merged.with_module(module.to_owned()),
        None => merged,
    };
    let merged = match live.destination().or(fallback.destination()) {
        Some(destination) => merged.with_destination(destination.to_owned()),
        None => merged,
    };
    let merged = match live.proof().or(fallback.proof()) {
        Some(proof) => merged.with_proof(proof.to_owned()),
        None => merged,
    };
    Ok(Some(merged))
}

fn probe_incompatible(probe: &erpx_client::ClientProbe) -> bool {
    !probe.compatible
        && (probe.reason.contains("outside supported range")
            || probe.reason.contains("does not overlap"))
}

pub fn bootstrap_denied<T: erpx_client::Transport>(
    inbox: &mut erpx_client::HttpInbox<T>,
) -> bool {
    let result = inbox.bootstrap();
    bootstrap_result_denied(
        &result,
        inbox.probe(),
        inbox.context_conflict(),
        inbox.session_expired(),
    )
}

pub fn bootstrap_result_denied(
    result: &Result<Option<erpx_client::WorkContext>, erpx_client::HttpError>,
    probe: Option<&erpx_client::ClientProbe>,
    conflict: bool,
    expired: bool,
) -> bool {
    if conflict || expired {
        return true;
    }
    if probe.is_some_and(probe_incompatible) {
        return true;
    }
    match result {
        Ok(Some(work)) => !work.valid(),
        Ok(None) => probe.is_some_and(|probe| {
            probe.reason.ends_with("http 401") || probe.reason.ends_with("http 403")
        }),
        Err(error) if error.is_session_expired() || error.is_context_conflict() => true,
        Err(erpx_client::HttpError::Status { status, code, .. }) => {
            *status == 401
                || *status == 403
                || matches!(
                    code.as_str(),
                    "SESSION_REVOKED"
                        | "SESSION_EXPIRED"
                        | "UNAUTHENTICATED"
                        | "INVALID_SESSION_PROOF"
                        | "INVALID_SAVED_ACCOUNT_PROOF"
                        | "AMBIGUOUS_REQUEST_AUTHORITY"
                )
        }
        Err(erpx_client::HttpError::Invalid(_)) => true,
        Err(_) => false,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Gate {
    Open(erpx_client::Context),
    SignInRequired,
}

pub(crate) fn gate(context: Option<erpx_client::Context>) -> Gate {
    match context {
        Some(context) => Gate::Open(context),
        None => Gate::SignInRequired,
    }
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn company_selector() -> Option<String> {
    stored_company_selector()
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn company_selector() -> Option<String> {
    use dioxus::prelude::ReadableExt;
    let has_runtime = dioxus::dioxus_vdom::Runtime::try_current().is_some();
    let signal = if has_runtime {
        (*NATIVE_COMPANY_SELECTOR.peek()).clone()
    } else {
        None
    };
    visible_company_selector(has_runtime, signal, pending_company_selector())
}

fn slug_unsupported(slug: &str) -> bool {
    slug.is_empty()
}

pub(crate) fn live_window_context(
    base: &str,
    slug: &str,
    headers: &[(String, String)],
) -> (
    Option<erpx_client::Context>,
    Option<erpx_client::WorkContext>,
    bool,
) {
    let mut inbox = erpx_client::HttpInbox::new(
        base.to_owned(),
        slug.to_owned(),
        headers.to_vec(),
        erpx_ui::live_transport(),
    )
    .with_requested_company(company_selector());
    let denied = if slug_unsupported(slug) {
        true
    } else {
        bootstrap_denied(&mut inbox)
    };
    if denied {
        clear_company_selector();
    }
    let work = if denied {
        None
    } else {
        inbox
            .work_context()
            .cloned()
            .filter(|work| work.valid())
    };
    (inbox.context().cloned(), work, denied)
}

pub(crate) fn holding_location_company(
    context: Option<&erpx_client::Context>,
    held: Option<&erpx_client::WorkContext>,
    denied: bool,
    slug: &str,
    selector: Option<&str>,
) -> Option<String> {
    if denied {
        return None;
    }
    let context = context?;
    let held = held?;
    if !erpx_client::slug(slug) || context.branch().is_some() {
        return None;
    }
    if !held.valid() || held.branch_slug().is_some() {
        return None;
    }
    if held.lease_expired(erpx_client::now_ms()) {
        return None;
    }
    let company = held.company_id()?.trim();
    if company.is_empty() || company.chars().count() > 256 || company.chars().any(char::is_control) {
        return None;
    }
    if company != context.company() {
        return None;
    }
    let company_slug = held.company_slug()?;
    if !erpx_client::slug(company_slug) {
        return None;
    }
    if let Some(selector) = selector {
        if !valid_company_selector(selector) || selector != context.company() {
            return None;
        }
    }
    Some(company.to_owned())
}

pub(crate) fn live_window_locations(
    base: &str,
    slug: &str,
    headers: &[(String, String)],
    context: &erpx_client::Context,
    held: &erpx_client::WorkContext,
    denied: bool,
) -> Vec<String> {
    let selector = company_selector();
    let Some(company) =
        holding_location_company(Some(context), Some(held), denied, slug, selector.as_deref())
    else {
        return Vec::new();
    };
    let mut send: Vec<(String, String)> = headers
        .iter()
        .filter(|(name, _)| {
            let lowered = name.to_ascii_lowercase();
            !lowered.starts_with("x-erpx-context-")
                && !lowered.starts_with("x-erpx-workspace-")
                && !lowered.eq("origin")
                && !lowered.eq("x-erpx-requested-company")
        })
        .cloned()
        .collect();
    if let Some(selector) = &selector {
        send.push(("x-erpx-requested-company".to_owned(), selector.clone()));
    }
    let url = format!(
        "{}/api/v1/holdings/{}/field-service/work-roles/context",
        base.trim_end_matches('/'),
        erpx_client::wire::escape(slug)
    );
    use erpx_client::Transport as _;
    let Ok(response) = erpx_ui::live_transport().get(&url, &send) else {
        return Vec::new();
    };
    if response.status != 200 {
        return Vec::new();
    }
    workspace_locations(
        &response.body,
        &company,
        held.user_id(),
        held.company_slug(),
        selector.as_deref(),
    )
}

fn workspace_locations(
    body: &str,
    company: &str,
    user: Option<&str>,
    expected_slug: Option<&str>,
    selector: Option<&str>,
) -> Vec<String> {
    if company.is_empty()
        || company.trim() != company
        || company.chars().count() > 256
        || company.chars().any(char::is_control)
    {
        return Vec::new();
    }
    if let Some(selector) = selector {
        if !valid_company_selector(selector) || selector != company {
            return Vec::new();
        }
    }
    let Ok(root) = serde_json::from_str::<serde_json::Value>(body) else {
        return Vec::new();
    };
    let Some(data) = root.get("data").and_then(|value| value.as_object()) else {
        return Vec::new();
    };
    if data.get("valid").and_then(|value| value.as_bool()) != Some(true) {
        return Vec::new();
    }
    if data.get("companyId").and_then(|value| value.as_str()) != Some(company) {
        return Vec::new();
    }
    match data.get("userId") {
        Some(value) if !value.is_null() => {
            let Some(got) = value.as_str() else {
                return Vec::new();
            };
            if got.is_empty()
                || got.trim() != got
                || got.chars().count() > 256
                || got.chars().any(char::is_control)
            {
                return Vec::new();
            }
            if user.is_some_and(|expected| expected != got) {
                return Vec::new();
            }
        }
        _ if user.is_some() => return Vec::new(),
        _ => {}
    }
    match data.get("companySlug") {
        Some(value) if !value.is_null() => {
            let Some(got) = value.as_str() else {
                return Vec::new();
            };
            if !erpx_client::slug(got) {
                return Vec::new();
            }
            if expected_slug.is_some_and(|expected| expected != got) {
                return Vec::new();
            }
        }
        _ => {}
    }
    let expires = data
        .get("context")
        .and_then(|value| value.get("expiresAt"))
        .or_else(|| {
            data.get("selection")
                .and_then(|value| value.get("expiresAt"))
        })
        .or_else(|| data.get("expiresAt"));
    if let Some(value) = expires.filter(|value| !value.is_null()) {
        let expired = value
            .as_i64()
            .or_else(|| {
                value
                    .as_f64()
                    .filter(|number| number.is_finite() && number.fract() == 0.0)
                    .map(|number| number as i64)
            })
            .is_none_or(|expires_at| {
                erpx_client::now_ms().is_none_or(|now| expires_at <= now)
            });
        if expired {
            return Vec::new();
        }
    }
    let Some(entries) = data.get("workspaces").and_then(|value| value.as_array()) else {
        return Vec::new();
    };
    let mut locations = Vec::new();
    for entry in entries {
        let branch = entry.get("branchSlug").and_then(|value| value.as_str());
        let department = entry
            .get("departmentSlug")
            .and_then(|value| value.as_str());
        let department_present = entry
            .get("departmentSlug")
            .is_some_and(|value| !value.is_null());
        let location = match entry.get("kind").and_then(|value| value.as_str()) {
            Some("branch")
                if branch.is_some_and(erpx_client::slug) && !department_present =>
            {
                branch.map(|value| format!("branches/{value}"))
            }
            Some("department")
                if branch.is_some_and(erpx_client::slug)
                    && department.is_some_and(erpx_client::slug) =>
            {
                Some(format!(
                    "branches/{}/departments/{}",
                    branch.unwrap_or_default(),
                    department.unwrap_or_default()
                ))
            }
            _ => None,
        };
        if let Some(location) = location {
            if !locations.contains(&location) {
                locations.push(location);
            }
        }
    }
    locations
}

pub(crate) fn live_context(
    base: &str,
    slug: &str,
    headers: &[(String, String)],
) -> (Option<erpx_client::Context>, Option<String>, bool) {
    let (context, work, denied) = live_window_context(base, slug, headers);
    let user_id = work.and_then(|work| work.user_id().map(str::to_owned));
    (context, user_id, denied)
}

#[derive(Clone, PartialEq, Eq)]
struct BoundKey {
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    company: Option<String>,
}

fn bound_key(stand: &Stand) -> BoundKey {
    BoundKey {
        base: stand.base.clone(),
        slug: stand.slug.clone(),
        headers: stand.headers.clone(),
        company: company_selector(),
    }
}

fn bound_value(
    cached: &BoundKey,
    current: &BoundKey,
    value: &(Option<erpx_client::Context>, Option<String>, bool),
) -> (Option<erpx_client::Context>, Option<String>, bool) {
    if bound_mismatch(cached, current) || value.2 {
        return (None, None, true);
    }
    value.clone()
}

fn bound_mismatch(cached: &BoundKey, current: &BoundKey) -> bool {
    cached.base != current.base
        || cached.slug != current.slug
        || cached.headers != current.headers
        || cached.company != current.company
}

pub(crate) fn use_bound_context(stand: &Stand) -> (Option<erpx_client::Context>, Option<String>, bool) {
    use dioxus::prelude::{ReadableExt, WritableExt, use_effect, use_signal};
    let current = bound_key(stand);
    let initial = current.clone();
    let held = use_signal(move || {
        let value = live_context(&initial.base, &initial.slug, &initial.headers);
        (initial.clone(), value)
    });
    let effect_key = current.clone();
    let mut refresh = held;
    let mut bound_effect = use_effect(move || {
        if bound_mismatch(&refresh.read().0, &effect_key) {
            let value = live_context(&effect_key.base, &effect_key.slug, &effect_key.headers);
            refresh.set((effect_key.clone(), value));
        }
    });
    if bound_mismatch(&held.read().0, &current) {
        bound_effect.mark_dirty();
    }
    let cached = held.read();
    bound_value(&cached.0, &current, &cached.1)
}

#[cfg(target_arch = "wasm32")]
struct RouteGuard {
    callback:
        Option<web_sys::wasm_bindgen::closure::Closure<dyn FnMut(web_sys::wasm_bindgen::JsValue)>>,
}

#[cfg(target_arch = "wasm32")]
impl RouteGuard {
    fn listen(mut tick: dioxus::prelude::Signal<u64>) -> Self {
        use dioxus::prelude::{ReadableExt, WritableExt};
        use web_sys::wasm_bindgen::JsCast;
        let Some(window) = web_sys::window() else {
            return Self { callback: None };
        };
        let callback = web_sys::wasm_bindgen::closure::Closure::wrap(Box::new(
            move |_event: web_sys::wasm_bindgen::JsValue| {
                let next = tick.read().wrapping_add(1);
                tick.set(next);
            },
        ) as Box<dyn FnMut(web_sys::wasm_bindgen::JsValue)>);
        if window
            .add_event_listener_with_callback("popstate", callback.as_ref().unchecked_ref())
            .is_err()
        {
            return Self { callback: None };
        }
        Self {
            callback: Some(callback),
        }
    }
}

#[cfg(target_arch = "wasm32")]
impl Drop for RouteGuard {
    fn drop(&mut self) {
        use web_sys::wasm_bindgen::JsCast;
        if let (Some(callback), Some(window)) = (&self.callback, web_sys::window()) {
            let _ = window.remove_event_listener_with_callback(
                "popstate",
                callback.as_ref().unchecked_ref(),
            );
        }
    }
}

pub(crate) fn use_route_tick() -> u64 {
    #[cfg(target_arch = "wasm32")]
    {
        use dioxus::prelude::{ReadableExt, use_signal};
        let tick = use_signal(|| 0u64);
        let _guard = use_signal(|| RouteGuard::listen(tick));
        *tick.read()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        0
    }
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
        BoundKey, ContextProblem, Gate, Product, RecoveryRoute, Selection, Stand,
        account_origin_from, applications_entry_path, arg_product, booking_directory_path,
        booking_entry_path,
        bootstrap_result_denied, bound_key, bound_mismatch, bound_value, build_context,
        catalog_from_search,
        gate, header_value, host_from_parts,
        identity, invalid_reason, label_slug, launcher_open_from_args, launcher_open_from_search,
        normalize_slug, probe_incompatible, product_from_saved, product_from_search,
        product_from_setting, record_section_from_raw, record_section_query_ok,
        recovery_route_from_args, recovery_route_from_path, reset_arg_link, reset_link_from,
        reset_link_from_args,
        reset_token_from, resolve, resolve_context, section_from_search, section_route, section_route_from,
        selection_from_search_path, selector_slot,
        slug_for_host,
        slug_unsupported, valid_company_selector, valid_host,
        valid_slug, visible_ascii,
    };

    #[test]
    fn route_tick_stays_zero_without_browser_history() {
        #[cfg(not(target_arch = "wasm32"))]
        assert_eq!(super::use_route_tick(), 0);
    }

    #[test]
    fn resolve_context_rejects_contested_stamps_and_keeps_agreeing_ones() {
        let live = erpx_client::Context::new(
            "co-acme",
            "as-7",
            4,
            2,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
            .expect("context");
        let agreeing = erpx_client::Context::new(
            "co-acme",
            "as-7",
            4,
            2,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        assert_eq!(resolve_context(None, None, false), Ok(None));
        assert_eq!(
            resolve_context(Some(live.clone()), None, false),
            Ok(Some(live.clone()))
        );
        assert_eq!(
            resolve_context(None, Some(live.clone()), false),
            Ok(Some(live.clone()))
        );
        assert_eq!(
            resolve_context(Some(agreeing), Some(live.clone()), false),
            Ok(Some(live.clone()))
        );
        for contested in [
            erpx_client::Context::new(
                "co-other",
                "as-7",
                4,
                2,
                Some("main".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("context"),
            erpx_client::Context::new(
                "co-acme",
                "as-9",
                4,
                2,
                Some("main".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("context"),
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                5,
                2,
                Some("main".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("context"),
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                4,
                3,
                Some("main".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("context"),
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                4,
                2,
                Some("east".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("context"),
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                4,
                2,
                Some("main".to_owned()),
                Some("sales".to_owned()),
            )
            .expect("context"),
        ] {
            assert_eq!(
                resolve_context(Some(contested.clone()), Some(live.clone()), false),
                Err(())
            );
            assert_eq!(
                resolve_context(Some(live.clone()), Some(contested), false),
                Err(())
            );
        }
        let sparse =
            erpx_client::Context::new("co-acme", "as-7", 4, 2, None, None).expect("context");
        assert_eq!(
            resolve_context(Some(sparse.clone()), Some(live.clone()), false),
            Ok(Some(live.clone()))
        );
        assert_eq!(
            resolve_context(Some(live.clone()), Some(sparse), false),
            Ok(Some(live))
        );
    }

    #[test]
    fn selected_role_branch_and_department_survive_a_version_change() {
        let selected = erpx_client::Context::new(
            String::from("co-acme"),
            String::from("as-7"),
            4,
            2,
            Some(String::from("main")),
            Some(String::from("ops")),
        )
        .expect("context");
        let live = erpx_client::Context::new(
            String::from("co-acme"),
            String::from("as-7"),
            4,
            3,
            None,
            None,
        )
        .expect("context");
        let resolved = resolve_context(Some(live), Some(selected.clone()), false)
            .expect("carried context")
            .expect("carried context");
        assert_eq!(resolved.company(), "co-acme");
        assert_eq!(resolved.assignment(), "as-7");
        assert_eq!(resolved.revision(), 4);
        assert_eq!(resolved.assignment_version(), 3);
        assert_eq!(resolved.branch(), Some("main"));
        assert_eq!(resolved.department(), Some("ops"));
        assert_eq!(
            resolved,
            erpx_client::Context::new(
                String::from("co-acme"),
                String::from("as-7"),
                4,
                3,
                Some(String::from("main")),
                Some(String::from("ops")),
            )
            .expect("context")
        );
        for stale in [
            erpx_client::Context::new(
                String::from("co-other"),
                String::from("as-7"),
                4,
                2,
                Some(String::from("main")),
                Some(String::from("ops")),
            )
            .expect("context"),
            erpx_client::Context::new(
                String::from("co-acme"),
                String::from("as-9"),
                4,
                2,
                Some(String::from("main")),
                Some(String::from("ops")),
            )
            .expect("context"),
            erpx_client::Context::new(
                String::from("co-acme"),
                String::from("as-7"),
                5,
                2,
                Some(String::from("main")),
                Some(String::from("ops")),
            )
            .expect("context"),
        ] {
            let live = erpx_client::Context::new(
                String::from("co-acme"),
                String::from("as-7"),
                4,
                3,
                None,
                None,
            )
            .expect("context");
            assert_eq!(
                resolve_context(Some(live), Some(stale), false),
                Err(())
            );
        }
        for stale in [
            selected.clone(),
            erpx_client::Context::new(
                String::from("co-acme"),
                String::from("as-7"),
                4,
                2,
                Some(String::from("east")),
                Some(String::from("ops")),
            )
            .expect("context"),
            erpx_client::Context::new(
                String::from("co-acme"),
                String::from("as-7"),
                4,
                2,
                Some(String::from("main")),
                Some(String::from("sales")),
            )
            .expect("context"),
        ] {
            let full_live = erpx_client::Context::new(
                String::from("co-acme"),
                String::from("as-7"),
                4,
                3,
                Some(String::from("main")),
                Some(String::from("ops")),
            )
            .expect("context");
            assert_eq!(
                resolve_context(Some(full_live), Some(stale), false),
                Err(())
            );
        }
    }

    #[test]
    fn resolve_context_never_falls_back_when_the_live_session_is_denied() {
        let live = erpx_client::Context::new("co-acme", "as-7", 4, 2, None, None).expect("context");
        assert_eq!(
            resolve_context(Some(live.clone()), Some(live.clone()), true),
            Err(())
        );
        assert_eq!(resolve_context(Some(live.clone()), None, true), Err(()));
        assert_eq!(resolve_context(None, Some(live), true), Err(()));
        assert_eq!(resolve_context(None, None, true), Err(()));
    }

    #[test]
    fn bootstrap_denies_forbidden_revoked_and_invalid_authority() {
        use erpx_client::{ClientProbe, HttpError, WorkContext};
        let status = |status: u16, code: &str| {
            Err(HttpError::Status {
                status,
                code: code.to_owned(),
                message: "denied".to_owned(),
            })
        };
        for denied in [
            Err(HttpError::SessionExpired {
                status: 401,
                code: "SESSION_EXPIRED".to_owned(),
                message: "expired".to_owned(),
            }),
            Err(HttpError::SessionExpired {
                status: 403,
                code: "SESSION_EXPIRED".to_owned(),
                message: "expired".to_owned(),
            }),
            status(401, "UNAUTHENTICATED"),
            status(403, "HTTP_ERROR"),
            status(403, "FORBIDDEN"),
            status(403, "ORIGIN_FORBIDDEN"),
            status(409, "SESSION_REVOKED"),
            status(403, "SESSION_REVOKED"),
            status(400, "INVALID_SESSION_PROOF"),
            status(400, "INVALID_SAVED_ACCOUNT_PROOF"),
            status(400, "AMBIGUOUS_REQUEST_AUTHORITY"),
            status(409, "WORK_CONTEXT_CHANGED"),
            status(409, "COMPANY_REQUIRED"),
            status(409, "COMPANY_CONTEXT_REQUIRED"),
            Err(HttpError::Invalid("holding slug is required".to_owned())),
            Ok(Some(WorkContext::new(false, Vec::new(), Vec::new(), None, None, None, None))),
        ] {
            assert!(
                bootstrap_result_denied(&denied, None, false, false),
                "{denied:?}"
            );
        }
        assert!(bootstrap_result_denied(
            &Ok(Some(WorkContext::new(
                true,
                Vec::new(),
                Vec::new(),
                None,
                None,
                None,
                None
            ))),
            None,
            true,
            false
        ));
        assert!(bootstrap_result_denied(
            &Ok(Some(WorkContext::new(
                true,
                Vec::new(),
                Vec::new(),
                None,
                None,
                None,
                None
            ))),
            None,
            false,
            true
        ));
        let probe = |reason: &str| ClientProbe {
            compatible: false,
            writes_allowed: false,
            reason: reason.to_owned(),
        };
        assert!(bootstrap_result_denied(
            &Ok(None),
            Some(&probe("server unavailable: http 403")),
            false,
            false
        ));
        assert!(bootstrap_result_denied(
            &Ok(None),
            Some(&probe("server unavailable: http 401")),
            false,
            false
        ));
        let fallback =
            erpx_client::Context::new("co-acme", "as-7", 4, 2, None, None).expect("context");
        let bare_403 = status(403, "HTTP_ERROR");
        let denied = bootstrap_result_denied(&bare_403, None, false, false);
        assert_eq!(
            resolve_context(None, Some(fallback.clone()), denied),
            Err(())
        );
        assert_eq!(
            resolve_context(Some(fallback.clone()), Some(fallback), denied),
            Err(())
        );
    }

    #[test]
    fn bootstrap_preserves_explicit_offline_and_transient_fallback() {
        use erpx_client::{ClientProbe, HttpError, WorkContext};
        let allowed: Vec<Result<Option<WorkContext>, HttpError>> = vec![
            Err(HttpError::Transport("connection refused".to_owned())),
            Err(HttpError::Malformed("missing data envelope".to_owned())),
            Err(HttpError::Blocked("writes blocked".to_owned())),
            Err(HttpError::Status {
                status: 500,
                code: "INTERNAL_ERROR".to_owned(),
                message: "failed".to_owned(),
            }),
            Err(HttpError::Status {
                status: 503,
                code: "UNAVAILABLE".to_owned(),
                message: "failed".to_owned(),
            }),
            Err(HttpError::Status {
                status: 404,
                code: "NOT_FOUND".to_owned(),
                message: "missing".to_owned(),
            }),
            Err(HttpError::Status {
                status: 409,
                code: "REVISION_CONFLICT".to_owned(),
                message: "stale".to_owned(),
            }),
            Ok(Some(WorkContext::new(
                true,
                Vec::new(),
                Vec::new(),
                None,
                None,
                None,
                None,
            ))),
            Ok(None),
        ];
        for allowed in &allowed {
            assert!(
                !bootstrap_result_denied(allowed, None, false, false),
                "{allowed:?}"
            );
        }
        let probe = |reason: &str| ClientProbe {
            compatible: false,
            writes_allowed: false,
            reason: reason.to_owned(),
        };
        for reason in [
            "server unavailable: connection refused",
            "server unavailable: http 503",
            "server unavailable: http 500",
            "version unverified: missing client object",
        ] {
            assert!(
                !bootstrap_result_denied(&Ok(None), Some(&probe(reason)), false, false),
                "{reason}"
            );
        }
        let fallback =
            erpx_client::Context::new("co-acme", "as-7", 4, 2, None, None).expect("context");
        let offline = Err(HttpError::Transport("connection refused".to_owned()));
        let denied = bootstrap_result_denied(&offline, None, false, false);
        assert_eq!(
            resolve_context(None, Some(fallback.clone()), denied),
            Ok(Some(fallback))
        );
    }

    struct BootMock {
        health: Result<u16, String>,
        body: String,
    }

    impl erpx_client::Transport for BootMock {
        fn get(
            &self,
            _url: &str,
            _headers: &[(String, String)],
        ) -> Result<erpx_client::TransportResponse, String> {
            match &self.health {
                Ok(status) => Ok(erpx_client::TransportResponse {
                    status: *status,
                    body: self.body.clone(),
                }),
                Err(message) => Err(message.clone()),
            }
        }

        fn post(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<erpx_client::TransportResponse, String> {
            Err("post is not used here".to_owned())
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<erpx_client::TransportResponse, String> {
            Err("patch is not used here".to_owned())
        }
    }

    #[test]
    fn bootstrap_denied_helper_denies_a_forbidden_health_probe() {
        let mut inbox = erpx_client::HttpInbox::new(
            "http://127.0.0.1:3100",
            "acme",
            Vec::new(),
            BootMock {
                health: Ok(403),
                body: String::new(),
            },
        );
        assert!(super::bootstrap_denied(&mut inbox));
    }

    #[test]
    fn bootstrap_denied_helper_preserves_an_offline_transport_failure() {
        let mut inbox = erpx_client::HttpInbox::new(
            "http://127.0.0.1:3100",
            "acme",
            Vec::new(),
            BootMock {
                health: Err("connection refused".to_owned()),
                body: String::new(),
            },
        );
        assert!(!super::bootstrap_denied(&mut inbox));
    }

    #[test]
    fn bootstrap_denied_helper_denies_an_incompatible_server_schema() {
        let mut inbox = erpx_client::HttpInbox::new(
            "http://127.0.0.1:3100",
            "acme",
            Vec::new(),
            BootMock {
                health: Ok(200),
                body: r#"{"client":{"apiMin":1,"apiMax":1,"schemaVersion":9,"schemaMin":1,"schemaMax":1,"writesAllowed":true}}"#
                    .to_owned(),
            },
        );
        let denied = super::bootstrap_denied(&mut inbox);
        assert!(denied);
        let fallback =
            erpx_client::Context::new("co-acme", "as-7", 4, 2, None, None).expect("context");
        assert_eq!(resolve_context(None, Some(fallback), denied), Err(()));
    }

    #[test]
    fn bootstrap_denies_incompatible_probes_without_cross_installation_fallback() {
        use erpx_client::{ClientProbe, HttpError, WorkContext};
        let fallback =
            erpx_client::Context::new("co-acme", "as-7", 4, 2, None, None).expect("context");
        let valid_work = WorkContext::new(true, Vec::new(), Vec::new(), None, None, None, None);
        for reason in [
            "server schema 9 outside supported range 1..1",
            "client api 1..1 does not overlap server api 2..2",
        ] {
            let probe = ClientProbe {
                compatible: false,
                writes_allowed: false,
                reason: reason.to_owned(),
            };
            assert!(probe_incompatible(&probe), "{reason}");
            let results: Vec<Result<Option<WorkContext>, HttpError>> = vec![
                Ok(None),
                Ok(Some(valid_work.clone())),
                Err(HttpError::Transport("connection refused".to_owned())),
            ];
            for result in &results {
                let denied = bootstrap_result_denied(result, Some(&probe), false, false);
                assert!(denied, "{reason} {result:?}");
                assert_eq!(
                    resolve_context(None, Some(fallback.clone()), denied),
                    Err(())
                );
                assert_eq!(
                    gate(
                        resolve_context(None, Some(fallback.clone()), denied)
                            .ok()
                            .flatten()
                    ),
                    Gate::SignInRequired
                );
            }
        }
        for reason in [
            "server unavailable: connection refused",
            "server unavailable: http 503",
            "version unverified: missing client object",
            "server api downgrade: negotiated 0 inside server 0..1, writes disabled",
            "server reports writes are not allowed",
        ] {
            let probe = ClientProbe {
                compatible: false,
                writes_allowed: false,
                reason: reason.to_owned(),
            };
            assert!(!probe_incompatible(&probe), "{reason}");
            assert!(
                !bootstrap_result_denied(&Ok(None), Some(&probe), false, false),
                "{reason}"
            );
        }
    }

    #[test]
    fn unsupported_slug_denies_the_binding_before_bootstrap() {
        assert!(slug_unsupported(""));
        assert!(!slug_unsupported("local"));
        assert!(!slug_unsupported("acme"));
        let source = include_str!("select.rs");
        let start = source
            .find("pub(crate) fn live_window_context")
            .expect("live_window_context");
        let rest = &source[start..];
        let end = rest.find("fn build_context").expect("build_context");
        let body = &rest[..end];
        let guard_at = body.find("slug_unsupported(slug)").expect("slug guard");
        let boot_at = body
            .find("bootstrap_denied(&mut inbox)")
            .expect("bootstrap");
        assert!(guard_at < boot_at);
    }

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
    fn booking_entry_path_accepts_only_recognized_book_links() {
        for path in [
            "/book/acme",
            "/book/acme/hotel-1",
            "/book/acme/manage",
            "/book/acme/Manage",
            "/dom/book/acme",
            "/dom/book/acme/hotel-1",
            "/blitz/book/acme/manage",
        ] {
            assert!(booking_entry_path(path), "{path}");
        }
    }

    #[test]
    fn booking_entry_path_rejects_unrecognized_book_links() {
        for path in [
            "",
            "/",
            "/product-entry",
            "/book",
            "/book/",
            "/book/acme/",
            "/book/acme/hotel-1/extra",
            "/book/./hotel-1",
            "/book/../hotel-1",
            "/book/acme/has space",
            "/book/acme/has\ttab",
            "/other/acme/hotel-1",
            "/Book/acme/hotel-1",
            "book/acme/hotel-1",
            "/dom/book",
            "/dombook/acme",
        ] {
            assert!(!booking_entry_path(path), "{path}");
        }
        let long_property = format!("/book/acme/{}", "x".repeat(129));
        assert!(!booking_entry_path(&long_property));
        let long_holding = format!("/book/{}", "x".repeat(201));
        assert!(!booking_entry_path(&long_holding));
    }

    #[test]
    fn booking_directory_path_accepts_only_the_product_entry_route() {
        for path in [
            "/product-entry",
            "/dom/product-entry",
            "/blitz/product-entry",
        ] {
            assert!(booking_directory_path(path), "{path}");
            assert!(!booking_entry_path(path), "{path}");
        }
        for path in ["", "/", "/dom", "/dom/", "/book/acme", "/product-entry/"] {
            assert!(!booking_directory_path(path), "{path}");
        }
    }

    #[test]
    fn booking_deep_link_pins_booking_over_an_unauthorized_product_param() {
        for search in ["?product=finance", "?product=bogus", "?product="] {
            assert_eq!(
                selection_from_search_path(search, Some("/book/acme/hotel-1"), Some("acme.jesadakorn.com")),
                Selection::Product(Product::Booking),
                "{search}"
            );
            assert_eq!(
                selection_from_search_path(search, Some("/book/acme/manage"), Some("acme.jesadakorn.com")),
                Selection::Product(Product::Booking),
                "{search}"
            );
        }
        assert_eq!(
            selection_from_search_path("?product=finance", Some("/book/acme"), Some("evil.example")),
            Selection::None
        );
        assert_eq!(
            selection_from_search_path("", Some("/book/acme"), Some("evil.example")),
            Selection::None
        );
    }

    #[test]
    fn booking_directory_entry_is_host_gated_and_generic_root_stays_workspace() {
        assert_eq!(
            selection_from_search_path("", Some("/product-entry"), Some("acme.jesadakorn.com")),
            Selection::Product(Product::Booking)
        );
        assert_eq!(
            selection_from_search_path("", Some("/dom/product-entry"), Some("northstar.jesadakorn.com")),
            Selection::Product(Product::Booking)
        );
        assert_eq!(
            selection_from_search_path("", Some("/product-entry"), Some("evil.example")),
            Selection::None
        );
        assert_eq!(
            selection_from_search_path("", Some("/product-entry"), None),
            Selection::None
        );
        assert_eq!(
            selection_from_search_path("", Some("/"), Some("acme.jesadakorn.com")),
            Selection::None
        );
        assert_eq!(
            selection_from_search_path("?product=finance", Some("/product-entry"), Some("acme.jesadakorn.com")),
            Selection::Product(Product::Finance)
        );
        assert_eq!(
            selection_from_search_path("?product=finance", Some("/product-entry"), Some("evil.example")),
            Selection::None
        );
        assert_eq!(
            selection_from_search_path("?product=finance", Some("/"), Some("evil.example")),
            Selection::None
        );
    }

    #[test]
    fn foreign_host_denies_deep_links_without_fallback_product() {
        let authorized = Some("acme.jesadakorn.com");
        for (search, path, product) in [
            ("", "/customer-portal/acme/tickets", Product::Customer),
            ("", "/support/local", Product::Support),
            ("", "/applications", Product::Apps),
            ("?launcher=open", "/", Product::Apps),
            ("?product=finance", "/finance/documents", Product::Finance),
        ] {
            assert_eq!(
                selection_from_search_path(search, Some(path), authorized),
                Selection::Product(product),
                "{search} {path}"
            );
            assert_eq!(
                selection_from_search_path(search, Some(path), Some("evil.example")),
                Selection::None,
                "{search} {path}"
            );
        }
        assert_eq!(
            selection_from_search_path("", Some("/customer-portal/acme/tickets"), None),
            Selection::Product(Product::Customer)
        );
        assert_eq!(
            selection_from_search_path(
                "?product=bogus",
                Some("/customer-portal/acme/tickets"),
                authorized
            ),
            Selection::Invalid("?product=")
        );
        assert_eq!(
            selection_from_search_path(
                "?product=bogus",
                Some("/customer-portal/acme/tickets"),
                Some("evil.example")
            ),
            Selection::None
        );
    }

    #[test]
    fn customer_launch_entry_selects_customer_behind_host_gate() {
        for path in ["/public/launch", "/dom/public/launch", "/blitz/public/launch"] {
            assert_eq!(
                selection_from_search_path("", Some(path), Some("acme.jesadakorn.com")),
                Selection::Product(Product::Customer),
                "{path}"
            );
            assert_eq!(
                selection_from_search_path("", Some(path), Some("evil.example")),
                Selection::None,
                "{path}"
            );
        }
        for path in ["/public/launch/", "/public/launch/extra"] {
            assert_eq!(
                selection_from_search_path("", Some(path), Some("acme.jesadakorn.com")),
                Selection::None,
                "{path}"
            );
        }
    }

    #[test]
    fn customer_bare_launch_and_role_entries_select_customer_only_for_customer_targets() {
        let host = Some("acme.jesadakorn.com");
        let notes = "%2Fholdings%2Facme%2Fcustomers%2Fc1%3Fsection%3Dhistory";
        let notes_search = format!("?companyId=co-acme&next={notes}");
        for path in ["/launch", "/dom/launch", "/blitz/launch"] {
            assert_eq!(
                selection_from_search_path(&notes_search, Some(path), host),
                Selection::Product(Product::Customer),
                "{path}"
            );
        }
        for path in [
            "/choose-work-role",
            "/dom/choose-work-role",
            "/blitz/choose-work-role",
        ] {
            assert_eq!(
                selection_from_search_path(&notes_search, Some(path), host),
                Selection::Product(Product::Customer),
                "{path}"
            );
        }
        assert_eq!(
            selection_from_search_path(
                "?companyId=co-acme&next=%2Fholdings%2Facme%2Fcustomers",
                Some("/launch"),
                host
            ),
            Selection::Product(Product::Customer)
        );
        let role_next = format!("/choose-work-role?companyId=co-acme&next={notes}");
        assert_eq!(
            selection_from_search_path(
                &format!(
                    "?companyId=co-acme&next={}",
                    erpx_client::wire::escape(&role_next)
                ),
                Some("/launch"),
                host
            ),
            Selection::Product(Product::Customer)
        );
        assert_eq!(
            selection_from_search_path(
                &format!("{notes_search}&product=finance"),
                Some("/choose-work-role"),
                host
            ),
            Selection::Invalid("?product=")
        );
        for foreign in [
            Some("evil.example"),
            Some("account-dev-erpx.jesadakorn.com"),
        ] {
            for path in ["/launch", "/choose-work-role"] {
                assert_eq!(
                    selection_from_search_path(&notes_search, Some(path), foreign),
                    Selection::None,
                    "{path} {foreign:?}"
                );
            }
        }
        for (search, path) in [
            ("", "/launch"),
            ("?companyId=co-acme", "/launch"),
            (
                "?companyId=co-acme&companyId=co-acme&next=%2Fholdings%2Facme%2Fcustomers%2Fc1",
                "/launch",
            ),
            (
                "?companyId=co-acme&next=%2Fholdings%2Facme%2Ffinance%2Fhome",
                "/launch",
            ),
            (
                "?companyId=co-acme&next=https%3A%2F%2Fevil.example%2Fholdings%2Facme%2Fcustomers%2Fc1",
                "/launch",
            ),
            (
                "?companyId=co-acme&next=%2Fholdings%2Facme%2Fcustomers%2Fc1",
                "/launch/extra",
            ),
            ("", "/choose-work-role"),
            ("?companyId=co-acme", "/choose-work-role"),
            (
                "?companyId=co-acme&next=%2Fholdings%2Facme%2Ffinance%2Fhome",
                "/choose-work-role",
            ),
            (
                "?companyId=co-acme&next=%2Fholdings%2Facme%2Fcustomers%2Fc1",
                "/choose-work-role/extra",
            ),
            (
                "?companyId=co-acme&next=%2Fholdings%2Facme%2Fcustomers%2Fc1",
                "/holdings/%61cme/choose-work-role",
            ),
        ] {
            assert_eq!(
                selection_from_search_path(search, Some(path), host),
                Selection::None,
                "{search} {path}"
            );
        }
    }

    #[test]
    fn customer_scoped_launch_selects_customer_only_for_matching_holding_targets() {
        let host = Some("acme.jesadakorn.com");
        let customers = "%2Fholdings%2Facme%2Fcustomers";
        let scoped = [
            "/holdings/acme/launch",
            "/holdings/acme/branches/main/launch",
            "/holdings/acme/departments/ops/launch",
            "/holdings/acme/branches/main/departments/ops/launch",
        ];
        for path in scoped {
            assert_eq!(
                selection_from_search_path(
                    &format!("?companyId=co-acme&next={customers}"),
                    Some(path),
                    host
                ),
                Selection::Product(Product::Customer),
                "{path}"
            );
        }
        for prefix in ["/dom", "/blitz"] {
            assert_eq!(
                selection_from_search_path(
                    &format!("?companyId=co-acme&next={customers}"),
                    Some(&format!("{prefix}/holdings/acme/branches/main/launch")),
                    host
                ),
                Selection::Product(Product::Customer),
                "{prefix}"
            );
        }
        let notes = "%2Fholdings%2Facme%2Fcustomers%2Fc1%3Fsection%3Dhistory";
        assert_eq!(
            selection_from_search_path(
                &format!("?companyId=co-acme&next={notes}"),
                Some("/holdings/acme/departments/ops/launch"),
                host
            ),
            Selection::Product(Product::Customer)
        );
        for (search, path) in [
            ("", "/holdings/acme/launch"),
            ("?companyId=co-acme", "/holdings/acme/launch"),
            (
                "?next=%2Fholdings%2Facme%2Fcustomers",
                "/holdings/acme/launch",
            ),
            (
                "?companyId=co-acme&next=%2Fholdings%2Fother%2Fcustomers",
                "/holdings/acme/launch",
            ),
            (
                "?companyId=co-acme&next=%2Fholdings%2Fother%2Fcustomers",
                "/holdings/acme/branches/main/departments/ops/launch",
            ),
            (
                "?companyId=co-acme&next=%2Fholdings%2Facme%2Ffinance%2Fhome",
                "/holdings/acme/launch",
            ),
            (
                "?companyId=co-acme&next=%2Fholdings%2Facme%2Fcustomers&next=%2Fholdings%2Facme%2Fcustomers",
                "/holdings/acme/launch",
            ),
            (
                "?companyId=co-acme&companyId=co-acme&next=%2Fholdings%2Facme%2Fcustomers",
                "/holdings/acme/branches/main/launch",
            ),
            (
                "?companyId=co-acme&next=%2Fholdings%2Facme%2Fcustomers&extra=x",
                "/holdings/acme/departments/ops/launch",
            ),
            (
                "?companyId=co-acme&next=https%3A%2F%2Fevil.example%2Fholdings%2Facme%2Fcustomers",
                "/holdings/acme/launch",
            ),
            (
                "?companyId=co-acme&next=%2Fholdings%2Facme%2Fcustomers",
                "/holdings/%61cme/launch",
            ),
            (
                "?companyId=co-acme&next=%2Fholdings%2Facme%2Fcustomers",
                "/holdings/acme/launch/extra",
            ),
            (
                "?companyId=co-acme&next=%2Fholdings%2Facme%2Fcustomers",
                "/holdings/acme/branches/Main/launch",
            ),
            (
                "?companyId=co-acme&next=%2Fholdings%2Facme%2Fcustomers",
                "/holdings/acme/departments/ops/branches/main/launch",
            ),
        ] {
            assert_eq!(
                selection_from_search_path(search, Some(path), host),
                Selection::None,
                "{search} {path}"
            );
        }
        assert_eq!(
            selection_from_search_path(
                &format!("?companyId=co-acme&next={customers}"),
                Some("/holdings/acme/launch"),
                Some("evil.example")
            ),
            Selection::None
        );
    }

    #[test]
    fn customer_cold_links_select_customer_behind_host_gate() {
        let host = Some("acme.jesadakorn.com");
        for path in [
            "/customer-portal/enroll",
            "/legal-portal/enroll",
            "/legal-portal/acme",
            "/customer-portal/acme",
            "/dom/customer-portal/enroll",
            "/dom/legal-portal/acme",
            "/blitz/customer-portal/acme",
            "/dom/legal-portal/enroll",
        ] {
            assert_eq!(
                selection_from_search_path("", Some(path), host),
                Selection::Product(Product::Customer),
                "{path}"
            );
            assert_eq!(
                selection_from_search_path("", Some(path), Some("evil.example")),
                Selection::None,
                "{path}"
            );
        }
        for (search, path) in [
            (
                "?holding=acme&share=share-1",
                "/legal-portal/continue",
            ),
            (
                "?share=share-1&holding=acme",
                "/legal-portal/continue",
            ),
            (
                "?holding=acme&share=share-1",
                "/dom/legal-portal/continue",
            ),
            (
                "?holding=acme&share=share-1",
                "/blitz/legal-portal/continue",
            ),
            (
                "?holding=acme&share=share-1",
                "/legal-portal/%63ontinue",
            ),
            (
                "?holding=acme&share=share-1",
                "/dom/legal-portal/%63ontinue",
            ),
        ] {
            assert_eq!(
                selection_from_search_path(search, Some(path), host),
                Selection::Product(Product::Customer),
                "{search} {path}"
            );
            assert_eq!(
                selection_from_search_path(search, Some(path), Some("evil.example")),
                Selection::None,
                "{search} {path}"
            );
        }
        for (search, path) in [
            ("", "/legal-portal/continue"),
            ("", "/legal-portal/%63ontinue"),
            ("", "/dom/legal-portal/continue"),
            ("?holding=acme", "/legal-portal/continue"),
            ("?share=share-1", "/legal-portal/continue"),
            ("?holding=acme&share=", "/legal-portal/continue"),
            ("?holding=&share=share-1", "/legal-portal/continue"),
            (
                "?holding=acme&share=share-1&extra=x",
                "/legal-portal/continue",
            ),
            (
                "?holding=acme&holding=acme&share=share-1",
                "/legal-portal/continue",
            ),
            ("", "/customer-portal"),
            ("", "/customer-portal/"),
            ("", "/legal-portal"),
            ("", "/legal-portal/"),
            ("", "/nowhere"),
        ] {
            assert_eq!(
                selection_from_search_path(search, Some(path), host),
                Selection::None,
                "{search} {path}"
            );
        }
        assert_eq!(
            selection_from_search_path(
                "?product=finance&holding=acme&share=share-1",
                Some("/legal-portal/continue"),
                host,
            ),
            Selection::Invalid("?product=")
        );
        assert_eq!(
            selection_from_search_path(
                "?product=finance",
                Some("/customer-portal/enroll"),
                host,
            ),
            Selection::Invalid("?product=")
        );
    }

    #[test]
    fn support_deep_link_query_guards_use_search() {
        let host = Some("acme.jesadakorn.com");
        for (search, path) in [
            ("", "/support/acme/case/case-1/overview"),
            ("?recordSection=overview", "/support/acme/case/case-1"),
            ("?recordSection=overview", "/support/acme/case/case-1/overview"),
            ("?section=overview", "/support/acme/session/session-1/overview"),
            ("?ticketId=ticket-1", "/holdings/acme/customers-sales/customers/service/portal"),
        ] {
            assert_eq!(
                selection_from_search_path(search, Some(path), host),
                Selection::Product(Product::Support),
                "{search} {path}"
            );
        }
        for (search, path) in [
            ("?recordSection=history", "/support/acme/case/case-1"),
            ("?recordSection=history", "/support/acme/case/case-1/overview"),
            ("?section=overview&section=overview", "/support/acme/case/case-1/overview"),
            ("?recordSection=history", "/support/acme/session/session-1/overview"),
            ("?recordSection=history", "/support/acme/desk/req-1/overview"),
            ("?recordSection=history", "/holdings/acme/customers-sales/customers/service/cases/case-1"),
            ("?recordSection=%zz", "/support/acme/session/session-1/overview"),
            ("?ticketId=", "/holdings/acme/customers-sales/customers/service/portal"),
            ("?ticketId=a&ticketId=b", "/holdings/acme/customers-sales/customers/service/portal"),
        ] {
            assert_eq!(
                selection_from_search_path(search, Some(path), host),
                Selection::None,
                "{search} {path}"
            );
        }
    }

    #[test]
    fn legal_envelope_family_deep_link_selects_legal_behind_host_gate() {
        let host = Some("acme.jesadakorn.com");
        for (search, path) in [
            ("", "/legal/acme/contract/c1/documents"),
            ("", "/legal/acme/contract/c1/activity"),
            ("?section=documents", "/legal/acme/contract/c1"),
            ("?recordSection=activity", "/legal/acme/contract/c1"),
            ("", "/holdings/acme/services/legal/contract/c1/documents"),
            (
                "",
                "/holdings/acme/@record/services/legal/contract/c1/activity",
            ),
            ("?record=c1&kind=contract&section=documents", "/legal/acme"),
            (
                "?record=c1&kind=contract&section=documents",
                "/holdings/acme/services/legal",
            ),
            ("", "/legal/acme/contract/c1/holds"),
            ("?section=holds", "/legal/acme/contract/c1"),
            ("?recordSection=holds", "/legal/acme/contract/c1"),
            ("", "/holdings/acme/services/legal/contract/c1/holds"),
            (
                "",
                "/holdings/acme/@record/services/legal/contract/c1/holds",
            ),
            ("?record=c1&kind=contract&section=holds", "/legal/acme"),
            (
                "?record=c1&kind=contract&section=holds",
                "/holdings/acme/services/legal",
            ),
        ] {
            assert_eq!(
                selection_from_search_path(search, Some(path), host),
                Selection::Product(Product::Legal),
                "{search} {path}"
            );
        }
        for (search, path) in [
            ("", "/legal/acme/contract/c1/overview"),
            ("", "/legal/acme/contract/c1"),
            ("?section=overview", "/legal/acme/contract/c1"),
            (
                "?section=documents&section=documents",
                "/legal/acme/contract/c1",
            ),
            ("?recordSection=%zz", "/legal/acme/contract/c1/documents"),
            ("?section=holds&section=holds", "/legal/acme/contract/c1"),
            ("?section=documents", "/legal/acme/contract/c1/holds"),
            ("?recordSection=%zz", "/legal/acme/contract/c1/holds"),
        ] {
            assert_eq!(
                selection_from_search_path(search, Some(path), host),
                Selection::None,
                "{search} {path}"
            );
        }
        assert_eq!(
            selection_from_search_path(
                "?product=finance",
                Some("/legal/acme/contract/c1/documents"),
                host
            ),
            Selection::Invalid("?product=")
        );
        assert_eq!(
            selection_from_search_path(
                "",
                Some("/legal/acme/contract/c1/documents"),
                Some("evil.example")
            ),
            Selection::None
        );
        assert_eq!(
            selection_from_search_path(
                "?product=legal",
                Some("/legal/acme/contract/c1/documents"),
                host
            ),
            Selection::Product(Product::Legal)
        );
    }

    #[test]
    fn conflicting_product_query_denies_trusted_deep_link_without_fallback() {
        let host = Some("acme.jesadakorn.com");
        for (search, path) in [
            ("?product=finance", "/customer-portal/acme/tickets"),
            ("?product=sales", "/public/launch"),
            ("?product=finance", "/support/acme/case/case-1/overview"),
            (
                "?product=finance&recordSection=overview",
                "/support/acme/case/case-1",
            ),
        ] {
            assert_eq!(
                selection_from_search_path(search, Some(path), host),
                Selection::Invalid("?product="),
                "{search} {path}"
            );
            assert_eq!(
                selection_from_search_path(search, Some(path), Some("evil.example")),
                Selection::None,
                "{search} {path}"
            );
        }
        for (search, path, product) in [
            ("?product=customer", "/customer-portal/acme/tickets", Product::Customer),
            ("?product=customer", "/dom/public/launch", Product::Customer),
            (
                "?product=support&recordSection=overview",
                "/support/acme/case/case-1",
                Product::Support,
            ),
            ("?product=finance", "/applications", Product::Finance),
        ] {
            assert_eq!(
                selection_from_search_path(search, Some(path), host),
                Selection::Product(product),
                "{search} {path}"
            );
        }
    }

    #[test]
    fn sales_duplicate_and_people_move_links_select_owning_product() {
        let host = Some("acme.jesadakorn.com");
        let foreign = Some("evil.example");
        for path in [
            "/holdings/acme/customers-sales/customers/reviews/duplicates/dup-1",
            "/holdings/acme/customers-sales/customers/reviews/duplicates/dup-1/overview",
            "/holdings/acme/@record/customers-sales/customers/reviews/duplicates/dup-1/overview",
            "/holdings/acme/branches/main/customers-sales/customers/reviews/duplicates/dup-1/overview",
            "/holdings/acme/departments/sales/customers-sales/customers/reviews/duplicates/dup-1/overview",
            "/holdings/acme/branches/main/departments/sales/customers-sales/customers/reviews/duplicates/dup-1/overview",
            "/holdings/acme/branches/main/@record/customers-sales/customers/reviews/duplicates/dup-1/overview",
        ] {
            assert_eq!(
                selection_from_search_path("", Some(path), host),
                Selection::Product(Product::Sales),
                "{path}"
            );
            assert_eq!(
                selection_from_search_path("?product=sales", Some(path), host),
                Selection::Product(Product::Sales),
                "{path}"
            );
            assert_eq!(
                selection_from_search_path("?product=finance", Some(path), host),
                Selection::Invalid("?product="),
                "{path}"
            );
            assert_eq!(
                selection_from_search_path("", Some(path), foreign),
                Selection::None,
                "{path}"
            );
        }
        let duplicate = "/holdings/acme/customers-sales/customers/reviews/duplicates/dup-1/overview";
        assert_eq!(
            selection_from_search_path("?tab=activity&x=1", Some(duplicate), host),
            Selection::Product(Product::Sales)
        );
        for (search, path) in [
            ("", "/holdings/acme/customers-sales/customers/reviews/duplicates/dup-1/history"),
            ("", "/holdings/acme/customers-sales/customers/reviews/duplicates//overview"),
            ("", "/holdings/acme/customers-sales/customers/reviews/duplicates/dup%2D1/overview"),
            ("?recordSection=overview", duplicate),
            ("?recordsection=overview", duplicate),
            ("?%zz=1", duplicate),
            ("", "/holdings/acme/customers-sales/customers/reviews/duplicates/../overview"),
            ("", "/holdings/acme/customers-sales/customers/reviews/duplicates/./overview"),
            ("", "/holdings/acme/bogus/customers-sales/customers/reviews/duplicates/dup-1/overview"),
        ] {
            assert_eq!(
                selection_from_search_path(search, Some(path), host),
                Selection::None,
                "{search} {path}"
            );
        }
        let move_query = "?kind=position&id=pos-1&targetKind=level&targetId=lvl-1";
        for path in [
            "/holdings/acme/people-organization/people/move/review",
            "/holdings/acme/@record/people-organization/people/move/review",
            "/holdings/acme/branches/main/people-organization/people/move/review",
            "/holdings/acme/departments/ops/people-organization/people/move/review",
            "/holdings/acme/branches/main/departments/ops/people-organization/people/move/review",
            "/holdings/acme/branches/main/@record/people-organization/people/move/review",
        ] {
            assert_eq!(
                selection_from_search_path(move_query, Some(path), host),
                Selection::Product(Product::People),
                "{path}"
            );
            assert_eq!(
                selection_from_search_path(
                    &format!("?product=people&{}", &move_query[1..]),
                    Some(path),
                    host
                ),
                Selection::Product(Product::People),
                "{path}"
            );
            assert_eq!(
                selection_from_search_path(
                    &format!("?product=sales&{}", &move_query[1..]),
                    Some(path),
                    host
                ),
                Selection::Invalid("?product="),
                "{path}"
            );
            assert_eq!(
                selection_from_search_path(move_query, Some(path), foreign),
                Selection::None,
                "{path}"
            );
        }
        let move_review = "/holdings/acme/people-organization/people/move/review";
        for search in [
            format!("{move_query}&recordSection=overview"),
            "?%6bind=%70osition&id=pos%2D1&targetKind=leve%6c&targetId=lvl-1".to_owned(),
        ] {
            assert_eq!(
                selection_from_search_path(&search, Some(move_review), host),
                Selection::Product(Product::People),
                "{search}"
            );
        }
        for search in [
            "".to_owned(),
            "?kind=position&id=pos-1&targetKind=level".to_owned(),
            "?kind=person&id=person-1&targetKind=position&targetId=pos-1".to_owned(),
            "?kind=position&kind=position&id=pos-1&targetKind=level&targetId=lvl-1".to_owned(),
            format!("{move_query}&recordSection=history"),
        ] {
            assert_eq!(
                selection_from_search_path(&search, Some(move_review), host),
                Selection::None,
                "{search}"
            );
        }
    }

    #[test]
    fn sales_customer_authority_links_select_sales_owner() {
        let host = Some("acme.jesadakorn.com");
        let foreign = Some("evil.example");
        for path in [
            "/holdings/acme/customers-sales/customers/reviews/access/acc-1",
            "/holdings/acme/customers-sales/customers/reviews/access/acc-1/overview",
            "/holdings/acme/@record/customers-sales/customers/reviews/access/acc-1/overview",
            "/holdings/acme/branches/main/customers-sales/customers/reviews/access/acc-1/overview",
            "/holdings/acme/departments/sales/customers-sales/customers/reviews/access/acc-1/overview",
            "/holdings/acme/branches/main/departments/sales/customers-sales/customers/reviews/access/acc-1/overview",
            "/holdings/acme/branches/main/@record/customers-sales/customers/reviews/access/acc-1/overview",
            "/holdings/acme/customers-sales/customers/reviews/identity",
            "/holdings/acme/departments/sales/customers-sales/customers/reviews/identity",
            "/holdings/acme/branches/main/customers-sales/customers/reviews/identity",
            "/holdings/acme/branches/main/departments/sales/customers-sales/customers/reviews/identity",
        ] {
            assert_eq!(
                selection_from_search_path("", Some(path), host),
                Selection::Product(Product::Sales),
                "{path}"
            );
            assert_eq!(
                selection_from_search_path("?product=sales", Some(path), host),
                Selection::Product(Product::Sales),
                "{path}"
            );
            assert_eq!(
                selection_from_search_path("?product=finance", Some(path), host),
                Selection::Invalid("?product="),
                "{path}"
            );
            assert_eq!(
                selection_from_search_path("?product=customer_authority", Some(path), host),
                Selection::Product(Product::Sales),
                "{path}"
            );
            assert_eq!(
                selection_from_search_path("", Some(path), foreign),
                Selection::None,
                "{path}"
            );
        }
        let access = "/holdings/acme/customers-sales/customers/reviews/access/acc-1/overview";
        assert_eq!(
            selection_from_search_path("?tab=activity&x=1", Some(access), host),
            Selection::Product(Product::Sales)
        );
        let identity = "/holdings/acme/customers-sales/customers/reviews/identity";
        assert_eq!(
            selection_from_search_path("?tab=activity&x=1", Some(identity), host),
            Selection::Product(Product::Sales)
        );
        for (search, path) in [
            ("", "/holdings/acme/customers-sales/customers/reviews/access"),
            ("", "/holdings/acme/customers-sales/customers/reviews/access/acc-1/history"),
            ("", "/holdings/acme/customers-sales/customers/reviews/access//overview"),
            ("", "/holdings/acme/customers-sales/customers/reviews/access/acc%2D1/overview"),
            ("", "/holdings/acme/customers-sales/customers/reviews/access/../overview"),
            ("", "/holdings/acme/customers-sales/customers/reviews/access/./overview"),
            ("", "/holdings/acme/bogus/customers-sales/customers/reviews/access/acc-1/overview"),
            ("", "/holdings/acme/customers-sales/customers/reviews/identity/id-1"),
            ("", "/holdings/acme/customers-sales/customers/reviews/identity/id-1/overview"),
            ("", "/holdings/acme/@record/customers-sales/customers/reviews/identity"),
            ("", "/holdings/acme/branches/main/@record/customers-sales/customers/reviews/identity"),
            ("?recordSection=overview", access),
            ("?recordsection=overview", access),
            ("?%zz=1", access),
            ("?recordSection=overview", identity),
        ] {
            assert_eq!(
                selection_from_search_path(search, Some(path), host),
                Selection::None,
                "{search} {path}"
            );
        }
        assert_eq!(
            product_from_search("?product=customer_authority"),
            Some(Product::Sales)
        );
        assert_eq!(
            selection_from_search_path("?product=customer_authority", Some("/"), host),
            Selection::Product(Product::Sales)
        );
        assert_eq!(
            selection_from_search_path("?product=customer_authority", Some("/"), foreign),
            Selection::None
        );
        for search in [
            "?product=customer-authority",
            "?product=Customer_Authority",
            "?product=customer_authority&product=customer_authority",
            "?product=",
            "?product",
        ] {
            assert_eq!(product_from_search(search), None, "{search}");
        }
    }

    #[test]
    fn people_payroll_task_links_select_people_owner() {
        let host = Some("acme.jesadakorn.com");
        let foreign = Some("evil.example");
        for path in [
            "/holdings/acme/tasks/people_payroll/task-1",
            "/holdings/acme/tasks/people_payroll/task-1/overview",
            "/holdings/acme/@record/tasks/people_payroll/task-1",
            "/holdings/acme/@record/tasks/people_payroll/task-1/overview",
            "/holdings/acme/branches/main/tasks/people_payroll/task-1/overview",
            "/holdings/acme/departments/payroll/tasks/people_payroll/task-1",
            "/holdings/acme/branches/main/departments/payroll/@record/tasks/people_payroll/task-1/overview",
        ] {
            assert_eq!(
                selection_from_search_path("", Some(path), host),
                Selection::Product(Product::People),
                "{path}"
            );
            assert_eq!(
                selection_from_search_path("?product=people", Some(path), host),
                Selection::Product(Product::People),
                "{path}"
            );
            assert_eq!(
                selection_from_search_path("?product=finance", Some(path), host),
                Selection::Invalid("?product="),
                "{path}"
            );
            assert_eq!(
                selection_from_search_path("", Some(path), foreign),
                Selection::None,
                "{path}"
            );
        }
        let task = "/holdings/acme/tasks/people_payroll/task-1/overview";
        assert_eq!(
            selection_from_search_path("?tab=activity&x=1", Some(task), host),
            Selection::Product(Product::People)
        );
        for search in [
            "?recordSection=overview",
            "?section=overview",
            "?section=overview#top",
            "?recordSection=overview&tab=activity",
        ] {
            assert_eq!(
                selection_from_search_path(search, Some(task), host),
                Selection::Product(Product::People),
                "{search}"
            );
            assert_eq!(
                selection_from_search_path(
                    search,
                    Some("/holdings/acme/tasks/people_payroll/task-1"),
                    host
                ),
                Selection::Product(Product::People),
                "{search}"
            );
        }
        assert_eq!(
            selection_from_search_path(
                "?product=finance&recordSection=overview",
                Some(task),
                host
            ),
            Selection::Invalid("?product=")
        );
        for (search, path) in [
            ("", "/holdings/acme/tasks/people_payroll"),
            ("", "/holdings/acme/tasks/people_payroll/"),
            ("", "/holdings/acme/tasks/people_payroll/new"),
            ("", "/holdings/acme/tasks/people_payroll/../overview"),
            ("", "/holdings/acme/tasks/people_payroll/task%2D1/overview"),
            ("", "/holdings/acme/tasks/people_payroll/task-1/history"),
            ("", "/holdings/acme/bogus/tasks/people_payroll/task-1/overview"),
            ("?section=history", task),
            ("?recordSection=history", task),
            ("?recordSection=", task),
            ("?section=%zz", task),
            ("?recordSection=overview&section=overview", task),
        ] {
            assert_eq!(
                selection_from_search_path(search, Some(path), host),
                Selection::None,
                "{search} {path}"
            );
        }
    }

    #[test]
    fn people_leave_links_select_people_owner() {
        let host = Some("acme.jesadakorn.com");
        let foreign = Some("evil.example");
        for path in [
            "/holdings/acme/leave",
            "/holdings/acme/leave/new",
        ] {
            assert_eq!(
                selection_from_search_path("", Some(path), host),
                Selection::Product(Product::People),
                "{path}"
            );
            assert_eq!(
                selection_from_search_path("?product=people", Some(path), host),
                Selection::Product(Product::People),
                "{path}"
            );
            assert_eq!(
                selection_from_search_path("?product=finance", Some(path), host),
                Selection::Invalid("?product="),
                "{path}"
            );
            assert_eq!(
                selection_from_search_path("", Some(path), foreign),
                Selection::None,
                "{path}"
            );
        }
        for search in [
            "?month=2026-09",
            "?filter=pending",
            "?tab=activity&x=1",
            "?recordSection=overview",
            "?section=overview#top",
        ] {
            assert_eq!(
                selection_from_search_path(search, Some("/holdings/acme/leave"), host),
                Selection::Product(Product::People),
                "{search}"
            );
        }
        assert_eq!(
            selection_from_search_path(
                "?date=2026-09-01&return=type%3Dservice_request#top",
                Some("/holdings/acme/leave/new"),
                host
            ),
            Selection::Product(Product::People)
        );
        for (search, path) in [
            ("", "/holdings/acme/leaves"),
            ("", "/holdings/acme/leave/"),
            ("", "/holdings/acme/leave/extra"),
            ("", "/holdings/acme/leave/new/extra"),
            ("", "/holdings/ACME/leave"),
            ("", "/people/acme/leave"),
            ("?recordSection=history", "/holdings/acme/leave"),
            ("?section=%68istory", "/holdings/acme/leave/new"),
            ("?recordSection=%zz", "/holdings/acme/leave"),
            ("?recordSection=", "/holdings/acme/leave"),
            (
                "?recordSection=overview&section=overview",
                "/holdings/acme/leave",
            ),
        ] {
            assert_eq!(
                selection_from_search_path(search, Some(path), host),
                Selection::None,
                "{search} {path}"
            );
        }
    }

    #[test]
    fn people_overtime_links_select_people_owner() {
        let host = Some("acme.jesadakorn.com");
        let foreign = Some("evil.example");
        for path in [
            "/holdings/acme/overtime/ot-1",
            "/holdings/acme/overtime/ot-1/overview",
            "/holdings/acme/overtime/new",
            "/holdings/acme/overtime/ot%2D1/overview",
            "/holdings/acme/@record/overtime/ot-1",
            "/holdings/acme/@record/overtime/ot-1/overview",
        ] {
            assert_eq!(
                selection_from_search_path("", Some(path), host),
                Selection::Product(Product::People),
                "{path}"
            );
            assert_eq!(
                selection_from_search_path("?product=people", Some(path), host),
                Selection::Product(Product::People),
                "{path}"
            );
            assert_eq!(
                selection_from_search_path("?product=finance", Some(path), host),
                Selection::Invalid("?product="),
                "{path}"
            );
            assert_eq!(
                selection_from_search_path("", Some(path), foreign),
                Selection::None,
                "{path}"
            );
        }
        for search in [
            "?recordSection=overview",
            "?section=overview",
            "?tab=activity&x=1",
        ] {
            assert_eq!(
                selection_from_search_path(search, Some("/holdings/acme/overtime/ot-1"), host),
                Selection::Product(Product::People),
                "{search}"
            );
        }
        assert_eq!(
            selection_from_search_path(
                "?section=overview#top",
                Some("/holdings/acme/@record/overtime/ot-1/overview"),
                host
            ),
            Selection::Product(Product::People)
        );
        for (search, path) in [
            ("", "/holdings/acme/overtime"),
            ("", "/holdings/acme/overtime/"),
            ("", "/holdings/acme/@record/overtime"),
            ("", "/holdings/acme/@record/overtime/"),
            ("", "/holdings/acme/overtime/ot-1/history"),
            ("", "/holdings/acme/overtime/ot-1/extra"),
            ("", "/holdings/acme/overtime/.."),
            ("", "/holdings/acme/overtime/has space"),
            ("", "/holdings/acme/overtimes/ot-1"),
            ("", "/holdings/ACME/overtime/ot-1"),
            ("", "/holdings/acme/branches/main/overtime/ot-1"),
            ("", "/people/acme/overtime/ot-1"),
            ("?recordSection=history", "/holdings/acme/overtime/ot-1/overview"),
            ("?recordSection=%zz", "/holdings/acme/overtime/ot-1"),
            ("?recordSection=", "/holdings/acme/overtime/ot-1"),
            (
                "?recordSection=overview&section=overview",
                "/holdings/acme/@record/overtime/ot-1",
            ),
            ("?shift=sh-1", "/holdings/acme/overtime/ot-1"),
            ("?shift=sh-1", "/holdings/acme/@record/overtime/ot-1/overview"),
            ("?shift=", "/holdings/acme/overtime/new"),
        ] {
            assert_eq!(
                selection_from_search_path(search, Some(path), host),
                Selection::None,
                "{search} {path}"
            );
        }
    }

    #[test]
    fn forms_links_select_forms_owner() {
        let host = Some("acme.jesadakorn.com");
        let foreign = Some("evil.example");
        for path in [
            "/forms/Survey.A:42",
            "/forms/contact",
            "/forms/acme/contact",
            "/forms/acme/Survey.A:42",
            "/dom/forms/contact",
            "/blitz/forms/acme/contact",
        ] {
            assert_eq!(
                selection_from_search_path("", Some(path), host),
                Selection::Product(Product::Forms),
                "{path}"
            );
            assert_eq!(
                selection_from_search_path("?product=forms", Some(path), host),
                Selection::Product(Product::Forms),
                "{path}"
            );
            assert_eq!(
                selection_from_search_path("?utm_source=partner", Some(path), host),
                Selection::Product(Product::Forms),
                "{path}"
            );
            assert_eq!(
                selection_from_search_path("?product=finance", Some(path), host),
                Selection::Invalid("?product="),
                "{path}"
            );
            assert_eq!(
                selection_from_search_path("", Some(path), foreign),
                Selection::None,
                "{path}"
            );
            assert_eq!(
                selection_from_search_path("", Some(path), None),
                Selection::None,
                "{path}"
            );
        }
        assert_eq!(
            selection_from_search_path("", Some("/forms/contact"), Some("localhost")),
            Selection::Product(Product::Forms)
        );
        assert_eq!(
            selection_from_search_path(
                "",
                Some("/forms/northstar/form.2:3"),
                Some("northstar.jesadakorn.com")
            ),
            Selection::Product(Product::Forms)
        );
        for path in [
            "/forms",
            "/forms/",
            "/forms/acme",
            "/forms/northstar",
            "/forms/northstar/contact",
            "/forms/acme/acme",
            "/forms/Acme/contact",
            "/forms/acme/contact/extra",
            "/forms/contact/",
            "/forms//contact",
            "/forms/%2e%2e",
            "/forms/acme/%2e%2e",
            "/forms/acme/bad id",
            "/forms/bad id",
            "/formsx/acme/contact",
        ] {
            assert_eq!(
                selection_from_search_path("", Some(path), host),
                Selection::None,
                "{path}"
            );
        }
    }

    #[test]
    fn holdings_posts_links_select_apps_owner() {
        let host = Some("acme.jesadakorn.com");
        let foreign = Some("evil.example");
        for path in [
            "/holdings/acme/posts",
            "/holdings/acme/posts/",
            "/holdings/acme/posts/p1",
            "/holdings/acme/posts/post.v1",
        ] {
            assert_eq!(
                selection_from_search_path("", Some(path), host),
                Selection::Product(Product::Apps),
                "{path}"
            );
            assert_eq!(
                selection_from_search_path("?product=apps", Some(path), host),
                Selection::Product(Product::Apps),
                "{path}"
            );
            assert_eq!(
                selection_from_search_path("?product=finance", Some(path), host),
                Selection::Invalid("?product="),
                "{path}"
            );
            assert_eq!(
                selection_from_search_path("", Some(path), foreign),
                Selection::None,
                "{path}"
            );
        }
        for (search, path) in [
            ("?tab=newest", "/holdings/acme/posts"),
            ("?tab=comments", "/holdings/acme/posts/p1"),
            ("?utm_source=partner", "/holdings/acme/posts/p1"),
        ] {
            assert_eq!(
                selection_from_search_path(search, Some(path), host),
                Selection::Product(Product::Apps),
                "{search} {path}"
            );
        }
        for (search, path) in [
            ("", "/holdings/acme/posts/p1/extra"),
            ("", "/holdings/acme/posts/has space"),
            ("", "/holdings/acme/posts/p%2f1"),
            ("", "/holdings/acme/posts/.."),
            ("", "/holdings/acme/posts//"),
            ("", "/holdings/acme/post/p1"),
            ("", "/holdings/ACME/posts/p1"),
            ("", "/posts/p1"),
            ("?token=secret", "/holdings/acme/posts/p1"),
        ] {
            assert_eq!(
                selection_from_search_path(search, Some(path), host),
                Selection::None,
                "{search} {path}"
            );
        }
    }

    #[test]
    fn mounted_holdings_sales_receipt_links_select_finance_owner() {
        let host = Some("acme.jesadakorn.com");
        let foreign = Some("evil.example");
        for path in [
            "/holdings/acme/finance/documents/sales/receipts",
            "/holdings/acme/finance/documents/sales/receipts/rcpt-1",
            "/dom/holdings/acme/finance/documents/sales/receipts",
            "/blitz/holdings/acme/finance/documents/sales/receipts/rcpt-1",
        ] {
            assert_eq!(
                selection_from_search_path("", Some(path), host),
                Selection::Product(Product::Finance),
                "{path}"
            );
            assert_eq!(
                selection_from_search_path("?product=finance", Some(path), host),
                Selection::Product(Product::Finance),
                "{path}"
            );
            for search in [
                "?product=sales",
                "?product=bogus",
                "?product=finance&product=finance",
            ] {
                assert_eq!(
                    selection_from_search_path(search, Some(path), host),
                    Selection::Invalid("?product="),
                    "{search} {path}"
                );
            }
            assert_eq!(
                selection_from_search_path("", Some(path), foreign),
                Selection::None,
                "{path}"
            );
            assert_eq!(
                selection_from_search_path("", Some(path), Some("northstar.jesadakorn.com")),
                Selection::None,
                "{path}"
            );
            assert_eq!(
                selection_from_search_path("", Some(path), None),
                Selection::None,
                "{path}"
            );
        }
        for path in [
            "/holdings/acme/branches/bangkok/finance/documents/sales/receipts",
            "/holdings/acme/branches/bangkok/finance/documents/sales/receipts/rcpt-1",
            "/holdings/acme/departments/ops/finance/documents/sales/receipts/rcpt-1",
            "/holdings/acme/branches/bangkok/departments/ops/finance/documents/sales/receipts/rcpt-1",
            "/dom/holdings/acme/branches/bangkok/finance/documents/sales/receipts",
            "/dom/holdings/acme/branches/bangkok/finance/documents/sales/receipts/rcpt-1",
            "/blitz/holdings/acme/branches/bangkok/finance/documents/sales/receipts/rcpt-1",
            "/dom/holdings/acme/departments/ops/finance/documents/sales/receipts",
            "/dom/holdings/acme/departments/ops/finance/documents/sales/receipts/rcpt-1",
            "/dom/holdings/acme/branches/bangkok/departments/ops/finance/documents/sales/receipts/rcpt-1",
            "/blitz/holdings/acme/branches/bangkok/departments/ops/finance/documents/sales/receipts",
        ] {
            assert_eq!(
                selection_from_search_path("", Some(path), host),
                Selection::Product(Product::Finance),
                "{path}"
            );
            assert_eq!(
                selection_from_search_path("?recordSection=overview", Some(path), host),
                Selection::Product(Product::Finance),
                "{path}"
            );
            assert_eq!(
                selection_from_search_path("?product=finance", Some(path), host),
                Selection::Product(Product::Finance),
                "{path}"
            );
            for search in [
                "?product=sales",
                "?product=bogus",
                "?product=finance&product=finance",
            ] {
                assert_eq!(
                    selection_from_search_path(search, Some(path), host),
                    Selection::Invalid("?product="),
                    "{search} {path}"
                );
            }
            assert_eq!(
                selection_from_search_path("", Some(path), foreign),
                Selection::None,
                "{path}"
            );
            assert_eq!(
                selection_from_search_path("", Some(path), Some("northstar.jesadakorn.com")),
                Selection::None,
                "{path}"
            );
            assert_eq!(
                selection_from_search_path("", Some(path), None),
                Selection::None,
                "{path}"
            );
        }
        let scoped_detail =
            "/dom/holdings/acme/branches/bangkok/finance/documents/sales/receipts/rcpt-1";
        assert_eq!(
            selection_from_search_path("?recordSection=overview", Some(scoped_detail), host),
            Selection::Product(Product::Finance)
        );
        for search in [
            "?recordSection=bogus",
            "?recordSection=overview&recordSection=overview",
        ] {
            assert_eq!(
                selection_from_search_path(search, Some(scoped_detail), host),
                Selection::None,
                "{search}"
            );
        }
        let detail = "/dom/holdings/acme/finance/documents/sales/receipts/rcpt-1";
        assert_eq!(
            selection_from_search_path("?recordSection=overview", Some(detail), host),
            Selection::Product(Product::Finance)
        );
        for search in [
            "?recordSection=bogus",
            "?recordSection=overview&recordSection=overview",
        ] {
            assert_eq!(
                selection_from_search_path(search, Some(detail), host),
                Selection::None,
                "{search}"
            );
        }
        let bare_detail = "/holdings/acme/finance/documents/sales/receipts/rcpt-1";
        assert_eq!(
            selection_from_search_path("?recordSection=overview", Some(bare_detail), host),
            Selection::Product(Product::Finance)
        );
        for search in [
            "?recordSection=bogus",
            "?recordSection=overview&recordSection=overview",
        ] {
            assert_eq!(
                selection_from_search_path(search, Some(bare_detail), host),
                Selection::None,
                "{search}"
            );
        }
        for path in [
            "/dom/holdings/ACME/finance/documents/sales/receipts",
            "/dom/holdings/acme/finance/documents/sales/receipts/rcpt-1/extra",
            "/dom/holdings/acme/finance/documents/sales/receipts/",
            "/dom/holdings/acme/finance/documents/sales/orders",
            "/dom/holdings/acme/foo/finance/documents/sales/receipts",
            "/dom/holdings/acme/branches/finance/documents/sales/receipts",
            "/dom/holdings/acme/branches/bangkok/@record/finance/documents/sales/receipts",
            "/dom/holdings/acme/branches/bangkok/finance/documents/sales/receipts/rcpt-1/extra",
            "/dom/holdings/acme/branches/bangkok/finance/documents/sales/orders",
        ] {
            assert_eq!(
                selection_from_search_path("", Some(path), host),
                Selection::None,
                "{path}"
            );
        }
    }

    #[test]
    fn finance_receipt_selection_uses_typed_route_forms() {
        let host = Some("acme.jesadakorn.com");
        for path in [
            "/holdings/acme/finance/sales/receipts",
            "/holdings/acme/finance/sales/receipts/rcpt-1",
            "/holdings/acme/branches/bangkok/finance/sales/receipts/rcpt-1",
            "/finance/acme/sales/receipts/rcpt-1",
        ] {
            assert_eq!(
                selection_from_search_path("", Some(path), host),
                Selection::Product(Product::Finance),
                "{path}"
            );
        }
        assert_eq!(
            selection_from_search_path(
                "?tab=receipts",
                Some("/holdings/acme/finance/documents/sales/receipts/rcpt-1"),
                host
            ),
            Selection::Product(Product::Finance)
        );
        for (search, path) in [
            (
                "?tab=orders",
                "/holdings/acme/finance/documents/sales/receipts/rcpt-1",
            ),
            ("?tab=orders", "/finance/acme/sales/receipts"),
            (
                "?recordSection=bogus",
                "/holdings/acme/finance/sales/receipts/rcpt-1",
            ),
        ] {
            assert_eq!(
                selection_from_search_path(search, Some(path), host),
                Selection::None,
                "{search} {path}"
            );
        }
        let source = include_str!("select.rs");
        assert!(source.contains("crate::finance::receipt_route(raw, holding)"));
        assert!(source.contains("ReceiptRouteForm::ShortDocuments"));
    }

    #[test]
    fn short_root_finance_sales_receipt_links_select_finance_owner() {
        let host = Some("acme.jesadakorn.com");
        let foreign = Some("evil.example");
        for path in [
            "/finance/acme/sales/receipts",
            "/finance/acme/sales/receipts/rcpt-1",
            "/dom/finance/acme/sales/receipts",
            "/blitz/finance/acme/sales/receipts",
            "/dom/finance/acme/sales/receipts/rcpt-1",
            "/blitz/finance/acme/sales/receipts/rcpt-1",
        ] {
            assert_eq!(
                selection_from_search_path("", Some(path), host),
                Selection::Product(Product::Finance),
                "{path}"
            );
            assert_eq!(
                selection_from_search_path("?product=finance", Some(path), host),
                Selection::Product(Product::Finance),
                "{path}"
            );
            for search in [
                "?product=sales",
                "?product=bogus",
                "?product=finance&product=finance",
            ] {
                assert_eq!(
                    selection_from_search_path(search, Some(path), host),
                    Selection::Invalid("?product="),
                    "{search} {path}"
                );
            }
            assert_eq!(
                selection_from_search_path("", Some(path), foreign),
                Selection::None,
                "{path}"
            );
            assert_eq!(
                selection_from_search_path("", Some(path), Some("northstar.jesadakorn.com")),
                Selection::None,
                "{path}"
            );
            assert_eq!(
                selection_from_search_path("", Some(path), None),
                Selection::None,
                "{path}"
            );
        }
        let detail = "/dom/finance/acme/sales/receipts/rcpt-1";
        assert_eq!(
            selection_from_search_path("?recordSection=overview", Some(detail), host),
            Selection::Product(Product::Finance)
        );
        for search in [
            "?recordSection=bogus",
            "?recordSection=overview&recordSection=overview",
        ] {
            assert_eq!(
                selection_from_search_path(search, Some(detail), host),
                Selection::None,
                "{search}"
            );
        }
        let bare_detail = "/finance/acme/sales/receipts/rcpt-1";
        assert_eq!(
            selection_from_search_path("?recordSection=overview", Some(bare_detail), host),
            Selection::Product(Product::Finance)
        );
        for search in [
            "?recordSection=bogus",
            "?recordSection=overview&recordSection=overview",
        ] {
            assert_eq!(
                selection_from_search_path(search, Some(bare_detail), host),
                Selection::None,
                "{search}"
            );
        }
        for path in [
            "/dom/dom/finance/acme/sales/receipts/rcpt-1",
            "/dom/blitz/finance/acme/sales/receipts/rcpt-1",
            "/dombook/finance/acme/sales/receipts/rcpt-1",
            "/dom/finance/ACME/sales/receipts/rcpt-1",
            "/dom/finance/other/sales/receipts/rcpt-1",
            "/dom/finance/acme/sales/receipts/rcpt-1/extra",
            "/dom/finance/acme/sales/receipts/rcpt-1/",
            "/dom/finance/acme/sales/receipts/",
            "/dom/finance/acme/sales/receipts/has space",
            "/dom/finance/acme/sales/receipts/%2e%2e",
            "/dom/finance/acme/branches/bangkok/sales/receipts/rcpt-1",
            "/dom/finance/acme/@record/sales/receipts/rcpt-1",
            "/dom/finance/acme/documents/sales/receipts/rcpt-1",
            "/dom/finance/acme/sales/orders",
            "/dom/finance/acme/sales/receipts/rcpt-1/overview",
        ] {
            assert_eq!(
                selection_from_search_path("", Some(path), host),
                Selection::None,
                "{path}"
            );
        }
    }

    #[test]
    fn unmatched_record_slot_selects_no_standalone_product() {
        let host = Some("acme.jesadakorn.com");
        let foreign = Some("evil.example");
        for path in [
            "/holdings/acme/@record",
            "/holdings/acme/@record/anything/at/all",
            "/holdings/acme/branches/bangkok/@record/nope",
            "/holdings/acme/departments/sales/@record",
            "/holdings/acme/branches/bangkok/departments/sales/@record/x",
        ] {
            assert_eq!(
                selection_from_search_path("", Some(path), host),
                Selection::None,
                "{path}"
            );
            assert_eq!(
                selection_from_search_path("?product=sales", Some(path), host),
                Selection::None,
                "{path}"
            );
            assert_eq!(
                selection_from_search_path("?product=finance", Some(path), host),
                Selection::Product(Product::Finance),
                "{path}"
            );
            assert_eq!(
                selection_from_search_path("?product=finance&product=sales", Some(path), host),
                Selection::Invalid("?product="),
                "{path}"
            );
            assert_eq!(
                selection_from_search_path("?product=sales", Some(path), foreign),
                Selection::None,
                "{path}"
            );
            assert_eq!(
                selection_from_search_path("?product=finance", Some(path), foreign),
                Selection::None,
                "{path}"
            );
        }
        for path in [
            "/holdings/acme/foo/@record/x",
            "/holdings/acme/@recordx/y",
            "/holdings/ACME/@record/x",
            "/holdings/acme/branches/@record/x",
        ] {
            assert_eq!(
                selection_from_search_path("?product=sales", Some(path), host),
                Selection::Product(Product::Sales),
                "{path}"
            );
        }
        assert_eq!(
            selection_from_search_path(
                "?product=sales",
                Some("/holdings/acme/@record/customers-sales/customers/reviews/duplicates/dup-1/overview"),
                host
            ),
            Selection::Product(Product::Sales)
        );
    }

    #[test]
    fn duplicate_or_empty_product_query_is_invalid_before_dispatch() {
        let host = Some("acme.jesadakorn.com");
        for search in [
            "?product=finance&product=sales",
            "?product=finance&product=finance",
            "?product=&product=finance",
            "?product=finance&product=",
            "?product=",
            "?product",
            "?product&product=finance",
            "?product=%20",
        ] {
            assert_eq!(
                selection_from_search_path(search, Some("/"), host),
                Selection::Invalid("?product="),
                "{search}"
            );
        }
        for search in [
            "?product=customer&product=customer",
            "?product",
            "?product=",
        ] {
            assert_eq!(
                selection_from_search_path(
                    search,
                    Some("/customer-portal/acme/tickets"),
                    host
                ),
                Selection::Invalid("?product="),
                "{search}"
            );
            assert_eq!(
                selection_from_search_path(
                    search,
                    Some("/customer-portal/acme/tickets"),
                    Some("evil.example")
                ),
                Selection::None,
                "{search}"
            );
        }
        assert_eq!(
            selection_from_search_path("?product=finance", Some("/"), host),
            Selection::Product(Product::Finance)
        );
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
    fn product_from_search_rejects_duplicates_and_decodes() {
        assert_eq!(product_from_search("?product=finance&product=sales"), None);
        assert_eq!(
            product_from_search("?product=finance&product=finance"),
            None
        );
        assert_eq!(product_from_search("?product=&product=finance"), None);
        assert_eq!(product_from_search("?product=finance&product="), None);
        assert_eq!(product_from_search("?product&product=finance"), None);
        assert_eq!(product_from_search("?product"), None);
        assert_eq!(product_from_search("?product=%70os"), Some(Product::Pos));
        assert_eq!(product_from_search("?product=%zz"), None);
    }

    #[test]
    fn product_from_search_accepts_supported_sections_and_preserves_slugs() {
        let supported = [
            ("finance", Product::Finance),
            ("sales", Product::Sales),
            ("crm", Product::Crm),
            ("support", Product::Support),
            ("procurement", Product::Supply),
            ("quality", Product::Quality),
            ("legal", Product::Legal),
            ("identity_access", Product::It),
            ("customer_360", Product::Customer),
            ("assets", Product::Assets),
            ("manufacturing", Product::Manufacturing),
            ("projects", Product::Projects),
            ("learning", Product::Learn),
            ("talent", Product::Recruit),
            ("field_service", Product::Service),
            ("agent", Product::Agent),
            ("collaboration", Product::Apps),
            ("pms", Product::Pms),
            ("pos", Product::Pos),
            ("benefits", Product::People),
            ("customer_authority", Product::Sales),
            ("marketing", Product::Sales),
            ("manage_erpx", Product::Admin),
            ("ecommerce", Product::Sales),
            ("inventory", Product::Supply),
            ("maintenance", Product::Assets),
            ("planning", Product::Manufacturing),
            ("brand", Product::Admin),
            ("commercial", Product::Admin),
            ("platform_administration", Product::Admin),
            ("operations", Product::Admin),
            ("organization", Product::Admin),
        ];
        assert_eq!(supported.len(), 32);
        for (section, product) in supported {
            assert_eq!(Product::from_section(section), Some(product), "{section}");
            assert_eq!(
                product_from_search(&format!("?product={section}")),
                Some(product),
                "{section}"
            );
            assert_eq!(
                product_from_search(&format!("?product={}", product.slug())),
                Some(product),
                "{section}"
            );
        }
        assert_eq!(Product::from_slug("procurement"), None);
        assert_eq!(Product::from_slug("identity_access"), None);
        assert_eq!(Product::from_slug("customer_360"), None);
        assert_eq!(Product::from_slug("learning"), None);
        assert_eq!(Product::from_slug("talent"), None);
        assert_eq!(Product::from_slug("field_service"), None);
        assert_eq!(Product::from_slug("collaboration"), None);
        assert_eq!(Product::from_slug("benefits"), None);
        assert_eq!(Product::from_slug("ecommerce"), None);
        assert_eq!(Product::from_slug("inventory"), None);
        assert_eq!(Product::from_slug("maintenance"), None);
        assert_eq!(Product::from_slug("planning"), None);
        assert_eq!(Product::from_slug("brand"), None);
        assert_eq!(Product::from_slug("commercial"), None);
        assert_eq!(Product::from_slug("platform_administration"), None);
        assert_eq!(Product::from_slug("customer_authority"), None);
        assert_eq!(Product::from_slug("marketing"), None);
        assert_eq!(Product::from_slug("manage_erpx"), None);
        assert_eq!(Product::from_slug("operations"), Some(Product::Operations));
        assert_eq!(Product::from_slug("organization"), None);
    }

    #[test]
    fn product_from_search_denies_uncovered_sections_and_unknown_ids() {
        let uncovered: [&str; 0] = [];
        assert_eq!(uncovered.len(), 0);
        for section in uncovered {
            assert_eq!(Product::from_section(section), None, "{section}");
            assert_eq!(
                product_from_search(&format!("?product={section}")),
                None,
                "{section}"
            );
        }
        for search in [
            "?product=Identity_Access",
            "?product=PROCUREMENT",
            "?product=Customer_360",
            "?product=customer360",
            "?product=identity-access",
            "?product=field-service",
            "?product=inventories",
            "?product=Brand",
            "?product=BRAND",
            "?product=Commercial",
            "?product=commercials",
            "?product=Ecommerce",
            "?product=ecommerces",
            "?product=Inventory",
            "?product=Maintenance",
            "?product=maintenances",
            "?product=Planning",
            "?product=planning&product=planning",
            "?product=Platform_Administration",
            "?product=platform-administration",
            "?product=Customer_Authority",
            "?product=customer_authority&product=customer_authority",
            "?product=Marketing",
            "?product=marketing&product=marketing",
            "?product=Manage_Erpx",
            "?product=MANAGE_ERPX",
            "?product=manage-erpx",
            "?product=manage_erpx&product=manage_erpx",
            "?product=Organization",
            "?product=organizations",
            "?product=organization&product=organization",
            "?product=finance&prod%75ct=sales",
            "?prod%75ct=finance",
            "?product=benefits&prod%75ct=benefits",
            "?product=Operations",
            "?product=OPERATIONS",
            "?product=operations%20",
            "?product=operations&product=operations",
            "?product=finance%20",
        ] {
            assert_eq!(product_from_search(search), None, "{search:?}");
        }
        assert_eq!(section_from_search("?product=finance"), Some("finance".to_owned()));
        assert_eq!(section_from_search("?product=%65commerce"), Some("ecommerce".to_owned()));
        assert_eq!(section_from_search("?product=Brand"), Some("Brand".to_owned()));
        assert_eq!(section_from_search("?product=finance&product=sales"), None);
        assert_eq!(section_from_search("?product&product=finance"), None);
        assert_eq!(section_from_search("?product"), None);
        assert_eq!(section_from_search("?product="), Some(String::new()));
        assert_eq!(section_from_search("?product=%zz"), None);
        assert_eq!(section_from_search("?company=evil&role=admin"), None);
        assert_eq!(section_from_search("?prod%75ct=finance"), None);
        assert_eq!(
            section_from_search("?product=finance&prod%75ct=sales"),
            None
        );
    }

    #[test]
    fn selection_from_search_opens_supported_sections_and_invalidates_the_rest() {
        let host = Some("acme.jesadakorn.com");
        for (section, product) in [
            ("procurement", Product::Supply),
            ("identity_access", Product::It),
            ("customer_360", Product::Customer),
            ("learning", Product::Learn),
            ("talent", Product::Recruit),
            ("field_service", Product::Service),
            ("collaboration", Product::Apps),
            ("finance", Product::Finance),
            ("ecommerce", Product::Sales),
            ("inventory", Product::Supply),
            ("maintenance", Product::Assets),
            ("planning", Product::Manufacturing),
            ("brand", Product::Admin),
            ("commercial", Product::Admin),
            ("platform_administration", Product::Admin),
            ("customer_authority", Product::Sales),
            ("marketing", Product::Sales),
            ("manage_erpx", Product::Admin),
            ("organization", Product::Admin),
            ("operations", Product::Admin),
        ] {
            assert_eq!(
                selection_from_search_path(&format!("?product={section}"), Some("/"), host),
                Selection::Product(product),
                "{section}"
            );
        }
        for search in [
            "?product=bogus",
            "?product=Finance",
            "?product=identity_access&product=finance",
            "?product=Ecommerce",
            "?product=Brand",
            "?product=Commercial",
            "?product=Inventory",
            "?product=Maintenance",
            "?product=Planning",
            "?product=Platform_Administration",
            "?product=Marketing",
            "?product=Customer_Authority",
            "?product=Manage_Erpx",
            "?product=manage-erpx",
            "?product",
            "?product=",
            "?prod%75ct=finance",
            "?product=finance&prod%75ct=sales",
        ] {
            assert_eq!(
                selection_from_search_path(search, Some("/"), host),
                Selection::Invalid("?product="),
                "{search:?}"
            );
        }
        assert_eq!(
            selection_from_search_path(
                "?product=identity_access",
                Some("/"),
                Some("evil.example")
            ),
            Selection::None
        );
        for search in [
            "?product=ecommerce",
            "?product=inventory",
            "?product=planning",
            "?product=brand",
            "?product=commercial",
            "?product=platform_administration",
            "?product=maintenance",
            "?product=customer_authority",
            "?product=marketing",
            "?product=manage_erpx",
            "?product=organization",
            "?product=operations",
        ] {
            assert_eq!(
                selection_from_search_path(search, Some("/"), Some("evil.example")),
                Selection::None,
                "{search:?}"
            );
        }
        assert_eq!(
            selection_from_search_path(
                "?product=commercial",
                Some("/provider/commercial/packages"),
                host
            ),
            Selection::Product(Product::Admin)
        );
    }

    #[test]
    fn selection_from_search_opens_organization_index_and_records_and_denies_the_rest() {
        let host = Some("acme.jesadakorn.com");
        let record = "/holdings/acme/administration/technology/organization/position/pos-1";
        for path in [
            record,
            "/holdings/acme/administration/technology/organization/position/pos-1/policies",
            "/holdings/acme/administration/technology/organization/position/pos-1/delivery",
            "/holdings/acme/administration/technology/organization/company/co-1",
            "/holdings/acme/administration/technology/organization/company/co-1/directory",
            "/holdings/acme/administration/technology/organization/branch/rec-1/delivery",
            "/holdings/acme/administration/technology/organization/level/rec-1",
            "/holdings/acme/administration/technology/organization/person/rec-1",
            "/holdings/acme/administration/technology/organization/team/rec-1/policies",
            "/holdings/acme/branches/b1/administration/technology/organization/company/co-1/delivery",
            "/holdings/acme/departments/d1/administration/technology/organization/position/pos-1/delivery",
            "/holdings/acme/branches/b1/departments/d1/administration/technology/organization/position/pos-1/policies",
        ] {
            for search in ["?product=organization", "", "?product=admin"] {
                assert_eq!(
                    selection_from_search_path(search, Some(path), host),
                    Selection::Product(Product::Admin),
                    "{search} {path}"
                );
            }
        }
        for path in [
            "/holdings/acme/administration/technology/organization",
            "/holdings/acme/administration/technology/organization/position",
            "/holdings/acme/administration/technology/organization/company",
            "/holdings/acme/administration/technology/organization/department",
            "/holdings/acme/administration/technology/organization/branch",
            "/holdings/acme/administration/technology/organization/level",
            "/holdings/acme/administration/technology/organization/person",
            "/holdings/acme/administration/technology/organization/team",
            "/holdings/acme/branches/b1/administration/technology/organization",
            "/holdings/acme/departments/d1/administration/technology/organization/position",
            "/holdings/acme/branches/b1/departments/d1/administration/technology/organization/team",
        ] {
            for search in ["?product=organization", "", "?product=admin"] {
                assert_eq!(
                    selection_from_search_path(search, Some(path), host),
                    Selection::Product(Product::Admin),
                    "{search} {path}"
                );
            }
        }
        for path in ["/", "/product-entry"] {
            assert_eq!(
                selection_from_search_path("?product=organization", Some(path), host),
                Selection::Product(Product::Admin),
                "{path}"
            );
        }
        assert_eq!(
            product_from_search("?product=organization"),
            Some(Product::Admin)
        );
        for (search, path) in [
            ("?product=Organization", record),
            ("?product=organizations", record),
            ("?product=organization&product=organization", record),
            ("?product=organization", "/holdings/erpx/erpx-management"),
            ("?product=finance", record),
            (
                "?product=organization",
                "/holdings/acme/administration/technology/organization/bogus/rec-1",
            ),
            (
                "?product=organization",
                "/holdings/acme/administration/technology/organization/unassigned/rec-1",
            ),
            (
                "?product=organization",
                "/holdings/acme/administration/technology/organization/department/dept-1",
            ),
            (
                "?product=organization",
                "/holdings/acme/administration/technology/organization/unassigned",
            ),
            (
                "?product=organization",
                "/holdings/acme/administration/technology/organization/",
            ),
            (
                "?product=organization",
                "/holdings/acme/administration/technology/organization/position/",
            ),
            ("?product=organization", "/somewhere-else"),
            ("?product=organization", "/holdings/acme/administration"),
            (
                "?product=organization",
                "/holdings/acme/administration/technology/organization/position/pos-1/overview",
            ),
            (
                "?product=organization",
                "/holdings/ACME/administration/technology/organization/position/pos-1",
            ),
        ] {
            assert_eq!(
                selection_from_search_path(search, Some(path), host),
                Selection::Invalid("?product="),
                "{search} {path}"
            );
        }
        for path in [
            "/holdings/acme/administration/technology/organization/bogus/rec-1",
            "/holdings/acme/administration/technology/organization/unassigned/rec-1",
            "/holdings/acme/administration/technology/organization/department/dept-1",
            "/holdings/acme/administration/technology/organization/unassigned",
            "/holdings/acme/administration/technology/organization/",
        ] {
            assert_eq!(
                selection_from_search_path("", Some(path), host),
                Selection::None,
                "{path}"
            );
        }
        assert_eq!(
            selection_from_search_path("?product=organization", Some(record), Some("evil.example")),
            Selection::None
        );
        assert_eq!(
            selection_from_search_path("?product=organization", Some("/"), Some("evil.example")),
            Selection::None
        );
    }

    #[test]
    fn selection_from_search_binds_benefits_to_its_own_destination_and_denies_the_rest() {
        let host = Some("acme.jesadakorn.com");
        let base = "/holdings/acme/people-organization/benefits";
        for (search, path) in [
            ("?product=benefits", base),
            ("?product=people", base),
            ("", base),
            ("?product=benefits", "/holdings/acme/people-organization/benefits/plans"),
            (
                "?product=benefits",
                "/holdings/acme/people-organization/benefits/mine",
            ),
            (
                "?product=benefits",
                "/holdings/acme/people-organization/benefits/enrollments",
            ),
            (
                "?product=benefits",
                "/holdings/acme/people-organization/benefits/benefit-1/overview",
            ),
            (
                "?product=benefits",
                "/holdings/acme/people-organization/benefits/records/benefit_plan/plan-1/overview",
            ),
            (
                "?product=benefits",
                "/holdings/acme/@record/people-organization/benefits",
            ),
            (
                "?product=benefits",
                "/holdings/acme/branches/main/people-organization/benefits",
            ),
            (
                "?product=benefits&recordSection=overview",
                "/holdings/acme/people-organization/benefits",
            ),
            ("?product=benefits", "/"),
            ("?product=benefits", ""),
            ("?product=benefits&recordSection=overview", "/"),
            ("?product=benefits&company=other", "/"),
        ] {
            assert_eq!(
                selection_from_search_path(search, Some(path), host),
                Selection::Product(Product::People),
                "{search:?} {path:?}"
            );
        }
        for (search, path) in [
            ("?product=benefits&recordSection=history", "/"),
            ("?product=benefits&recordSection=history", ""),
            ("?product=benefits&product=benefits", "/"),
            ("?product=benefits&prod%75ct=benefits", "/"),
            ("?product", "/"),
            ("?product=Benefits", "/"),
            ("?product=benefits%20", "/"),
            ("?product=benefits", "/product-entry"),
            (
                "?product=benefits",
                "/holdings/acme/people-organization/benefits/plans/extra",
            ),
            (
                "?product=benefits",
                "/holdings/acme/people-organization/benefits/benefit-1/history",
            ),
            (
                "?product=benefits",
                "/holdings/acme/people-organization/benefits/mine/extra",
            ),
            (
                "?product=benefits&recordSection=history",
                "/holdings/acme/people-organization/benefits",
            ),
            ("?product=benefits", "/holdings/acme/leave"),
            ("?product=finance", "/holdings/acme/people-organization/benefits"),
            ("?product=Benefits", "/holdings/acme/people-organization/benefits"),
            ("?product=benefitss", "/holdings/acme/people-organization/benefits"),
            ("?product=bogus", "/holdings/acme/people-organization/benefits"),
            (
                "?product=benefits&product=people",
                "/holdings/acme/people-organization/benefits",
            ),
            (
                "?product=benefits&prod%75ct=people",
                "/holdings/acme/people-organization/benefits",
            ),
            ("?product", "/holdings/acme/people-organization/benefits"),
            (
                "?product=benefits",
                "/holdings/acme/people-organization/benefits/",
            ),
        ] {
            assert_eq!(
                selection_from_search_path(search, Some(path), host),
                Selection::Invalid("?product="),
                "{search:?} {path:?}"
            );
        }
        assert_eq!(
            selection_from_search_path(
                "?product=benefits",
                Some("/holdings/acme/people-organization/benefits"),
                Some("evil.example")
            ),
            Selection::None
        );
        assert_eq!(
            selection_from_search_path("?product=benefits", Some("/"), Some("evil.example")),
            Selection::None
        );
        assert_eq!(
            product_from_search("?product=benefits"),
            Some(Product::People)
        );
        assert_eq!(Product::from_slug("benefits"), None);
        assert_eq!(product_from_search("?product=benefit"), None);
        assert_eq!(product_from_search("?product=benefits%20"), None);
    }

    #[test]
    fn sales_marketing_links_select_sales_owner() {
        let host = Some("acme.jesadakorn.com");
        let foreign = Some("evil.example");
        let record = "/holdings/acme/@record/customers-sales/marketing/records/marketing_campaign_sources/camp-1/overview";
        for path in [
            "/holdings/acme/@record/customers-sales/marketing/records/marketing_campaign_sources/camp-1/overview",
            "/holdings/acme/@record/customers-sales/marketing/records/marketing_campaign_sources/camp-1",
            "/holdings/acme/branches/main/@record/customers-sales/marketing/records/marketing_campaign_sources/camp-1/overview",
            "/holdings/acme/departments/ops/@record/customers-sales/marketing/records/marketing_campaign_sources/camp-1/overview",
            "/holdings/acme/branches/main/departments/ops/@record/customers-sales/marketing/records/marketing_campaign_sources/camp-1/overview",
        ] {
            assert_eq!(
                selection_from_search_path("", Some(path), host),
                Selection::Product(Product::Sales),
                "{path}"
            );
            assert_eq!(
                selection_from_search_path("?product=sales", Some(path), host),
                Selection::Product(Product::Sales),
                "{path}"
            );
            assert_eq!(
                selection_from_search_path("?product=finance", Some(path), host),
                Selection::Invalid("?product="),
                "{path}"
            );
            assert_eq!(
                selection_from_search_path("?product=marketing", Some(path), host),
                Selection::Product(Product::Sales),
                "{path}"
            );
            assert_eq!(
                selection_from_search_path("", Some(path), foreign),
                Selection::None,
                "{path}"
            );
        }
        for search in [
            "?source=form",
            "?%73ource=form",
            "?source%20=form",
            "?source+=form",
            "?source=Spring+launch",
            "?source=Spring%20launch",
            "?tab=activity&x=1",
        ] {
            assert_eq!(
                selection_from_search_path(search, Some(record), host),
                Selection::Product(Product::Sales),
                "{search}"
            );
        }
        assert_eq!(
            selection_from_search_path(&format!("?source={}", "s".repeat(180)), Some(record), host),
            Selection::Product(Product::Sales)
        );
        assert_eq!(
            selection_from_search_path(&format!("?source={}", "s".repeat(181)), Some(record), host),
            Selection::None
        );
        assert_eq!(
            selection_from_search_path(
                "",
                Some(&format!(
                    "/holdings/acme/@record/customers-sales/marketing/records/marketing_campaign_sources/{}/overview",
                    "x".repeat(201)
                )),
                host
            ),
            Selection::None
        );
        for path in [
            "/holdings/acme/customers-sales/marketing",
            "/holdings/acme/branches/main/customers-sales/marketing",
            "/holdings/acme/departments/ops/customers-sales/marketing",
            "/holdings/acme/branches/main/departments/ops/customers-sales/marketing",
        ] {
            for search in ["", "?product=sales", "?product=marketing"] {
                assert_eq!(
                    selection_from_search_path(search, Some(path), host),
                    Selection::Product(Product::Sales),
                    "{search} {path}"
                );
            }
            assert_eq!(
                selection_from_search_path("?product=finance", Some(path), host),
                Selection::Invalid("?product="),
                "{path}"
            );
            assert_eq!(
                selection_from_search_path("?product=marketing", Some(path), foreign),
                Selection::None,
                "{path}"
            );
        }
        for prefix in ["/dom", "/blitz"] {
            for scope in ["", "/branches/main", "/departments/ops"] {
                let path = format!("{prefix}/holdings/acme{scope}/customers-sales/marketing");
                for search in ["", "?product=sales", "?product=marketing"] {
                    assert_eq!(
                        selection_from_search_path(search, Some(&path), host),
                        Selection::Product(Product::Sales),
                        "{search} {path}"
                    );
                }
                assert_eq!(
                    selection_from_search_path("?product=finance", Some(&path), host),
                    Selection::Invalid("?product="),
                    "{path}"
                );
                let candidate = format!("{path}/cand-1/overview");
                assert_eq!(
                    selection_from_search_path("?product=sales", Some(&candidate), host),
                    Selection::Product(Product::Sales),
                    "{candidate}"
                );
                assert_eq!(
                    selection_from_search_path("?product=marketing", Some(&candidate), host),
                    Selection::Invalid("?product="),
                    "{candidate}"
                );
                assert_eq!(
                    selection_from_search_path("", Some(&candidate), host),
                    Selection::None,
                    "{candidate}"
                );
            }
            let doubled = format!("{prefix}{prefix}/holdings/acme/customers-sales/marketing");
            assert_eq!(
                selection_from_search_path("", Some(&doubled), host),
                Selection::None,
                "{doubled}"
            );
        }
        assert_eq!(
            selection_from_search_path(
                "",
                Some("/dombook/holdings/acme/customers-sales/marketing"),
                host
            ),
            Selection::None
        );
        for path in ["/", ""] {
            assert_eq!(
                selection_from_search_path("?product=marketing", Some(path), host),
                Selection::Product(Product::Sales),
                "{path}"
            );
        }
        assert_eq!(
            selection_from_search_path("?product=marketing", Some("/"), foreign),
            Selection::None
        );
        for path in [
            "/holdings/acme/customers-sales/marketing/cand-1/overview",
            "/holdings/acme/customers-sales/sales/reports",
            "/product-entry",
        ] {
            assert_eq!(
                selection_from_search_path("?product=marketing", Some(path), host),
                Selection::Invalid("?product="),
                "{path}"
            );
        }
        assert_eq!(
            selection_from_search_path(
                "",
                Some("/holdings/acme/@record/customers-sales/marketing"),
                host
            ),
            Selection::None
        );
        for (search, path) in [
            ("", "/holdings/acme/customers-sales/marketing/cand-1"),
            ("", "/holdings/acme/customers-sales/marketing/cand-1/overview"),
            ("", "/holdings/acme/@record/customers-sales/marketing/cand-1/overview"),
            ("", "/holdings/acme/customers-sales/marketing/records/marketing_campaign_sources/camp-1/overview"),
            ("", "/holdings/acme/customers-sales/marketing/records/marketing_campaign_sources/camp-1"),
            ("", "/holdings/acme/@record/customers-sales/marketing/records/marketing_campaign_sources/camp-1/history"),
            ("", "/holdings/acme/@record/customers-sales/marketing/records/marketing_campaign_sources/camp-1/bogus"),
            ("", "/holdings/acme/@record/customers-sales/marketing/records/marketing_campaign_sources/camp-1/Overview"),
            ("", "/holdings/acme/@record/customers-sales/marketing/records/marketing_campaign_sources"),
            ("", "/holdings/acme/@record/customers-sales/marketing/records/marketing_campaign_sources/"),
            ("", "/holdings/acme/@record/customers-sales/marketing/records/marketing_campaign_sources/camp-1/overview/extra"),
            ("", "/holdings/acme/@record/customers-sales/marketing/records/marketing_campaign_sources//overview"),
            ("", "/holdings/acme/@record/customers-sales/marketing/records/marketing_campaign_sources/has space/overview"),
            ("", "/holdings/acme/@record/customers-sales/marketing/records/marketing_campaign_sources/camp%2D1/overview"),
            ("", "/holdings/acme/@record/customers-sales/marketing/records/marketing_campaign_sources/cand\\1/overview"),
            ("", "/holdings/acme/bogus/@record/customers-sales/marketing/records/marketing_campaign_sources/camp-1/overview"),
            ("", "/holdings/ACME/@record/customers-sales/marketing/records/marketing_campaign_sources/camp-1/overview"),
            ("?recordSection=overview", record),
            ("?%72ecordSection=history", record),
            ("#recordSection=history", record),
            ("?%zz=1", record),
            ("?source=a&source=b", record),
            ("?SOURCE=form", record),
            ("?source=a&%73ource=b", record),
            ("?source=%01", record),
            ("?source=%zz", record),
            ("?source=%2", record),
            ("?%zz=form", record),
        ] {
            assert_eq!(
                selection_from_search_path(search, Some(path), host),
                Selection::None,
                "{search} {path}"
            );
        }
        assert_eq!(Product::from_section("marketing"), Some(Product::Sales));
        assert_eq!(product_from_search("?product=marketing"), Some(Product::Sales));
        for search in [
            "?product=Marketing",
            "?product=marketing_campaign_sources",
            "?product=marketing&product=marketing",
            "?product=",
            "?product",
        ] {
            assert_eq!(product_from_search(search), None, "{search}");
        }
    }

    #[test]
    fn operations_section_selects_admin_bare_query_and_denies_the_rest() {
        let host = Some("acme.jesadakorn.com");
        assert_eq!(Product::from_section("operations"), Some(Product::Admin));
        assert_eq!(Product::from_slug("operations"), Some(Product::Operations));
        for search in [
            "?product=operations",
            "?product=%6fperations",
            "?product=operations&company=erpx&role=platform_admin",
        ] {
            assert_eq!(
                product_from_search(search),
                Some(Product::Admin),
                "{search:?}"
            );
        }
        for path in ["/", "/product-entry"] {
            assert_eq!(
                selection_from_search_path("?product=operations", Some(path), host),
                Selection::Product(Product::Admin),
                "{path}"
            );
        }
        assert_eq!(
            selection_from_search_path(
                "?product=operations",
                Some("/"),
                Some("evil.example")
            ),
            Selection::None
        );
        for search in [
            "?product=Operations",
            "?product=OPERATIONS",
            "?product=operation",
            "?product=operations%20",
            "?product=operations&product=finance",
            "?product=operations&product=operations",
            "?product",
            "?product=",
        ] {
            assert_eq!(product_from_search(search), None, "{search:?}");
            assert_eq!(
                selection_from_search_path(search, Some("/"), host),
                Selection::Invalid("?product="),
                "{search:?}"
            );
        }
        for path in [
            "/holdings/acme/projects-routines/operations",
            "/holdings/erpx/projects-routines/operations",
            "/nowhere",
        ] {
            assert_eq!(
                selection_from_search_path("?product=operations", Some(path), host),
                Selection::Invalid("?product="),
                "{path}"
            );
        }
    }

    #[test]
    fn operations_product_mounts_on_holding_deep_links_only() {
        let host = Some("acme.jesadakorn.com");
        assert_eq!(Product::Operations.slug(), "operations");
        assert_eq!(Product::Operations.prefix(), "OPERATIONS");
        assert_eq!(Product::from_slug("operations"), Some(Product::Operations));
        assert_eq!(product_from_saved("operations\n"), Some(Product::Operations));
        assert_eq!(
            product_from_search("?product=operations"),
            Some(Product::Admin)
        );
        for path in [
            "/holdings/acme/operations",
            "/holdings/acme/operations/",
            "/holdings/acme/operations/escalations",
            "/holdings/acme/operations/escalations/",
            "/holdings/acme/operations/escalations/exc-1",
            "/holdings/acme/operations/exc-1",
            "/holdings/acme/@record/operations",
            "/holdings/acme/@record/operations/escalations/exc-1",
            "/dom/holdings/acme/operations",
            "/blitz/holdings/acme/operations/escalations/exc-1",
        ] {
            assert_eq!(
                selection_from_search_path("", Some(path), host),
                Selection::Product(Product::Operations),
                "{path}"
            );
            assert_eq!(
                selection_from_search_path("?product=operations", Some(path), host),
                Selection::Product(Product::Operations),
                "{path}"
            );
        }
        assert_eq!(
            selection_from_search_path(
                "?product=finance",
                Some("/holdings/acme/operations"),
                host
            ),
            Selection::Invalid("?product=")
        );
        for path in [
            "/holdings/acme/operations/exc-1/extra",
            "/holdings/acme/operationsx",
            "/holdings/acme/projects-routines/operations",
            "/holdings/ACME/operations",
            "/holdings/acme/erpx-management/operations",
        ] {
            assert_eq!(
                selection_from_search_path("", Some(path), host),
                Selection::None,
                "{path}"
            );
        }
        for host in [Some("northstar.jesadakorn.com"), Some("evil.example"), None] {
            assert_eq!(
                selection_from_search_path("", Some("/holdings/acme/operations"), host),
                Selection::None,
                "{host:?}"
            );
        }
        assert_eq!(
            selection_from_search_path("?product=operations", Some("/"), host),
            Selection::Product(Product::Admin)
        );
    }

    #[test]
    fn supply_purchasing_mounts_on_holding_deep_links_only() {
        let host = Some("acme.jesadakorn.com");
        for path in [
            "/holdings/acme/purchasing/orders",
            "/holdings/acme/purchasing/orders/po-1",
            "/holdings/acme/purchasing/orders/po-1/overview",
            "/holdings/acme/@record/purchasing/orders",
            "/holdings/acme/@record/purchasing/orders/po-1/overview",
            "/holdings/acme/purchasing/requisitions/req-1/progress",
            "/holdings/acme/@record/purchasing/requisitions/req-1/progress",
            "/dom/holdings/acme/purchasing/orders/po-1",
            "/blitz/holdings/acme/purchasing/orders/po-1/overview",
            "/dom/holdings/acme/@record/purchasing/requisitions/req-1/progress",
            "/blitz/holdings/acme/@record/purchasing/orders",
        ] {
            assert_eq!(
                selection_from_search_path("", Some(path), host),
                Selection::Product(Product::Supply),
                "{path}"
            );
        }
        assert_eq!(
            selection_from_search_path(
                "?product=supply",
                Some("/blitz/holdings/acme/purchasing/requisitions/req-1/progress"),
                host
            ),
            Selection::Product(Product::Supply)
        );
        assert_eq!(
            selection_from_search_path(
                "?recordSection=overview",
                Some("/dom/holdings/acme/purchasing/orders/po-1"),
                host
            ),
            Selection::Product(Product::Supply)
        );
        assert_eq!(
            selection_from_search_path(
                "?product=finance",
                Some("/holdings/acme/purchasing/orders/po-1"),
                host
            ),
            Selection::Invalid("?product=")
        );
        for path in [
            "/holdings/other/purchasing/orders/po-1",
            "/holdings/ACME/purchasing/orders/po-1",
            "/holdings/acme/purchasing/orders/",
            "/holdings/acme/purchasing/orders/po 1",
            "/holdings/acme/purchasing/orders/po-1/bogus",
            "/holdings/acme/purchasing/orders/po-1/overview/extra",
            "/holdings/acme/@record/@record/purchasing/orders/po-1",
            "/holdings/acme/purchasing/requisitions/req-1",
            "/holdings/acme/purchasing/requisitions/req-1/summary",
            "/holdings/acme/purchasing/requisitions/req 1/progress",
            "/dom/dom/holdings/acme/purchasing/orders/po-1",
            "/dom/blitz/holdings/acme/purchasing/orders/po-1",
            "/blitz/dom/holdings/acme/purchasing/requisitions/req-1/progress",
            "/blitz/blitz/holdings/acme/purchasing/orders",
        ] {
            assert_eq!(
                selection_from_search_path("", Some(path), host),
                Selection::None,
                "{path}"
            );
        }
        for search in [
            "?recordSection=history",
            "?section=overview&recordSection=overview",
            "?section=history",
            "?RECORDSECTION=overview",
            "?recordSection%20=overview",
            "?x=1;recordSection=history",
            "?x=1;SECTION=history",
        ] {
            assert_eq!(
                selection_from_search_path(
                    search,
                    Some("/dom/holdings/acme/purchasing/orders/po-1"),
                    host
                ),
                Selection::None,
                "{search}"
            );
            assert_eq!(
                selection_from_search_path(
                    search,
                    Some("/holdings/acme/purchasing/requisitions/req-1/progress"),
                    host
                ),
                Selection::None,
                "{search}"
            );
        }
        for bad_host in [Some("northstar.jesadakorn.com"), Some("evil.example"), None] {
            assert_eq!(
                selection_from_search_path(
                    "",
                    Some("/dom/holdings/acme/purchasing/orders/po-1"),
                    bad_host
                ),
                Selection::None,
                "{bad_host:?}"
            );
        }
    }

    #[test]
    fn finance_reports_mounts_on_holding_deep_links_only() {
        let host = Some("acme.jesadakorn.com");
        for path in [
            "/holdings/acme/finance/reports",
            "/holdings/acme/@record/finance/reports",
            "/holdings/acme/finance/reports/company",
            "/holdings/acme/branches/bangkok/finance/reports",
            "/holdings/acme/departments/sales/finance/reports",
            "/holdings/acme/branches/bangkok/departments/sales/finance/reports",
            "/holdings/acme/branches/bangkok/@record/finance/reports",
            "/holdings/acme/departments/sales/@record/finance/reports",
            "/holdings/acme/branches/bangkok/departments/sales/@record/finance/reports",
            "/holdings/acme/branches/bangkok/finance/reports/company",
            "/holdings/acme/branches/bangkok/departments/sales/@record/finance/reports/company",
            "/dom/holdings/acme/finance/reports",
            "/dom/holdings/acme/@record/finance/reports",
            "/dom/holdings/acme/branches/bangkok/finance/reports",
            "/blitz/holdings/acme/finance/reports",
            "/blitz/holdings/acme/@record/finance/reports",
            "/blitz/holdings/acme/departments/sales/finance/reports/company",
        ] {
            assert_eq!(
                selection_from_search_path("", Some(path), host),
                Selection::Product(Product::Finance),
                "{path}"
            );
        }
        for search in ["?chart=chart-1", "?tab=rows"] {
            assert_eq!(
                selection_from_search_path(
                    search,
                    Some("/holdings/acme/finance/reports"),
                    host
                ),
                Selection::Product(Product::Finance),
                "{search}"
            );
            assert_eq!(
                selection_from_search_path(
                    search,
                    Some("/blitz/holdings/acme/@record/finance/reports"),
                    host
                ),
                Selection::Product(Product::Finance),
                "{search}"
            );
            assert_eq!(
                selection_from_search_path(
                    search,
                    Some("/holdings/acme/branches/bangkok/departments/sales/@record/finance/reports/company"),
                    host
                ),
                Selection::Product(Product::Finance),
                "{search}"
            );
        }
        assert_eq!(
            selection_from_search_path(
                "?product=finance",
                Some("/blitz/holdings/acme/finance/reports"),
                host
            ),
            Selection::Product(Product::Finance)
        );
        assert_eq!(
            selection_from_search_path(
                "?product=sales",
                Some("/holdings/acme/finance/reports"),
                host
            ),
            Selection::Invalid("?product=")
        );
        assert_eq!(
            selection_from_search_path(
                "?product=supply",
                Some("/dom/holdings/acme/@record/finance/reports"),
                host
            ),
            Selection::Invalid("?product=")
        );
        for path in [
            "/holdings/other/finance/reports",
            "/holdings/other/@record/finance/reports",
            "/holdings/ACME/finance/reports",
            "/holdings/acme/finance/reports/group",
            "/holdings/acme/finance/reports/",
            "/holdings/acme/finance/report",
            "/holdings/acme/finance/reports/extra",
            "/holdings/acme/finance/reports/company/extra",
            "/holdings/acme/@record/@record/finance/reports",
            "/holdings/acme/branches//finance/reports",
            "/holdings/acme/branches/../finance/reports",
            "/holdings/acme/departments//finance/reports",
            "/holdings/acme/branches/bangkok/departments//finance/reports",
            "/holdings/acme/branches/bangkok/@record/@record/finance/reports",
            "/holdings/acme/branches/Bangkok/finance/reports",
            "/holdings/acme/branches/bangkok.v2/finance/reports",
            "/holdings/acme/departments/Sales/finance/reports",
            "/holdings/acme/branches/bangkok/departments/sales.v2/finance/reports",
            "/holdings/acme/branches/bangkok/finance/reports/group",
            "/holdings/acme/branches/bangkok/finance/reports/company/extra",
            "/holdings/acme/departments/sales/finance/reports/",
            "/holdings/other/branches/bangkok/finance/reports",
            "/holdings//finance/reports",
            "/finance/acme/reports",
            "/finance/reports",
            "/dom/dom/holdings/acme/finance/reports",
            "/dom/blitz/holdings/acme/finance/reports",
            "/blitz/dom/holdings/acme/@record/finance/reports",
            "/blitz/blitz/holdings/acme/finance/reports",
        ] {
            assert_eq!(
                selection_from_search_path("", Some(path), host),
                Selection::None,
                "{path}"
            );
        }
        for search in [
            "?recordSection=overview",
            "?recordSection=",
            "?recordSection=overview&recordSection=overview",
            "?chart=chart-1&recordSection=overview",
            "?%72ecordSection=overview",
            "?RECORDSECTION=overview",
            "?recordSection%20=overview",
            "?x=1;recordSection=history",
            "?tab=rows#recordSection=history",
        ] {
            assert_eq!(
                selection_from_search_path(
                    search,
                    Some("/holdings/acme/finance/reports"),
                    host
                ),
                Selection::None,
                "{search}"
            );
            assert_eq!(
                selection_from_search_path(
                    search,
                    Some("/blitz/holdings/acme/finance/reports"),
                    host
                ),
                Selection::None,
                "{search}"
            );
            assert_eq!(
                selection_from_search_path(
                    search,
                    Some("/holdings/acme/branches/bangkok/finance/reports/company"),
                    host
                ),
                Selection::None,
                "{search}"
            );
        }
        for bad_host in [Some("northstar.jesadakorn.com"), Some("evil.example"), None] {
            assert_eq!(
                selection_from_search_path(
                    "",
                    Some("/dom/holdings/acme/finance/reports"),
                    bad_host
                ),
                Selection::None,
                "{bad_host:?}"
            );
        }
    }

    #[test]
    fn product_from_search_accepts_manage_erpx_as_admin_section() {
        assert_eq!(Product::from_section("manage_erpx"), Some(Product::Admin));
        assert_eq!(Product::from_slug("manage_erpx"), None);
        for search in [
            "?product=manage_erpx",
            "?product=%6Danage_erpx",
            "?product=manage_erpx&company=erpx&role=platform_admin",
        ] {
            assert_eq!(
                product_from_search(search),
                Some(Product::Admin),
                "{search:?}"
            );
        }
        for search in [
            "?product=Manage_Erpx",
            "?product=MANAGE_ERPX",
            "?product=manage-erpx",
            "?product=manage_erpxx",
            "?product=xmanage_erpx",
            "?product=manage_erpx%20",
            "?product=manage_erpx&product=manage_erpx",
        ] {
            assert_eq!(product_from_search(search), None, "{search:?}");
        }
        assert_eq!(product_from_search("?product=admin"), Some(Product::Admin));
    }

    #[test]
    fn backup_recovery_selects_admin_only_on_supported_entries() {
        assert_eq!(Product::from_section("backup_recovery"), Some(Product::Admin));
        assert_eq!(Product::from_slug("backup_recovery"), None);
        assert_eq!(
            section_route(Product::Admin, "backup_recovery"),
            Some("/?product=backup_recovery".to_owned())
        );
        for search in [
            "?product=backup_recovery",
            "?product=%62ackup_recovery",
            "?product=backup_recovery&tab=health",
        ] {
            assert_eq!(
                product_from_search(search),
                Some(Product::Admin),
                "{search:?}"
            );
        }
        for search in [
            "?product=Backup_Recovery",
            "?product=backup-recovery",
            "?product=backup_recoveryx",
            "?product=backup_recovery&product=backup_recovery",
            "?product",
            "?product=",
        ] {
            assert_eq!(product_from_search(search), None, "{search:?}");
        }
        let host = Some("admin.jesadakorn.com");
        for path in ["/", "/product-entry", "/dom", "/blitz/product-entry"] {
            assert_eq!(
                selection_from_search_path("?product=backup_recovery", Some(path), host),
                Selection::Product(Product::Admin),
                "{path}"
            );
        }
        let backup = "/holdings/erpx/erpx-management/backup-recovery";
        for path in [backup, "/holdings/erpx/erpx-management/backup-recovery/"] {
            for search in ["", "?product=backup_recovery"] {
                assert_eq!(
                    selection_from_search_path(search, Some(path), host),
                    Selection::Product(Product::Admin),
                    "{search:?} {path}"
                );
            }
        }
        for (search, path) in [
            ("", "/holdings/acme/erpx-management/backup-recovery"),
            (
                "",
                "/holdings/erpx/branches/main/erpx-management/backup-recovery",
            ),
            ("", "/holdings/erpx/erpx-management/backup-recovery/records/r-1"),
            ("?product=backup_recovery", "/nowhere"),
            (
                "?product=backup_recovery",
                "/holdings/erpx/erpx-management/operations",
            ),
            (
                "?product=backup_recovery&product=backup_recovery",
                backup,
            ),
            ("?product=backup-recovery", backup),
            ("?product=finance", backup),
        ] {
            let expected = if search.contains("backup_recovery")
                || search.contains("backup-recovery")
                || search.contains("finance")
            {
                Selection::Invalid("?product=")
            } else {
                Selection::None
            };
            assert_eq!(
                selection_from_search_path(search, Some(path), host),
                expected,
                "{search:?} {path}"
            );
        }
        assert_eq!(
            selection_from_search_path("?product=backup_recovery", Some(backup), Some("evil.example")),
            Selection::None
        );
        assert_eq!(
            selection_from_search_path("", Some(backup), Some("evil.example")),
            Selection::None
        );
    }

    #[test]
    fn selection_from_search_opens_manage_erpx_for_admin_on_entitled_hosts() {
        for host in [Some("acme.jesadakorn.com"), Some("admin.jesadakorn.com")] {
            assert_eq!(
                selection_from_search_path("?product=manage_erpx", Some("/"), host),
                Selection::Product(Product::Admin)
            );
            assert_eq!(
                selection_from_search_path("?product=admin", Some("/"), host),
                Selection::Product(Product::Admin)
            );
        }
        let manage = "/holdings/erpx/erpx-management";
        for host in [Some("acme.jesadakorn.com"), Some("admin.jesadakorn.com")] {
            assert_eq!(
                selection_from_search_path("?product=manage_erpx", Some(manage), host),
                Selection::Product(Product::Admin)
            );
            assert_eq!(
                selection_from_search_path("?product=admin", Some(manage), host),
                Selection::Product(Product::Admin)
            );
            assert_eq!(
                selection_from_search_path("", Some(manage), host),
                Selection::Product(Product::Admin)
            );
            assert_eq!(
                selection_from_search_path("?product=finance", Some(manage), host),
                Selection::Invalid("?product=")
            );
            assert_eq!(
                selection_from_search_path("", Some("/holdings/acme/erpx-management"), host),
                Selection::None
            );
            assert_eq!(
                selection_from_search_path("", Some("/holdings/erpx/erpx-management/"), host),
                Selection::None
            );
            assert_eq!(
                selection_from_search_path(
                    "",
                    Some("/holdings/erpx/erpx-management/executive"),
                    host
                ),
                Selection::None
            );
            let operations = "/holdings/erpx/erpx-management/operations";
            for search in [
                "",
                "?product=manage_erpx",
                "?product=operations",
                "?product=operations&company=erpx&role=platform_admin",
            ] {
                assert_eq!(
                    selection_from_search_path(search, Some(operations), host),
                    Selection::Product(Product::Admin),
                    "{search:?}"
                );
            }
            assert_eq!(
                selection_from_search_path("?product=finance", Some(operations), host),
                Selection::Invalid("?product=")
            );
            assert_eq!(
                selection_from_search_path("?product=operations", Some(manage), host),
                Selection::Invalid("?product=")
            );
            assert_eq!(
                selection_from_search_path(
                    "?product=operations&product=operations",
                    Some(operations),
                    host
                ),
                Selection::Invalid("?product=")
            );
            for path in [
                "/holdings/acme/erpx-management/operations",
                "/holdings/erpx/erpx-management/operations/",
                "/holdings/erpx/erpx-management/operations/records/r-1",
            ] {
                assert_eq!(
                    selection_from_search_path("", Some(path), host),
                    Selection::None,
                    "{path}"
                );
                assert_eq!(
                    selection_from_search_path("?product=operations", Some(path), host),
                    Selection::Invalid("?product="),
                    "{path}"
                );
            }
        }
        assert_eq!(
            selection_from_search_path(
                "?product=operations",
                Some("/holdings/erpx/erpx-management/operations"),
                Some("evil.example")
            ),
            Selection::None
        );
        assert_eq!(
            selection_from_search_path("?product=manage_erpx", Some("/"), Some("evil.example")),
            Selection::None
        );
        assert_eq!(
            selection_from_search_path("?product=manage_erpx", Some(manage), Some("evil.example")),
            Selection::None
        );
        for search in [
            "?product=manage_erpx&product=manage_erpx",
            "?product=manage-erpx",
            "?product=Manage_Erpx",
            "?product",
            "?product=",
        ] {
            assert_eq!(
                selection_from_search_path(search, Some("/"), Some("acme.jesadakorn.com")),
                Selection::Invalid("?product="),
                "{search:?}"
            );
        }
    }

    #[test]
    fn percent_decoding_rejects_truncated_partial_and_alias_encodings() {
        for search in [
            "?product=%2",
            "?product=%",
            "?product=finance%2",
            "?product=%70os%2",
            "?product=%C3",
            "?product=%E2%82",
            "?product=%C0%AF",
            "?product=%ED%A0%80",
            "?product=%zz",
        ] {
            assert_eq!(product_from_search(search), None, "{search:?}");
        }
        assert_eq!(product_from_search("?product=%70os"), Some(Product::Pos));
        assert!(!launcher_open_from_search("?launcher=%2"));
        assert!(!launcher_open_from_search("?launcher=%C3"));
        assert!(launcher_open_from_search("?launcher=%6Fpen"));
        for search in [
            "?catalog_manifest=%2",
            "?catalog_manifest=%C3",
            "?catalog_manifest=%E2%82",
            "?catalog_manifest=%C0%AF",
        ] {
            assert_eq!(catalog_from_search(search), (None, None, None), "{search:?}");
        }
        assert_eq!(
            catalog_from_search("?catalog_manifest=%7B%7D"),
            (None, Some("{}".to_owned()), None)
        );
        assert_eq!(reset_link_from("?token=%2", ""), (None, true));
        assert_eq!(reset_link_from("?token=%C3", ""), (None, true));
        assert_eq!(
            reset_link_from("?token=abc", ""),
            (Some("abc".to_owned()), false)
        );
    }

    #[test]
    fn live_launch_stamped_context_round_trips_with_selected_context() {
        let live = erpx_client::Context::new("co-acme", "0000users", 4, 3, None, None)
            .expect("context")
            .with_module("pos")
            .with_destination("pos")
            .with_proof("proof-1");
        let selected = erpx_client::Context::new(
            "co-acme",
            "0000users",
            4,
            2,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        let resolved = resolve_context(Some(live.clone()), Some(selected.clone()), false)
            .expect("resolved")
            .expect("resolved");
        assert_eq!(resolved.assignment_version(), 3);
        assert_eq!(resolved.branch(), Some("main"));
        assert_eq!(resolved.department(), Some("ops"));
        assert_eq!(resolved.module(), Some("pos"));
        assert_eq!(resolved.destination(), Some("pos"));
        assert_eq!(resolved.proof(), Some("proof-1"));
        assert_eq!(
            resolved,
            erpx_client::Context::new(
                "co-acme",
                "0000users",
                4,
                3,
                Some("main".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("context")
            .with_module("pos")
            .with_destination("pos")
            .with_proof("proof-1")
        );
        let bare_live =
            erpx_client::Context::new("co-acme", "0000users", 4, 3, None, None).expect("context");
        let stamped_selected = selected
            .clone()
            .with_module("pos")
            .with_destination("pos")
            .with_proof("proof-1");
        let filled = resolve_context(Some(bare_live), Some(stamped_selected), false)
            .expect("resolved")
            .expect("resolved");
        assert_eq!(filled.branch(), Some("main"));
        assert_eq!(filled.department(), Some("ops"));
        assert_eq!(filled.module(), Some("pos"));
        assert_eq!(filled.destination(), Some("pos"));
        assert_eq!(filled.proof(), Some("proof-1"));
        let contested = selected.with_module("crm");
        assert_eq!(
            resolve_context(Some(live), Some(contested), false),
            Err(())
        );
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
    fn slug_for_host_maps_browser_loopback_registered_holdings() {
        assert_eq!(slug_for_host("acme.erpxbrowser.test:3102"), Some("acme"));
        assert_eq!(
            slug_for_host("northstar.erpxbrowser.test:3102"),
            Some("northstar")
        );
        assert_eq!(slug_for_host("admin.erpxbrowser.test:3102"), Some("erpx"));
        assert_eq!(slug_for_host("ACME.ERPXBROWSER.TEST:3102"), Some("acme"));
    }

    #[test]
    fn slug_for_host_rejects_unregistered_browser_loopback_hosts() {
        assert_eq!(slug_for_host("account.erpxbrowser.test:3102"), None);
        assert_eq!(slug_for_host("evil.erpxbrowser.test:3102"), None);
        assert_eq!(slug_for_host("ezze-dev.erpxbrowser.test:3102"), None);
        assert_eq!(slug_for_host("acme.erpxbrowser.test"), None);
        assert_eq!(slug_for_host("acme.erpxbrowser.test:3103"), None);
        assert_eq!(slug_for_host("acme.erpxbrowser.test:3104"), None);
        assert_eq!(slug_for_host("acme.erpxbrowser.test:443"), None);
    }

    #[test]
    fn host_from_parts_preserves_only_the_browser_test_port() {
        let slug = |host: &str, hostname: &str| {
            slug_for_host(
                &host_from_parts(Some(host.to_owned()), Some(hostname.to_owned())).unwrap(),
            )
        };
        assert_eq!(
            slug("acme.erpxbrowser.test:3102", "acme.erpxbrowser.test"),
            Some("acme")
        );
        assert_eq!(
            slug("northstar.erpxbrowser.test:3102", "northstar.erpxbrowser.test"),
            Some("northstar")
        );
        assert_eq!(
            slug("admin.erpxbrowser.test:3102", "admin.erpxbrowser.test"),
            Some("erpx")
        );
        assert_eq!(slug("acme.erpxbrowser.test", "acme.erpxbrowser.test"), None);
        assert_eq!(
            slug("acme.erpxbrowser.test:3103", "acme.erpxbrowser.test"),
            None
        );
        assert_eq!(
            slug("account.erpxbrowser.test:3102", "account.erpxbrowser.test"),
            None
        );
        assert_eq!(slug("acme.jesadakorn.com", "acme.jesadakorn.com"), Some("acme"));
        assert_eq!(
            slug("acme.jesadakorn.com:8443", "acme.jesadakorn.com"),
            Some("acme")
        );
        assert_eq!(slug("127.0.0.1:3100", "127.0.0.1"), Some("local"));
        assert_eq!(slug("localhost:3100", "localhost"), Some("local"));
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
            "acme.erpxbrowser.test:3102",
            "northstar.erpxbrowser.test:3102",
            "admin.erpxbrowser.test:3102",
            "ACME.ERPXBROWSER.TEST:3102",
            "account.erpxbrowser.test:3102",
            "evil.erpxbrowser.test:3102",
            "ezze-dev.erpxbrowser.test:3102",
            "acme.erpxbrowser.test",
            "acme.erpxbrowser.test:3103",
            "acme.erpxbrowser.test:3104",
            "acme.erpxbrowser.test:443",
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
        assert_eq!(
            recovery_route_from_path("/front-access/reset-password"),
            Some(RecoveryRoute::Reset)
        );
        for path in [
            "",
            "/",
            "/forgot-password/",
            "/reset-password/extra",
            "//reset-password",
            "/Forgot-Password",
            "/front-access/reset-password/",
            "/front-access/reset-password-evil",
            "/front-access/reset-password/extra",
            "/front-access/forgot-password",
            "/front-access/%72eset-password",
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
    fn access_reviews_selects_only_the_exact_account_entry() {
        let account = Some("account-dev-erpx.jesadakorn.com");
        for path in ["/access-reviews", "/dom/access-reviews", "/blitz/access-reviews"] {
            assert_eq!(
                super::selection_from_search_path("", Some(path), account),
                Selection::Product(Product::Account)
            );
            assert_eq!(
                super::selection_from_search_path("?product=finance", Some(path), account),
                Selection::Invalid("?product=")
            );
            for host in ["acme.jesadakorn.com", "account-dev-erpx.jesadakorn.com:8443"] {
                assert_eq!(
                    super::selection_from_search_path("", Some(path), Some(host)),
                    Selection::None
                );
            }
        }
        for path in ["/access-reviews/", "/access-reviews/extra", "/dom/blitz/access-reviews"] {
            assert!(!super::account_entry_path(path), "{path}");
        }
    }

    #[test]
    fn account_selection_pins_account_host_and_entry_paths() {
        assert!(super::account_host("account-dev-erpx.jesadakorn.com"));
        assert!(super::account_host("ACCOUNT-DEV-ERPX.JESADAKORN.COM:443"));
        assert!(super::account_host("account.erpxbrowser.test:3102"));
        for host in [
            "acme.jesadakorn.com",
            "account-dev-erpx.jesadakorn.com.",
            "account-dev-erpx.jesadakorn.com:8443",
            "evil-account-dev-erpx.jesadakorn.com",
            "",
        ] {
            assert!(!super::account_host(host), "{host}");
        }
        for path in [
            "/login",
            "/my-profile",
            "/security",
            "/account/launch",
            "/dom/my-access",
            "/blitz/reset-password",
        ] {
            assert!(super::account_entry_path(path), "{path}");
        }
        for path in [
            "/",
            "/legal-portal/continue",
            "/holdings/acme/front",
            "/my-profile/extra",
            "/book/acme",
        ] {
            assert!(!super::account_entry_path(path), "{path}");
        }
        let account_host = Some("account-dev-erpx.jesadakorn.com");
        for path in ["/", "/login", "/my-profile", "/security"] {
            assert_eq!(
                super::selection_from_search_path("", Some(path), account_host),
                Selection::Product(Product::Account),
                "{path}"
            );
        }
        assert_eq!(
            super::selection_from_search_path("?product=account", Some("/login"), account_host),
            Selection::Product(Product::Account)
        );
        assert_eq!(
            super::selection_from_search_path("?product=finance", Some("/login"), account_host),
            Selection::Invalid("?product=")
        );
        assert_eq!(
            super::selection_from_search_path("", Some("/my-profile"), Some("acme.jesadakorn.com")),
            Selection::None
        );
        assert_eq!(
            super::selection_from_search_path(
                "",
                Some("/my-profile"),
                Some("account.erpxbrowser.test:3102")
            ),
            Selection::Product(Product::Account)
        );
        assert_eq!(
            super::selection_from_search_path("", Some("/"), Some("acme.jesadakorn.com")),
            Selection::None
        );
        assert_eq!(Product::Account.slug(), "account");
        assert_eq!(Product::Account.prefix(), "ACCOUNT");
        assert_eq!(Product::from_slug("account"), Some(Product::Account));
        assert_eq!(Product::from_section("account"), None);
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
            account_origin_from("http://account.erpxbrowser.test:3102").as_deref(),
            Some("http://account.erpxbrowser.test:3102")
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
            "http://account.erpxbrowser.test",
            "http://account.erpxbrowser.test:3103",
            "http://acme.erpxbrowser.test:3102",
            "http://evil.erpxbrowser.test:3102",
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
    fn native_reset_link_preserves_argv_query_and_rejects_bad_links() {
        let args = |items: &[&str]| {
            items
                .iter()
                .map(|item| item.to_string())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            reset_link_from_args(&args(&["/reset-password?token=abc"]), None),
            (Some("abc".to_owned()), false)
        );
        assert_eq!(
            recovery_route_from_args(&args(&["/reset-password?token=abc"])),
            Some(RecoveryRoute::Reset)
        );
        assert_eq!(
            reset_link_from_args(&args(&["/front-access/reset-password?token=abc"]), None),
            (Some("abc".to_owned()), false)
        );
        assert_eq!(
            recovery_route_from_args(&args(&["/front-access/reset-password?token=abc"])),
            Some(RecoveryRoute::Reset)
        );
        assert_eq!(
            reset_link_from_args(&args(&["/front-access/reset-password#token=frag"]), None),
            (Some("frag".to_owned()), false)
        );
        assert_eq!(
            reset_link_from_args(
                &args(&["https://account-dev-erpx.jesadakorn.com/front-access/reset-password?token=abc"]),
                None
            ),
            (Some("abc".to_owned()), false)
        );
        assert_eq!(
            reset_link_from_args(
                &args(&["https://evil.example/front-access/reset-password?token=abc"]),
                None
            ),
            (None, true)
        );
        assert_eq!(
            reset_link_from_args(
                &args(&["//evil.example/front-access/reset-password?token=abc"]),
                None
            ),
            (None, true)
        );
        assert_eq!(
            recovery_route_from_args(&args(&["/front-access/reset-password-evil?token=abc"])),
            None
        );
        assert_eq!(
            recovery_route_from_args(&args(&["/front-access/forgot-password"])),
            None
        );
        assert_eq!(
            reset_link_from_args(&args(&["--reset-password?token=abc&error=E"]), None),
            (Some("abc".to_owned()), true)
        );
        assert_eq!(
            reset_link_from_args(
                &args(&["https://account-dev-erpx.jesadakorn.com/reset-password?token=abc"]),
                None
            ),
            (Some("abc".to_owned()), false)
        );
        assert_eq!(
            reset_link_from_args(
                &args(&["http://127.0.0.1:3101/reset-password?token=abc"]),
                None
            ),
            (Some("abc".to_owned()), false)
        );
        for untrusted in [
            "https://evil.example/reset-password?token=abc",
            "//evil.example/reset-password?token=abc",
            "https://user@account-dev-erpx.jesadakorn.com/reset-password?token=abc",
            "http://account-dev-erpx.jesadakorn.com/reset-password?token=abc",
        ] {
            assert_eq!(
                reset_link_from_args(&args(&[untrusted]), None),
                (None, true),
                "{untrusted}"
            );
            assert_eq!(
                recovery_route_from_args(&args(&[untrusted])),
                Some(RecoveryRoute::Reset),
                "{untrusted}"
            );
        }
        assert_eq!(
            reset_link_from_args(&args(&["/reset-password?token=a&token=b"]), None),
            (None, true)
        );
        assert_eq!(
            reset_link_from_args(
                &args(&["/reset-password?token=a", "/reset-password?token=b"]),
                None
            ),
            (None, true)
        );
        assert_eq!(
            reset_link_from_args(&args(&["/reset-password?token=a#token=b"]), None),
            (None, true)
        );
        for malformed in [
            "/reset-password?token=%2",
            "/reset-password?token=%C3",
            "/reset-password?token=%zz",
            "/reset-password?%74oken=%2",
        ] {
            assert_eq!(
                reset_link_from_args(&args(&[malformed]), None),
                (None, true),
                "{malformed}"
            );
        }
        assert_eq!(
            reset_link_from_args(&args(&["/reset-password#token=frag"]), None),
            (Some("frag".to_owned()), false)
        );
        assert_eq!(
            reset_link_from_args(
                &args(&["--reset-password"]),
                Some("proof-value".to_owned())
            ),
            (Some("proof-value".to_owned()), false)
        );
        assert_eq!(
            reset_link_from_args(
                &args(&["/reset-password?token=argv"]),
                Some("env-value".to_owned())
            ),
            (Some("argv".to_owned()), false)
        );
        assert_eq!(
            reset_link_from_args(
                &args(&["/reset-password?token="]),
                Some("env-value".to_owned())
            ),
            (None, false)
        );
        assert_eq!(
            reset_link_from_args(
                &args(&["/reset-password?error=E"]),
                Some("env-value".to_owned())
            ),
            (None, true)
        );
        assert_eq!(
            recovery_route_from_args(&args(&["/reset-password-evil?token=abc"])),
            None
        );
        assert_eq!(
            recovery_route_from_args(&args(&["https://evil.example/login?token=abc"])),
            None
        );
    }

    #[test]
    fn reset_arg_link_never_retains_raw_token_text() {
        for (index, arg) in [
            "/reset-password?token=rawsecret",
            "/reset-password#token=rawsecret",
            "https://account-dev-erpx.jesadakorn.com/reset-password?token=rawsecret",
        ]
        .into_iter()
        .enumerate()
        {
            let link = reset_arg_link(arg);
            assert_eq!(
                link,
                Some(Ok(Some((Some("rawsecret".to_owned()), false)))),
                "{index}"
            );
            let shown = format!("{link:?}");
            assert!(!shown.contains("token="), "{shown}");
            assert!(!shown.contains('#'), "{shown}");
        }
        let bad = reset_arg_link("https://evil.example/reset-password?token=rawsecret");
        assert_eq!(bad, Some(Err(())));
        assert!(!format!("{bad:?}").contains("rawsecret"));
        assert_eq!(reset_arg_link("/reset-password"), Some(Ok(None)));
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
    fn product_from_setting_accepts_supported_sections_and_denies_unknown() {
        let sections = [
            ("finance", Product::Finance),
            ("sales", Product::Sales),
            ("crm", Product::Crm),
            ("support", Product::Support),
            ("procurement", Product::Supply),
            ("quality", Product::Quality),
            ("legal", Product::Legal),
            ("identity_access", Product::It),
            ("customer_360", Product::Customer),
            ("assets", Product::Assets),
            ("manufacturing", Product::Manufacturing),
            ("projects", Product::Projects),
            ("learning", Product::Learn),
            ("talent", Product::Recruit),
            ("field_service", Product::Service),
            ("agent", Product::Agent),
            ("collaboration", Product::Apps),
            ("pms", Product::Pms),
            ("pos", Product::Pos),
            ("benefits", Product::People),
            ("customer_authority", Product::Sales),
            ("marketing", Product::Sales),
            ("manage_erpx", Product::Admin),
            ("ecommerce", Product::Sales),
            ("inventory", Product::Supply),
            ("maintenance", Product::Assets),
            ("planning", Product::Manufacturing),
            ("brand", Product::Admin),
            ("commercial", Product::Admin),
            ("platform_administration", Product::Admin),
            ("organization", Product::Admin),
            ("operations", Product::Admin),
        ];
        assert_eq!(sections.len(), 32);
        for (value, expected) in sections {
            assert_eq!(product_from_setting(value), Some(expected), "{value}");
            assert_eq!(product_from_setting(value), Product::from_section(value), "{value}");
        }
        assert_eq!(product_from_setting("it"), Some(Product::It));
        assert_eq!(product_from_setting("people"), Some(Product::People));
        assert_eq!(product_from_setting("supply"), Some(Product::Supply));
        assert_eq!(product_from_setting("learn"), Some(Product::Learn));
        assert_eq!(product_from_setting("recruit"), Some(Product::Recruit));
        assert_eq!(product_from_setting("service"), Some(Product::Service));
        assert_eq!(product_from_setting("apps"), Some(Product::Apps));
        assert_eq!(product_from_setting("customer"), Some(Product::Customer));
        assert_eq!(product_from_setting("admin"), Some(Product::Admin));
        assert_eq!(product_from_setting("forms"), Some(Product::Forms));
        assert_eq!(product_from_setting("booking"), Some(Product::Booking));
        assert_eq!(product_from_setting("Benefits"), None);
        assert_eq!(product_from_setting("procurement "), None);
        assert_eq!(product_from_setting("bogus"), None);
        assert_eq!(product_from_setting(""), None);
        assert_eq!(product_from_saved("benefits\n"), None);
        assert_eq!(product_from_saved("procurement\n"), None);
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
        let (_company, user, revision, version) = full();
        assert_eq!(identity(None, user, revision, version), None);
        let (company, _user, revision, version) = full();
        assert_eq!(identity(company, None, revision, version), None);
        let (company, user, _revision, version) = full();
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
            "booking",
        ] {
            assert_eq!(Product::from_slug(slug).map(|p| p.slug()), Some(slug));
        }
    }

    #[test]
    fn booking_selection_matches_other_products() {
        assert_eq!(Product::Booking.slug(), "booking");
        assert_eq!(Product::Booking.prefix(), "BOOKING");
        assert_eq!(Product::from_slug("booking"), Some(Product::Booking));
        assert_eq!(
            product_from_search("?product=booking"),
            Some(Product::Booking)
        );
        assert_eq!(product_from_search("?product=Booking"), None);
        assert_eq!(product_from_setting("booking"), Some(Product::Booking));
        assert_eq!(product_from_setting("Booking"), None);
        assert_eq!(product_from_saved("booking\n"), Some(Product::Booking));
        assert_eq!(product_from_saved("booking\r\n"), Some(Product::Booking));
        assert_eq!(product_from_saved("Booking\n"), None);
        assert_eq!(
            arg_product(&["--product=booking".to_owned()]),
            Some(Some("booking".to_owned()))
        );
        assert_eq!(
            resolve(Ok(Some(Product::Booking)), Ok(Some(Product::Finance))),
            Selection::Product(Product::Booking)
        );
        assert_eq!(
            build_context(
                Product::Booking.prefix(),
                none(),
                none(),
                none(),
                none(),
                none(),
                none()
            ),
            Ok(None)
        );
        assert_eq!(
            build_context(
                Product::Booking.prefix(),
                some("acme-co"),
                none(),
                none(),
                none(),
                none(),
                none()
            ),
            Err(ContextProblem {
                variable: "ERPX_BOOKING_USER".to_owned(),
                missing: true,
            })
        );
    }

    #[test]
    fn native_company_selector_binds_only_valid_verified_values() {
        assert_eq!(
            super::bound_company_selector(Some("acme-co".to_owned()), true),
            Some("acme-co".to_owned())
        );
        assert_eq!(super::bound_company_selector(Some(" acme".to_owned()), true), None);
        assert_eq!(super::bound_company_selector(Some("acme\nco".to_owned()), true), None);
        assert_eq!(super::bound_company_selector(None, true), None);
        assert_eq!(
            super::bound_company_selector(Some("acme-co".to_owned()), false),
            None
        );
        #[cfg(not(target_arch = "wasm32"))]
        {
            let source = include_str!("select.rs");
            let start = source
                .find("#[cfg(not(target_arch = \"wasm32\"))]\npub(crate) fn company_selector()")
                .expect("native company_selector");
            let body = &source[start..start + 600];
            assert!(body.contains("NATIVE_COMPANY_SELECTOR.peek()"));
            assert!(body.contains("visible_company_selector(has_runtime, signal, pending_company_selector())"));
            assert!(!body.contains("\n    None\n}"));
            let bind = source
                .find("pub fn bind_company_selector")
                .expect("bind_company_selector");
            let bind_body = &source[bind..bind + 700];
            assert!(bind_body.contains("bound_company_selector(value, true)"));
            assert!(bind_body.contains("record_pending_company_selector"));
            assert!(bind_body.contains("Runtime::try_current()"));
            assert!(!bind_body.split("bound_company_selector(value, true)").next().unwrap().contains("set_var"));
            let clear = source
                .find("#[cfg(not(target_arch = \"wasm32\"))]\npub fn clear_company_selector()")
                .expect("native clear_company_selector");
            let clear_body = &source[clear..clear + 400];
            assert!(clear_body.contains("record_pending_company_selector(None)"));
        }
    }

    #[test]
    fn visible_company_selector_transitions_cover_prelaunch_bind_and_clear() {
        let bound = |value: &str| Some(Some(value.to_owned()));
        assert_eq!(super::visible_company_selector(false, None, None), None);
        assert_eq!(
            super::visible_company_selector(false, None, bound("acme-co")),
            Some("acme-co".to_owned())
        );
        assert_eq!(super::visible_company_selector(false, None, Some(None)), None);
        assert_eq!(
            super::visible_company_selector(true, None, bound("acme-co")),
            Some("acme-co".to_owned())
        );
        assert_eq!(
            super::visible_company_selector(true, Some("signal-co".to_owned()), bound("acme-co")),
            Some("acme-co".to_owned())
        );
        assert_eq!(
            super::visible_company_selector(true, Some("stale-co".to_owned()), Some(None)),
            None
        );
        assert_eq!(
            super::visible_company_selector(true, Some("signal-co".to_owned()), None),
            Some("signal-co".to_owned())
        );
        assert_eq!(
            super::visible_company_selector(true, None, Some(Some(" acme".to_owned()))),
            None
        );
        assert_eq!(
            super::visible_company_selector(false, Some("signal-co".to_owned()), Some(None)),
            None
        );
    }

    #[test]
    fn live_context_wires_company_selector_and_denied_bootstrap() {
        let _: fn(&str, &str, &[(String, String)]) -> (
            Option<erpx_client::Context>,
            Option<erpx_client::WorkContext>,
            bool,
        ) = super::live_window_context;
        let _: fn(&str, &str, &[(String, String)]) -> (
            Option<erpx_client::Context>,
            Option<String>,
            bool,
        ) = super::live_context;
        let source = include_str!("select.rs");
        let start = source
            .find("pub(crate) fn live_window_context")
            .expect("live_window_context");
        let rest = &source[start..];
        let end = rest.find("fn build_context").expect("build_context");
        let body = &rest[..end];
        assert!(body.contains(".with_requested_company(company_selector())"));
        assert!(body.contains("bootstrap_denied(&mut inbox)"));
        assert_eq!(body.matches("HttpInbox::new").count(), 1);
        assert_eq!(body.matches("bootstrap_denied(&mut inbox)").count(), 1);
        assert!(body.contains("if denied"));
        assert!(body.contains("work.valid()"));
        assert!(body.contains("live_window_context(base, slug, headers)"));
        assert!(body.contains("work.user_id()"));
        let boot_at = body.find("bootstrap_denied(&mut inbox)").expect("bootstrap");
        let valid_at = body.find("work.valid()").expect("valid work");
        let user_at = body.find("work.user_id()").expect("user");
        assert!(boot_at < valid_at && valid_at < user_at);
        assert!(source.contains("pub(crate) fn company_selector() -> Option<String>"));
        assert!(source.contains("stored_company_selector()"));
    }

    #[test]
    fn workspace_locations_keep_only_authorized_branches_for_the_company() {
        let body = r#"{"data":{"holdingName":"Acme Holding","holdingId":"hold-1","companyId":"acme-co","userId":"user-1","sessionId":"sess-1","expiresAt":9999999999000,"companyName":"Acme Corporation","companySlug":"acme-co","branchName":null,"departmentName":null,"workspaces":[{"kind":"holding","id":"acme-co","label":"Holding","branchSlug":null,"departmentSlug":null,"inherited":false},{"kind":"branch","id":"br-bangkok","label":"Bangkok","branchSlug":"bangkok","departmentSlug":null,"inherited":true},{"kind":"branch","id":"br-new-york","label":"New York","branchSlug":"new-york","departmentSlug":null,"inherited":false},{"kind":"branch","id":"br-bangkok","label":"Bangkok","branchSlug":"bangkok","departmentSlug":null,"inherited":true},{"kind":"department","id":"dept-accounting","label":"Accounting","branchSlug":"bangkok","departmentSlug":"accounting","inherited":true},{"kind":"department","id":"dept-bad","label":"Bad Dept","branchSlug":"bangkok","departmentSlug":"Bad Dept","inherited":true},{"kind":"branch","id":"br-bad","label":"Bad Slug","branchSlug":"Bad Slug","departmentSlug":null,"inherited":true}],"context":null,"options":[],"selection":null,"valid":true,"branchId":null,"departmentId":null,"branchSlug":null,"departmentSlug":null}}"#;
        let expected = vec![
            "branches/bangkok".to_owned(),
            "branches/new-york".to_owned(),
            "branches/bangkok/departments/accounting".to_owned(),
        ];
        assert_eq!(
            super::workspace_locations(
                body,
                "acme-co",
                Some("user-1"),
                Some("acme-co"),
                Some("acme-co"),
            ),
            expected
        );
        assert_eq!(
            super::workspace_locations(body, "acme-co", None, None, None),
            expected
        );
        assert!(super::workspace_locations(body, "co-south", Some("user-1"), None, None).is_empty());
        assert!(super::workspace_locations(body, "", None, None, None).is_empty());
        assert!(super::workspace_locations(body, "acme-co ", None, None, None).is_empty());
        assert!(
            super::workspace_locations(body, "acme-co", Some("user-1"), None, Some("co-south"))
                .is_empty()
        );
        assert!(
            super::workspace_locations(body, "acme-co", Some("user-1"), None, Some("bad\nco"))
                .is_empty()
        );
        assert!(
            super::workspace_locations(body, "acme-co", Some("user-2"), None, None).is_empty()
        );
        assert!(
            super::workspace_locations(body, "acme-co", None, Some("other-co"), None).is_empty()
        );
        let invalid = body.replace("\"valid\":true", "\"valid\":false");
        assert!(super::workspace_locations(&invalid, "acme-co", Some("user-1"), None, None).is_empty());
        let typed = body.replace("\"valid\":true", "\"valid\":\"true\"");
        assert!(super::workspace_locations(&typed, "acme-co", Some("user-1"), None, None).is_empty());
        let bad_user = body.replace("\"userId\":\"user-1\"", "\"userId\":7");
        assert!(super::workspace_locations(&bad_user, "acme-co", None, None, None).is_empty());
        let missing_user = body.replace("\"userId\":\"user-1\",", "");
        assert!(
            super::workspace_locations(&missing_user, "acme-co", Some("user-1"), None, None)
                .is_empty()
        );
        assert_eq!(
            super::workspace_locations(&missing_user, "acme-co", None, None, None),
            expected
        );
        let bad_slug = body.replace("\"companySlug\":\"acme-co\"", "\"companySlug\":\"Bad Slug\"");
        assert!(super::workspace_locations(&bad_slug, "acme-co", None, None, None).is_empty());
        let expired = body.replace("9999999999000", "1");
        assert!(super::workspace_locations(&expired, "acme-co", Some("user-1"), None, None).is_empty());
        let expired_context = body.replace("\"context\":null", "\"context\":{\"expiresAt\":1}");
        assert!(
            super::workspace_locations(&expired_context, "acme-co", Some("user-1"), None, None)
                .is_empty()
        );
        let malformed_expiry = body.replace("\"expiresAt\":9999999999000", "\"expiresAt\":\"soon\"");
        assert!(
            super::workspace_locations(&malformed_expiry, "acme-co", Some("user-1"), None, None)
                .is_empty()
        );
        let empty = r#"{"data":{"holdingName":"Acme Holding","holdingId":"hold-1","companyId":"acme-co","userId":"user-1","sessionId":"sess-1","expiresAt":9999999999000,"companyName":"Acme Corporation","companySlug":"acme-co","branchName":null,"departmentName":null,"workspaces":[],"context":null,"options":[],"selection":null,"valid":true,"branchId":null,"departmentId":null,"branchSlug":null,"departmentSlug":null}}"#;
        assert!(super::workspace_locations(empty, "acme-co", Some("user-1"), None, None).is_empty());
        assert!(super::workspace_locations("not json", "acme-co", None, None, None).is_empty());
        assert!(
            super::workspace_locations(r#"{"data":{"valid":true,"companyId":"acme-co"}}"#, "acme-co", None, None, None)
                .is_empty()
        );
        assert!(super::workspace_locations(r#"{"data":[]}"#, "acme-co", None, None, None).is_empty());
        assert!(
            super::workspace_locations(
                r#"{"data":{"valid":true,"companyId":"acme-co","userId":"user-1","companySlug":"acme-co","workspaces":{}}}"#,
                "acme-co",
                Some("user-1"),
                Some("acme-co"),
                None,
            )
            .is_empty()
        );
        let ragged = r#"{"data":{"valid":true,"companyId":"acme-co","userId":"user-1","companySlug":"acme-co","expiresAt":9999999999000,"workspaces":[{"kind":"branch","branchSlug":"bangkok","departmentSlug":null},{"kind":"branch","branchSlug":7,"departmentSlug":null},{"kind":"department","branchSlug":"bangkok","departmentSlug":null},{"kind":"branch","branchSlug":"north","departmentSlug":"ops"},{"kind":"department","branchSlug":"bangkok","departmentSlug":"Bad Dept"},{"kind":"department","branchSlug":"bangkok","departmentSlug":"accounting"}]}}"#;
        assert_eq!(
            super::workspace_locations(ragged, "acme-co", Some("user-1"), Some("acme-co"), None),
            vec![
                "branches/bangkok".to_owned(),
                "branches/bangkok/departments/accounting".to_owned(),
            ]
        );
    }

    #[test]
    fn holding_location_company_requires_validated_context_live_lease_and_selector() {
        let context =
            erpx_client::Context::new("acme-co", "as-7", 4, 2, None, None).expect("context");
        let held = |expires: Option<i64>| {
            erpx_client::WorkContext::new(
                true,
                vec!["pms.read".to_owned()],
                vec!["pms".to_owned()],
                Some("pms_frontdesk".to_owned()),
                None,
                None,
                expires,
            )
            .with_company(
                Some("acme-co".to_owned()),
                Some("acme-co".to_owned()),
                Some("Acme Corporation".to_owned()),
            )
            .with_user_id(Some("user-1".to_owned()))
        };
        let live = held(Some(9999999999000));
        assert_eq!(
            super::holding_location_company(
                Some(&context),
                Some(&live),
                false,
                "acme",
                Some("acme-co"),
            ),
            Some("acme-co".to_owned())
        );
        assert_eq!(
            super::holding_location_company(Some(&context), Some(&live), false, "acme", None),
            Some("acme-co".to_owned())
        );
        assert!(
            super::holding_location_company(Some(&context), Some(&live), true, "acme", None)
                .is_none()
        );
        let expired = held(Some(1));
        assert!(
            super::holding_location_company(Some(&context), Some(&expired), false, "acme", None)
                .is_none()
        );
        let invalid = erpx_client::WorkContext::new(
            false,
            vec!["pms.read".to_owned()],
            vec!["pms".to_owned()],
            Some("pms_frontdesk".to_owned()),
            None,
            None,
            None,
        )
        .with_company(
            Some("acme-co".to_owned()),
            Some("acme-co".to_owned()),
            Some("Acme Corporation".to_owned()),
        );
        assert!(
            super::holding_location_company(Some(&context), Some(&invalid), false, "acme", None)
                .is_none()
        );
        let foreign = erpx_client::WorkContext::new(
            true,
            vec!["pms.read".to_owned()],
            vec!["pms".to_owned()],
            Some("pms_frontdesk".to_owned()),
            None,
            None,
            None,
        )
        .with_company(
            Some("co-south".to_owned()),
            Some("acme-co".to_owned()),
            Some("Acme Corporation".to_owned()),
        );
        assert!(
            super::holding_location_company(Some(&context), Some(&foreign), false, "acme", None)
                .is_none()
        );
        let bad_slug = erpx_client::WorkContext::new(
            true,
            vec!["pms.read".to_owned()],
            vec!["pms".to_owned()],
            Some("pms_frontdesk".to_owned()),
            None,
            None,
            None,
        )
        .with_company(
            Some("acme-co".to_owned()),
            Some("Bad Slug".to_owned()),
            Some("Acme Corporation".to_owned()),
        );
        assert!(
            super::holding_location_company(Some(&context), Some(&bad_slug), false, "acme", None)
                .is_none()
        );
        let branched = erpx_client::WorkContext::new(
            true,
            vec!["pms.read".to_owned()],
            vec!["pms".to_owned()],
            Some("pms_frontdesk".to_owned()),
            Some("bangkok".to_owned()),
            None,
            None,
        )
        .with_company(
            Some("acme-co".to_owned()),
            Some("acme-co".to_owned()),
            Some("Acme Corporation".to_owned()),
        );
        assert!(
            super::holding_location_company(Some(&context), Some(&branched), false, "acme", None)
                .is_none()
        );
        assert!(
            super::holding_location_company(Some(&context), Some(&live), false, "acme", Some("co-south"))
                .is_none()
        );
        assert!(
            super::holding_location_company(Some(&context), Some(&live), false, "acme", Some("bad\nco"))
                .is_none()
        );
        assert!(
            super::holding_location_company(Some(&context), Some(&live), false, "", None).is_none()
        );
        assert!(
            super::holding_location_company(Some(&context), Some(&live), false, "Bad Slug", None)
                .is_none()
        );
        assert!(super::holding_location_company(None, Some(&live), false, "acme", None).is_none());
        assert!(super::holding_location_company(Some(&context), None, false, "acme", None).is_none());
        let branched_context = erpx_client::Context::new(
            "acme-co",
            "as-7",
            4,
            2,
            Some("bangkok".to_owned()),
            None,
        )
        .expect("branched context");
        assert!(
            super::holding_location_company(
                Some(&branched_context),
                Some(&live),
                false,
                "acme",
                None,
            )
            .is_none()
        );
    }

    #[test]
    fn holding_locations_fetch_is_gated_before_transport() {
        let source = include_str!("select.rs");
        let gate_start = source
            .find("pub(crate) fn holding_location_company")
            .expect("holding gate");
        let gate_rest = &source[gate_start..];
        let gate_end = gate_rest
            .find("pub(crate) fn live_window_locations")
            .expect("live locations");
        let gate_body = &gate_rest[..gate_end];
        assert!(gate_body.contains("if denied"));
        assert!(gate_body.contains("held.lease_expired(erpx_client::now_ms())"));
        assert!(gate_body.contains("company != context.company()"));
        assert!(gate_body.contains("valid_company_selector(selector)"));
        assert!(gate_body.contains("selector != context.company()"));
        let start = source
            .find("pub(crate) fn live_window_locations")
            .expect("live locations");
        let rest = &source[start..];
        let end = rest.find("pub(crate) fn live_context").expect("live context");
        let body = &rest[..end];
        let gate_at = body.find("holding_location_company(").expect("gate call");
        let fetch_at = body
            .find("live_transport().get(&url, &send)")
            .expect("transport get");
        assert!(gate_at < fetch_at);
        assert_eq!(body.matches("live_transport().get(&url, &send)").count(), 1);
        assert!(body.contains("held.user_id()"));
        assert!(body.contains("held.company_slug()"));
    }

    #[test]
    fn gate_none_requires_sign_in_and_some_opens_with_context_stamps() {
        assert_eq!(gate(None), Gate::SignInRequired);
        let context =
            erpx_client::Context::new("co-acme", "as-7", 4, 2, None, None).expect("context");
        let Gate::Open(open) = gate(Some(context)) else {
            panic!("held context must open the gate");
        };
        assert_eq!(open.company(), "co-acme");
        assert_eq!(open.assignment(), "as-7");
        assert_eq!(open.revision(), 4);
        assert_eq!(open.assignment_version(), 2);
    }

    #[test]
    fn bound_value_reuses_only_the_exact_identity() {
        let context =
            erpx_client::Context::new("co-acme", "as-7", 4, 2, None, None).expect("context");
        let cached = BoundKey {
            base: "https://stand.example".to_owned(),
            slug: "acme".to_owned(),
            headers: vec![("host".to_owned(), "acme.example".to_owned())],
            company: Some("co-acme".to_owned()),
        };
        let value = (Some(context.clone()), Some("user-1".to_owned()), false);
        assert_eq!(bound_value(&cached, &cached.clone(), &value), value);
        for changed in [
            BoundKey {
                base: "https://other.example".to_owned(),
                ..cached.clone()
            },
            BoundKey {
                slug: "other".to_owned(),
                ..cached.clone()
            },
            BoundKey {
                headers: vec![("host".to_owned(), "other.example".to_owned())],
                ..cached.clone()
            },
            BoundKey {
                company: None,
                ..cached.clone()
            },
            BoundKey {
                company: Some("co-other".to_owned()),
                ..cached.clone()
            },
        ] {
            assert_eq!(
                bound_value(&cached, &changed, &value),
                (None, None, true)
            );
        }
        let denied = (Some(context), Some("user-1".to_owned()), true);
        assert_eq!(bound_value(&cached, &cached, &denied), (None, None, true));
    }

    #[test]
    fn bound_context_bootstraps_once_for_unchanged_input() {
        let stand = Stand {
            slug: "acme".to_owned(),
            base: "https://stand.example".to_owned(),
            headers: vec![("host".to_owned(), "acme.example".to_owned())],
        };
        let key = bound_key(&stand);
        assert_eq!(key.base, stand.base);
        assert_eq!(key.slug, stand.slug);
        assert_eq!(key.headers, stand.headers);
        assert_eq!(key.company, super::company_selector());
        let source = include_str!("select.rs");
        let start = source
            .find("pub(crate) fn use_bound_context")
            .expect("use_bound_context");
        let rest = &source[start..];
        let end = rest.find("struct RouteGuard").expect("RouteGuard");
        let body = &rest[..end];
        assert_eq!(body.matches("live_context(").count(), 2);
        assert_eq!(body.matches("use_signal(").count(), 1);
        assert!(!body.contains("HttpInbox::new"));
        assert!(body.contains("bound_mismatch(&held.read().0, &current)"));
        assert!(body.contains("bound_effect.mark_dirty()"));
        assert!(body.contains("refresh.set((effect_key.clone(), value))"));
        assert!(body.contains("bound_value(&cached.0, &current, &cached.1)"));
    }

    #[test]
    fn bound_mismatch_flags_each_navigation_context_change() {
        let cached = BoundKey {
            base: "https://stand.example".to_owned(),
            slug: "acme".to_owned(),
            headers: vec![("host".to_owned(), "acme.example".to_owned())],
            company: Some("co-acme".to_owned()),
        };
        assert!(!bound_mismatch(&cached, &cached.clone()));
        for changed in [
            BoundKey {
                base: "https://other.example".to_owned(),
                ..cached.clone()
            },
            BoundKey {
                slug: "other".to_owned(),
                ..cached.clone()
            },
            BoundKey {
                headers: vec![("host".to_owned(), "other.example".to_owned())],
                ..cached.clone()
            },
            BoundKey {
                company: None,
                ..cached.clone()
            },
            BoundKey {
                company: Some("co-other".to_owned()),
                ..cached.clone()
            },
        ] {
            assert!(bound_mismatch(&cached, &changed));
            assert!(bound_mismatch(&changed, &cached));
        }
    }

    #[test]
    fn record_section_from_raw_accepts_single_decoded_allowed_value() {
        let allowed = &["overview"];
        assert_eq!(record_section_from_raw("/x/y", allowed), Ok(None));
        assert_eq!(record_section_from_raw("/x/y?a=1", allowed), Ok(None));
        assert_eq!(
            record_section_from_raw("/x/y?recordSection=overview", allowed),
            Ok(Some("overview".to_owned()))
        );
        assert_eq!(
            record_section_from_raw("/x/y?section=overview&tab=activity", allowed),
            Ok(Some("overview".to_owned()))
        );
        assert_eq!(
            record_section_from_raw("/x/y?record%53ection=over%76iew", allowed),
            Ok(Some("overview".to_owned()))
        );
        assert_eq!(
            record_section_from_raw(
                "/x/y?%73ection=overview#recordSection=history",
                allowed
            ),
            Ok(Some("overview".to_owned()))
        );
        assert_eq!(
            record_section_from_raw(
                "/x/y?recordSection=history",
                &["overview", "history"]
            ),
            Ok(Some("history".to_owned()))
        );
        assert!(record_section_query_ok("/x/y?recordSection=overview", allowed));
        assert!(record_section_query_ok("/x/y", allowed));
    }

    #[test]
    fn record_section_from_raw_rejects_conflicts_and_malformed_encoding() {
        let allowed = &["overview"];
        for raw in [
            "/x/y?recordSection=overview&recordSection=overview",
            "/x/y?recordSection=overview&recordSection=history",
            "/x/y?recordSection=overview&section=overview",
            "/x/y?section=overview&record%53ection=overview",
            "/x/y?recordSection=history",
            "/x/y?recordSection=Overview",
            "/x/y?recordSection=",
            "/x/y?recordSection",
            "/x/y?recordSection=%zz",
            "/x/y?recordSection=over%2",
            "/x/y?recordSection=%ff",
            "/x/y?record%zzSection=overview",
            "/x/y?recordSection=over+view",
            "/x/y?recordSection=overview&recordSection=%zz",
        ] {
            assert_eq!(record_section_from_raw(raw, allowed), Err(()), "{raw}");
            assert!(!record_section_query_ok(raw, allowed), "{raw}");
        }
    }

    #[test]
    fn bare_root_selection_opens_all_supported_sections() {
        let host = Some("acme.jesadakorn.com");
        let supported = [
            ("finance", Product::Finance),
            ("sales", Product::Sales),
            ("crm", Product::Crm),
            ("support", Product::Support),
            ("procurement", Product::Supply),
            ("quality", Product::Quality),
            ("legal", Product::Legal),
            ("identity_access", Product::It),
            ("customer_360", Product::Customer),
            ("assets", Product::Assets),
            ("manufacturing", Product::Manufacturing),
            ("projects", Product::Projects),
            ("learning", Product::Learn),
            ("talent", Product::Recruit),
            ("field_service", Product::Service),
            ("agent", Product::Agent),
            ("collaboration", Product::Apps),
            ("pms", Product::Pms),
            ("pos", Product::Pos),
            ("customer_authority", Product::Sales),
            ("marketing", Product::Sales),
            ("manage_erpx", Product::Admin),
            ("ecommerce", Product::Sales),
            ("inventory", Product::Supply),
            ("maintenance", Product::Assets),
            ("planning", Product::Manufacturing),
            ("brand", Product::Admin),
            ("commercial", Product::Admin),
            ("platform_administration", Product::Admin),
            ("organization", Product::Admin),
            ("operations", Product::Admin),
        ];
        assert_eq!(supported.len(), 31);
        for (section, product) in supported {
            assert_eq!(
                section_from_search(&format!("?product={section}")),
                Some(section.to_owned()),
                "{section}"
            );
            assert_eq!(
                selection_from_search_path(&format!("?product={section}"), Some("/"), host),
                Selection::Product(product),
                "{section}"
            );
            assert_eq!(
                product_from_search(&format!("?product={}", section.to_ascii_uppercase())),
                None,
                "{section}"
            );
        }
        assert_eq!(
            selection_from_search_path("?product=benefits", Some("/"), host),
            Selection::Product(Product::People)
        );
        assert_eq!(
            selection_from_search_path("?product=benefits", Some(""), host),
            Selection::Product(Product::People)
        );
        assert_eq!(
            selection_from_search_path(
                "?product=benefits&recordSection=overview",
                Some("/"),
                host
            ),
            Selection::Product(Product::People)
        );
        assert_eq!(
            selection_from_search_path(
                "?product=benefits&recordSection=overview",
                Some(""),
                host
            ),
            Selection::Product(Product::People)
        );
    }

    #[test]
    fn shared_entry_foreign_host_denies_all_sections() {
        let foreign = Some("evil.example");
        for section in [
            "finance",
            "sales",
            "crm",
            "support",
            "procurement",
            "quality",
            "legal",
            "identity_access",
            "customer_360",
            "assets",
            "manufacturing",
            "projects",
            "learning",
            "talent",
            "field_service",
            "agent",
            "collaboration",
            "pms",
            "pos",
            "benefits",
            "customer_authority",
            "marketing",
            "manage_erpx",
            "ecommerce",
            "inventory",
            "maintenance",
            "planning",
            "brand",
            "commercial",
            "platform_administration",
            "organization",
            "operations",
        ] {
            for path in ["/", "/product-entry"] {
                assert_eq!(
                    selection_from_search_path(
                        &format!("?product={section}"),
                        Some(path),
                        foreign
                    ),
                    Selection::None,
                    "{section} {path}"
                );
            }
        }
    }

    #[test]
    fn product_entry_root_denies_guarded_destinations() {
        let host = Some("acme.jesadakorn.com");
        for (section, product) in [
            ("finance", Product::Finance),
            ("sales", Product::Sales),
            ("crm", Product::Crm),
            ("support", Product::Support),
            ("procurement", Product::Supply),
            ("quality", Product::Quality),
            ("legal", Product::Legal),
            ("identity_access", Product::It),
            ("customer_360", Product::Customer),
            ("assets", Product::Assets),
            ("manufacturing", Product::Manufacturing),
            ("projects", Product::Projects),
            ("learning", Product::Learn),
            ("talent", Product::Recruit),
            ("field_service", Product::Service),
            ("agent", Product::Agent),
            ("collaboration", Product::Apps),
            ("pms", Product::Pms),
            ("pos", Product::Pos),
            ("customer_authority", Product::Sales),
            ("manage_erpx", Product::Admin),
            ("ecommerce", Product::Sales),
            ("inventory", Product::Supply),
            ("maintenance", Product::Assets),
            ("planning", Product::Manufacturing),
            ("brand", Product::Admin),
            ("commercial", Product::Admin),
            ("platform_administration", Product::Admin),
            ("organization", Product::Admin),
            ("operations", Product::Admin),
        ] {
            assert_eq!(
                selection_from_search_path(
                    &format!("?product={section}"),
                    Some("/product-entry"),
                    host
                ),
                Selection::Product(product),
                "{section}"
            );
        }
        for section in ["marketing", "benefits"] {
            assert_eq!(
                selection_from_search_path(
                    &format!("?product={section}"),
                    Some("/product-entry"),
                    host
                ),
                Selection::Invalid("?product="),
                "{section}"
            );
        }
    }

    #[test]
    fn selection_binds_guarded_destinations() {
        let host = Some("acme.jesadakorn.com");
        let benefits = "/holdings/acme/people-organization/benefits";
        for path in [
            benefits,
            "/holdings/acme/people-organization/benefits/plans",
            "/holdings/acme/people-organization/benefits/mine",
            "/holdings/acme/people-organization/benefits/enrollments",
            "/holdings/acme/people-organization/benefits/benefit-1/overview",
            "/holdings/acme/people-organization/benefits/records/benefit_plan/plan-1/overview",
            "/holdings/acme/@record/people-organization/benefits",
            "/holdings/acme/branches/main/people-organization/benefits",
        ] {
            assert_eq!(
                selection_from_search_path("?product=benefits", Some(path), host),
                Selection::Product(Product::People),
                "{path}"
            );
        }
        assert_eq!(
            selection_from_search_path("?product=people", Some(benefits), host),
            Selection::Product(Product::People)
        );
        for path in [
            "/product-entry",
            "/holdings/acme/people-organization/benefits/plans/extra",
            "/holdings/acme/people-organization/benefits/benefit-1/history",
            "/holdings/acme/people-organization/benefits/",
            "/holdings/acme/leave",
            "/nowhere",
        ] {
            assert_eq!(
                selection_from_search_path("?product=benefits", Some(path), host),
                Selection::Invalid("?product="),
                "{path}"
            );
        }
        assert_eq!(
            selection_from_search_path(
                "?product=benefits&recordSection=history",
                Some("/"),
                host
            ),
            Selection::Invalid("?product=")
        );
        for path in [
            "/holdings/acme/customers-sales/marketing",
            "/holdings/acme/branches/main/customers-sales/marketing",
            "/holdings/acme/@record/customers-sales/marketing/records/marketing_campaign_sources/camp-1/overview",
        ] {
            assert_eq!(
                selection_from_search_path("?product=marketing", Some(path), host),
                Selection::Product(Product::Sales),
                "{path}"
            );
        }
        for path in ["/product-entry", "/nowhere", "/holdings/acme/customers-sales"] {
            assert_eq!(
                selection_from_search_path("?product=marketing", Some(path), host),
                Selection::Invalid("?product="),
                "{path}"
            );
        }
        for path in [
            "/",
            "/product-entry",
            "/holdings/acme/administration/technology/organization",
            "/holdings/acme/administration/technology/organization/position",
            "/holdings/acme/administration/technology/organization/position/pos-1",
            "/holdings/acme/administration/technology/organization/position/pos-1/policies",
            "/holdings/acme/branches/b1/administration/technology/organization/company/co-1/delivery",
        ] {
            assert_eq!(
                selection_from_search_path("?product=organization", Some(path), host),
                Selection::Product(Product::Admin),
                "{path}"
            );
        }
        for path in [
            "/nowhere",
            "/holdings/acme/administration/technology/organization/bogus/rec-1",
            "/holdings/acme/administration/technology/organization/department/dept-1",
            "/holdings/acme/administration/technology/organization/position/",
        ] {
            assert_eq!(
                selection_from_search_path("?product=organization", Some(path), host),
                Selection::Invalid("?product="),
                "{path}"
            );
        }
        for (section, product) in [
            ("brand", Product::Admin),
            ("commercial", Product::Admin),
            ("platform_administration", Product::Admin),
            ("manage_erpx", Product::Admin),
            ("customer_authority", Product::Sales),
        ] {
            assert_eq!(
                selection_from_search_path(&format!("?product={section}"), Some("/dom"), host),
                Selection::Product(product),
                "{section}"
            );
        }
        for section in ["benefits", "marketing", "organization", "operations"] {
            assert_eq!(
                selection_from_search_path(&format!("?product={section}"), Some("/dom"), host),
                Selection::Invalid("?product="),
                "{section}"
            );
        }
    }

    #[test]
    fn duplicate_product_query_invalid_before_path_fallbacks() {
        let host = Some("acme.jesadakorn.com");
        for search in [
            "?product=finance&product=sales",
            "?product=finance&product=finance",
            "?product=&product=finance",
            "?product=finance&product=",
            "?product=",
            "?product",
            "?product&product=finance",
            "?product=%20",
        ] {
            assert_eq!(
                selection_from_search_path(search, Some("/"), host),
                Selection::Invalid("?product="),
                "{search}"
            );
        }
        for search in ["?product=customer&product=customer", "?product", "?product="] {
            assert_eq!(
                selection_from_search_path(
                    search,
                    Some("/customer-portal/acme/tickets"),
                    host
                ),
                Selection::Invalid("?product="),
                "{search}"
            );
        }
        assert_eq!(
            selection_from_search_path(
                "?product=customer",
                Some("/customer-portal/acme/tickets"),
                host
            ),
            Selection::Product(Product::Customer)
        );
    }

    #[test]
    fn projects_deep_links_select_standalone_without_capturing_shell_or_other_products() {
        let host = Some("acme.jesadakorn.com");
        for path in [
            "/holdings/acme/projects-routines/projects/p1/wbs",
            "/holdings/acme/@record/projects-routines/projects/p1",
            "/holdings/acme/branches/main/@record/projects-routines/projects/p1",
            "/projects/acme/record/p1",
            "/projects/acme",
            "/dom/holdings/acme/projects-routines/projects/p1/wbs",
            "/dom/holdings/acme/@record/projects-routines/projects/p1",
            "/dom/holdings/acme/branches/main/@record/projects-routines/projects/p1",
            "/dom/projects/acme/record/p1",
            "/dom/projects/acme",
        ] {
            assert_eq!(
                selection_from_search_path("?product=projects", Some(path), host),
                Selection::Product(Product::Projects),
                "{path}"
            );
        }
        for search in ["?product=people", "?product=sales"] {
            for path in [
                "/holdings/acme/@record/projects-routines/projects/p1",
                "/dom/holdings/acme/@record/projects-routines/projects/p1",
            ] {
                assert_eq!(
                    selection_from_search_path(search, Some(path), host),
                    Selection::None,
                    "{search} {path}"
                );
            }
        }
        for path in [
            "/holdings/acme/@record/projects-routines/projects/p1",
            "/dom/holdings/acme/@record/projects-routines/projects/p1",
        ] {
            assert_eq!(
                selection_from_search_path("?product=finance", Some(path), host),
                Selection::Product(Product::Finance),
                "{path}"
            );
        }
        for search in [
            "?product=projects&product=projects",
            "?product=projects&%70roduct=projects",
            "?product=bogus",
        ] {
            assert_eq!(
                selection_from_search_path(
                    search,
                    Some("/dom/holdings/acme/projects-routines/projects/p1"),
                    host
                ),
                Selection::Invalid("?product="),
                "{search}"
            );
        }
        assert_eq!(
            selection_from_search_path("?product=projects", Some("/dom/book/acme"), host),
            Selection::Product(Product::Booking)
        );
        assert_eq!(
            selection_from_search_path(
                "?product=projects",
                Some("/dom/holdings/acme/projects-routines/projects/p1"),
                Some("evil.example")
            ),
            Selection::None
        );
    }


    #[test]
    fn projects_dom_encoded_key_and_launch_selection_hold() {
        let host = Some("acme.jesadakorn.com");
        assert_eq!(
            selection_from_search_path(
                "?%70roduct=projects",
                Some("/dom/holdings/acme/projects-routines/projects/p1/wbs"),
                host
            ),
            Selection::Invalid("?product=")
        );
        for path in ["/dom/launch", "/dom/choose-work-role", "/blitz/projects/acme/record/p1"] {
            assert_eq!(
                selection_from_search_path("?product=projects", Some(path), host),
                Selection::Product(Product::Projects),
                "{path}"
            );
        }
    }

    #[test]
    fn section_route_maps_only_destination_sections_to_bare_product_query() {
        for (product, name) in [
            (Product::People, "benefits"),
            (Product::Sales, "customer_authority"),
            (Product::Sales, "marketing"),
            (Product::Sales, "ecommerce"),
            (Product::Supply, "inventory"),
            (Product::Assets, "maintenance"),
            (Product::Manufacturing, "planning"),
            (Product::Admin, "manage_erpx"),
            (Product::Admin, "brand"),
            (Product::Admin, "commercial"),
            (Product::Admin, "platform_administration"),
            (Product::Admin, "organization"),
            (Product::Admin, "operations"),
        ] {
            assert_eq!(
                section_route(product, name),
                Some(format!("/?product={name}")),
                "{name}"
            );
        }
        for (product, name) in [
            (Product::People, "people"),
            (Product::Sales, "sales"),
            (Product::Supply, "supply"),
            (Product::Supply, "procurement"),
            (Product::Assets, "assets"),
            (Product::Manufacturing, "manufacturing"),
            (Product::Admin, "admin"),
            (Product::People, "marketing"),
            (Product::Sales, "benefits"),
            (Product::Admin, "inventory"),
            (Product::Supply, "brand"),
        ] {
            assert_eq!(section_route(product, name), None, "{name}");
        }
        for name in ["", "Benefits", "benefits ", " benefits", "benefit", "bogus"] {
            assert_eq!(section_route(Product::People, name), None, "{name:?}");
        }
    }

    #[test]
    fn bare_assets_maintenance_path_selects_assets_only_on_authorized_hosts() {
        let host = Some("acme.jesadakorn.com");
        assert_eq!(
            selection_from_search_path("", Some("/assets/maintenance"), host),
            Selection::Product(Product::Assets)
        );
        assert_eq!(
            selection_from_search_path(
                "?product=maintenance",
                Some("/assets/maintenance"),
                host
            ),
            Selection::Product(Product::Assets)
        );
        assert_eq!(
            selection_from_search_path(
                "?product=assets",
                Some("/assets/maintenance"),
                host
            ),
            Selection::Product(Product::Assets)
        );
        assert_eq!(
            selection_from_search_path(
                "?product=finance",
                Some("/assets/maintenance"),
                host
            ),
            Selection::Invalid("?product=")
        );
        assert_eq!(
            selection_from_search_path("", Some("/assets/maintenance"), Some("evil.example")),
            Selection::None
        );
        assert_eq!(
            selection_from_search_path("", Some("/assets/maintenance"), None),
            Selection::None
        );
        for path in [
            "/assets/maintenance/",
            "/assets/maintenance/work-1",
            "/assets/maintenancex",
            "/assets/other",
        ] {
            assert_eq!(
                selection_from_search_path("", Some(path), host),
                Selection::None,
                "{path:?}"
            );
        }
    }

    #[test]
    fn bare_assets_blocked_work_path_selects_assets_only_on_authorized_hosts() {
        let host = Some("acme.jesadakorn.com");
        for path in [
            "/assets/maintenance/blocked",
            "/dom/assets/maintenance/blocked",
            "/blitz/assets/maintenance/blocked",
        ] {
            assert_eq!(
                selection_from_search_path("", Some(path), host),
                Selection::Product(Product::Assets),
                "{path:?}"
            );
            assert_eq!(
                selection_from_search_path("?product=maintenance", Some(path), host),
                Selection::Product(Product::Assets),
                "{path:?}"
            );
            assert_eq!(
                selection_from_search_path("?product=assets", Some(path), host),
                Selection::Product(Product::Assets),
                "{path:?}"
            );
            assert_eq!(
                selection_from_search_path("?product=finance", Some(path), host),
                Selection::Invalid("?product="),
                "{path:?}"
            );
        }
        assert_eq!(
            selection_from_search_path(
                "",
                Some("/assets/maintenance/blocked"),
                Some("evil.example")
            ),
            Selection::None
        );
        assert_eq!(
            selection_from_search_path("", Some("/assets/maintenance/blocked"), None),
            Selection::None
        );
        for path in [
            "/assets/maintenance/blocked/",
            "/assets/maintenance/blocked/overview",
            "/assets/maintenance/blockedx",
            "/assets/other",
        ] {
            assert_eq!(
                selection_from_search_path("", Some(path), host),
                Selection::None,
                "{path:?}"
            );
        }
    }

    #[test]
    fn canonical_assets_maintenance_paths_select_assets_only_on_the_registered_host() {
        let host = Some("acme.jesadakorn.com");
        for path in [
            "/holdings/acme/services/assets/maintenance",
            "/dom/holdings/acme/services/assets/maintenance",
            "/blitz/holdings/acme/services/assets/maintenance",
            "/holdings/acme/services/assets/maintenance/blocked",
            "/dom/holdings/acme/services/assets/maintenance/blocked",
            "/blitz/holdings/acme/services/assets/maintenance/blocked",
            "/holdings/acme/branches/main/services/assets/maintenance",
            "/holdings/acme/departments/ops/services/assets/maintenance",
            "/holdings/acme/branches/main/departments/ops/services/assets/maintenance",
            "/holdings/acme/branches/main/services/assets/maintenance/blocked",
            "/holdings/acme/departments/ops/services/assets/maintenance/blocked",
            "/holdings/acme/branches/main/departments/ops/services/assets/maintenance/blocked",
            "/dom/holdings/acme/branches/main/services/assets/maintenance/blocked",
            "/blitz/holdings/acme/departments/ops/services/assets/maintenance",
            "/holdings/acme/branches/main/departments/ops/@record/services/assets/maintenance/blocked",
            "/holdings/acme/maintenance/blocked",
            "/holdings/acme/branches/main/maintenance/blocked",
            "/holdings/acme/@record/maintenance/blocked",
        ] {
            assert_eq!(
                selection_from_search_path("", Some(path), host),
                Selection::Product(Product::Assets),
                "{path:?}"
            );
            assert_eq!(
                selection_from_search_path("?product=maintenance", Some(path), host),
                Selection::Product(Product::Assets),
                "{path:?}"
            );
            assert_eq!(
                selection_from_search_path("?product=assets", Some(path), host),
                Selection::Product(Product::Assets),
                "{path:?}"
            );
            assert_eq!(
                selection_from_search_path("?product=finance", Some(path), host),
                Selection::Invalid("?product="),
                "{path:?}"
            );
        }
        for search in ["?status=blocked", "?q=pump"] {
            assert_eq!(
                selection_from_search_path(
                    search,
                    Some("/holdings/acme/services/assets/maintenance/blocked"),
                    host
                ),
                Selection::Product(Product::Assets),
                "{search:?}"
            );
        }
        for search in ["?status=blocked", "?q=pump"] {
            assert_eq!(
                selection_from_search_path(
                    search,
                    Some("/holdings/acme/branches/main/services/assets/maintenance/blocked"),
                    host
                ),
                Selection::Product(Product::Assets),
                "{search:?}"
            );
        }
        for search in ["?status=blocked", "?q=pump"] {
            assert_eq!(
                selection_from_search_path(
                    search,
                    Some(
                        "/holdings/acme/branches/main/departments/ops/@record/services/assets/maintenance/blocked"
                    ),
                    host
                ),
                Selection::Product(Product::Assets),
                "{search:?}"
            );
        }
        for blocked_search in ["?status=open", "?status=blocked&status=blocked"] {
            assert_eq!(
                selection_from_search_path(
                    blocked_search,
                    Some("/holdings/acme/branches/main/services/assets/maintenance/blocked"),
                    host
                ),
                Selection::None,
                "{blocked_search:?}"
            );
        }
        for blocked_search in ["?status=open", "?status=blocked&status=blocked", "?q=a@b"] {
            assert_eq!(
                selection_from_search_path(
                    blocked_search,
                    Some(
                        "/holdings/acme/branches/main/departments/ops/@record/services/assets/maintenance/blocked"
                    ),
                    host
                ),
                Selection::None,
                "{blocked_search:?}"
            );
        }
        assert_eq!(
            selection_from_search_path(
                "",
                Some("/holdings/northstar/branches/main/services/assets/maintenance/blocked"),
                Some("northstar.jesadakorn.com")
            ),
            Selection::Product(Product::Assets)
        );
        for path in [
            "/holdings/acme/services/assets/maintenance/",
            "/holdings/acme/services/assets/maintenance/blocked/",
            "/holdings/acme/services/assets/maintenance/blocked/overview",
            "/holdings/acme/services/assets/maintenance/blockedx",
            "/holdings/acme/services/assets/maintenance/%62locked",
            "/holdings/other/services/assets/maintenance",
            "/holdings/other/services/assets/maintenance/blocked",
            "/holdings/ACME/services/assets/maintenance",
            "/holdings/%61cme/services/assets/maintenance/blocked",
            "/holdings/acme/@record/services/assets/maintenance",
            "/holdings/acme/branches/main/@record/services/assets/maintenance",
            "/holdings/acme/branches/main/departments/ops/@record/services/assets/maintenance",
            "/holdings/acme/departments/ops/branches/main/services/assets/maintenance/blocked",
            "/holdings/acme/branches/main/branches/east/services/assets/maintenance/blocked",
            "/holdings/acme/branches//services/assets/maintenance/blocked",
            "/holdings/acme/branches/%2e%2e/services/assets/maintenance/blocked",
            "/holdings/acme/branches/main%2Fevil/services/assets/maintenance",
            "/holdings/acme/branches/services/assets/maintenance/blocked",
            "/holdings/acme/branches/main/departments//services/assets/maintenance",
            "/holdings/acme/branches/main/services/assets/maintenance/blocked/",
            "/holdings/acme/branches/main/services/assets/maintenance/blocked/overview",
            "/holdings/acme/branches/main/services/assets/maintenance/%62locked",
            "/holdings/acme/branches/main/maintenance/blocked/overview",
            "/holdings/acme/foo/maintenance/blocked",
        ] {
            assert_eq!(
                selection_from_search_path("", Some(path), host),
                Selection::None,
                "{path:?}"
            );
        }
        for blocked_search in [
            "?status=open",
            "?status=open&status=blocked",
            "?status=blocked&status=blocked",
            "?status=%zz",
            "?%zz",
            "?q=%zz",
        ] {
            assert_eq!(
                selection_from_search_path(
                    blocked_search,
                    Some("/holdings/acme/services/assets/maintenance/blocked"),
                    host
                ),
                Selection::None,
                "{blocked_search:?}"
            );
        }
        for foreign in [
            Some("northstar.jesadakorn.com"),
            Some("evil.example"),
            None,
        ] {
            for path in [
                "/holdings/acme/services/assets/maintenance",
                "/holdings/acme/services/assets/maintenance/blocked",
                "/holdings/acme/branches/main/services/assets/maintenance/blocked",
                "/holdings/acme/branches/main/maintenance/blocked",
                "/holdings/acme/branches/main/departments/ops/@record/services/assets/maintenance/blocked",
                "/holdings/acme/@record/maintenance/blocked",
            ] {
                assert_eq!(
                    selection_from_search_path("", Some(path), foreign),
                    Selection::None,
                    "{path:?} {foreign:?}"
                );
            }
        }
        assert_eq!(
            selection_from_search_path(
                "",
                Some("/holdings/northstar/services/assets/maintenance/blocked"),
                Some("northstar.jesadakorn.com")
            ),
            Selection::Product(Product::Assets)
        );
    }

    #[test]
    fn bare_assets_accounting_path_selects_assets_only_on_authorized_hosts() {
        let host = Some("acme.jesadakorn.com");
        assert_eq!(
            selection_from_search_path("", Some("/assets/accounting"), host),
            Selection::Product(Product::Assets)
        );
        assert_eq!(
            selection_from_search_path(
                "?product=assets",
                Some("/assets/accounting"),
                host
            ),
            Selection::Product(Product::Assets)
        );
        assert_eq!(
            selection_from_search_path(
                "?product=finance",
                Some("/assets/accounting"),
                host
            ),
            Selection::Invalid("?product=")
        );
        assert_eq!(
            selection_from_search_path(
                "",
                Some("/assets/accounting"),
                Some("northstar.jesadakorn.com")
            ),
            Selection::Product(Product::Assets)
        );
        assert_eq!(
            selection_from_search_path(
                "",
                Some("/assets/accounting"),
                Some("evil.example")
            ),
            Selection::None
        );
        assert_eq!(
            selection_from_search_path("", Some("/assets/accounting"), None),
            Selection::None
        );
        for path in [
            "/assets/accounting/",
            "/assets/accountingx",
            "/assets/other",
            "/holdings/acme/services/assets/accounting",
        ] {
            assert_eq!(
                selection_from_search_path("", Some(path), host),
                Selection::None,
                "{path:?}"
            );
        }
    }

    #[test]
    fn bare_assets_accounting_detail_path_selects_assets_only_on_authorized_hosts() {
        let host = Some("acme.jesadakorn.com");
        assert_eq!(
            selection_from_search_path("", Some("/assets/accounting/fin-1"), host),
            Selection::Product(Product::Assets)
        );
        assert_eq!(
            selection_from_search_path(
                "?product=assets",
                Some("/assets/accounting/fin-1"),
                host
            ),
            Selection::Product(Product::Assets)
        );
        assert_eq!(
            selection_from_search_path(
                "?product=finance",
                Some("/assets/accounting/fin-1"),
                host
            ),
            Selection::Invalid("?product=")
        );
        assert_eq!(
            selection_from_search_path(
                "",
                Some("/assets/accounting/fin-1"),
                Some("evil.example")
            ),
            Selection::None
        );
        assert_eq!(
            selection_from_search_path("", Some("/assets/accounting/fin-1"), None),
            Selection::None
        );
        for path in [
            "/assets/accounting/",
            "/assets/accounting/fin-1/overview",
            "/assets/accounting/fin-1/",
            "/assets/accountingx/fin-1",
            "/assets/other/fin-1",
        ] {
            assert_eq!(
                selection_from_search_path("", Some(path), host),
                Selection::None,
                "{path:?}"
            );
        }
    }

    #[test]
    fn bare_assets_paths_select_assets_under_dom_and_blitz_prefixes() {
        let host = Some("acme.jesadakorn.com");
        for path in [
            "/dom/assets/maintenance",
            "/blitz/assets/maintenance",
            "/dom/assets/accounting",
            "/blitz/assets/accounting",
            "/dom/assets/accounting/fin-1",
            "/blitz/assets/accounting/fin-1",
        ] {
            assert_eq!(
                selection_from_search_path("", Some(path), host),
                Selection::Product(Product::Assets),
                "{path:?}"
            );
            assert_eq!(
                selection_from_search_path("?product=finance", Some(path), host),
                Selection::Invalid("?product="),
                "{path:?}"
            );
        }
        for path in [
            "/dom/assets/maintenance/",
            "/dom/assets/accounting/fin-1/overview",
        ] {
            assert_eq!(
                selection_from_search_path("", Some(path), host),
                Selection::None,
                "{path:?}"
            );
        }
    }

    #[test]
    fn bare_assets_register_path_selects_assets_only_on_registered_hosts() {
        let host = Some("acme.jesadakorn.com");
        for path in [
            "/assets/register",
            "/dom/assets/register",
            "/blitz/assets/register",
        ] {
            assert_eq!(
                selection_from_search_path("", Some(path), host),
                Selection::Product(Product::Assets),
                "{path:?}"
            );
            assert_eq!(
                selection_from_search_path("?product=assets", Some(path), host),
                Selection::Product(Product::Assets),
                "{path:?}"
            );
            assert_eq!(
                selection_from_search_path("?product=finance", Some(path), host),
                Selection::Invalid("?product="),
                "{path:?}"
            );
            assert_eq!(
                selection_from_search_path(
                    "?product=assets&product=assets",
                    Some(path),
                    host
                ),
                Selection::Invalid("?product="),
                "{path:?}"
            );
        }
        for search in [
            "?q=pump",
            "?product=assets&q=pump",
            "?recordSection=overview",
            "?section=overview",
        ] {
            assert_eq!(
                selection_from_search_path(search, Some("/assets/register"), host),
                Selection::Product(Product::Assets),
                "{search:?}"
            );
        }
        assert_eq!(
            selection_from_search_path(
                "",
                Some("/assets/register"),
                Some("northstar.jesadakorn.com")
            ),
            Selection::Product(Product::Assets)
        );
        for foreign in [Some("evil.example"), None] {
            assert_eq!(
                selection_from_search_path("", Some("/assets/register"), foreign),
                Selection::None,
                "{foreign:?}"
            );
        }
        for path in [
            "/assets/register/",
            "/assets/register/ast-1",
            "/assets/registerc",
            "/assets/other",
            "/assets//register",
            "/assets/register/../maintenance",
            "/assets/register/%2e%2e",
            "/dom/dom/assets/register",
            "/blitz/dom/assets/register",
            "/dom/blitz/assets/register",
            "/domx/assets/register",
        ] {
            assert_eq!(
                selection_from_search_path("", Some(path), host),
                Selection::None,
                "{path:?}"
            );
        }
        for search in [
            "?recordSection=bogus",
            "?recordSection=overview&recordSection=overview",
            "?recordSection=%zz",
            "?%zz",
            "?q=%zz",
            "?q=a%252fb",
            "?token=secret",
            "?tab=a//b",
        ] {
            assert_eq!(
                selection_from_search_path(search, Some("/assets/register"), host),
                Selection::None,
                "{search:?}"
            );
        }
    }

    #[test]
    fn canonical_assets_register_list_paths_select_assets_only_on_the_registered_host() {
        let host = Some("acme.jesadakorn.com");
        for path in [
            "/holdings/acme/services/assets/register",
            "/dom/holdings/acme/services/assets/register",
            "/blitz/holdings/acme/services/assets/register",
            "/holdings/acme/branches/main/services/assets/register",
            "/holdings/acme/departments/ops/services/assets/register",
            "/holdings/acme/branches/main/departments/ops/services/assets/register",
            "/dom/holdings/acme/branches/main/services/assets/register",
            "/blitz/holdings/acme/departments/ops/services/assets/register",
        ] {
            assert_eq!(
                selection_from_search_path("", Some(path), host),
                Selection::Product(Product::Assets),
                "{path:?}"
            );
            assert_eq!(
                selection_from_search_path("?product=assets", Some(path), host),
                Selection::Product(Product::Assets),
                "{path:?}"
            );
            assert_eq!(
                selection_from_search_path("?product=finance", Some(path), host),
                Selection::Invalid("?product="),
                "{path:?}"
            );
        }
        for search in ["?q=pump", "?recordSection=overview"] {
            assert_eq!(
                selection_from_search_path(
                    search,
                    Some("/holdings/acme/branches/main/services/assets/register"),
                    host
                ),
                Selection::Product(Product::Assets),
                "{search:?}"
            );
        }
        assert_eq!(
            selection_from_search_path(
                "",
                Some("/holdings/northstar/services/assets/register"),
                Some("northstar.jesadakorn.com")
            ),
            Selection::Product(Product::Assets)
        );
        for path in [
            "/holdings/acme/services/assets/register/",
            "/holdings/acme/services/assets/registerx",
            "/holdings/other/services/assets/register",
            "/holdings/other/branches/main/services/assets/register",
            "/holdings/ACME/services/assets/register",
            "/holdings/%61cme/services/assets/register",
            "/holdings/acme/@record/services/assets/register",
            "/holdings/acme/branches/main/@record/services/assets/register",
            "/holdings/acme/departments/ops/branches/main/services/assets/register",
            "/holdings/acme/branches/main/branches/east/services/assets/register",
            "/holdings/acme/branches//services/assets/register",
            "/holdings/acme/branches/%2e%2e/services/assets/register",
            "/holdings/acme/branches/main%2Fevil/services/assets/register",
            "/holdings/acme/branches/services/assets/register",
            "/holdings/acme/branches/main/departments//services/assets/register",
            "/holdings/acme/foo/services/assets/register",
        ] {
            assert_eq!(
                selection_from_search_path("", Some(path), host),
                Selection::None,
                "{path:?}"
            );
        }
        for search in [
            "?recordSection=bogus",
            "?recordSection=overview&recordSection=overview",
            "?recordSection=%zz",
            "?%zz",
            "?q=%zz",
        ] {
            assert_eq!(
                selection_from_search_path(
                    search,
                    Some("/holdings/acme/services/assets/register"),
                    host
                ),
                Selection::None,
                "{search:?}"
            );
        }
        for foreign in [
            Some("northstar.jesadakorn.com"),
            Some("evil.example"),
            None,
        ] {
            for path in [
                "/holdings/acme/services/assets/register",
                "/holdings/acme/branches/main/services/assets/register",
            ] {
                assert_eq!(
                    selection_from_search_path("", Some(path), foreign),
                    Selection::None,
                    "{path:?} {foreign:?}"
                );
            }
        }
    }

    #[test]
    fn assets_detail_paths_select_assets_only_on_registered_hosts() {
        let host = Some("acme.jesadakorn.com");
        for path in [
            "/assets/acme/asset/asset-1",
            "/assets/acme/plan/plan-1",
            "/assets/acme/financial-asset/financial-1",
            "/dom/assets/acme/asset/asset-1",
            "/blitz/assets/acme/work/work-1",
            "/dom/assets/acme/plan/plan-1",
            "/blitz/assets/acme/financial-asset/financial-1",
            "/holdings/acme/services/assets/register/ast-1",
            "/holdings/acme/services/assets/register/ast-1/overview",
            "/holdings/acme/branches/main/services/assets/register/ast-1",
            "/holdings/acme/branches/main/departments/ops/services/assets/register/ast-1",
            "/holdings/acme/services/assets/maintenance/work-1",
            "/holdings/acme/services/assets/plans/plan-1",
            "/holdings/acme/services/assets/accounting/fin-1",
            "/holdings/acme/@record/services/assets/register/ast-1",
            "/blitz/holdings/acme/services/assets/register/ast-1",
            "/dom/holdings/acme/services/assets/register/ast-1/overview",
            "/blitz/holdings/acme/branches/main/services/assets/register/ast-1",
            "/dom/holdings/acme/branches/main/departments/ops/services/assets/register/ast-1",
            "/dom/holdings/acme/services/assets/maintenance/work-1",
            "/blitz/holdings/acme/services/assets/plans/plan-1",
            "/dom/holdings/acme/services/assets/accounting/fin-1",
            "/blitz/holdings/acme/@record/services/assets/register/ast-1",
        ] {
            assert_eq!(
                selection_from_search_path("", Some(path), host),
                Selection::Product(Product::Assets),
                "{path:?}"
            );
            assert_eq!(
                selection_from_search_path("?product=assets", Some(path), host),
                Selection::Product(Product::Assets),
                "{path:?}"
            );
            assert_eq!(
                selection_from_search_path("?product=finance", Some(path), host),
                Selection::Invalid("?product="),
                "{path:?}"
            );
        }
        assert_eq!(
            selection_from_search_path(
                "?recordSection=overview",
                Some("/blitz/assets/acme/asset/asset-1"),
                host
            ),
            Selection::Product(Product::Assets)
        );
        assert_eq!(
            selection_from_search_path(
                "?recordSection=bogus",
                Some("/blitz/assets/acme/asset/asset-1"),
                host
            ),
            Selection::None
        );
        assert_eq!(
            selection_from_search_path(
                "?recordSection=overview",
                Some("/assets/acme/asset/asset-1"),
                host
            ),
            Selection::Product(Product::Assets)
        );
        assert_eq!(
            selection_from_search_path(
                "?recordSection=bogus",
                Some("/assets/acme/asset/asset-1"),
                host
            ),
            Selection::None
        );
        for path in [
            "/dom/assets/other/asset/asset-1",
            "/dom/assets/acme/bogus/record-1",
            "/dom/assets/acme/asset/",
            "/dom/assets/acme/asset/asset-1/",
            "/dom/assets/acme/asset/asset-1/extra",
            "/dom/assets/acme/asset/has space",
            "/dom/assets/acme/asset/%2e%2e",
            "/blitz/holdings/other/services/assets/register/ast-1",
            "/blitz/holdings/ACME/services/assets/register/ast-1",
            "/dom/holdings/acme/services/assets/register/",
            "/dom/holdings/acme/services/assets/register/ast-1/bogus",
            "/blitz/holdings/acme/branches/services/assets/register/ast-1",
            "/blitz/dom/holdings/acme/services/assets/register/ast-1",
            "/blitz/dom/assets/acme/asset/asset-1",
            "/domx/assets/acme/asset/asset-1",
            "/dom/dom/assets/acme/asset/asset-1",
            "/dom/blitz/assets/acme/asset/asset-1",
        ] {
            assert_eq!(
                selection_from_search_path("", Some(path), host),
                Selection::None,
                "{path:?}"
            );
        }
        for foreign in [
            Some("northstar.jesadakorn.com"),
            Some("evil.example"),
            None,
        ] {
            assert_eq!(
                selection_from_search_path(
                    "",
                    Some("/dom/assets/acme/asset/asset-1"),
                    foreign
                ),
                Selection::None,
                "{foreign:?}"
            );
            assert_eq!(
                selection_from_search_path(
                    "",
                    Some("/blitz/holdings/acme/services/assets/register/ast-1"),
                    foreign
                ),
                Selection::None,
                "{foreign:?}"
            );
            assert_eq!(
                selection_from_search_path("", Some("/assets/acme/asset/asset-1"), foreign),
                Selection::None,
                "{foreign:?}"
            );
            assert_eq!(
                selection_from_search_path(
                    "",
                    Some("/holdings/acme/services/assets/register/ast-1"),
                    foreign
                ),
                Selection::None,
                "{foreign:?}"
            );
        }
    }

    #[test]
    fn section_route_from_keeps_arg_precedence_over_env_setting() {
        let args = |value: &str| vec!["--product".to_owned(), value.to_owned()];
        assert_eq!(
            section_route_from(Product::People, &args("benefits"), Some("people")),
            Some("/?product=benefits".to_owned())
        );
        assert_eq!(
            section_route_from(Product::Sales, &args("marketing"), Some("ecommerce")),
            Some("/?product=marketing".to_owned())
        );
        assert_eq!(
            section_route_from(Product::Sales, &args("sales"), Some("marketing")),
            None
        );
        assert_eq!(
            section_route_from(Product::People, &[], Some("benefits")),
            Some("/?product=benefits".to_owned())
        );
        assert_eq!(section_route_from(Product::People, &[], Some("people")), None);
        assert_eq!(section_route_from(Product::People, &[], None), None);
        assert_eq!(
            section_route_from(Product::People, &["--product".to_owned()], Some("benefits")),
            None
        );
        assert_eq!(
            section_route_from(Product::Admin, &args("brand"), Some("commercial")),
            Some("/?product=brand".to_owned())
        );
    }
}
