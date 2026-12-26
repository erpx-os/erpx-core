use erpx_client::Transport;
use serde::de::DeserializeSeed;

use crate::select::Product;

pub const PATH: &str = "/api/v1/catalog/verify";
const CONTEXT_REQUIRED: &str = "catalog verification needs an explicit company context: select your company context in ERPX, then retry the launch";

pub fn context_required(reason: &str) -> bool {
    reason.contains(CONTEXT_REQUIRED)
}
const MAX: usize = 1_048_576;

pub struct Bundle {
    manifest: String,
    package: String,
    product: String,
    publisher: String,
    version: String,
    entrypoint: String,
    companies: Vec<String>,
}

fn safe_route(route: &str) -> bool {
    let lowered = route.to_ascii_lowercase();
    !(route.is_empty()
        || !route.starts_with('/')
        || route.starts_with("//")
        || route.contains("://")
        || route.contains('\\')
        || route.contains('?')
        || route.contains('#')
        || route.chars().any(|ch| ch.is_control() || ch.is_whitespace())
        || route.split('/').any(|segment| segment == "..")
        || lowered.contains("%2e")
        || lowered.contains("%2f")
        || lowered.contains("%5c"))
}

fn accepted_route(entrypoint: &str, slug: &str) -> bool {
    let root = format!("/{slug}");
    entrypoint == root
        || entrypoint
            .strip_prefix(&root)
            .is_some_and(|rest| rest.starts_with('/'))
}

enum V {
    S(String),
    B,
    N(String),
    Z,
    A(Vec<V>),
    O(Vec<(String, V)>),
}

struct Seed(usize);

impl<'de> serde::de::DeserializeSeed<'de> for Seed {
    type Value = V;

    fn deserialize<D>(self, deserializer: D) -> Result<V, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        if self.0 > 32 {
            return Err(<D::Error as serde::de::Error>::custom("nesting too deep"));
        }
        deserializer.deserialize_any(Visit { depth: self.0 })
    }
}

struct Visit {
    depth: usize,
}

impl<'de> serde::de::Visitor<'de> for Visit {
    type Value = V;

    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("a JSON value")
    }

    fn visit_bool<E>(self, _value: bool) -> Result<V, E> {
        Ok(V::B)
    }

    fn visit_i64<E>(self, value: i64) -> Result<V, E> {
        Ok(V::N(value.to_string()))
    }

    fn visit_u64<E>(self, value: u64) -> Result<V, E> {
        Ok(V::N(value.to_string()))
    }

    fn visit_f64<E>(self, value: f64) -> Result<V, E>
    where
        E: serde::de::Error,
    {
        match serde_json::Number::from_f64(value) {
            Some(number) => Ok(V::N(number.to_string())),
            None => Err(<E as serde::de::Error>::custom("invalid number")),
        }
    }

    fn visit_str<E>(self, value: &str) -> Result<V, E> {
        Ok(V::S(value.to_owned()))
    }

    fn visit_string<E>(self, value: String) -> Result<V, E> {
        Ok(V::S(value))
    }

    fn visit_none<E>(self) -> Result<V, E> {
        Ok(V::Z)
    }

    fn visit_unit<E>(self) -> Result<V, E> {
        Ok(V::Z)
    }

    fn visit_seq<A>(self, mut seq: A) -> Result<V, A::Error>
    where
        A: serde::de::SeqAccess<'de>,
    {
        let mut items = Vec::new();
        while let Some(item) = seq.next_element_seed(Seed(self.depth + 1))? {
            items.push(item);
        }
        Ok(V::A(items))
    }

    fn visit_map<A>(self, mut map: A) -> Result<V, A::Error>
    where
        A: serde::de::MapAccess<'de>,
    {
        let mut fields: Vec<(String, V)> = Vec::new();
        while let Some(key) = map.next_key::<String>()? {
            if fields.iter().any(|(seen, _)| seen == &key) {
                return Err(<A::Error as serde::de::Error>::custom("duplicate key"));
            }
            let value = map.next_value_seed(Seed(self.depth + 1))?;
            fields.push((key, value));
        }
        Ok(V::O(fields))
    }
}

fn parse(text: &str) -> Option<V> {
    let mut de = serde_json::Deserializer::from_str(text);
    let value = Seed(0).deserialize(&mut de).ok()?;
    de.end().ok()?;
    Some(value)
}

fn obj(value: &V) -> Option<&Vec<(String, V)>> {
    match value {
        V::O(fields) => Some(fields),
        _ => None,
    }
}

fn field<'a>(fields: &'a [(String, V)], key: &str) -> Option<&'a V> {
    fields.iter().find(|(name, _)| name == key).map(|(_, v)| v)
}

fn text(value: Option<&V>) -> Option<&str> {
    match value {
        Some(V::S(value)) => Some(value),
        _ => None,
    }
}

fn list(value: Option<&V>) -> Option<Vec<String>> {
    match value {
        Some(V::A(items)) => items
            .iter()
            .map(|item| match item {
                V::S(item) => Some(item.clone()),
                _ => None,
            })
            .collect(),
        _ => None,
    }
}

fn clean(value: &str) -> bool {
    !value.is_empty() && value.chars().count() <= 512 && !value.chars().any(char::is_control)
}

fn b64(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.is_empty() || bytes.len() % 4 != 0 {
        return false;
    }
    let pad = bytes.iter().rev().take_while(|b| **b == b'=').count();
    pad <= 2
        && bytes[..bytes.len() - pad]
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/'))
}

fn bundle_from(manifest: &str, package: &str, slug: &str) -> Option<Bundle> {
    if manifest.is_empty() || manifest.len() > MAX || !b64(package) {
        return None;
    }
    let value = parse(manifest)?;
    let fields = obj(&value)?;
    match field(fields, "schema") {
        Some(V::N(raw)) if raw == "1" => {}
        _ => return None,
    }
    let product = text(field(fields, "product_id"))?;
    let valid_product = !product.is_empty()
        && product.len() <= 128
        && product
            .as_bytes()
            .first()
            .is_some_and(|b| b.is_ascii_alphanumeric())
        && product
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '-' | '_'));
    let bound_product = product.rsplit('.').next() == Some(slug)
        && product.split('.').all(|part| !part.is_empty());
    if !valid_product || !bound_product {
        return None;
    }
    let publisher = text(field(fields, "publisher"))?;
    if !clean(publisher) || !clean(text(field(fields, "owner"))?) {
        return None;
    }
    let version_raw = text(field(fields, "version"))?;
    let mut parts = version_raw.split('.');
    let major: u32 = parts.next()?.parse().ok()?;
    let minor: u32 = parts.next()?.parse().ok()?;
    let patch: u32 = parts.next()?.parse().ok()?;
    if parts.next().is_some()
        || ![major, minor, patch]
            .iter()
            .zip(version_raw.split('.'))
            .all(|(n, raw)| {
                !raw.is_empty()
                    && raw.bytes().all(|b| b.is_ascii_digit())
                    && raw.parse::<u32>() == Ok(*n)
            })
    {
        return None;
    }
    let digest = text(field(fields, "digest"))?;
    if digest.len() != 64
        || !digest
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    {
        return None;
    }
    if !clean(text(field(fields, "signature"))?) {
        return None;
    }
    let positive_major = |key: &str| {
        matches!(field(fields, key), Some(V::N(raw)) if !raw.is_empty() && raw.bytes().all(|b| b.is_ascii_digit()) && raw.parse::<u32>().is_ok_and(|major| major > 0))
    };
    if !positive_major("provides_api_major") || !positive_major("requires_api_major_min") {
        return None;
    }
    let entrypoint = text(field(fields, "entrypoint"))?;
    let routes = list(field(fields, "routes"))?;
    if routes.is_empty()
        || !routes.iter().all(|route| safe_route(route))
        || !routes.iter().all(|route| accepted_route(route, slug))
        || !routes.iter().any(|route| route == entrypoint)
    {
        return None;
    }
    let surfaces = list(field(fields, "surfaces"))?;
    let duplicate = surfaces
        .iter()
        .enumerate()
        .any(|(index, surface)| surfaces[..index].contains(surface));
    if surfaces.is_empty()
        || duplicate
        || !surfaces
            .iter()
            .all(|surface| matches!(surface.as_str(), "standalone" | "shell" | "window"))
        || !surfaces.iter().any(|surface| surface == "standalone")
    {
        return None;
    }
    let Some(permissions) = field(fields, "permissions").and_then(|v| list(Some(v))) else {
        return None;
    };
    let valid_permission = |permission: &str| {
        !permission.is_empty()
            && permission.len() <= 128
            && permission
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
    };
    if !permissions.iter().all(|permission| valid_permission(permission)) {
        return None;
    }
    let duplicate_permission = permissions
        .iter()
        .enumerate()
        .any(|(index, permission)| permissions[..index].contains(permission));
    if duplicate_permission {
        return None;
    }
    let companies = match field(fields, "companies") {
        Some(value) => list(Some(value))?,
        None => Vec::new(),
    };
    let duplicate_company = companies
        .iter()
        .enumerate()
        .any(|(index, company)| companies[..index].contains(company));
    if duplicate_company || !companies.iter().all(|company| clean(company)) {
        return None;
    }
    Some(Bundle {
        manifest: manifest.to_owned(),
        package: package.to_owned(),
        product: product.to_owned(),
        publisher: publisher.to_owned(),
        version: format!("{major}.{minor}.{patch}"),
        entrypoint: entrypoint.to_owned(),
        companies,
    })
}

