#[cfg(target_arch = "wasm32")]
use dioxus::prelude::document;

use super::inbox::Filter;
use super::query::{decode_part, needs_replace};

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn setting(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|value| !value.is_empty())
}

#[cfg(target_arch = "wasm32")]
pub(super) fn setting(_name: &str) -> Option<String> {
    None
}

pub(super) fn slug_from(env_slug: Option<&str>, host: Option<&str>) -> String {
    erpx_client::slug_from(env_slug, host)
}

#[cfg(any(target_arch = "wasm32", test))]
pub(super) fn browser_test_authority(host: &str) -> bool {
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

#[cfg(any(target_arch = "wasm32", test))]
pub(super) fn host_from_parts(host: Option<String>, hostname: Option<String>) -> Option<String> {
    match host {
        Some(host) if browser_test_authority(&host) => Some(host),
        _ => hostname,
    }
}

#[cfg(target_arch = "wasm32")]
pub(super) fn location_host() -> Option<String> {
    let location = web_sys::window()?.location();
    host_from_parts(location.host().ok(), location.hostname().ok())
}

#[cfg(target_arch = "wasm32")]
pub(super) fn url_search() -> String {
    web_sys::window()
        .map(|window| window.location().search().unwrap_or_default())
        .unwrap_or_default()
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn url_search() -> String {
    let args: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    search_from_args(&args)
}

#[cfg(any(not(target_arch = "wasm32"), test))]
pub(super) fn search_from_args(args: &[String]) -> String {
    for (index, arg) in args.iter().enumerate() {
        if let Some(value) = arg.strip_prefix("--search=") {
            return sanitize_search(value);
        }
        if arg == "--search" {
            return args
                .get(index + 1)
                .map_or_else(String::new, |value| sanitize_search(value));
        }
    }
    for arg in args {
        if arg.starts_with('?') {
            return sanitize_search(arg);
        }
    }
    String::new()
}

#[cfg(any(not(target_arch = "wasm32"), test))]
pub(super) fn sanitize_search(raw: &str) -> String {
    const MAX_LEN: usize = 2048;
    const MAX_VALUE_LEN: usize = 512;
    let raw = raw.split('#').next().unwrap_or_default();
    if raw.len() > MAX_LEN || raw.chars().any(|ch| ch.is_control()) || raw.contains("://") {
        return String::new();
    }
    let mut parts: Vec<String> = Vec::new();
    for pair in raw.trim_start_matches('?').split('&') {
        if pair.is_empty() {
            continue;
        }
        let (key, value) = match pair.split_once('=') {
            Some((key, value)) => (key, value),
            None => (pair, ""),
        };
        if value.len() > MAX_VALUE_LEN {
            continue;
        }
        let decoded = decode_part(key);
        let key = decoded.trim().to_ascii_lowercase();
        if key == "token" || key == "error" || key.starts_with("catalog_") {
            continue;
        }
        if !matches!(key.as_str(), "filter" | "q" | "task" | "area" | "tiles") {
            continue;
        }
        if parts.iter().any(|part| part.starts_with(&format!("{key}="))) {
            continue;
        }
        parts.push(format!("{key}={value}"));
    }
    if parts.is_empty() {
        String::new()
    } else {
        format!("?{}", parts.join("&"))
    }
}

#[cfg(target_arch = "wasm32")]
pub(super) fn reflect_url(
    filter: Filter,
    query: &str,
    task: Option<&str>,
    area: Option<&str>,
    tiles: bool,
) {
    let Some(window) = web_sys::window() else {
        return;
    };
    let location = window.location();
    let Some(search) = needs_replace(
        &location.search().unwrap_or_default(),
        filter,
        query,
        task,
        area,
        tiles,
    ) else {
        return;
    };
    let url = format!(
        "{}{}{}",
        location.pathname().unwrap_or_default(),
        search,
        location.hash().unwrap_or_default()
    );
    document::eval(&format!("history.replaceState(null, '', {url:?});"));
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn reflect_url(
    filter: Filter,
    query: &str,
    task: Option<&str>,
    area: Option<&str>,
    tiles: bool,
) {
    let _ = needs_replace("", filter, query, task, area, tiles);
}

#[cfg(target_arch = "wasm32")]
pub(super) fn location_origin() -> Option<String> {
    web_sys::window()?
        .location()
        .origin()
        .ok()
        .filter(|value| !value.is_empty())
}

pub(super) fn live_config() -> Result<ClientConfig, String> {
    #[cfg(not(target_arch = "wasm32"))]
    let file = match setting("ERPX_CLIENT_CONFIG") {
        Some(path) => Some(read_client_file(std::path::Path::new(&path))?),
        None => None,
    };
    #[cfg(target_arch = "wasm32")]
    let file: Option<ClientFile> = None;
    #[cfg(target_arch = "wasm32")]
    let host = location_host();
    #[cfg(not(target_arch = "wasm32"))]
    let host: Option<String> = None;
    #[cfg(target_arch = "wasm32")]
    let origin = location_origin();
    #[cfg(not(target_arch = "wasm32"))]
    let origin: Option<String> = None;
    resolve_config(
        setting("ERPX_INBOX_BASE_URL"),
        setting("ERPX_HOLDING_SLUG"),
        file,
        host,
        origin,
    )
}

#[cfg(target_arch = "wasm32")]
pub(super) fn default_base() -> String {
    String::new()
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn default_base() -> String {
    "http://127.0.0.1:3100".to_owned()
}

pub(super) fn inbox_base(env_base: Option<String>) -> String {
    env_base.unwrap_or_else(default_base)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    #[cfg(not(target_arch = "wasm32"))]
    Native,
    #[cfg(target_arch = "wasm32")]
    Browser,
}

pub(super) fn transport_kind() -> Kind {
    #[cfg(target_arch = "wasm32")]
    {
        Kind::Browser
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        Kind::Native
    }
}

#[allow(dead_code)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ClientConfig {
    pub(super) base: String,
    pub(super) slug: String,
    pub(super) anchor: String,
    pub(super) fingerprint: Option<String>,
    pub(super) account_anchor: Option<String>,
    pub(super) account_fingerprint: Option<String>,
    pub(super) api_min: i64,
    pub(super) api_max: i64,
    pub(super) kind: Kind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ClientFile {
    pub(super) base: Option<String>,
    pub(super) slug: Option<String>,
    pub(super) anchor: Option<String>,
    pub(super) fingerprint: Option<String>,
    pub(super) account_anchor: Option<String>,
    pub(super) account_fingerprint: Option<String>,
}

pub(super) fn parse_port(digits: &str) -> Option<u16> {
    if digits.is_empty() || digits.len() > 5 || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    digits.parse::<u16>().ok()
}

pub(super) fn split_authority(authority: &str) -> Option<(String, String, Option<u16>)> {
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

pub(super) fn origin_parts(value: &str) -> Option<(String, String, String)> {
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

pub(super) fn origin_of(value: &str) -> Option<String> {
    let (scheme, _, authority) = origin_parts(value)?;
    Some(format!("{scheme}://{authority}"))
}

pub(super) fn loopback_host(host: &str) -> bool {
    matches!(host, "127.0.0.1" | "localhost" | "::1")
}

pub(super) fn build_config(
    base: &str,
    slug: &str,
    anchor: &str,
    fingerprint: Option<&str>,
    api_min: i64,
    api_max: i64,
) -> Result<ClientConfig, String> {
    let base_parts = if base.is_empty() {
        None
    } else {
        Some(origin_parts(base).ok_or_else(|| "invalid base URL".to_owned())?)
    };
    if slug.is_empty() || slug.chars().any(|ch| ch.is_control() || ch.is_whitespace()) {
        return Err("holding slug is required".into());
    }
    if anchor.matches('/').count() != 2 {
        return Err("invalid trust anchor".into());
    }
    let anchor_parts = origin_parts(anchor).ok_or_else(|| "invalid trust anchor".to_owned())?;
    if let Some((scheme, host, authority)) = &base_parts {
        let expected = format!("{scheme}://{authority}");
        let actual = format!("{}://{}", anchor_parts.0, anchor_parts.2);
        if actual != expected {
            return Err("trust anchor does not match base URL".into());
        }
        if loopback_host(host) && !loopback_host(&anchor_parts.1) {
            return Err("trust anchor does not match base URL".into());
        }
    }
    let fingerprint = match fingerprint {
        Some(raw) => {
            let normalized = erpx_client::normalize_fingerprint(raw)
                .ok_or_else(|| "invalid trust anchor fingerprint".to_owned())?;
            #[cfg(target_arch = "wasm32")]
            {
                let _ = &normalized;
                return Err("trust anchor fingerprint requires the native transport".into());
            }
            #[cfg(not(target_arch = "wasm32"))]
            {
                match &base_parts {
                    Some((scheme, _, _)) if scheme == "https" => Some(normalized),
                    _ => return Err("trust anchor fingerprint requires an https base URL".into()),
                }
            }
        }
        None => None,
    };
    if api_min < 0 || api_max < api_min {
        return Err("invalid client API version range".into());
    }
    Ok(ClientConfig {
        base: base.trim_end_matches('/').to_owned(),
        slug: slug.to_owned(),
        anchor: format!("{}://{}", anchor_parts.0, anchor_parts.2),
        fingerprint,
        account_anchor: None,
        account_fingerprint: None,
        api_min,
        api_max,
        kind: transport_kind(),
    })
}

pub(super) fn resolve_config(
    env_base: Option<String>,
    env_slug: Option<String>,
    file: Option<ClientFile>,
    host: Option<String>,
    origin: Option<String>,
) -> Result<ClientConfig, String> {
    let base = inbox_base(env_base.filter(|value| !value.is_empty()).or_else(|| {
        file.as_ref()
            .and_then(|item| item.base.clone())
            .filter(|value| !value.is_empty())
    }));
    let preferred = env_slug.or_else(|| file.as_ref().and_then(|item| item.slug.clone()));
    let slug = slug_from(preferred.as_deref(), host.as_deref());
    let anchor = file
        .as_ref()
        .and_then(|item| item.anchor.clone())
        .or_else(|| origin_of(&base))
        .or(origin)
        .unwrap_or_default();
    let account_anchor = file.as_ref().and_then(|item| item.account_anchor.clone());
    let account_fingerprint = file
        .as_ref()
        .and_then(|item| item.account_fingerprint.clone());
    let fingerprint = file.and_then(|item| item.fingerprint);
    let mut config = build_config(
        &base,
        &slug,
        &anchor,
        fingerprint.as_deref(),
        erpx_client::CLIENT_MIN_API_VERSION,
        erpx_client::CLIENT_MAX_API_VERSION,
    )?;
    let (account_anchor, account_fingerprint) =
        account_trust(account_anchor.as_deref(), account_fingerprint.as_deref())?;
    config.account_anchor = account_anchor;
    config.account_fingerprint = account_fingerprint;
    Ok(config)
}

pub(super) fn account_trust(
    anchor: Option<&str>,
    fingerprint: Option<&str>,
) -> Result<(Option<String>, Option<String>), String> {
    let anchor = match anchor {
        Some(raw) => {
            let (scheme, host, authority) =
                origin_parts(raw).ok_or_else(|| "invalid account trust anchor".to_owned())?;
            let browser_account = authority == "account.erpxbrowser.test:3102";
            if scheme != "https" && !loopback_host(&host) && !browser_account {
                return Err("account trust anchor requires https".into());
            }
            Some(format!("{scheme}://{authority}"))
        }
        None => None,
    };
    let fingerprint = match fingerprint {
        Some(raw) => {
            if anchor.is_none() {
                return Err(
                    "account trust anchor fingerprint requires an account trust anchor".into(),
                );
            }
            #[cfg(target_arch = "wasm32")]
            {
                let _ = raw;
                return Err(
                    "account trust anchor fingerprint requires the native transport".into(),
                );
            }
            #[cfg(not(target_arch = "wasm32"))]
            {
                Some(
                    erpx_client::normalize_fingerprint(raw)
                        .ok_or_else(|| "invalid account trust anchor fingerprint".to_owned())?,
                )
            }
        }
        None => None,
    };
    Ok((anchor, fingerprint))
}

#[cfg(any(not(target_arch = "wasm32"), test))]
pub(super) fn account_pin(
    origin: &str,
    holding_anchor: &str,
    holding_fingerprint: Option<&str>,
    account_anchor: Option<&str>,
    account_fingerprint: Option<&str>,
) -> Result<Option<String>, String> {
    let (scheme, host, authority) =
        origin_parts(origin).ok_or_else(|| "invalid account origin".to_owned())?;
    let normalized = format!("{scheme}://{authority}");
    if scheme == "http" {
        return if loopback_host(&host) || authority == "account.erpxbrowser.test:3102" {
            Ok(None)
        } else {
            Err("account origin requires https".into())
        };
    }
    let same_authority = |anchor: &str| origin_of(anchor).as_deref() == Some(normalized.as_str());
    if let Some(anchor) = account_anchor {
        if !same_authority(anchor) {
            return Err("account trust anchor does not match account origin".into());
        }
    }
    if let Some(raw) = account_fingerprint {
        if account_anchor.is_none() {
            return Err("account trust anchor fingerprint requires an account trust anchor".into());
        }
        return erpx_client::normalize_fingerprint(raw)
            .map(Some)
            .ok_or_else(|| "invalid account trust anchor fingerprint".to_owned());
    }
    match holding_fingerprint {
        Some(raw) => {
            if !same_authority(holding_anchor) {
                return Err("trust anchor fingerprint does not match account origin".into());
            }
            erpx_client::normalize_fingerprint(raw)
                .map(Some)
                .ok_or_else(|| "invalid trust anchor fingerprint".to_owned())
        }
        None => Ok(None),
    }
}

pub(super) fn probe_line(probe: Option<&erpx_client::ClientProbe>) -> Option<String> {
    let probe = probe?;
    if probe.allows_writes() {
        if probe.reason.is_empty() {
            None
        } else {
            Some(probe.reason.clone())
        }
    } else {
        Some(format!("Writes blocked: {}", probe.reason))
    }
}

#[cfg(any(not(target_arch = "wasm32"), test))]
pub(super) enum FileValue {
    Text(String),
    Number(String),
}

#[cfg(any(not(target_arch = "wasm32"), test))]
pub(super) struct FileParser {
    chars: Vec<char>,
    index: usize,
}

#[cfg(any(not(target_arch = "wasm32"), test))]
impl FileParser {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.index).copied()
    }

    fn next(&mut self) -> Option<char> {
        let ch = self.peek()?;
        self.index += 1;
        Some(ch)
    }

    fn ws(&mut self) {
        while matches!(self.peek(), Some(' ' | '\t' | '\n' | '\r')) {
            self.index += 1;
        }
    }

    fn expect(&mut self, want: char) -> Result<(), String> {
        match self.next() {
            Some(ch) if ch == want => Ok(()),
            _ => Err("invalid client configuration".into()),
        }
    }

    fn value(&mut self) -> Result<FileValue, String> {
        self.ws();
        match self.peek() {
            Some('"') => Ok(FileValue::Text(self.string()?)),
            Some(ch) if ch == '-' || ch.is_ascii_digit() => Ok(FileValue::Number(self.number()?)),
            _ => Err("invalid client configuration".into()),
        }
    }

    fn number(&mut self) -> Result<String, String> {
        let start = self.index;
        while matches!(self.peek(), Some(ch) if ch.is_ascii_digit() || matches!(ch, '-' | '+' | '.' | 'e' | 'E'))
        {
            self.index += 1;
        }
        if self.index == start {
            return Err("invalid client configuration".into());
        }
        Ok(self.chars[start..self.index].iter().collect())
    }

    fn string(&mut self) -> Result<String, String> {
        self.expect('"')?;
        let mut out = String::new();
        loop {
            match self.next() {
                None => return Err("invalid client configuration".into()),
                Some('"') => break,
                Some('\\') => out.push(self.escape()?),
                Some(ch) if !ch.is_control() => out.push(ch),
                Some(_) => return Err("invalid client configuration".into()),
            }
        }
        Ok(out)
    }

    fn escape(&mut self) -> Result<char, String> {
        match self.next() {
            Some('"') => Ok('"'),
            Some('\\') => Ok('\\'),
            Some('/') => Ok('/'),
            Some('b') => Ok('\u{0008}'),
            Some('f') => Ok('\u{000c}'),
            Some('n') => Ok('\n'),
            Some('r') => Ok('\r'),
            Some('t') => Ok('\t'),
            Some('u') => self.unicode(),
            _ => Err("invalid client configuration".into()),
        }
    }

    fn hex4(&mut self) -> Result<u32, String> {
        let mut value = 0u32;
        for _ in 0..4 {
            let ch = self
                .next()
                .ok_or_else(|| "invalid client configuration".to_owned())?;
            value = value * 16
                + ch.to_digit(16)
                    .ok_or_else(|| "invalid client configuration".to_owned())?;
        }
        Ok(value)
    }

    fn unicode(&mut self) -> Result<char, String> {
        let first = self.hex4()?;
        if (0xd800..0xdc00).contains(&first) {
            if self.next() == Some('\\') && self.peek() == Some('u') {
                self.index += 1;
                let second = self.hex4()?;
                if (0xdc00..0xe000).contains(&second) {
                    let combined = 0x10000 + ((first - 0xd800) << 10) + (second - 0xdc00);
                    return char::from_u32(combined)
                        .ok_or_else(|| "invalid client configuration".to_owned());
                }
                return Err("invalid client configuration".into());
            }
            return Err("invalid client configuration".into());
        }
        char::from_u32(first).ok_or_else(|| "invalid client configuration".to_owned())
    }
}

#[cfg(any(not(target_arch = "wasm32"), test))]
pub(super) fn file_text(value: FileValue, key: &str) -> Result<String, String> {
    match value {
        FileValue::Text(text) => Ok(text),
        FileValue::Number(_) => Err(format!("{key} must be a string")),
    }
}

#[cfg(any(not(target_arch = "wasm32"), test))]
pub(super) fn parse_client_file(text: &str) -> Result<ClientFile, String> {
    if text.len() > 32 * 1024 {
        return Err("client configuration is too large".into());
    }
    let mut parser = FileParser {
        chars: text.chars().collect(),
        index: 0,
    };
    parser.ws();
    parser.expect('{')?;
    let mut version: Option<FileValue> = None;
    let mut file = ClientFile {
        base: None,
        slug: None,
        anchor: None,
        fingerprint: None,
        account_anchor: None,
        account_fingerprint: None,
    };
    parser.ws();
    if parser.peek() == Some('}') {
        parser.index += 1;
    } else {
        loop {
            parser.ws();
            let key = parser.string()?;
            parser.ws();
            parser.expect(':')?;
            let value = parser.value()?;
            match key.as_str() {
                "version" => {
                    if version.replace(value).is_some() {
                        return Err("duplicate version field".into());
                    }
                }
                "baseUrl" => {
                    let text = file_text(value, "baseUrl")?;
                    if file.base.replace(text).is_some() {
                        return Err("duplicate baseUrl field".into());
                    }
                }
                "holdingSlug" => {
                    let text = file_text(value, "holdingSlug")?;
                    if file.slug.replace(text).is_some() {
                        return Err("duplicate holdingSlug field".into());
                    }
                }
                "trustAnchor" => {
                    let text = file_text(value, "trustAnchor")?;
                    if file.anchor.replace(text).is_some() {
                        return Err("duplicate trustAnchor field".into());
                    }
                }
                "trustAnchorFingerprint" => {
                    let text = file_text(value, "trustAnchorFingerprint")?;
                    if file.fingerprint.replace(text).is_some() {
                        return Err("duplicate trustAnchorFingerprint field".into());
                    }
                }
                "accountTrustAnchor" => {
                    let text = file_text(value, "accountTrustAnchor")?;
                    if file.account_anchor.replace(text).is_some() {
                        return Err("duplicate accountTrustAnchor field".into());
                    }
                }
                "accountTrustAnchorFingerprint" => {
                    let text = file_text(value, "accountTrustAnchorFingerprint")?;
                    if file.account_fingerprint.replace(text).is_some() {
                        return Err("duplicate accountTrustAnchorFingerprint field".into());
                    }
                }
                _ => return Err(format!("unknown field {key}")),
            }
            parser.ws();
            match parser.next() {
                Some(',') => continue,
                Some('}') => break,
                _ => return Err("invalid client configuration".into()),
            }
        }
    }
    parser.ws();
    if parser.index != parser.chars.len() {
        return Err("invalid client configuration".into());
    }
    match version {
        Some(FileValue::Number(raw)) if raw == "1" => {}
        Some(_) => return Err("client configuration version is unsupported".into()),
        None => return Err("client configuration version is required".into()),
    }
    Ok(file)
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn read_client_file(path: &std::path::Path) -> Result<ClientFile, String> {
    use std::io::Read;
    if !path.is_absolute() {
        return Err("client configuration path must be absolute".into());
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
        .map_err(|_| "invalid client configuration".to_owned())?;
    parse_client_file(&text)
}