fn verify<T: Transport>(
    transport: &T,
    base: &str,
    headers: &[(String, String)],
    bundle: &Bundle,
) -> Result<(), String> {
    let body = format!(
        "{{\"manifest\":{},\"package_b64\":\"{}\"}}",
        bundle.manifest, bundle.package
    );
    if body.len() > MAX {
        return Err("catalog bundle exceeds the verification size limit".to_owned());
    }
    let mut sent: Vec<(String, String)> = headers
        .iter()
        .filter(|(name, _)| !name.eq_ignore_ascii_case("content-type"))
        .cloned()
        .collect();
    sent.push(("content-type".to_owned(), "application/json".to_owned()));
    let url = format!("{}{}", base.trim_end_matches('/'), PATH);
    let response = transport
        .post(&url, &sent, &body)
        .map_err(|error| format!("catalog verification transport failed: {error}"))?;
    let value = parse(&response.body);
    let verdict = value
        .as_ref()
        .and_then(obj)
        .and_then(|fields| text(field(fields, "verdict")))
        .map(str::to_owned);
    if response.status != 200 {
        let code = erpx_client::wire::error_code(&response.body);
        if response.status == 409
            && matches!(
                code.as_deref(),
                Some("WORK_CONTEXT_CHANGED" | "COMPANY_REQUIRED" | "COMPANY_CONTEXT_REQUIRED")
            )
        {
            return Err(CONTEXT_REQUIRED.to_owned());
        }
        return Err(match verdict {
            Some(verdict) => format!("catalog verification denied ({verdict})"),
            None => format!("catalog verification denied: HTTP {}", response.status),
        });
    }
    let Some(value) = value else {
        return Err("catalog verification response is invalid".to_owned());
    };
    let Some(fields) = obj(&value) else {
        return Err("catalog verification response is invalid".to_owned());
    };
    match text(field(fields, "verdict")) {
        Some("valid") => {}
        Some(verdict) => return Err(format!("catalog verification denied ({verdict})")),
        None => return Err("catalog verification response is invalid".to_owned()),
    }
    if text(field(fields, "product_id")) == Some(bundle.product.as_str())
        && text(field(fields, "publisher")) == Some(bundle.publisher.as_str())
        && text(field(fields, "version")) == Some(bundle.version.as_str())
    {
        Ok(())
    } else {
        Err("catalog verification identity does not match the bundle".to_owned())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Builtin,
    External,
}

#[cfg(not(target_arch = "wasm32"))]
fn present(name: &str) -> bool {
    std::env::var_os(name).is_some()
}

#[cfg(target_arch = "wasm32")]
#[allow(dead_code)]
fn present(_name: &str) -> bool {
    false
}

fn launch_kind(
    manifest: bool,
    package: bool,
    marker: Option<&str>,
    trust: bool,
) -> Result<Kind, String> {
    match marker {
        Some("1") => Ok(Kind::External),
        Some(_) => Err("catalog external marker is invalid; expected 1".to_owned()),
        None if manifest || package || trust => Ok(Kind::External),
        None => Ok(Kind::Builtin),
    }
}

#[cfg(any(not(target_arch = "wasm32"), test))]
fn bound_pin(
    anchor: Option<&str>,
    fingerprint: Option<&str>,
    origin: &str,
) -> Result<Option<String>, String> {
    let Some(fingerprint) = fingerprint else {
        return Ok(None);
    };
    let Some(anchor) = anchor else {
        return Err("catalog trust pin has no trust anchor".to_owned());
    };
    if origin_of(anchor).as_deref() != Some(origin) {
        return Err("catalog trust anchor does not match the product base authority".to_owned());
    }
    if !origin.starts_with("https://") {
        return Err("catalog trust pin requires an https product base".to_owned());
    }
    erpx_client::normalize_fingerprint(fingerprint)
        .map(Some)
        .ok_or_else(|| "catalog trust fingerprint is invalid".to_owned())
}

fn verify_headers(
    stand: &crate::select::Stand,
    product: Product,
    scoped: Option<Option<String>>,
) -> Vec<(String, String)> {
    let mut headers = stand.headers.clone();
    let mut context = crate::select::context(product.prefix());
    if product == Product::Pos {
        context = context.map(|context| {
            let context = context.with_module("pos").with_destination("pos");
            match crate::select::setting("ERPX_INBOX_COOKIE") {
                Some(cookie) => context.with_proof(cookie),
                None => context,
            }
        });
    }
    #[cfg(not(target_arch = "wasm32"))]
    let requested = context.as_ref().map(|context| context.company().to_owned());
    if let Some(context) = context {
        headers.push((
            "x-erpx-context-company".to_owned(),
            context.company().to_owned(),
        ));
        headers.push((
            "x-erpx-context-assignment".to_owned(),
            context.assignment().to_owned(),
        ));
        headers.push((
            "x-erpx-context-revision".to_owned(),
            context.revision().to_string(),
        ));
        headers.push((
            "x-erpx-context-assignment-version".to_owned(),
            context.assignment_version().to_string(),
        ));
        if let Some(branch) = context.branch() {
            headers.push(("x-erpx-workspace-branch".to_owned(), branch.to_owned()));
        }
        if let Some(department) = context.department() {
            headers.push((
                "x-erpx-workspace-department".to_owned(),
                department.to_owned(),
            ));
        }
        if let Some(module) = context.module() {
            headers.push(("x-erpx-context-module".to_owned(), module.to_owned()));
        }
        if let Some(destination) = context.destination() {
            headers.push((
                "x-erpx-context-destination".to_owned(),
                destination.to_owned(),
            ));
        }
        if let Some(proof) = context.proof() {
            headers.push(("x-erpx-context-proof".to_owned(), proof.to_owned()));
        }
    }
    #[cfg(target_arch = "wasm32")]
    with_requested_company(
        &mut headers,
        match scoped {
            Some(company) => company,
            None => crate::select::stored_company_selector(),
        },
    );
    #[cfg(not(target_arch = "wasm32"))]
    with_requested_company(
        &mut headers,
        requested_selector(
            scoped,
            requested,
            crate::select::setting(&format!("ERPX_{}_COMPANY", product.prefix())),
        ),
    );
    headers
}

#[cfg(any(not(target_arch = "wasm32"), test))]
fn requested_selector(
    scoped: Option<Option<String>>,
    context_company: Option<String>,
    env_company: Option<String>,
) -> Option<String> {
    match scoped {
        Some(company) => company,
        None => context_company.or(env_company),
    }
}

fn with_requested_company(headers: &mut Vec<(String, String)>, selector: Option<String>) {
    let Some(selector) = selector.filter(|value| crate::select::valid_company_selector(value))
    else {
        return;
    };
    if headers
        .iter()
        .any(|(name, _)| name.eq_ignore_ascii_case("x-erpx-requested-company"))
    {
        return;
    }
    headers.push(("x-erpx-requested-company".to_owned(), selector));
}

#[cfg(any(not(target_arch = "wasm32"), test))]
fn effective_company(headers: &[(String, String)]) -> Option<String> {
    let mut cookies: Vec<(String, String)> = Vec::new();
    let mut requested: Option<String> = None;
    let mut context: Option<String> = None;
    for (name, value) in headers {
        if name.eq_ignore_ascii_case("cookie") {
            for pair in value.split(';') {
                let Some(rest) = pair.trim().strip_prefix("erpx_company_") else {
                    continue;
                };
                let Some((holding, company)) = rest.split_once('=') else {
                    continue;
                };
                let company = company.trim();
                if company.is_empty() {
                    continue;
                }
                if cookies.iter().any(|(seen, seen_value)| {
                    seen.as_str() == holding && seen_value.as_str() != company
                }) {
                    return None;
                }
                if !cookies.iter().any(|(seen, seen_value)| {
                    seen.as_str() == holding && seen_value.as_str() == company
                }) {
                    cookies.push((holding.to_owned(), company.to_owned()));
                }
            }
        } else if name.eq_ignore_ascii_case("x-erpx-requested-company") && !value.is_empty() {
            if requested.as_deref().is_some_and(|seen| seen != value.as_str()) {
                return None;
            }
            requested = Some(value.clone());
        } else if name.eq_ignore_ascii_case("x-erpx-context-company") && !value.is_empty() {
            if context.as_deref().is_some_and(|seen| seen != value.as_str()) {
                return None;
            }
            context = Some(value.clone());
        }
    }
    cookies
        .into_iter()
        .next()
        .map(|(_, value)| value)
        .or(requested)
        .or(context)
}

#[cfg(any(not(target_arch = "wasm32"), test))]
fn company_authorized(companies: &[String], company: Option<&str>) -> Result<(), String> {
    if companies.is_empty() {
        return Ok(());
    }
    match company {
        Some(company) if companies.iter().any(|scoped| scoped == company) => Ok(()),
        Some(_) => Err(
            "external catalog bundle is not authorized for the selected company".to_owned(),
        ),
        None => Err(CONTEXT_REQUIRED.to_owned()),
    }
}

#[cfg(any(not(target_arch = "wasm32"), test))]
struct GlobalPin {
    base: Option<String>,
    anchor: Option<String>,
    fingerprint: Option<String>,
}

#[cfg(any(not(target_arch = "wasm32"), test))]
fn parse_global_pin(input: &str) -> Result<GlobalPin, String> {
    let err = || "client configuration is invalid".to_owned();
    let value = parse(input).ok_or_else(err)?;
    let fields = obj(&value).ok_or_else(err)?;
    match field(fields, "version") {
        Some(V::N(raw)) if raw == "1" => {}
        _ => return Err(err()),
    }
    let mut pin = GlobalPin {
        base: None,
        anchor: None,
        fingerprint: None,
    };
    for (name, value) in fields {
        match name.as_str() {
            "version" => {}
            "baseUrl" | "holdingSlug" | "trustAnchor" | "trustAnchorFingerprint" => {
                let Some(text_value) = text(Some(value)) else {
                    return Err(err());
                };
                let slot = match name.as_str() {
                    "baseUrl" => &mut pin.base,
                    "trustAnchor" => &mut pin.anchor,
                    "trustAnchorFingerprint" => &mut pin.fingerprint,
                    _ => continue,
                };
                if slot.replace(text_value.to_owned()).is_some() {
                    return Err(err());
                }
            }
            _ => return Err(err()),
        }
    }
    Ok(pin)
}

#[cfg(any(not(target_arch = "wasm32"), test))]
fn parse_port(digits: &str) -> Option<u16> {
    if digits.is_empty() || digits.len() > 5 || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    digits.parse::<u16>().ok()
}

#[cfg(any(not(target_arch = "wasm32"), test))]
fn split_authority(authority: &str) -> Option<(String, String, Option<u16>)> {
    let lower = authority.to_ascii_lowercase();
    if let Some(rest) = lower.strip_prefix('[') {
        let end = rest.find(']')?;
        let host = &rest[..end];
        if host.is_empty() {
            return None;
        }
        let tail = &rest[end + 1..];
        let port = if tail.is_empty() {
            None
        } else {
            Some(parse_port(tail.strip_prefix(':')?)?)
        };
        return Some((format!("[{host}]"), host.to_owned(), port));
    }
    match lower.rsplit_once(':') {
        Some((host, digits)) => {
            let port = parse_port(digits)?;
            if host.is_empty() {
                return None;
            }
            Some((host.to_owned(), host.to_owned(), Some(port)))
        }
        None => {
            if lower.is_empty() {
                return None;
            }
            Some((lower.clone(), lower, None))
        }
    }
}

#[cfg(any(not(target_arch = "wasm32"), test))]
fn origin_parts(value: &str) -> Option<(String, String, String)> {
    if value.is_empty()
        || value
            .chars()
            .any(|ch| ch.is_control() || ch.is_whitespace() || ch == '\\')
    {
        return None;
    }
    let (scheme, rest) = value.split_once("://")?;
    let scheme = scheme.to_ascii_lowercase();
    if scheme != "http" && scheme != "https" {
        return None;
    }
    if rest.contains('@') || rest.contains('?') || rest.contains('#') {
        return None;
    }
    let authority = rest.split('/').next()?;
    let (display, host, port) = split_authority(authority)?;
    let default_port = if scheme == "http" { 80 } else { 443 };
    let normalized = match port {
        Some(port) if port != default_port => format!("{display}:{port}"),
        _ => display,
    };
    Some((scheme, host, normalized))
}

#[cfg(any(not(target_arch = "wasm32"), test))]
fn origin_of(value: &str) -> Option<String> {
    let (scheme, _, authority) = origin_parts(value)?;
    Some(format!("{scheme}://{authority}"))
}

#[cfg(not(target_arch = "wasm32"))]
fn read_client_config_text(path: &str) -> Result<String, String> {
    use std::io::Read;
    let path = std::path::Path::new(path);
    if !path.is_absolute() {
        return Err("client configuration path must be absolute".to_owned());
    }
    let unavailable = || "client configuration is unavailable".to_owned();
    let link = std::fs::symlink_metadata(path).map_err(|_| unavailable())?;
    if link.file_type().is_symlink() || !link.is_file() || link.len() > 32 * 1024 {
        return Err(unavailable());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if link.permissions().mode() & 0o077 != 0 {
            return Err(unavailable());
        }
    }
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        #[cfg(target_os = "linux")]
        options.custom_flags(131_072);
        #[cfg(any(
            target_os = "macos",
            target_os = "freebsd",
            target_os = "netbsd",
            target_os = "openbsd",
            target_os = "dragonfly"
        ))]
        options.custom_flags(256);
    }
    let file = options.open(path).map_err(|_| unavailable())?;
    let meta = file.metadata().map_err(|_| unavailable())?;
    if !meta.is_file() || meta.len() > 32 * 1024 {
        return Err(unavailable());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if meta.permissions().mode() & 0o077 != 0 {
            return Err(unavailable());
        }
    }
    let mut text = String::new();
    file.take(32 * 1024 + 1)
        .read_to_string(&mut text)
        .map_err(|_| "client configuration is invalid".to_owned())?;
    Ok(text)
}

#[cfg(not(target_arch = "wasm32"))]
fn global_bound_pin(origin: &str) -> Result<Option<String>, String> {
    let Some(path) = crate::select::setting("ERPX_CLIENT_CONFIG") else {
        return if present("ERPX_CLIENT_CONFIG") {
            Err("client configuration is unavailable".to_owned())
        } else {
            Ok(None)
        };
    };
    let text = read_client_config_text(&path)?;
    let parsed = parse_global_pin(&text)?;
    let anchor = parsed
        .anchor
        .or_else(|| parsed.base.as_deref().and_then(origin_of));
    bound_pin(anchor.as_deref(), parsed.fingerprint.as_deref(), origin)
}

#[cfg(not(target_arch = "wasm32"))]
struct StandTransport {
    fingerprint: Option<String>,
}

#[cfg(not(target_arch = "wasm32"))]
impl StandTransport {
    fn send(
        &self,
        method: &str,
        url: &str,
        headers: &[(String, String)],
        body: Option<&str>,
    ) -> Result<erpx_client::TransportResponse, String> {
        use std::io::Write;
        let tool = curl_tool().ok_or_else(|| "curl unavailable at a trusted path".to_owned())?;
        let pinned = match &self.fingerprint {
            Some(pin) => Some(pinned_curl_args(url, pin)?),
            None => None,
        };
        let config = curl_config(headers)?;
        let body_file = match body {
            Some(data) => Some(write_private_temp(data.as_bytes())?),
            None => None,
        };
        let mut cmd = std::process::Command::new(tool);
        cmd.args([
            "-q",
            "-sS",
            "--proxy",
            "",
            "-X",
            method,
            "-w",
            "\n%{http_code}",
            "--max-time",
            "20",
            "--max-filesize",
            "16777216",
            "-K",
            "-",
        ]);
        if let Some((pin_arg, cert)) = &pinned {
            cmd.args(["--pinnedpubkey", pin_arg, "--cacert"]);
            cmd.arg(cert.as_os_str());
        }
        if let Some(file) = &body_file {
            cmd.arg("--data-binary");
            cmd.arg(format!("@{}", file.0.display()));
        }
        cmd.arg(url)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped());
        let mut child = cmd
            .spawn()
            .map_err(|error| format!("curl unavailable: {error}"))?;
        let mut stdin = child.stdin.take();
        let writer = std::thread::spawn(move || {
            if let Some(mut pipe) = stdin.take() {
                let _ = pipe.write_all(config.as_bytes());
            }
        });
        let output = child
            .wait_with_output()
            .map_err(|error| error.to_string())?;
        let _ = writer.join();
        drop(body_file);
        if !output.status.success() {
            let text = String::from_utf8_lossy(&output.stderr).trim().to_owned();
            return Err(if text.is_empty() {
                "curl failed".to_owned()
            } else {
                text
            });
        }
        let text = String::from_utf8_lossy(&output.stdout).into_owned();
        let Some(split) = text.rfind('\n') else {
            return Err("curl response is missing its status".to_owned());
        };
        let status: u16 = text[split + 1..]
            .trim()
            .parse()
            .map_err(|_| "curl response status is invalid".to_owned())?;
        Ok(erpx_client::TransportResponse {
            status,
            body: text[..split].to_owned(),
        })
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Transport for StandTransport {
    fn get(
        &self,
        url: &str,
        headers: &[(String, String)],
    ) -> Result<erpx_client::TransportResponse, String> {
        self.send("GET", url, headers, None)
    }

    fn post(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<erpx_client::TransportResponse, String> {
        self.send("POST", url, headers, Some(body))
    }

    fn patch(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<erpx_client::TransportResponse, String> {
        self.send("PATCH", url, headers, Some(body))
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn stand_transport(prefix: &str, stand: &crate::select::Stand) -> Result<StandTransport, String> {
    let origin =
        origin_of(&stand.base).ok_or_else(|| "catalog product base URL is invalid".to_owned())?;
    let anchor_key = format!("ERPX_{prefix}_CATALOG_TRUST_ANCHOR");
    let fingerprint_key = format!("ERPX_{prefix}_CATALOG_TRUST_FINGERPRINT");
    let anchor = crate::select::setting(&anchor_key);
    let fingerprint = crate::select::setting(&fingerprint_key);
    let trust = (present(&anchor_key), present(&fingerprint_key));
    let pin = match (anchor.as_deref(), fingerprint.as_deref(), trust) {
        (None, None, (false, false)) => global_bound_pin(&origin)?,
        (Some(anchor), Some(fingerprint), _) => {
            bound_pin(Some(anchor), Some(fingerprint), &origin)?
        }
        _ => {
            return Err("catalog trust anchor and fingerprint must be set together".to_owned());
        }
    };
    Ok(StandTransport { fingerprint: pin })
}

#[cfg(not(target_arch = "wasm32"))]
fn url_host_port(url: &str) -> Option<(String, String, u16)> {
    let (scheme, rest) = url.split_once("://")?;
    let scheme = scheme.to_ascii_lowercase();
    if scheme != "http" && scheme != "https" {
        return None;
    }
    let authority = rest.split('/').next()?;
    let (_, host, port) = split_authority(authority)?;
    let port = port.unwrap_or(if scheme == "https" { 443 } else { 80 });
    Some((scheme, host, port))
}

#[cfg(not(target_arch = "wasm32"))]
fn pem_blocks(text: &str) -> Vec<String> {
    let mut blocks = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find("-----BEGIN CERTIFICATE-----") {
        let after = &rest[start..];
        let Some(end) = after.find("-----END CERTIFICATE-----") else {
            break;
        };
        let end = end + 25;
        blocks.push(after[..end].to_owned());
        rest = &after[end..];
    }
    blocks
}

#[cfg(not(target_arch = "wasm32"))]
const OPENSSL_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);

#[cfg(not(target_arch = "wasm32"))]
const S_CLIENT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

#[cfg(not(target_arch = "wasm32"))]
const OPENSSL_OUTPUT_LIMIT: usize = 1 << 20;

#[cfg(not(target_arch = "wasm32"))]
fn drain_limited(mut pipe: impl std::io::Read, limit: usize) -> (Vec<u8>, bool) {
    let mut buf = Vec::new();
    let mut overflow = false;
    let mut chunk = [0u8; 8192];
    loop {
        match pipe.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(count) => {
                if overflow {
                    continue;
                }
                if buf.len() + count > limit {
                    overflow = true;
                    buf.clear();
                } else {
                    buf.extend_from_slice(&chunk[..count]);
                }
            }
        }
    }
    (buf, overflow)
}

#[cfg(not(target_arch = "wasm32"))]
fn trusted_tool_candidate(
    env_value: Option<String>,
    candidates: &[std::path::PathBuf],
) -> Option<std::path::PathBuf> {
    let usable = |path: &std::path::Path| {
        if !path.is_file() {
            return false;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::metadata(path).is_ok_and(|meta| meta.permissions().mode() & 0o111 != 0)
        }
        #[cfg(not(unix))]
        {
            true
        }
    };
    if let Some(value) = env_value.filter(|value| !value.is_empty()) {
        let path = std::path::PathBuf::from(value);
        return path.is_absolute().then(|| path).filter(|path| usable(path));
    }
    candidates.iter().find(|path| usable(path)).cloned()
}

#[cfg(not(target_arch = "wasm32"))]
fn trusted_tool(name: &str, env: &str, probe_arg: &str) -> Option<std::path::PathBuf> {
    let candidates: Vec<std::path::PathBuf> =
        ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin", "/bin"]
            .iter()
            .map(|dir| std::path::Path::new(dir).join(name))
            .collect();
    let path = trusted_tool_candidate(std::env::var(env).ok(), &candidates)?;
    std::process::Command::new(&path)
        .arg(probe_arg)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
        .then_some(path)
}

#[cfg(not(target_arch = "wasm32"))]
fn openssl_tool() -> Option<std::path::PathBuf> {
    static CACHE: std::sync::OnceLock<Option<std::path::PathBuf>> = std::sync::OnceLock::new();
    CACHE
        .get_or_init(|| trusted_tool("openssl", "ERPX_OPENSSL_PATH", "version"))
        .clone()
}

#[cfg(not(target_arch = "wasm32"))]
fn curl_tool() -> Option<std::path::PathBuf> {
    static CACHE: std::sync::OnceLock<Option<std::path::PathBuf>> = std::sync::OnceLock::new();
    CACHE
        .get_or_init(|| trusted_tool("curl", "ERPX_CURL_PATH", "--version"))
        .clone()
}

#[cfg(not(target_arch = "wasm32"))]
fn curl_config(headers: &[(String, String)]) -> Result<String, String> {
    let mut out = String::new();
    for (name, value) in headers {
        if name.is_empty()
            || !name
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.'))
            || value.chars().any(|ch| ch.is_control())
        {
            return Err("curl header is invalid".into());
        }
        let escaped = value.replace('\\', "\\\\").replace('"', "\\\"");
        out.push_str(&format!("header = \"{name}: {escaped}\"\n"));
    }
    Ok(out)
}

#[cfg(not(target_arch = "wasm32"))]
fn write_private_temp(data: &[u8]) -> Result<PinnedCert, String> {
    use std::io::Write;
    static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1_000_000);
    for _ in 0..16 {
        let serial = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path = pinned_temp_path(serial);
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        match options.open(&path) {
            Ok(mut file) => {
                if let Err(error) = file.write_all(data) {
                    drop(file);
                    let _ = std::fs::remove_file(&path);
                    return Err(error.to_string());
                }
                return Ok(PinnedCert(path));
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error.to_string()),
        }
    }
    Err("private temp file unavailable".into())
}

#[cfg(not(target_arch = "wasm32"))]
fn openssl_run(
    args: &[&str],
    stdin_data: Option<&[u8]>,
    timeout: std::time::Duration,
    require_success: bool,
) -> Result<Vec<u8>, String> {
    use std::io::Write;
    let tool = openssl_tool().ok_or_else(|| "openssl unavailable at a trusted path".to_owned())?;
    let mut cmd = std::process::Command::new(tool);
    cmd.args(args)
        .stdin(if stdin_data.is_some() {
            std::process::Stdio::piped()
        } else {
            std::process::Stdio::null()
        })
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    let mut child = cmd
        .spawn()
        .map_err(|error| format!("openssl unavailable: {error}"))?;
    let mut stdin = child.stdin.take();
    let writer = stdin_data.map(|data| {
        let data = data.to_vec();
        std::thread::spawn(move || {
            if let Some(mut pipe) = stdin.take() {
                let _ = pipe.write_all(&data);
            }
        })
    });
    let mut stdout_pipe = child.stdout.take();
    let stdout_thread = std::thread::spawn(move || match stdout_pipe.take() {
        Some(pipe) => drain_limited(pipe, OPENSSL_OUTPUT_LIMIT),
        None => (Vec::new(), false),
    });
    let mut stderr_pipe = child.stderr.take();
    let stderr_thread = std::thread::spawn(move || {
        if let Some(pipe) = stderr_pipe.take() {
            let _ = drain_limited(pipe, OPENSSL_OUTPUT_LIMIT);
        }
    });
    let deadline = std::time::Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {
                if std::time::Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err("openssl command timed out".into());
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            Err(error) => return Err(error.to_string()),
        }
    };
    if let Some(writer) = writer {
        let _ = writer.join();
    }
    let (stdout, overflow) = stdout_thread.join().unwrap_or_default();
    let _ = stderr_thread.join();
    if overflow {
        return Err("openssl output too large".into());
    }
    if require_success && !status.success() {
        return Err("openssl command failed".into());
    }
    Ok(stdout)
}

#[cfg(not(target_arch = "wasm32"))]
fn presented_fingerprint(pem: &str) -> Result<String, String> {
    let out = openssl_run(
        &["x509", "-noout", "-fingerprint", "-sha256"],
        Some(pem.as_bytes()),
        OPENSSL_TIMEOUT,
        true,
    )?;
    let text = String::from_utf8_lossy(&out);
    text.rsplit('=')
        .next()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| "server certificate fingerprint unavailable".to_owned())
}

#[cfg(not(target_arch = "wasm32"))]
fn b64_encode(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        out.push(ALPHABET[(n >> 18) as usize & 63] as char);
        out.push(ALPHABET[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 {
            ALPHABET[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            ALPHABET[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

#[cfg(not(target_arch = "wasm32"))]
fn connect_target(host: &str, port: u16) -> String {
    if host.contains(':') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn pinned_chain(shown: &str, pin: &str) -> Result<String, String> {
    let blocks = pem_blocks(shown);
    let leaf = blocks
        .first()
        .ok_or_else(|| "pinned server certificate unavailable".to_owned())?;
    let presented = presented_fingerprint(leaf)?;
    if !erpx_client::fingerprint_matches(pin, &presented) {
        return Err("trust anchor fingerprint mismatch".into());
    }
    Ok(blocks.join("\n"))
}

#[cfg(not(target_arch = "wasm32"))]
struct PinnedCert(std::path::PathBuf);

#[cfg(not(target_arch = "wasm32"))]
impl Drop for PinnedCert {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn pinned_temp_path(serial: u64) -> std::path::PathBuf {
    let mut seed = [0u8; 8];
    #[cfg(unix)]
    {
        use std::io::Read as _;
        if let Ok(file) = std::fs::File::open("/dev/urandom") {
            let mut limited = file.take(8);
            let _ = limited.read_exact(&mut seed);
        }
    }
    if seed == [0u8; 8] {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|dur| dur.as_nanos() as u64)
            .unwrap_or_default();
        let mut mixed = nanos
            ^ (std::process::id() as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15)
            ^ serial.wrapping_mul(0xbf58_476d_1ce4_e5b9);
        mixed ^= mixed >> 30;
        mixed = mixed.wrapping_mul(0xbf58_476d_1ce4_e5b9);
        mixed ^= mixed >> 27;
        mixed = mixed.wrapping_mul(0x94d0_49bb_1331_11eb);
        mixed ^= mixed >> 31;
        seed.copy_from_slice(&mixed.to_be_bytes());
    }
    std::env::temp_dir().join(format!(
        "erpx-pin-{}-{:016x}-{}.pem",
        std::process::id(),
        u64::from_be_bytes(seed),
        serial
    ))
}

#[cfg(not(target_arch = "wasm32"))]
fn pin_cache() -> &'static std::sync::Mutex<
    std::collections::HashMap<(String, String, u16, String), (String, std::path::PathBuf)>,
> {
    static CACHE: std::sync::OnceLock<
        std::sync::Mutex<
            std::collections::HashMap<(String, String, u16, String), (String, std::path::PathBuf)>,
        >,
    > = std::sync::OnceLock::new();
    CACHE.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

#[cfg(not(target_arch = "wasm32"))]
fn pinned_curl_args(url: &str, pin: &str) -> Result<(String, std::path::PathBuf), String> {
    use std::io::Write;
    let (scheme, host, port) =
        url_host_port(url).ok_or_else(|| "pinned request URL is invalid".to_owned())?;
    if scheme != "https" {
        return Err("trust anchor fingerprint requires an https request".into());
    }
    let key = (scheme.clone(), host.clone(), port, pin.to_owned());
    if let Ok(cache) = pin_cache().lock() {
        if let Some((pin_arg, path)) = cache.get(&key) {
            if path.is_file() {
                return Ok((pin_arg.clone(), path.clone()));
            }
        }
    }
    let target = connect_target(&host, port);
    let shown = openssl_run(
        &[
            "s_client",
            "-showcerts",
            "-connect",
            &target,
            "-servername",
            &host,
        ],
        None,
        S_CLIENT_TIMEOUT,
        false,
    )?;
    let shown = String::from_utf8_lossy(&shown).into_owned();
    let pem = pinned_chain(&shown, pin)?;
    let pubkey = openssl_run(
        &["x509", "-noout", "-pubkey"],
        Some(pem.as_bytes()),
        OPENSSL_TIMEOUT,
        true,
    )?;
    let pubkey = String::from_utf8_lossy(&pubkey).into_owned();
    let der = openssl_run(
        &["pkey", "-pubin", "-outform", "DER"],
        Some(pubkey.as_bytes()),
        OPENSSL_TIMEOUT,
        true,
    )?;
    let hashed = openssl_run(
        &["dgst", "-sha256", "-binary"],
        Some(&der),
        OPENSSL_TIMEOUT,
        true,
    )?;
    if hashed.is_empty() {
        return Err("openssl command failed".into());
    }
    static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    for _ in 0..16 {
        let serial = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path = pinned_temp_path(serial);
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        match options.open(&path) {
            Ok(mut file) => {
                if let Err(error) = file.write_all(pem.as_bytes()) {
                    drop(file);
                    let _ = std::fs::remove_file(&path);
                    return Err(error.to_string());
                }
                let pin_arg = format!("sha256//{}", b64_encode(&hashed));
                if let Ok(mut cache) = pin_cache().lock() {
                    cache.insert(key, (pin_arg.clone(), path.clone()));
                }
                return Ok((pin_arg, path));
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error.to_string()),
        }
    }
    Err("pinned certificate file unavailable".into())
}

pub fn open(selected: Option<Product>) -> Result<Option<Product>, String> {
    open_with(selected, None)
}

pub fn open_scoped(
    selected: Option<Product>,
    scoped: Option<String>,
) -> Result<Option<Product>, String> {
    open_with(selected, Some(scoped))
}

fn open_with(
    selected: Option<Product>,
    scoped: Option<Option<String>>,
) -> Result<Option<Product>, String> {
    let Some(product) = selected else {
        return Ok(None);
    };
    let prefix = product.prefix();
    #[cfg(not(target_arch = "wasm32"))]
    let (manifest, package, marker, has_manifest, has_package, trust) = {
        let manifest_key = format!("ERPX_{prefix}_CATALOG_MANIFEST");
        let package_key = format!("ERPX_{prefix}_CATALOG_PACKAGE_B64");
        let marker_key = format!("ERPX_{prefix}_CATALOG_EXTERNAL");
        (
            crate::select::setting(&manifest_key),
            crate::select::setting(&package_key),
            present(&marker_key).then(|| crate::select::setting(&marker_key).unwrap_or_default()),
            present(&manifest_key),
            present(&package_key),
            present(&format!("ERPX_{prefix}_CATALOG_TRUST_ANCHOR"))
                || present(&format!("ERPX_{prefix}_CATALOG_TRUST_FINGERPRINT")),
        )
    };
    #[cfg(target_arch = "wasm32")]
    let (manifest, package, marker, has_manifest, has_package, trust) = {
        let (marker, manifest, package) = crate::select::catalog_params();
        let has_manifest = manifest.is_some();
        let has_package = package.is_some();
        (manifest, package, marker, has_manifest, has_package, false)
    };
    let deny = |reason: String| format!("{}: {reason}", product.slug());
    let kind = launch_kind(has_manifest, has_package, marker.as_deref(), trust)
        .map_err(|reason| deny(reason))?;
    if kind == Kind::Builtin {
        return Ok(Some(product));
    }
    let (manifest, package) = match (manifest, package) {
        (Some(manifest), Some(package)) => (manifest, package),
        _ => {
            return Err(deny(
                "external product is unverified: catalog bundle incomplete".to_owned(),
            ));
        }
    };
    let bundle = bundle_from(&manifest, &package, product.slug())
        .ok_or_else(|| deny("external catalog bundle is invalid".to_owned()))?;
    let stand = crate::select::stand(prefix);
    let headers = verify_headers(&stand, product, scoped);
    #[cfg(not(target_arch = "wasm32"))]
    company_authorized(&bundle.companies, effective_company(&headers).as_deref())
        .map_err(|reason| deny(reason))?;
    #[cfg(target_arch = "wasm32")]
    verify(&erpx_client::Browser, &stand.base, &headers, &bundle).map_err(|reason| deny(reason))?;
    #[cfg(not(target_arch = "wasm32"))]
    {
        let transport = stand_transport(prefix, &stand).map_err(|reason| deny(reason))?;
        verify(&transport, &stand.base, &headers, &bundle).map_err(|reason| deny(reason))?;
    }
    if !accepted_route(&bundle.entrypoint, product.slug()) {
        return Err(deny(
            "external catalog entrypoint does not match the selected product route".to_owned(),
        ));
    }
    Ok(Some(product))
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use erpx_client::{Transport, TransportResponse};

    use super::{
        Bundle, Kind, accepted_route, bound_pin, bundle_from, company_authorized,
        context_required, effective_company, launch_kind, origin_of, parse_global_pin,
        requested_selector, safe_route, verify, verify_headers, with_requested_company,
    };

    struct Stub {
        status: u16,
        body: String,
        seen: RefCell<Vec<(String, String)>>,
    }

    impl Transport for Stub {
        fn get(
            &self,
            _url: &str,
            _headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            Err("unused".to_owned())
        }

        fn post(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.seen
                .borrow_mut()
                .push((format!("{url}|{}", headers.len()), body.to_owned()));
            Ok(TransportResponse {
                status: self.status,
                body: self.body.clone(),
            })
        }

        fn patch(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.seen
                .borrow_mut()
                .push((format!("{url}|{}", headers.len()), body.to_owned()));
            Ok(TransportResponse {
                status: self.status,
                body: self.body.clone(),
            })
        }
    }

    fn manifest() -> &'static str {
        r#"{"schema":1,"product_id":"erpx.finance","owner":"erp-team","publisher":"ERPX","version":"1.4.0","digest":"0000000000000000000000000000000000000000000000000000000000000000","signature":"sig","provides_api_major":1,"requires_api_major_min":1,"surfaces":["shell","standalone"],"permissions":["finance.read"],"routes":["/finance"],"entrypoint":"/finance","depends_on":[],"companies":["acme"],"migration":{"id":"finance-0001","reversible":true}}"#
    }

    fn bundle() -> Bundle {
        bundle_from(manifest(), "QUJD", "finance").expect("valid bundle")
    }

    fn run(status: u16, body: &str) -> bool {
        let stub = Stub {
            status,
            body: body.to_owned(),
            seen: RefCell::new(Vec::new()),
        };
        let verdict = verify(&stub, "", &[], &bundle()).is_ok();
        let seen = stub.seen.borrow();
        assert_eq!(seen.len(), 1);
        assert!(seen[0].0.starts_with("/api/v1/catalog/verify|1"));
        assert!(seen[0].1.starts_with("{\"manifest\":{"));
        assert!(seen[0].1.contains("\"package_b64\":\"QUJD\""));
        verdict
    }

    #[test]
    fn bound_valid_verdict_opens() {
        assert!(run(
            200,
            r#"{"verdict":"valid","product_id":"erpx.finance","publisher":"ERPX","version":"1.4.0"}"#
        ));
    }

    #[test]
    fn valid_n_minus_1_manifest_opens() {
        let candidate =
            manifest().replace("\"provides_api_major\":1", "\"provides_api_major\":2");
        let bundle = bundle_from(&candidate, "QUJD", "finance").expect("valid N-1 bundle");
        let stub = Stub {
            status: 200,
            body: r#"{"verdict":"valid","product_id":"erpx.finance","publisher":"ERPX","version":"1.4.0"}"#.to_owned(),
            seen: RefCell::new(Vec::new()),
        };
        assert!(verify(&stub, "", &[], &bundle).is_ok());
    }

    #[test]
    fn deny_verdicts_and_statuses_never_open() {
        for (status, body) in [
            (
                200,
                r#"{"verdict":"revoked","product_id":"erpx.finance","publisher":"ERPX","version":"1.4.0"}"#,
            ),
            (200, r#"{"verdict":"bad_signature"}"#),
            (
                200,
                r#"{"verdict":"unknown_signer","product_id":"erpx.finance","publisher":"ERPX","version":"1.4.0"}"#,
            ),
            (
                200,
                r#"{"verdict":"expired","product_id":"erpx.finance","publisher":"ERPX","version":"1.4.0"}"#,
            ),
            (
                200,
                r#"{"verdict":"digest_mismatch","product_id":"erpx.finance","publisher":"ERPX","version":"1.4.0"}"#,
            ),
            (
                200,
                r#"{"verdict":"invalid_manifest","product_id":"erpx.finance","publisher":"ERPX","version":"1.4.0"}"#,
            ),
            (
                200,
                r#"{"verdict":"unapproved_module","product_id":"erpx.finance","publisher":"ERPX","version":"1.4.0"}"#,
            ),
            (
                503,
                r#"{"verdict":"valid","product_id":"erpx.finance","publisher":"ERPX","version":"1.4.0"}"#,
            ),
            (200, "not json"),
            (
                200,
                r#"{"verdict":"valid","verdict":"valid","product_id":"erpx.finance","publisher":"ERPX","version":"1.4.0"}"#,
            ),
        ] {
            assert!(!run(status, body));
        }
    }

    #[test]
    fn substituted_identity_never_opens() {
        assert!(!run(
            200,
            r#"{"verdict":"valid","product_id":"erpx.sales","publisher":"ERPX","version":"1.4.0"}"#
        ));
        assert!(!run(
            200,
            r#"{"verdict":"valid","product_id":"erpx.finance","publisher":"Other","version":"1.4.0"}"#
        ));
        assert!(!run(
            200,
            r#"{"verdict":"valid","product_id":"erpx.finance","publisher":"ERPX","version":"9.9.9"}"#
        ));
        assert!(!run(
            200,
            r#"{"verdict":"valid","publisher":"ERPX","version":"1.4.0"}"#
        ));
    }

    #[test]
    fn unconfigured_or_malformed_bundles_fail_closed() {
        assert!(bundle_from(manifest(), "QUJD", "sales").is_none());
        assert!(bundle_from(manifest(), "QUJD!", "finance").is_none());
        assert!(bundle_from(manifest(), "QUJ", "finance").is_none());
        assert!(
            bundle_from(
                &manifest().replace("\"signature\":\"sig\",", ""),
                "QUJD",
                "finance"
            )
            .is_none()
        );
        assert!(
            bundle_from(
                &manifest().replace(
                    "\"surfaces\":[\"shell\",\"standalone\"]",
                    "\"surfaces\":[\"window\"]"
                ),
                "QUJD",
                "finance"
            )
            .is_none()
        );
        assert!(
            bundle_from(
                &manifest().replace("\"schema\":1", "\"schema\":2"),
                "QUJD",
                "finance"
            )
            .is_none()
        );
        assert!(
            bundle_from(
                &format!("{manifest}x", manifest = manifest()),
                "QUJD",
                "finance"
            )
            .is_none()
        );
    }

    #[test]
    fn refreshed_catalog_must_declare_standalone_surface_for_independent_launch() {
        for surfaces in [
            "\"surfaces\":[\"shell\"]",
            "\"surfaces\":[\"shell\",\"window\"]",
            "\"surfaces\":[\"window\"]",
            "\"surfaces\":[\"standalone\",\"portal\"]",
            "\"surfaces\":[\"Standalone\"]",
        ] {
            let stale = manifest().replace("\"surfaces\":[\"shell\",\"standalone\"]", surfaces);
            assert!(bundle_from(&stale, "QUJD", "finance").is_none(), "{stale}");
        }
        for surfaces in [
            "\"surfaces\":[\"standalone\"]",
            "\"surfaces\":[\"shell\",\"standalone\"]",
            "\"surfaces\":[\"window\",\"standalone\",\"shell\"]",
        ] {
            let refreshed =
                manifest().replace("\"surfaces\":[\"shell\",\"standalone\"]", surfaces);
            assert!(
                bundle_from(&refreshed, "QUJD", "finance").is_some(),
                "{refreshed}"
            );
        }
    }

    #[test]
    fn escaped_publisher_binds_to_decoded_response() {
        let escaped = manifest().replace("\"publisher\":\"ERPX\"", "\"publisher\":\"ERP\\u0058\"");
        let bundle = bundle_from(&escaped, "QUJD", "finance").expect("valid bundle");
        let stub = Stub {
            status: 200,
            body: r#"{"verdict":"valid","product_id":"erpx.finance","publisher":"ERPX","version":"1.4.0"}"#.to_owned(),
            seen: RefCell::new(Vec::new()),
        };
        assert!(verify(&stub, "", &[], &bundle).is_ok());
    }

    #[test]
    fn launch_kind_distinguishes_builtin_and_external() {
        assert_eq!(launch_kind(false, false, None, false), Ok(Kind::Builtin));
        assert_eq!(launch_kind(true, true, None, false), Ok(Kind::External));
        assert_eq!(launch_kind(true, false, None, false), Ok(Kind::External));
        assert_eq!(launch_kind(false, true, None, false), Ok(Kind::External));
        assert_eq!(
            launch_kind(false, false, Some("1"), false),
            Ok(Kind::External)
        );
        assert_eq!(launch_kind(false, false, None, true), Ok(Kind::External));
        assert!(launch_kind(false, false, Some("0"), false).is_err());
        assert!(launch_kind(false, false, Some("yes"), false).is_err());
        assert!(launch_kind(false, false, Some(""), false).is_err());
    }

    #[test]
    fn wasm_external_claim_classifies_from_search_params() {
        let kind = |search: &str| {
            let (marker, manifest, package) = crate::select::catalog_from_search(search);
            launch_kind(
                manifest.is_some(),
                package.is_some(),
                marker.as_deref(),
                false,
            )
        };
        assert_eq!(kind("?product=finance"), Ok(Kind::Builtin));
        assert_eq!(
            kind("?product=finance&catalog_external=1"),
            Ok(Kind::External)
        );
        assert_eq!(
            kind("?product=finance&catalog_manifest=%7B%7D&catalog_package_b64=QUJD"),
            Ok(Kind::External)
        );
        assert_eq!(
            kind("?product=finance&company=evil&role=admin"),
            Ok(Kind::Builtin)
        );
        assert!(kind("?product=finance&catalog_external=0").is_err());
        assert!(kind("?product=finance&catalog_external").is_err());
    }

    #[test]
    fn bound_pin_requires_matching_https_anchor() {
        let pin = "ab".repeat(32);
        assert_eq!(bound_pin(None, None, "https://127.0.0.1:3443"), Ok(None));
        assert_eq!(
            bound_pin(
                Some("https://127.0.0.1:3443"),
                None,
                "https://127.0.0.1:3443"
            ),
            Ok(None)
        );
        assert_eq!(
            bound_pin(
                Some("https://127.0.0.1:3443"),
                Some(&pin),
                "https://127.0.0.1:3443"
            ),
            Ok(Some("AB".repeat(32)))
        );
        assert!(
            bound_pin(
                Some("https://other.example:3443"),
                Some(&pin),
                "https://127.0.0.1:3443"
            )
            .is_err()
        );
        assert!(
            bound_pin(
                Some("http://127.0.0.1:3100"),
                Some(&pin),
                "http://127.0.0.1:3100"
            )
            .is_err()
        );
        assert!(bound_pin(None, Some(&pin), "https://127.0.0.1:3443").is_err());
        assert!(
            bound_pin(
                Some("https://127.0.0.1:3443"),
                Some("zz"),
                "https://127.0.0.1:3443"
            )
            .is_err()
        );
    }

    #[test]
    fn origin_normalizes_default_ports_and_rejects_userinfo() {
        assert_eq!(
            origin_of("https://EXAMPLE.com:443/path"),
            Some("https://example.com".to_owned())
        );
        assert_eq!(
            origin_of("http://127.0.0.1:3100"),
            Some("http://127.0.0.1:3100".to_owned())
        );
        assert_eq!(origin_of("https://user@example.com"), None);
        assert_eq!(origin_of("ftp://example.com"), None);
        assert_eq!(origin_of(""), None);
    }

    #[test]
    fn global_client_pin_parses_only_known_fields() {
        let pin = parse_global_pin(
            r#"{"version":1,"trustAnchor":"https://127.0.0.1:3443","trustAnchorFingerprint":"AB"}"#,
        )
        .expect("pin");
        assert_eq!(pin.anchor.as_deref(), Some("https://127.0.0.1:3443"));
        assert_eq!(pin.fingerprint.as_deref(), Some("AB"));
        assert!(parse_global_pin(r#"{"version":1,"unknown":"x"}"#).is_err());
        assert!(parse_global_pin(r#"{"trustAnchor":"https://127.0.0.1:3443"}"#).is_err());
        assert!(parse_global_pin(r#"{"version":1,"trustAnchor":1}"#).is_err());
    }

    #[test]
    fn verify_headers_keep_stand_cookie_and_host() {
        let stand = crate::select::Stand {
            slug: "acme".to_owned(),
            base: "http://127.0.0.1:3100".to_owned(),
            headers: vec![
                ("cookie".to_owned(), "session=abc".to_owned()),
                ("host".to_owned(), "acme.erpx.localhost:3443".to_owned()),
            ],
        };
        let headers = verify_headers(&stand, crate::select::Product::Finance, None);
        assert!(headers.contains(&("cookie".to_owned(), "session=abc".to_owned())));
        assert!(headers.contains(&("host".to_owned(), "acme.erpx.localhost:3443".to_owned())));
    }

    #[test]
    fn context_required_denial_names_explicit_recovery() {
        let stub = Stub {
            status: 409,
            body: r#"{"error":{"code":"WORK_CONTEXT_CHANGED","message":"Your work role changed. Reload and review before retrying."}}"#
                .to_owned(),
            seen: RefCell::new(Vec::new()),
        };
        let error = verify(&stub, "", &[], &bundle()).expect_err("context denial must fail");
        assert!(error.contains("explicit company context"), "{error}");
        assert!(error.contains("select your company"), "{error}");
    }

    #[test]
    fn other_409_denials_keep_generic_reason() {
        let stub = Stub {
            status: 409,
            body: r#"{"error":{"code":"OTHER_CONFLICT","message":"nope"}}"#.to_owned(),
            seen: RefCell::new(Vec::new()),
        };
        let error = verify(&stub, "", &[], &bundle()).expect_err("conflict must deny");
        assert!(!error.contains("explicit company context"), "{error}");
        assert!(error.contains("409"), "{error}");
    }

    #[test]
    fn requested_company_header_is_single_and_validated() {
        let mut headers = vec![("content-type".to_owned(), "application/json".to_owned())];
        with_requested_company(&mut headers, Some("acme-co".to_owned()));
        assert_eq!(headers.len(), 2);
        assert_eq!(
            headers[1],
            ("x-erpx-requested-company".to_owned(), "acme-co".to_owned())
        );
        with_requested_company(&mut headers, Some("northstar".to_owned()));
        assert_eq!(headers.len(), 2);
        with_requested_company(&mut headers, Some("bad\nco".to_owned()));
        assert_eq!(headers.len(), 2);
        let mut empty: Vec<(String, String)> = Vec::new();
        with_requested_company(&mut empty, None);
        assert!(empty.is_empty());
    }

    #[test]
    fn requested_selector_prefers_scoped_then_context_then_env() {
        assert_eq!(
            requested_selector(
                Some(Some("scoped-co".to_owned())),
                Some("acme".to_owned()),
                Some("northstar".to_owned())
            ),
            Some("scoped-co".to_owned())
        );
        assert_eq!(
            requested_selector(
                Some(None),
                Some("acme".to_owned()),
                Some("northstar".to_owned())
            ),
            None
        );
        assert_eq!(
            requested_selector(None, Some("acme".to_owned()), Some("northstar".to_owned())),
            Some("acme".to_owned())
        );
        assert_eq!(
            requested_selector(None, None, Some("northstar".to_owned())),
            Some("northstar".to_owned())
        );
        assert_eq!(requested_selector(None, None, None), None);
    }

    #[test]
    fn verify_headers_send_scoped_company_without_context_or_env() {
        let stand = crate::select::Stand {
            slug: "acme".to_owned(),
            base: "http://127.0.0.1:3100".to_owned(),
            headers: vec![("cookie".to_owned(), "session=abc".to_owned())],
        };
        let headers = verify_headers(
            &stand,
            crate::select::Product::Finance,
            Some(Some("scoped-co".to_owned())),
        );
        assert!(headers.contains(&(
            "x-erpx-requested-company".to_owned(),
            "scoped-co".to_owned()
        )));
        let headers = verify_headers(&stand, crate::select::Product::Finance, Some(None));
        assert!(
            !headers
                .iter()
                .any(|(name, _)| name == "x-erpx-requested-company")
        );
    }

    #[test]
    fn context_required_reason_is_recognized_for_selector_clear() {
        assert!(context_required(
            "finance: catalog verification needs an explicit company context: select your company context in ERPX, then retry the launch"
        ));
        assert!(!context_required(
            "finance: catalog verification denied: HTTP 409"
        ));
        assert!(!context_required(
            "finance: catalog verification denied (revoked)"
        ));
    }

    #[test]
    fn denied_verdict_reason_is_surfaced() {
        let stub = Stub {
            status: 200,
            body: r#"{"verdict":"revoked","product_id":"erpx.finance","publisher":"ERPX","version":"1.4.0"}"#
                .to_owned(),
            seen: RefCell::new(Vec::new()),
        };
        let error = verify(&stub, "", &[], &bundle()).expect_err("revoked must deny");
        assert!(error.contains("revoked"), "{error}");
    }

    #[test]
    fn unsafe_stale_entrypoints_fail_closed() {
        for route in [
            "//evil.example/finance",
            "https://evil.example/finance",
            "/../finance",
            "/finance?next=/sales",
            "/finance#top",
            "/%2e%2e/finance",
            "/%2Fevil.example",
            "/finance\\evil",
            "/fin ance",
            "finance",
            "",
        ] {
            assert!(!safe_route(route), "{route}");
            let stale = manifest().replace(
                "\"routes\":[\"/finance\"],\"entrypoint\":\"/finance\"",
                &format!("\"routes\":[\"{route}\"],\"entrypoint\":\"{route}\""),
            );
            assert!(bundle_from(&stale, "QUJD", "finance").is_none(), "{route}");
        }
        let sibling = manifest().replace(
            "\"routes\":[\"/finance\"]",
            "\"routes\":[\"/finance\",\"//evil.example/finance\"]",
        );
        assert!(bundle_from(&sibling, "QUJD", "finance").is_none());
        assert!(safe_route("/finance"));
        assert!(safe_route("/finance/orders"));
    }

    #[test]
    fn accepted_route_binds_entrypoint_to_selected_product() {
        assert!(accepted_route("/finance", "finance"));
        assert!(accepted_route("/finance/orders", "finance"));
        assert!(!accepted_route("/sales", "finance"));
        assert!(!accepted_route("/finance.evil", "finance"));
        assert!(!accepted_route("/finances", "finance"));
        assert!(!accepted_route("finance", "finance"));
        assert!(!accepted_route("/FINANCE", "finance"));
        let stale = manifest().replace(
            "\"routes\":[\"/finance\"],\"entrypoint\":\"/finance\"",
            "\"routes\":[\"/sales\"],\"entrypoint\":\"/sales\"",
        );
        assert!(bundle_from(&stale, "QUJD", "finance").is_none());
        assert!(accepted_route(&bundle().entrypoint, "finance"));
    }

    #[test]
    fn supplementary_routes_bind_to_selected_product_without_host_or_token_escape() {
        let deep = manifest().replace(
            "\"routes\":[\"/finance\"],\"entrypoint\":\"/finance\"",
            "\"routes\":[\"/finance\",\"/finance/orders\"],\"entrypoint\":\"/finance/orders\"",
        );
        let deep_bundle = bundle_from(&deep, "QUJD", "finance").expect("valid deep bundle");
        assert_eq!(deep_bundle.entrypoint, "/finance/orders");
        assert!(accepted_route(&deep_bundle.entrypoint, "finance"));
        for route in [
            "/sales/orders",
            "/holdings/acme/finance",
            "/finance/orders?token=secret",
            "/finance/orders#token=secret",
            "https://evil.example/finance",
            "//evil.example/finance",
            "/finance/%2fevil.example",
        ] {
            let stale = manifest().replace(
                "\"routes\":[\"/finance\"],\"entrypoint\":\"/finance\"",
                &format!("\"routes\":[\"/finance\",\"{route}\"],\"entrypoint\":\"/finance\""),
            );
            assert!(bundle_from(&stale, "QUJD", "finance").is_none(), "{route}");
        }
    }

    fn booking_manifest() -> String {
        manifest()
            .replace(
                "\"product_id\":\"erpx.finance\"",
                "\"product_id\":\"erpx.booking\"",
            )
            .replace(
                "\"routes\":[\"/finance\"],\"entrypoint\":\"/finance\"",
                "\"routes\":[\"/booking\"],\"entrypoint\":\"/booking\"",
            )
    }

    #[test]
    fn booking_launch_catalog_registration_opens() {
        let slug = crate::select::Product::Booking.slug();
        assert_eq!(crate::select::Product::Booking.prefix(), "BOOKING");
        let signed = booking_manifest();
        assert!(signed.contains("\"signature\":\"sig\""));
        let bundle = bundle_from(&signed, "QUJD", slug).expect("valid booking bundle");
        assert_eq!(bundle.product, "erpx.booking");
        assert_eq!(bundle.entrypoint, "/booking");
        assert!(accepted_route(&bundle.entrypoint, slug));
        let stub = Stub {
            status: 200,
            body: r#"{"verdict":"valid","product_id":"erpx.booking","publisher":"ERPX","version":"1.4.0"}"#.to_owned(),
            seen: RefCell::new(Vec::new()),
        };
        assert!(verify(&stub, "", &[], &bundle).is_ok());
        let (marker, manifest_param, package) =
            crate::select::catalog_from_search("?product=booking");
        assert_eq!(
            launch_kind(
                manifest_param.is_some(),
                package.is_some(),
                marker.as_deref(),
                false,
            ),
            Ok(Kind::Builtin)
        );
    }

    #[test]
    fn booking_signed_manifest_product_id_mismatch_never_opens() {
        assert!(bundle_from(manifest(), "QUJD", "booking").is_none());
        assert!(bundle_from(&booking_manifest(), "QUJD", "finance").is_none());
        let upper_digest = booking_manifest().replace(
            "\"digest\":\"0000000000000000000000000000000000000000000000000000000000000000\"",
            &format!("\"digest\":\"{}\"", "A".repeat(64)),
        );
        assert!(bundle_from(&upper_digest, "QUJD", "booking").is_none());
        let bundle = bundle_from(&booking_manifest(), "QUJD", "booking").expect("valid bundle");
        let stub = Stub {
            status: 200,
            body: r#"{"verdict":"valid","product_id":"erpx.finance","publisher":"ERPX","version":"1.4.0"}"#.to_owned(),
            seen: RefCell::new(Vec::new()),
        };
        assert!(verify(&stub, "", &[], &bundle).is_err());
    }

    #[test]
    fn booking_builtin_alias_product_ids_rejected() {
        for alias in [
            "erpx.booking.evil",
            "booking.evil",
            "erpx.mybooking",
            "erpx.booking2",
            "erpx..booking",
            "erpx.booking.",
            "erpx.booking-",
            "ERPX.booking",
        ] {
            let aliased = booking_manifest().replace("erpx.booking", alias);
            assert!(bundle_from(&aliased, "QUJD", "booking").is_none(), "{alias}");
        }
        let kind = |search: &str| {
            let (marker, manifest_param, package) = crate::select::catalog_from_search(search);
            launch_kind(
                manifest_param.is_some(),
                package.is_some(),
                marker.as_deref(),
                false,
            )
        };
        assert_eq!(kind("?product=booking"), Ok(Kind::Builtin));
        assert!(kind("?product=booking&catalog_external=0").is_err());
        assert!(kind("?product=booking&catalog_external=").is_err());
    }

    #[test]
    fn company_scope_binds_bundle_to_selected_company() {
        assert_eq!(bundle().companies, vec!["acme".to_owned()]);
        let unscoped = manifest().replace("\"companies\":[\"acme\"]", "\"companies\":[]");
        assert!(
            bundle_from(&unscoped, "QUJD", "finance")
                .expect("valid bundle")
                .companies
                .is_empty()
        );
        let absent = manifest().replace(",\"companies\":[\"acme\"]", "");
        assert!(
            bundle_from(&absent, "QUJD", "finance")
                .expect("valid bundle")
                .companies
                .is_empty()
        );
        for bad in [
            manifest().replace("\"companies\":[\"acme\"]", "\"companies\":[\"acme\",\"acme\"]"),
            manifest().replace("\"companies\":[\"acme\"]", "\"companies\":[\"\"]"),
            manifest().replace("\"companies\":[\"acme\"]", "\"companies\":[1]"),
            manifest().replace("\"companies\":[\"acme\"]", "\"companies\":\"acme\""),
        ] {
            assert!(bundle_from(&bad, "QUJD", "finance").is_none(), "{bad}");
        }
    }

    #[test]
    fn company_authorized_requires_listed_scope_only_when_declared() {
        assert!(company_authorized(&[], None).is_ok());
        assert!(company_authorized(&[], Some("any-co")).is_ok());
        assert!(company_authorized(&["acme".to_owned()], Some("acme")).is_ok());
        let unlisted =
            company_authorized(&["acme".to_owned()], Some("northstar")).expect_err("deny");
        assert!(unlisted.contains("not authorized"), "{unlisted}");
        assert!(!context_required(&unlisted), "{unlisted}");
        let missing = company_authorized(&["acme".to_owned()], None).expect_err("deny");
        assert!(context_required(&missing), "{missing}");
    }

    #[test]
    fn declared_permissions_must_match_owning_contract_shape() {
        assert!(
            bundle_from(
                &manifest().replace("\"permissions\":[\"finance.read\"],", ""),
                "QUJD",
                "finance"
            )
            .is_none()
        );
        assert!(
            bundle_from(
                &manifest().replace(
                    "\"permissions\":[\"finance.read\"]",
                    "\"permissions\":[\"finance.read\",\"finance.read\"]"
                ),
                "QUJD",
                "finance"
            )
            .is_none()
        );
        for bad in ["", "finance read", "finance/read", "finance?read"] {
            let stale = manifest().replace(
                "\"permissions\":[\"finance.read\"]",
                &format!("\"permissions\":[\"{bad}\"]"),
            );
            assert!(bundle_from(&stale, "QUJD", "finance").is_none(), "{bad}");
        }
        let long = "p".repeat(129);
        let stale = manifest().replace(
            "\"permissions\":[\"finance.read\"]",
            &format!("\"permissions\":[\"{long}\"]"),
        );
        assert!(bundle_from(&stale, "QUJD", "finance").is_none());
        let unscoped = manifest().replace("\"permissions\":[\"finance.read\"]", "\"permissions\":[]");
        assert!(bundle_from(&unscoped, "QUJD", "finance").is_some());
        let multi = manifest().replace(
            "\"permissions\":[\"finance.read\"]",
            "\"permissions\":[\"finance.read\",\"finance.write\"]",
        );
        assert!(bundle_from(&multi, "QUJD", "finance").is_some());
    }

    #[test]
    fn api_majors_must_be_present_and_positive() {
        for stale in [
            manifest().replace("\"provides_api_major\":1,", ""),
            manifest().replace("\"requires_api_major_min\":1,", ""),
            manifest().replace("\"provides_api_major\":1", "\"provides_api_major\":0"),
            manifest().replace("\"requires_api_major_min\":1", "\"requires_api_major_min\":0"),
            manifest().replace("\"provides_api_major\":1", "\"provides_api_major\":-1"),
            manifest().replace("\"provides_api_major\":1", "\"provides_api_major\":1.5"),
            manifest().replace("\"provides_api_major\":1", "\"provides_api_major\":\"2\""),
        ] {
            assert!(bundle_from(&stale, "QUJD", "finance").is_none(), "{stale}");
        }
        let n_minus_1 = manifest()
            .replace("\"provides_api_major\":1", "\"provides_api_major\":2")
            .replace("\"requires_api_major_min\":1", "\"requires_api_major_min\":2");
        assert!(bundle_from(&n_minus_1, "QUJD", "finance").is_some());
    }

    #[test]
    fn effective_company_mirrors_server_precedence() {
        let headers = vec![
            ("x-erpx-context-company".to_owned(), "context-co".to_owned()),
            (
                "x-erpx-requested-company".to_owned(),
                "requested-co".to_owned(),
            ),
            (
                "cookie".to_owned(),
                "session=abc; erpx_company_h-1=cookie-co; theme=dark".to_owned(),
            ),
        ];
        assert_eq!(effective_company(&headers).as_deref(), Some("cookie-co"));
        let headers = vec![
            ("cookie".to_owned(), "session=abc".to_owned()),
            ("x-erpx-context-company".to_owned(), "context-co".to_owned()),
            (
                "x-erpx-requested-company".to_owned(),
                "requested-co".to_owned(),
            ),
        ];
        assert_eq!(effective_company(&headers).as_deref(), Some("requested-co"));
        let headers = vec![("x-erpx-context-company".to_owned(), "context-co".to_owned())];
        assert_eq!(effective_company(&headers).as_deref(), Some("context-co"));
        assert_eq!(effective_company(&[]), None);
    }

    #[test]
    fn effective_company_rejects_contradictory_duplicates_regardless_of_casing() {
        for headers in [
            vec![
                ("x-erpx-requested-company".to_owned(), "co-a".to_owned()),
                ("X-ERPX-REQUESTED-COMPANY".to_owned(), "co-b".to_owned()),
            ],
            vec![
                ("X-Erpx-Context-Company".to_owned(), "co-a".to_owned()),
                ("x-erpx-context-company".to_owned(), "co-b".to_owned()),
            ],
            vec![
                ("cookie".to_owned(), "erpx_company_h-1=co-a".to_owned()),
                ("Cookie".to_owned(), "erpx_company_h-1=co-b".to_owned()),
            ],
            vec![(
                "COOKIE".to_owned(),
                "erpx_company_h-1=co-a; erpx_company_h-1=co-b".to_owned(),
            )],
        ] {
            assert_eq!(effective_company(&headers), None, "{headers:?}");
        }
        let headers = vec![
            ("x-erpx-requested-company".to_owned(), "co-a".to_owned()),
            ("X-ERPX-REQUESTED-COMPANY".to_owned(), "co-a".to_owned()),
            ("x-erpx-requested-company".to_owned(), String::new()),
        ];
        assert_eq!(effective_company(&headers).as_deref(), Some("co-a"));
    }

    #[test]
    fn scoped_company_header_gates_signed_launch_scope() {
        let stand = crate::select::Stand {
            slug: "acme".to_owned(),
            base: "http://127.0.0.1:3100".to_owned(),
            headers: vec![("cookie".to_owned(), "session=abc".to_owned())],
        };
        for (scoped, authorized) in [("acme", true), ("northstar", false)] {
            let headers = verify_headers(
                &stand,
                crate::select::Product::Finance,
                Some(Some(scoped.to_owned())),
            );
            let effective = effective_company(&headers);
            assert_eq!(effective.as_deref(), Some(scoped), "{scoped}");
            assert_eq!(
                company_authorized(&bundle().companies, effective.as_deref()).is_ok(),
                authorized,
                "{scoped}"
            );
        }
    }
}
