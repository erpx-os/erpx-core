pub const LOCAL: &str = "http://127.0.0.1:3100";
pub const MODE_ENV: &str = "ERPX_RUN_MODE";
pub const ORIGIN_ENV: &str = "ERPX_SERVER_ORIGIN";
pub const BASE_ENV: &str = "ERPX_INBOX_BASE_URL";
const COOKIE_ENV: &str = "ERPX_INBOX_COOKIE";
const CLIENT_CONFIG_ENV: &str = "ERPX_CLIENT_CONFIG";
const SLUG_ENV: &str = "ERPX_HOLDING_SLUG";
pub const SKIP_LOCAL_DISCOVERY_ONCE_ENV: &str = "ERPX_SKIP_LOCAL_DISCOVERY_ONCE";

const DENIED_HOSTS: [&str; 2] = ["erpx.jesadakorn.com", "console-erpx.jesadakorn.com"];

const PRODUCTS: [crate::select::Product; 25] = [
    crate::select::Product::Finance,
    crate::select::Product::Sales,
    crate::select::Product::Assets,
    crate::select::Product::Pos,
    crate::select::Product::Projects,
    crate::select::Product::Quality,
    crate::select::Product::Support,
    crate::select::Product::Manufacturing,
    crate::select::Product::Pms,
    crate::select::Product::Crm,
    crate::select::Product::Customer,
    crate::select::Product::Legal,
    crate::select::Product::It,
    crate::select::Product::People,
    crate::select::Product::Supply,
    crate::select::Product::Learn,
    crate::select::Product::Recruit,
    crate::select::Product::Service,
    crate::select::Product::Apps,
    crate::select::Product::Agent,
    crate::select::Product::Admin,
    crate::select::Product::Forms,
    crate::select::Product::Booking,
    crate::select::Product::Account,
    crate::select::Product::Operations,
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Mode {
    Local(String),
    Server(String),
}

impl Mode {
    pub fn origin(&self) -> &str {
        match self {
            Mode::Local(origin) | Mode::Server(origin) => origin,
        }
    }

    pub fn name(&self) -> &'static str {
        match self {
            Mode::Local(_) => "local",
            Mode::Server(_) => "server",
        }
    }
}

fn loopback(host: &str) -> bool {
    matches!(host, "127.0.0.1" | "localhost" | "::1")
}

fn reserved(port: u16) -> bool {
    matches!(
        port,
        3000 | 3001 | 3100 | 3101 | 3103 | 5432 | 5433 | 5435 | 8080 | 3200..=3299
    )
}

fn host_port(origin: &str) -> Option<(String, Option<u16>)> {
    let rest = origin.split("://").nth(1)?;
    if let Some(inner) = rest.strip_prefix('[') {
        let end = inner.find(']')?;
        let host = &inner[..end];
        let tail = &inner[end + 1..];
        let port = if tail.is_empty() {
            None
        } else {
            Some(tail.strip_prefix(':')?.parse().ok()?)
        };
        return Some((host.to_owned(), port));
    }
    match rest.rsplit_once(':') {
        Some((host, digits)) => Some((host.to_owned(), Some(digits.parse().ok()?))),
        None => Some((rest.to_owned(), None)),
    }
}

fn valid(origin: &str) -> Result<String, String> {
    erpx_ui::valid_account_origin(origin)
        .ok_or_else(|| "endpoint origin is invalid or insecure".to_owned())
}

pub fn server_origin(raw: &str) -> Result<String, String> {
    let origin = valid(raw)?;
    let (host, port) = host_port(&origin).ok_or_else(|| "endpoint origin is invalid".to_owned())?;
    if DENIED_HOSTS.contains(&host.as_str()) {
        return Err(
            "server endpoint is a staging or production host; refusing native server mode"
                .to_owned(),
        );
    }
    if let Some(port) = port {
        if reserved(port) {
            return Err("server endpoint port is reserved".to_owned());
        }
    }
    let bracketed = origin
        .split("://")
        .nth(1)
        .map(|rest| rest.starts_with('['))
        .unwrap_or(false);
    if bracketed && !host.contains(':') {
        return Err("endpoint origin is invalid".to_owned());
    }
    match host.parse::<std::net::IpAddr>() {
        Ok(std::net::IpAddr::V4(ip)) if loopback(&host) || ip.is_private() => Ok(origin),
        Ok(std::net::IpAddr::V6(ip)) if ip.is_loopback() => Ok(origin),
        Ok(_) => Err("server endpoint must be a loopback or private LAN address".to_owned()),
        Err(_) if bracketed => Err("endpoint origin is invalid".to_owned()),
        Err(_) if loopback(&host) => Ok(origin),
        Err(_) => Err("server endpoint must be a loopback or private LAN address".to_owned()),
    }
}

fn local_origin(raw: Option<&str>) -> Result<String, String> {
    let Some(raw) = raw else {
        return Ok(LOCAL.to_owned());
    };
    let origin = valid(raw)?;
    let (host, port) =
        host_port(&origin).ok_or_else(|| "endpoint origin is invalid".to_owned())?;
    let bracketed = origin
        .split("://")
        .nth(1)
        .map(|rest| rest.starts_with('['))
        .unwrap_or(false);
    if bracketed && !host.contains(':') {
        return Err("endpoint origin is invalid".to_owned());
    }
    if matches!(port, Some(3101 | 3103)) {
        return Err("local endpoint is a staging or production port".to_owned());
    }
    if loopback(&host) {
        Ok(origin)
    } else {
        Err("local mode requires a loopback endpoint".to_owned())
    }
}

fn loopback_origin(origin: &str) -> bool {
    valid(origin)
        .ok()
        .and_then(|origin| host_port(&origin))
        .is_some_and(|(host, port)| {
            (loopback(&host) && !matches!(port, Some(3101 | 3103)))
                || (host == "account.erpxbrowser.test" && port == Some(3102))
        })
}

fn picked(args: &[String], name: &str) -> Result<Option<String>, String> {
    let flag = format!("{name}=");
    let mut found: Option<String> = None;
    let mut index = 0;
    while index < args.len() {
        let (value, step) = if args[index] == name {
            match args.get(index + 1) {
                Some(value) if !value.starts_with("--") => (value.clone(), 2),
                _ => return Err(format!("{name} needs a value")),
            }
        } else if let Some(value) = args[index].strip_prefix(&flag) {
            (value.to_owned(), 1)
        } else {
            index += 1;
            continue;
        };
        if found.is_some() {
            return Err(format!("{name} given more than once"));
        }
        found = Some(value);
        index += step;
    }
    Ok(found)
}

pub fn resolve(
    args: &[String],
    mode_env: Option<&str>,
    origin_env: Option<&str>,
    base_env: Option<&str>,
) -> Result<Mode, String> {
    let mode_in = match picked(args, "--mode")? {
        Some(value) => Some(value),
        None => mode_env.map(str::to_owned),
    };
    let origin_arg = picked(args, "--server-origin")?;
    if origin_arg.is_none() {
        if let (Some(origin), Some(base)) = (origin_env, base_env) {
            if valid(origin)? != valid(base)? {
                return Err("server and inbox base endpoints conflict".to_owned());
            }
        }
    }
    let origin_in = match origin_arg {
        Some(value) => Some(value),
        None => origin_env
            .map(str::to_owned)
            .or_else(|| base_env.map(str::to_owned)),
    };
    match mode_in.as_deref() {
        Some("local") => Ok(Mode::Local(local_origin(origin_in.as_deref())?)),
        Some("server") => {
            let raw = origin_in.ok_or_else(|| {
                "server mode needs an explicit endpoint (ERPX_SERVER_ORIGIN or --server-origin)"
                    .to_owned()
            })?;
            Ok(Mode::Server(server_origin(&raw)?))
        }
        Some(_) => Err("run mode is invalid; expected local or server".to_owned()),
        None => match origin_in {
            None => Ok(Mode::Local(LOCAL.to_owned())),
            Some(raw) => {
                let origin = valid(&raw)?;
                let (host, _) =
                    host_port(&origin).ok_or_else(|| "endpoint origin is invalid".to_owned())?;
                if loopback(&host) {
                    Ok(Mode::Local(local_origin(Some(&raw))?))
                } else {
                    Err(
                        "server endpoint needs an explicit mode (--mode=server or ERPX_RUN_MODE=server)"
                            .to_owned(),
                    )
                }
            }
        },
    }
}

pub fn resolve_for(
    selection: crate::select::Selection,
    args: &[String],
    mode_env: Option<&str>,
    origin_env: Option<&str>,
    base_env: Option<&str>,
) -> Result<Mode, String> {
    match selection {
        crate::select::Selection::Invalid(source) => {
            Err(crate::select::invalid_reason(source))
        }
        crate::select::Selection::Product(_)
        | crate::select::Selection::Saved(_)
        | crate::select::Selection::None => resolve(args, mode_env, origin_env, base_env),
    }
}

fn resolve_switch(
    selection: crate::select::Selection,
    args: &[String],
    mode_env: Option<&str>,
    origin_env: Option<&str>,
    base_env: Option<&str>,
) -> Result<Mode, String> {
    match resolve_for(selection, args, mode_env, origin_env, base_env) {
        Ok(mode) => Ok(mode),
        Err(error) => {
            if explicit_local(args, mode_env)
                && picked(args, "--server-origin").is_ok_and(|value| value.is_none())
            {
                resolve_for(selection, args, mode_env, None, None)
            } else {
                Err(error)
            }
        }
    }
}

pub fn select() -> Result<Mode, String> {
    let args: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    resolve_switch(
        crate::select::selection(),
        &args,
        crate::select::setting(MODE_ENV).as_deref(),
        crate::select::setting(ORIGIN_ENV).as_deref(),
        crate::select::setting(BASE_ENV).as_deref(),
    )
}

fn inherited_env(
    selection: crate::select::Selection,
    origin: &str,
    setting: &dyn Fn(&str) -> Option<String>,
) -> Vec<String> {
    let always: &[&str] = match selection {
        crate::select::Selection::Product(crate::select::Product::Booking)
        | crate::select::Selection::Saved(crate::select::Product::Booking) => {
            &[COOKIE_ENV, "ERPX_BOOKING_HOST"]
        }
        crate::select::Selection::Product(crate::select::Product::Forms)
        | crate::select::Selection::Saved(crate::select::Product::Forms) => {
            &[COOKIE_ENV, "ERPX_FORMS_HOST"]
        }
        crate::select::Selection::Product(crate::select::Product::Account)
        | crate::select::Selection::Saved(crate::select::Product::Account) => {
            &[COOKIE_ENV, "ERPX_ACCOUNT_HOST"]
        }
        _ => &[],
    };
    let mut vars: Vec<String> = always
        .iter()
        .copied()
        .filter(|name| setting(name).is_some())
        .map(|name| name.to_owned())
        .collect();
    for product in PRODUCTS {
        let name = format!("ERPX_{}_BASE_URL", product.prefix());
        if setting(&name).is_some_and(|value| valid(&value).ok().as_deref() != Some(origin)) {
            vars.push(name);
        }
    }
    if setting(ORIGIN_ENV).is_some_and(|value| valid(&value).ok().as_deref() != Some(origin)) {
        vars.push(ORIGIN_ENV.to_owned());
    }
    vars
}

fn explicit_local(args: &[String], mode_env: Option<&str>) -> bool {
    match picked(args, "--mode") {
        Ok(Some(value)) => value == "local",
        Ok(None) => mode_env == Some("local"),
        Err(_) => false,
    }
}

fn explicit_bind(args: &[String], origin_env: Option<&str>) -> bool {
    origin_env.is_some() || picked(args, "--server-origin").is_ok_and(|value| value.is_some())
}

fn must_pin(
    args: &[String],
    mode_env: Option<&str>,
    origin_env: Option<&str>,
    base: Option<&str>,
    origin: &str,
    remembered: bool,
) -> bool {
    remembered
        && base.is_none()
        && loopback_origin(origin)
        && (explicit_local(args, mode_env) || explicit_bind(args, origin_env))
}

enum J {
    S(String),
    A(Vec<J>),
    O(Vec<(String, J)>),
    X,
}

struct Seed(usize);

impl<'de> serde::de::DeserializeSeed<'de> for Seed {
    type Value = J;

    fn deserialize<D>(self, deserializer: D) -> Result<J, D::Error>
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
    type Value = J;

    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("a JSON value")
    }

    fn visit_bool<E>(self, _value: bool) -> Result<J, E> {
        Ok(J::X)
    }

    fn visit_i64<E>(self, _value: i64) -> Result<J, E> {
        Ok(J::X)
    }

    fn visit_u64<E>(self, _value: u64) -> Result<J, E> {
        Ok(J::X)
    }

    fn visit_f64<E>(self, _value: f64) -> Result<J, E>
    where
        E: serde::de::Error,
    {
        Ok(J::X)
    }

    fn visit_str<E>(self, value: &str) -> Result<J, E> {
        Ok(J::S(value.to_owned()))
    }

    fn visit_string<E>(self, value: String) -> Result<J, E> {
        Ok(J::S(value))
    }

    fn visit_none<E>(self) -> Result<J, E> {
        Ok(J::X)
    }

    fn visit_unit<E>(self) -> Result<J, E> {
        Ok(J::X)
    }

    fn visit_seq<A>(self, mut seq: A) -> Result<J, A::Error>
    where
        A: serde::de::SeqAccess<'de>,
    {
        let mut items = Vec::new();
        while let Some(item) = seq.next_element_seed(Seed(self.depth + 1))? {
            items.push(item);
        }
        Ok(J::A(items))
    }

    fn visit_map<A>(self, mut map: A) -> Result<J, A::Error>
    where
        A: serde::de::MapAccess<'de>,
    {
        let mut fields: Vec<(String, J)> = Vec::new();
        while let Some(key) = map.next_key::<String>()? {
            if fields.iter().any(|(seen, _)| seen == &key) {
                return Err(<A::Error as serde::de::Error>::custom("duplicate key"));
            }
            let value = map.next_value_seed(Seed(self.depth + 1))?;
            fields.push((key, value));
        }
        Ok(J::O(fields))
    }
}

struct Top;

impl<'de> serde::de::Visitor<'de> for Top {
    type Value = Vec<(String, J)>;

    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("a JSON object")
    }

    fn visit_map<A>(self, mut map: A) -> Result<Vec<(String, J)>, A::Error>
    where
        A: serde::de::MapAccess<'de>,
    {
        let mut fields: Vec<(String, J)> = Vec::new();
        while let Some(key) = map.next_key::<String>()? {
            if fields.iter().any(|(seen, _)| seen == &key) {
                return Err(<A::Error as serde::de::Error>::custom("duplicate key"));
            }
            let value = map.next_value_seed(Seed(0))?;
            fields.push((key, value));
        }
        Ok(fields)
    }
}

struct FileObject(Vec<(String, J)>);

impl<'de> serde::Deserialize<'de> for FileObject {
    fn deserialize<D>(deserializer: D) -> Result<FileObject, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        deserializer.deserialize_map(Top).map(FileObject)
    }
}

fn misleading(text: &str) -> bool {
    text.contains("\"baseUrl\"")
        || text.contains("\"holdingSlug\"")
        || text.contains("\\\"baseUrl\\\"")
        || text.contains("\\\"holdingSlug\\\"")
}

fn misleading_value(value: &J) -> bool {
    match value {
        J::S(text) => misleading(text),
        J::A(items) => items.iter().any(misleading_value),
        J::O(fields) => fields
            .iter()
            .any(|(name, value)| misleading(name) || misleading_value(value)),
        J::X => false,
    }
}

fn file_field(text: &str, key: &str) -> Option<String> {
    if text.contains("\\u") || text.matches(&format!("\"{key}\"")).count() != 1 {
        return None;
    }
    let FileObject(fields) = serde_json::from_str(text).ok()?;
    if fields
        .iter()
        .any(|(name, value)| misleading(name) || misleading_value(value))
    {
        return None;
    }
    let (_, value) = fields.into_iter().find(|(name, _)| name == key)?;
    match value {
        J::S(value) => Some(value),
        _ => None,
    }
}

fn file_base(text: &str) -> Option<String> {
    if text.contains("\\u") || text.matches("\"baseUrl\"").count() != 1 {
        return None;
    }
    file_field(text, "baseUrl")
}

fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.len() <= 64
        && !slug
            .chars()
            .any(|ch| ch.is_whitespace() || ch.is_control() || ch == '"' || ch == '\\')
}

fn file_slug(text: &str) -> Option<String> {
    if text.contains("\\u") || text.matches("\"holdingSlug\"").count() != 1 {
        return None;
    }
    let start = text.find("\"holdingSlug\"")? + "\"holdingSlug\"".len();
    let rest = text[start..].trim_start();
    let rest = rest.strip_prefix(':')?.trim_start();
    let rest = rest.strip_prefix('"')?;
    if rest.split('"').next()?.contains('\\') {
        return None;
    }
    let slug = file_field(text, "holdingSlug")?;
    valid_slug(&slug).then_some(slug)
}

fn pinned_slug(text: Option<&str>, env_slug: Option<&str>) -> Option<String> {
    if let Some(slug) = env_slug.filter(|slug| valid_slug(slug)) {
        return Some(slug.to_owned());
    }
    text.and_then(file_slug)
}

fn pinned_config_text(slug: &str) -> String {
    format!("{{\"version\":1,\"holdingSlug\":\"{slug}\"}}")
}

fn is_pinned_config(text: Option<&str>) -> bool {
    text.is_some_and(|text| {
        file_slug(text).is_some_and(|slug| text == pinned_config_text(&slug))
    })
}

#[cfg(unix)]
fn write_pinned_config(slug: &str) -> Option<std::path::PathBuf> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let dir = std::env::temp_dir();
    if !dir.is_absolute() {
        return None;
    }
    let text = pinned_config_text(slug);
    for attempt in 0..16 {
        let path = dir.join(format!(
            "erpx-client-pin-{}-{attempt}.json",
            std::process::id()
        ));
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true).mode(0o600);
        match options.open(&path) {
            Ok(mut file) => {
                file.write_all(text.as_bytes()).ok()?;
                return Some(path);
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(_) => return None,
        }
    }
    None
}

fn lan_file(text: Option<&str>) -> bool {
    match text.and_then(file_base) {
        Some(base) if !base.is_empty() => match valid(&base) {
            Ok(origin) => host_port(&origin).is_none_or(|(host, port)| {
                !loopback(&host) || matches!(port, Some(3101 | 3103))
            }),
            Err(_) => true,
        },
        _ => true,
    }
}

fn pin_plan(
    args: &[String],
    mode_env: Option<&str>,
    origin_env: Option<&str>,
    origin: &str,
    remembered: bool,
    text: Option<&str>,
    env_slug: Option<&str>,
) -> (bool, Option<String>) {
    if !loopback_origin(origin) || !remembered || is_pinned_config(text) {
        return (false, None);
    }
    let pinned = must_pin(args, mode_env, origin_env, None, origin, true);
    if !pinned && !lan_file(text) {
        return (false, None);
    }
    (true, pinned_slug(text, env_slug))
}

fn drop_stale(pin_needed: bool, strip: &Option<String>, remembered: bool) -> bool {
    pin_needed && strip.is_none() && remembered
}

#[cfg(any(unix, test))]
fn restart_envs(
    origin: &str,
    mode_name: &str,
    vars: &[String],
    stale: bool,
    slug: Option<&str>,
) -> Option<Vec<(String, Option<String>)>> {
    if !loopback_origin(origin) && server_origin(origin).is_err() && slug.is_none() {
        return None;
    }
    let mut envs = vec![
        (BASE_ENV.to_owned(), Some(origin.to_owned())),
        (MODE_ENV.to_owned(), Some(mode_name.to_owned())),
    ];
    for var in vars {
        envs.push((var.clone(), None));
    }
    if stale && loopback_origin(origin) {
        envs.push((CLIENT_CONFIG_ENV.to_owned(), None));
        envs.push((SKIP_LOCAL_DISCOVERY_ONCE_ENV.to_owned(), Some("1".to_owned())));
    }
    Some(envs)
}

fn client_text(path: &str) -> Option<String> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > 32 * 1024 {
        return None;
    }
    std::fs::read_to_string(path).ok()
}

#[cfg(any(not(unix), test))]
fn hint_origin(origin: &str) -> Option<String> {
    let stripped = match origin.split_once("://") {
        Some((scheme, rest)) => {
            let end = rest
                .find(|ch| matches!(ch, '/' | '?' | '#'))
                .unwrap_or(rest.len());
            let authority = &rest[..end];
            let authority = authority
                .rsplit_once('@')
                .map_or(authority, |(_, host)| host);
            format!("{scheme}://{authority}")
        }
        None => {
            let end = origin
                .find(|ch| matches!(ch, '/' | '?' | '#'))
                .unwrap_or(origin.len());
            let authority = &origin[..end];
            authority
                .rsplit_once('@')
                .map_or_else(|| authority.to_owned(), |(_, host)| host.to_owned())
        }
    };
    valid(&stripped).ok()
}

#[cfg(any(not(unix), test))]
fn restart_hint(origin: &str, vars: &[String]) -> String {
    let vars: Vec<&str> = vars
        .iter()
        .map(|name| name.trim())
        .filter(|name| {
            !name.is_empty()
                && name
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        })
        .collect();
    let target = match hint_origin(origin) {
        Some(origin) => format!("{BASE_ENV}={origin}"),
        None => format!("{BASE_ENV} set to the selected origin"),
    };
    if vars.is_empty() {
        return format!("restart the launcher with {target} to apply the selected run mode");
    }
    format!(
        "unset {} and restart the launcher with {target} to apply the selected run mode",
        vars.join(", ")
    )
}

pub fn apply() -> Result<(), String> {
    let mode = select()?;
    let origin = mode.origin();
    let vars = inherited_env(crate::select::selection(), origin, &|name| {
        crate::select::setting(name)
    });
    let current = crate::select::setting(BASE_ENV);
    let args: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    let remembered = crate::select::setting(CLIENT_CONFIG_ENV);
    let text = remembered
        .as_deref()
        .and_then(|path| client_text(path));
    let (pin_needed, strip) = pin_plan(
        &args,
        crate::select::setting(MODE_ENV).as_deref(),
        crate::select::setting(ORIGIN_ENV).as_deref(),
        origin,
        remembered.is_some(),
        text.as_deref(),
        crate::select::setting(SLUG_ENV).as_deref(),
    );
    let stale = drop_stale(pin_needed, &strip, remembered.is_some());
    if vars.is_empty() && strip.is_none() && !stale {
        if current.as_deref() == Some(origin) {
            return Ok(());
        }
        if current.is_none() && origin == LOCAL && !pin_needed {
            return Ok(());
        }
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        let exe =
            std::env::current_exe().map_err(|error| format!("restart the launcher: {error}"))?;
        let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
        let Some(envs) =
            restart_envs(origin, mode.name(), &vars, stale, strip.as_deref())
        else {
            return Err(
                "restart the launcher to apply the selected run mode: endpoint origin is not a valid safe destination"
                    .to_owned(),
            );
        };
        let mut command = std::process::Command::new(exe);
        command.args(args);
        for (name, value) in envs {
            match value {
                Some(value) => {
                    command.env(name, value);
                }
                None => {
                    command.env_remove(name);
                }
            }
        }
        if let Some(slug) = &strip {
            command.env(SLUG_ENV, slug);
            match write_pinned_config(slug) {
                Some(path) => {
                    command.env(CLIENT_CONFIG_ENV, path.as_os_str());
                }
                None => {
                    return Err(
                        "restart the launcher to apply the selected run mode: pinned client configuration could not be written"
                            .to_owned(),
                    );
                }
            }
        }
        let error = command.exec();
        Err(format!(
            "restart the launcher to apply the selected run mode: {error}"
        ))
    }
    #[cfg(not(unix))]
    {
        let hint = restart_hint(origin, &vars);
        Err(match &strip {
            Some(slug) => format!(
                "{hint}; also unset {CLIENT_CONFIG_ENV} and set {SLUG_ENV}={slug}"
            ),
            None if stale => format!(
                "{hint}; also unset {CLIENT_CONFIG_ENV} and set {SKIP_LOCAL_DISCOVERY_ONCE_ENV}=1"
            ),
            None => hint,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn none() -> (
        Vec<String>,
        Option<&'static str>,
        Option<&'static str>,
        Option<&'static str>,
    ) {
        (Vec::new(), None, None, None)
    }

    #[test]
    fn absent_selection_is_the_loopback_default() {
        let (args, mode, origin, base) = none();
        assert_eq!(
            resolve(&args, mode, origin, base),
            Ok(Mode::Local(LOCAL.to_owned()))
        );
    }

    #[test]
    fn browser_test_account_origin_is_loopback_only_on_the_exact_port() {
        assert!(loopback_origin("http://account.erpxbrowser.test:3102"));
        assert!(!loopback_origin("http://account.erpxbrowser.test"));
        assert!(!loopback_origin("http://account.erpxbrowser.test:3103"));
        assert!(!loopback_origin("http://acme.erpxbrowser.test:3102"));
        assert!(loopback_origin("http://127.0.0.1:3100"));
        assert!(!loopback_origin("http://127.0.0.1:3101"));
    }

    #[test]
    fn loopback_base_stays_local() {
        let (args, mode, origin, _) = none();
        assert_eq!(
            resolve(&args, mode, origin, Some("http://127.0.0.1:3100")),
            Ok(Mode::Local(LOCAL.to_owned()))
        );
        assert_eq!(
            resolve(&args, Some("local"), origin, Some("http://localhost:3100/")),
            Ok(Mode::Local("http://localhost:3100".to_owned()))
        );
    }

    #[test]
    fn local_mode_rejects_a_non_loopback_endpoint() {
        let (args, _, _, _) = none();
        assert!(resolve(&args, Some("local"), None, Some("https://acme.example")).is_err());
        assert!(resolve(
            &args,
            Some("local"),
            Some("https://192.168.1.20:8443"),
            None
        )
        .is_err());
        assert!(resolve(&args, Some("local"), None, Some("http://192.168.1.20:8443")).is_err());
    }

    #[test]
    fn local_and_implicit_modes_deny_production_and_staging_ports() {
        let (args, mode, origin, _) = none();
        for raw in [
            "http://127.0.0.1:3101",
            "https://127.0.0.1:3101",
            "http://localhost:3101",
            "http://[::1]:3101",
            "http://127.0.0.1:3103",
        ] {
            assert!(resolve(&args, mode, origin, Some(raw)).is_err(), "{raw}");
            assert!(resolve(&args, mode, Some(raw), None).is_err(), "{raw}");
            assert!(
                resolve(&args, Some("local"), None, Some(raw)).is_err(),
                "{raw}"
            );
            assert!(resolve(&args, Some("local"), Some(raw), None).is_err(), "{raw}");
        }
        assert!(resolve(
            &args,
            mode,
            origin,
            Some("https://erpx.jesadakorn.com")
        )
        .is_err());
        assert!(resolve(
            &args,
            mode,
            origin,
            Some("https://console-erpx.jesadakorn.com:8443")
        )
        .is_err());
    }

    #[test]
    fn server_mode_accepts_an_explicit_private_lan_endpoint() {
        let (args, _, _, _) = none();
        assert_eq!(
            resolve(
                &args,
                Some("server"),
                Some("HTTPS://192.168.1.20:8443/"),
                None
            ),
            Ok(Mode::Server("https://192.168.1.20:8443".to_owned()))
        );
        assert_eq!(
            server_origin("https://10.0.0.8:9443"),
            Ok("https://10.0.0.8:9443".to_owned())
        );
        assert_eq!(
            server_origin("https://127.0.0.1:3443"),
            Ok("https://127.0.0.1:3443".to_owned())
        );
        assert_eq!(
            server_origin("https://localhost:8443"),
            Ok("https://localhost:8443".to_owned())
        );
    }

    #[test]
    fn server_mode_needs_an_explicit_valid_endpoint() {
        let (args, _, _, _) = none();
        assert!(resolve(&args, Some("server"), None, None).is_err());
        assert!(resolve(&args, Some("staging"), None, None).is_err());
        assert!(server_origin("http://192.168.1.20:8443").is_err());
        assert!(server_origin("http://server.example").is_err());
        assert!(server_origin("https://8.8.8.8:8443").is_err());
        assert!(server_origin("https://[fe80::1]:8443").is_err());
        assert!(server_origin("https://user@192.168.1.20:8443").is_err());
        assert!(server_origin("https://user:pass@192.168.1.20:8443").is_err());
        assert!(server_origin("https://user@server.example:8443").is_err());
        assert!(server_origin("http://8.8.8.8:8443").is_err());
        assert!(server_origin("https://server.example:8443").is_err());
        assert!(server_origin("https://acme.example").is_err());
        assert!(server_origin("https://2130706433:8443").is_err());
        assert!(server_origin("https://127.1:8443").is_err());
        assert!(server_origin("https://192.168.1.20:8443/api").is_err());
        assert!(server_origin("https://192.168.1.20:8443?x=1").is_err());
        assert!(server_origin("https://192.168.1.20:0").is_err());
        assert!(server_origin("").is_err());
    }

    #[test]
    fn server_mode_rejects_reserved_ports_and_staging_production_hosts() {
        for port in [
            3000, 3001, 3100, 3101, 3103, 5432, 5433, 5435, 8080, 3201, 3299,
        ] {
            let raw = format!("https://192.168.1.20:{port}");
            assert!(server_origin(&raw).is_err(), "{raw}");
        }
        assert!(server_origin("https://127.0.0.1:3101").is_err());
        assert!(server_origin("https://erpx.jesadakorn.com").is_err());
        assert!(server_origin("https://console-erpx.jesadakorn.com:8443").is_err());
    }

    #[test]
    fn absent_mode_fails_closed_on_an_insecure_endpoint() {
        let (args, mode, origin, _) = none();
        assert!(resolve(&args, mode, origin, Some("http://192.168.1.20:8443")).is_err());
        assert!(resolve(&args, mode, origin, Some("https://192.168.1.20:8443")).is_err());
        assert!(resolve(&args, mode, origin, Some("https://server.example:8443")).is_err());
    }

    #[test]
    fn flags_select_mode_and_endpoint_over_environment() {
        let args = vec![
            "--mode=server".to_owned(),
            "--server-origin".to_owned(),
            "https://172.16.0.9:9443".to_owned(),
        ];
        assert_eq!(
            resolve(&args, Some("local"), None, Some("http://127.0.0.1:3100")),
            Ok(Mode::Server("https://172.16.0.9:9443".to_owned()))
        );
        let args = vec!["--mode".to_owned(), "local".to_owned()];
        assert_eq!(
            resolve(&args, Some("server"), None, None),
            Ok(Mode::Local(LOCAL.to_owned()))
        );
        let args = vec!["--mode".to_owned()];
        assert!(resolve(&args, None, None, None).is_err());
    }

    #[test]
    fn local_mode_uses_actual_normalization() {
        let (args, _, _, _) = none();
        for (raw, expected) in [
            ("HTTP://LOCALHOST:3100/", "http://localhost:3100"),
            ("http://127.0.0.1:80", "http://127.0.0.1"),
            ("https://localhost:443", "https://localhost"),
            ("http://127.0.0.1:03100", "http://127.0.0.1:3100"),
            ("HTTP://[::1]:3100/", "http://[::1]:3100"),
            ("HtTpS://LOCALHOST:8443/", "https://localhost:8443"),
        ] {
            assert_eq!(
                resolve(&args, Some("local"), None, Some(raw)),
                Ok(Mode::Local(expected.to_owned())),
                "{raw}"
            );
        }
    }

    #[test]
    fn local_mode_fails_closed_on_malformed_and_external_hosts() {
        let (args, mode, origin, _) = none();
        for raw in [
            "http://[127.0.0.1]:3100",
            "https://[127.0.0.1]:8443",
            "https://0.0.0.0:8443",
            "http://0.0.0.0:3100",
            "https://[::]:8443",
            "http://127.0.0.1@evil.example:3100",
            "https://localhost@evil.example:8443",
            "https://2130706433:8443",
            "https://0177.0.0.1:8443",
            "https://127.1:8443",
            "https://localhost.:8443",
            "https://sub.localhost:8443",
            "https://[0:0:0:0:0:0:0:1]:8443",
            "https://[::ffff:127.0.0.1]:8443",
            "https://[::1:8443",
            "https://::1]:8443",
            "https://[]:8443",
            "https://:8443",
            "http://127.0.0.1:0",
            "http://127.0.0.1:99999",
            "http://127.0.0.1:abc",
            "http://127.0.0.1:",
            "http://127.0.0.1:3100/api",
            "http://127.0.0.1:3100?x=1",
            "http://127.0.0.1:3100#x",
            "http://127.0.0.1:3100 ",
            "http://127.0.0.1:3100\t",
            "http:\\127.0.0.1:3100",
            "https://%31%32%37.0.0.1:8443",
            "https://[%3a%3a1]:8443",
            "https://[fe80::1%25eth0]:8443",
            "http://127.0.0.1:3100@evil.example",
        ] {
            assert!(
                resolve(&args, Some("local"), None, Some(raw)).is_err(),
                "{raw}"
            );
            assert!(
                resolve(&args, Some("local"), Some(raw), None).is_err(),
                "{raw}"
            );
        }
        assert!(resolve(&args, mode, origin, Some("https://[127.0.0.1]:8443")).is_err());
        let args = vec![
            "--mode=local".to_owned(),
            "--server-origin=https://192.168.1.20:8443".to_owned(),
        ];
        assert!(resolve(&args, None, None, None).is_err());
    }

    #[test]
    fn default_mac_launch_is_local_for_standalone_and_shell() {
        for selection in [
            crate::select::Selection::Product(crate::select::Product::Finance),
            crate::select::Selection::Saved(crate::select::Product::Finance),
            crate::select::Selection::None,
        ] {
            let args = vec!["-psn_0_12345".to_owned()];
            assert_eq!(
                resolve_for(selection, &args, None, None, None),
                Ok(Mode::Local(LOCAL.to_owned()))
            );
        }
        let args = vec!["--product=finance".to_owned()];
        assert_eq!(
            resolve_for(
                crate::select::Selection::Product(crate::select::Product::Finance),
                &args,
                None,
                None,
                None
            ),
            Ok(Mode::Local(LOCAL.to_owned()))
        );
    }

    #[test]
    fn ambiguous_server_origin_without_explicit_mode_is_rejected() {
        for selection in [
            crate::select::Selection::Product(crate::select::Product::Finance),
            crate::select::Selection::Saved(crate::select::Product::Finance),
            crate::select::Selection::None,
        ] {
            let args = vec!["--server-origin=https://192.168.1.20:8443".to_owned()];
            assert!(resolve_for(selection, &args, None, None, None).is_err());
        }
        let (args, _, _, _) = none();
        assert!(resolve(&args, None, Some("https://192.168.1.20:8443"), None).is_err());
        assert!(resolve(&args, None, None, Some("https://192.168.1.20:8443")).is_err());
        let args = vec![
            "--mode=server".to_owned(),
            "--server-origin=https://192.168.1.20:8443".to_owned(),
        ];
        assert_eq!(
            resolve_for(
                crate::select::Selection::None,
                &args,
                None,
                None,
                None
            ),
            Ok(Mode::Server("https://192.168.1.20:8443".to_owned()))
        );
        assert_eq!(
            resolve(&args, None, None, None),
            Ok(Mode::Server("https://192.168.1.20:8443".to_owned()))
        );
    }

    #[test]
    fn duplicate_and_valueless_mode_arguments_are_rejected() {
        for args in [
            vec![
                "--mode=server".to_owned(),
                "--mode=local".to_owned(),
                "--server-origin=https://192.168.1.20:8443".to_owned(),
            ],
            vec!["--mode".to_owned(), "local".to_owned(), "--mode=server".to_owned()],
            vec![
                "--server-origin=https://192.168.1.20:8443".to_owned(),
                "--server-origin=https://10.0.0.8:9443".to_owned(),
                "--mode=server".to_owned(),
            ],
            vec![
                "--mode".to_owned(),
                "--server-origin=https://192.168.1.20:8443".to_owned(),
            ],
            vec!["--server-origin".to_owned()],
            vec!["--mode=".to_owned()],
            vec!["--server-origin=".to_owned(), "--mode=server".to_owned()],
        ] {
            assert!(resolve(&args, None, None, None).is_err(), "{args:?}");
        }
    }

    #[test]
    fn conflicting_origin_environment_is_rejected() {
        let (args, _, _, _) = none();
        assert!(resolve(
            &args,
            Some("server"),
            Some("https://192.168.1.20:8443"),
            Some("https://10.0.0.8:9443")
        )
        .is_err());
        assert_eq!(
            resolve(
                &args,
                Some("server"),
                Some("https://192.168.1.20:8443/"),
                Some("https://192.168.1.20:8443")
            ),
            Ok(Mode::Server("https://192.168.1.20:8443".to_owned()))
        );
    }

    #[test]
    fn explicit_local_switch_drops_stale_env_endpoint() {
        let lan = "https://192.168.1.20:8443";
        let local_arg = vec!["--mode=local".to_owned()];
        for selection in [
            crate::select::Selection::Product(crate::select::Product::Finance),
            crate::select::Selection::None,
        ] {
            assert_eq!(
                resolve_switch(selection, &local_arg, None, Some(lan), None),
                Ok(Mode::Local(LOCAL.to_owned())),
                "{selection:?}"
            );
            assert_eq!(
                resolve_switch(selection, &[], Some("local"), None, Some(lan)),
                Ok(Mode::Local(LOCAL.to_owned())),
                "{selection:?}"
            );
            assert_eq!(
                resolve_switch(selection, &[], Some("local"), Some(lan), Some(LOCAL)),
                Ok(Mode::Local(LOCAL.to_owned())),
                "{selection:?}"
            );
            assert_eq!(
                resolve_switch(
                    selection,
                    &[],
                    Some("local"),
                    None,
                    Some("http://localhost:3100/")
                ),
                Ok(Mode::Local("http://localhost:3100".to_owned())),
                "{selection:?}"
            );
            assert!(
                resolve_switch(selection, &[], None, Some(lan), None).is_err(),
                "{selection:?}"
            );
            assert!(
                resolve_switch(selection, &[], Some("server"), Some(lan), Some(LOCAL)).is_err(),
                "{selection:?}"
            );
        }
        let args = vec!["--mode=local".to_owned(), format!("--server-origin={lan}")];
        assert!(
            resolve_switch(crate::select::Selection::None, &args, None, None, None).is_err()
        );
        assert!(resolve_switch(
            crate::select::Selection::Invalid("--product"),
            &local_arg,
            None,
            Some(lan),
            None
        )
        .is_err());
        let setting = |name: &str| match name {
            ORIGIN_ENV => Some(lan.to_owned()),
            _ => None,
        };
        let vars = inherited_env(crate::select::Selection::None, LOCAL, &setting);
        assert_eq!(vars, vec![ORIGIN_ENV.to_owned()]);
        assert_eq!(
            restart_envs(LOCAL, "local", &vars, false, None),
            Some(vec![
                (BASE_ENV.to_owned(), Some(LOCAL.to_owned())),
                (MODE_ENV.to_owned(), Some("local".to_owned())),
                (ORIGIN_ENV.to_owned(), None),
            ])
        );
    }

    #[test]
    fn invalid_selection_is_denied_before_mode_resolution() {
        let args = vec![
            "--mode=server".to_owned(),
            "--server-origin=https://192.168.1.20:8443".to_owned(),
        ];
        assert!(resolve_for(
            crate::select::Selection::Invalid("--product"),
            &args,
            None,
            None,
            None
        )
        .is_err());
    }

    #[test]
    fn booking_and_forms_scrub_privileged_local_env_on_mode_switch() {
        for (selection, host, _base) in [
            (
                crate::select::Selection::Product(crate::select::Product::Booking),
                "ERPX_BOOKING_HOST",
                "ERPX_BOOKING_BASE_URL",
            ),
            (
                crate::select::Selection::Saved(crate::select::Product::Booking),
                "ERPX_BOOKING_HOST",
                "ERPX_BOOKING_BASE_URL",
            ),
            (
                crate::select::Selection::Product(crate::select::Product::Forms),
                "ERPX_FORMS_HOST",
                "ERPX_FORMS_BASE_URL",
            ),
            (
                crate::select::Selection::Saved(crate::select::Product::Forms),
                "ERPX_FORMS_HOST",
                "ERPX_FORMS_BASE_URL",
            ),
        ] {
            let setting = |name: &str| match name {
                "ERPX_INBOX_COOKIE" => Some("session=shell".to_owned()),
                "ERPX_BOOKING_HOST" | "ERPX_FORMS_HOST" => Some("stale.example".to_owned()),
                "ERPX_BOOKING_BASE_URL" | "ERPX_FORMS_BASE_URL" => {
                    Some("https://10.0.0.8:9443".to_owned())
                }
                _ => None,
            };
            assert_eq!(
                inherited_env(selection, "https://192.168.1.20:8443", &setting),
                vec![
                    "ERPX_INBOX_COOKIE".to_owned(),
                    host.to_owned(),
                    "ERPX_FORMS_BASE_URL".to_owned(),
                    "ERPX_BOOKING_BASE_URL".to_owned()
                ],
                "{selection:?}"
            );
            assert_eq!(
                inherited_env(selection, LOCAL, &setting),
                vec![
                    "ERPX_INBOX_COOKIE".to_owned(),
                    host.to_owned(),
                    "ERPX_FORMS_BASE_URL".to_owned(),
                    "ERPX_BOOKING_BASE_URL".to_owned()
                ],
                "{selection:?}"
            );
        }
    }

    #[test]
    fn account_scrubs_privileged_local_env_on_mode_switch() {
        for selection in [
            crate::select::Selection::Product(crate::select::Product::Account),
            crate::select::Selection::Saved(crate::select::Product::Account),
        ] {
            let setting = |name: &str| match name {
                "ERPX_INBOX_COOKIE" => Some("session=shell".to_owned()),
                "ERPX_ACCOUNT_HOST" => Some("account-dev-erpx.jesadakorn.com".to_owned()),
                "ERPX_ACCOUNT_BASE_URL" => Some("https://10.0.0.8:9443".to_owned()),
                _ => None,
            };
            assert_eq!(
                inherited_env(selection, "https://192.168.1.20:8443", &setting),
                vec![
                    "ERPX_INBOX_COOKIE".to_owned(),
                    "ERPX_ACCOUNT_HOST".to_owned(),
                    "ERPX_ACCOUNT_BASE_URL".to_owned()
                ],
                "{selection:?}"
            );
            let setting = |_: &str| Option::<String>::None;
            assert!(inherited_env(selection, LOCAL, &setting).is_empty());
        }
    }

    #[test]
    fn booking_and_forms_keep_a_base_url_matching_the_resolved_origin() {
        for selection in [
            crate::select::Selection::Product(crate::select::Product::Booking),
            crate::select::Selection::Product(crate::select::Product::Forms),
        ] {
            let setting = |name: &str| match name {
                "ERPX_BOOKING_BASE_URL" | "ERPX_FORMS_BASE_URL" => {
                    Some("https://192.168.1.20:8443/".to_owned())
                }
                _ => None,
            };
            assert!(inherited_env(selection, "https://192.168.1.20:8443", &setting).is_empty());
            let setting = |_: &str| Option::<String>::None;
            assert!(inherited_env(selection, LOCAL, &setting).is_empty());
        }
    }

    #[test]
    fn stale_server_origin_is_scrubbed_for_every_selection() {
        let setting = |name: &str| match name {
            "ERPX_SERVER_ORIGIN" => Some("https://10.0.0.8:9443".to_owned()),
            _ => None,
        };
        for selection in [
            crate::select::Selection::Product(crate::select::Product::Booking),
            crate::select::Selection::Product(crate::select::Product::Forms),
            crate::select::Selection::Product(crate::select::Product::Finance),
            crate::select::Selection::None,
        ] {
            assert_eq!(
                inherited_env(selection, "https://192.168.1.20:8443", &setting),
                vec![ORIGIN_ENV.to_owned()],
                "{selection:?}"
            );
        }
        let setting = |name: &str| match name {
            "ERPX_SERVER_ORIGIN" => Some("https://192.168.1.20:8443/".to_owned()),
            _ => None,
        };
        assert!(inherited_env(
            crate::select::Selection::Product(crate::select::Product::Booking),
            "https://192.168.1.20:8443",
            &setting
        )
        .is_empty());
    }

    #[test]
    fn selected_product_stale_prefix_base_url_is_scrubbed_on_mode_switch() {
        for (selection, name) in [
            (
                crate::select::Selection::Product(crate::select::Product::Finance),
                "ERPX_FINANCE_BASE_URL",
            ),
            (
                crate::select::Selection::Saved(crate::select::Product::Finance),
                "ERPX_FINANCE_BASE_URL",
            ),
            (
                crate::select::Selection::Product(crate::select::Product::Sales),
                "ERPX_SALES_BASE_URL",
            ),
            (
                crate::select::Selection::Product(crate::select::Product::Pos),
                "ERPX_POS_BASE_URL",
            ),
            (
                crate::select::Selection::Product(crate::select::Product::Apps),
                "ERPX_APPS_BASE_URL",
            ),
            (
                crate::select::Selection::Product(crate::select::Product::Admin),
                "ERPX_ADMIN_BASE_URL",
            ),
            (
                crate::select::Selection::Product(crate::select::Product::Operations),
                "ERPX_OPERATIONS_BASE_URL",
            ),
            (
                crate::select::Selection::Saved(crate::select::Product::Operations),
                "ERPX_OPERATIONS_BASE_URL",
            ),
        ] {
            let setting = |requested: &str| {
                (requested == name).then(|| "https://10.0.0.8:9443".to_owned())
            };
            assert_eq!(
                inherited_env(selection, LOCAL, &setting),
                vec![name.to_owned()],
                "{selection:?}"
            );
            let setting = |requested: &str| (requested == name).then(|| "not a url".to_owned());
            assert_eq!(
                inherited_env(selection, "https://192.168.1.20:8443", &setting),
                vec![name.to_owned()],
                "{selection:?}"
            );
            let setting = |requested: &str| {
                (requested == name).then(|| "http://127.0.0.1:3100/".to_owned())
            };
            assert!(inherited_env(selection, LOCAL, &setting).is_empty(), "{selection:?}");
        }
    }

    #[test]
    fn cross_prefix_stale_base_url_is_scrubbed_for_every_selection() {
        let setting = |name: &str| match name {
            "ERPX_APPS_BASE_URL" => Some("https://10.0.0.8:9443".to_owned()),
            _ => None,
        };
        for selection in [
            crate::select::Selection::Saved(crate::select::Product::Finance),
            crate::select::Selection::Product(crate::select::Product::Finance),
            crate::select::Selection::None,
        ] {
            assert_eq!(
                inherited_env(selection, LOCAL, &setting),
                vec!["ERPX_APPS_BASE_URL".to_owned()],
                "{selection:?}"
            );
        }
        let setting = |name: &str| match name {
            "ERPX_FINANCE_BASE_URL" | "ERPX_APPS_BASE_URL" => {
                Some("https://10.0.0.8:9443".to_owned())
            }
            _ => None,
        };
        assert_eq!(
            inherited_env(
                crate::select::Selection::Saved(crate::select::Product::Finance),
                LOCAL,
                &setting
            ),
            vec![
                "ERPX_FINANCE_BASE_URL".to_owned(),
                "ERPX_APPS_BASE_URL".to_owned()
            ]
        );
        let setting = |name: &str| match name {
            "ERPX_APPS_BASE_URL" => Some("not a url".to_owned()),
            _ => None,
        };
        assert_eq!(
            inherited_env(crate::select::Selection::None, LOCAL, &setting),
            vec!["ERPX_APPS_BASE_URL".to_owned()]
        );
        let setting = |name: &str| match name {
            "ERPX_APPS_BASE_URL" => Some("http://127.0.0.1:3100/".to_owned()),
            _ => None,
        };
        assert!(
            inherited_env(crate::select::Selection::None, LOCAL, &setting).is_empty()
        );
    }

    #[test]
    fn restart_hint_names_the_variables_to_unset() {
        let hint = restart_hint(
            LOCAL,
            &["ERPX_FINANCE_BASE_URL".to_owned(), ORIGIN_ENV.to_owned()],
        );
        assert!(hint.contains("ERPX_FINANCE_BASE_URL"), "{hint}");
        assert!(hint.contains(ORIGIN_ENV), "{hint}");
        assert!(hint.contains(&format!("{BASE_ENV}={LOCAL}")), "{hint}");
        let hint = restart_hint(LOCAL, &[]);
        assert!(hint.contains(&format!("{BASE_ENV}={LOCAL}")), "{hint}");
        assert!(!hint.contains("unset"), "{hint}");
    }

    #[test]
    fn restart_hint_never_contains_a_raw_credential() {
        for raw in [
            "https://user:s3cret@192.168.1.20:8443",
            "https://user@192.168.1.20:8443",
            "https://192.168.1.20:8443?token=s3cret",
            "https://192.168.1.20:8443#s3cret",
            "192.168.1.20:8443",
            "not a url s3cret",
        ] {
            let hint = restart_hint(raw, &["ERPX_INBOX_COOKIE".to_owned()]);
            assert!(!hint.contains("s3cret"), "{raw}: {hint}");
            assert!(!hint.contains("user"), "{raw}: {hint}");
            assert!(!hint.contains('@'), "{raw}: {hint}");
            assert!(hint.contains("ERPX_INBOX_COOKIE"), "{raw}: {hint}");
        }
        let hint = restart_hint(
            "https://user:s3cret@192.168.1.20:8443",
            &["ERPX_FINANCE_BASE_URL=https://user:s3cret@10.0.0.8:9443".to_owned()],
        );
        assert!(!hint.contains("s3cret"), "{hint}");
        assert!(!hint.contains('@'), "{hint}");
        assert!(
            hint.contains(&format!("{BASE_ENV}=https://192.168.1.20:8443")),
            "{hint}"
        );
        assert!(!hint.contains("unset"), "{hint}");
    }

    #[test]
    fn server_mode_rejects_malformed_bracketed_ip_literals() {
        for raw in [
            "https://[127.0.0.1]:8443",
            "https://[dead]:8443",
            "https://[fe80::1%25e0]:8443",
            "https://[::ffff:127.0.0.1]:8443",
        ] {
            assert!(server_origin(raw).is_err(), "{raw}");
        }
        assert_eq!(
            server_origin("https://[::1]:8443"),
            Ok("https://[::1]:8443".to_owned())
        );
    }

    #[test]
    fn authenticated_products_keep_the_shell_cookie_env() {
        let setting = |name: &str| match name {
            "ERPX_INBOX_COOKIE" => Some("session=shell".to_owned()),
            _ => None,
        };
        for selection in [
            crate::select::Selection::Product(crate::select::Product::Finance),
            crate::select::Selection::Saved(crate::select::Product::Finance),
            crate::select::Selection::None,
        ] {
            assert!(inherited_env(selection, LOCAL, &setting).is_empty(), "{selection:?}");
        }
    }

    #[test]
    fn booking_and_forms_switch_modes_from_explicit_arguments_only() {
        let args = vec![
            "--mode=server".to_owned(),
            "--server-origin=https://192.168.1.20:8443".to_owned(),
        ];
        for selection in [
            crate::select::Selection::Product(crate::select::Product::Booking),
            crate::select::Selection::Saved(crate::select::Product::Booking),
            crate::select::Selection::Product(crate::select::Product::Forms),
            crate::select::Selection::Saved(crate::select::Product::Forms),
        ] {
            assert_eq!(
                resolve_for(selection, &args, None, None, Some(LOCAL)),
                Ok(Mode::Server("https://192.168.1.20:8443".to_owned())),
                "{selection:?}"
            );
            let (args, _, _, _) = none();
            assert!(resolve_for(
                selection,
                &args,
                None,
                Some("https://192.168.1.20:8443"),
                Some(LOCAL)
            )
            .is_err());
            assert!(resolve_for(
                selection,
                &args,
                Some("local"),
                Some("https://192.168.1.20:8443"),
                None
            )
            .is_err());
        }
    }

    #[test]
    fn explicit_local_pins_base_over_remembered_client_config() {
        let local_arg = vec!["--mode=local".to_owned()];
        assert!(must_pin(&local_arg, None, None, None, LOCAL, true));
        assert!(must_pin(&[], Some("local"), None, None, LOCAL, true));
        assert!(must_pin(
            &["--mode".to_owned(), "local".to_owned()],
            Some("server"),
            None,
            None,
            LOCAL,
            true
        ));
        assert!(!must_pin(&[], None, None, None, LOCAL, true));
        assert!(!must_pin(&local_arg, None, None, None, LOCAL, false));
        assert!(!must_pin(&local_arg, None, None, Some(LOCAL), LOCAL, true));
        assert!(must_pin(
            &local_arg,
            None,
            None,
            None,
            "http://localhost:3100",
            true
        ));
        assert!(must_pin(
            &local_arg,
            None,
            None,
            None,
            "http://127.0.0.1:3320",
            true
        ));
        assert!(!must_pin(
            &local_arg,
            None,
            None,
            None,
            "http://127.0.0.1:3101",
            true
        ));
        assert!(!must_pin(
            &["--mode=server".to_owned()],
            Some("local"),
            None,
            None,
            LOCAL,
            true
        ));
    }

    #[test]
    fn explicit_loopback_bind_pins_base_over_remembered_client_config() {
        assert!(must_pin(
            &["--server-origin=http://127.0.0.1:3100".to_owned()],
            None,
            None,
            None,
            LOCAL,
            true
        ));
        assert!(must_pin(&[], None, Some(LOCAL), None, LOCAL, true));
        assert!(must_pin(
            &["--server-origin=http://localhost:3100".to_owned()],
            None,
            None,
            None,
            "http://localhost:3100",
            true
        ));
        assert!(must_pin(
            &[],
            None,
            Some("http://127.0.0.1:3320"),
            None,
            "http://127.0.0.1:3320",
            true
        ));
        assert!(!must_pin(
            &[],
            None,
            Some(LOCAL),
            None,
            "https://192.168.1.20:8443",
            true
        ));
        assert!(!must_pin(&[], None, None, None, LOCAL, false));
    }

    #[test]
    fn remembered_lan_base_is_flagged_for_local_pinning() {
        assert!(!lan_file(Some(
            r#"{"version":1,"baseUrl":"http://127.0.0.1:3320","holdingSlug":"local"}"#
        )));
        assert!(!lan_file(Some(
            r#"{"baseUrl" : "https://127.0.0.1:3443"}"#
        )));
        assert!(!lan_file(Some(r#"{"baseUrl":"http://[::1]:3100"}"#)));
        assert!(!lan_file(Some(r#"{"baseUrl":"http://127.0.0.1:3100"}"#)));
        assert!(!lan_file(Some(
            r#"{"baseUrl":"http://localhost:3100","holdingSlug":"local","trustAnchor":"http://localhost:3100"}"#
        )));
        for text in [
            r#"{"baseUrl":"http://127.0.0.1:3101"}"#,
            r#"{"baseUrl":"https://127.0.0.1:3101"}"#,
            r#"{"baseUrl":"http://localhost:3101"}"#,
            r#"{"baseUrl":"http://[::1]:3101"}"#,
            r#"{"baseUrl":"http://127.0.0.1:3103"}"#,
            r#"{"baseUrl":"http://localhost:3103"}"#,
            r#"{"baseUrl":"https://192.168.1.20:8443"}"#,
            r#"{"baseUrl":"http://192.168.1.20:8443"}"#,
            r#"{"baseUrl":"https://8.8.8.8:8443"}"#,
            r#"{"baseUrl":"https://erpx.jesadakorn.com"}"#,
            r#"{"baseUrl":"not a url"}"#,
            r#"{"baseUrl":""}"#,
            r#"{"holdingSlug":"local"}"#,
            r#"{"baseUrl":1}"#,
            r#"{"baseUrl":"http://127.0.0.1:3100","baseUrl":"https://192.168.1.20:8443"}"#,
            r#"{"baseUrl":"http://127.0.0.1:3100","base\u0055rl":"https://192.168.1.20:8443"}"#,
            r#"{"base\u0055rl":"https://192.168.1.20:8443","baseUrl":"http://127.0.0.1:3100"}"#,
        ] {
            assert!(lan_file(Some(text)), "{text}");
        }
        assert!(lan_file(None));
        assert_eq!(
            file_base(r#"{"baseUrl":"http://127.0.0.1:3320"}"#).as_deref(),
            Some("http://127.0.0.1:3320")
        );
        assert_eq!(
            file_base(
                r#"{"baseUrl":"http://127.0.0.1:3100","base\u0055rl":"https://192.168.1.20:8443"}"#
            ),
            None
        );
        assert_eq!(
            file_base(r#"{"base\u0055rl":"http://127.0.0.1:3100"}"#),
            None
        );
        assert_eq!(
            file_base(r#"{"baseUrl":"http://127.0.0.1:3100\u0061"}"#),
            None
        );
    }

    #[test]
    fn file_fields_deny_malformed_trailing_duplicate_and_wrong_type_values() {
        for text in [
            r#"{"baseUrl":"http://127.0.0.1:3100"} trailing"#,
            r#"{"baseUrl":"http://127.0.0.1:3100","baseUrl":"https://192.168.1.20:8443"}"#,
            r#"{"baseUrl":1}"#,
            r#"{"baseUrl":null}"#,
            r#"{"baseUrl":["http://127.0.0.1:3100"]}"#,
            r#"{"baseUrl":"http://127.0.0.1:3100""#,
            r#"{"baseUrl":"http://127.0.0.1:3100",}"#,
            r#"[{"baseUrl":"http://127.0.0.1:3100"}]"#,
            r#"{"baseUrl":"http://127.0.0.1:3100\u0061"}"#,
            r#"{"baseUrl":"x \"baseUrl\":\"evil\"","trustAnchor":"http://127.0.0.1:3100"}"#,
            r#"{"nested":{"a":1,"a":2},"baseUrl":"http://127.0.0.1:3100"}"#,
        ] {
            assert_eq!(file_base(text), None, "{text}");
        }
        for text in [
            r#"{"holdingSlug":"acme"} trailing"#,
            r#"{"holdingSlug":"acme","holdingSlug":"evil"}"#,
            r#"{"holdingSlug":1}"#,
            r#"{"holdingSlug":"ac\u006de"}"#,
        ] {
            assert_eq!(file_slug(text), None, "{text}");
        }
        assert_eq!(
            file_base(
                r#"{"baseUrl":"http://127.0.0.1:3100","nested":{"a":[1,true,null]},"version":1}"#
            )
            .as_deref(),
            Some("http://127.0.0.1:3100")
        );
    }

    #[test]
    fn pinned_restart_strips_remembered_config_only_with_a_usable_slug() {
        let file = r#"{"version":1,"baseUrl":"http://127.0.0.1:3320","holdingSlug":"acme","trustAnchor":"http://127.0.0.1:3320"}"#;
        assert_eq!(pinned_slug(Some(file), None), Some("acme".to_owned()));
        assert_eq!(
            pinned_slug(Some(file), Some("northstar")),
            Some("northstar".to_owned())
        );
        assert_eq!(pinned_slug(None, Some("acme")), Some("acme".to_owned()));
        assert_eq!(
            pinned_slug(Some(file), Some("not a slug")),
            Some("acme".to_owned())
        );
        assert_eq!(pinned_slug(None, None), None);
        assert_eq!(
            pinned_slug(Some(r#"{"baseUrl":"http://127.0.0.1:3320"}"#), None),
            None
        );
        assert_eq!(
            pinned_slug(Some(r#"{"holdingSlug":"not a slug"}"#), None),
            None
        );
        assert_eq!(
            pinned_slug(Some(r#"{"holdingSlug":"\u0061cme"}"#), None),
            None
        );
        assert_eq!(
            pinned_slug(
                Some(r#"{"baseUrl":"x \"holdingSlug\":\"evil\"","holdingSlug":"acme"}"#),
                None
            ),
            None
        );
        assert_eq!(file_slug(r#"{"holdingSlug":"acme"}"#).as_deref(), Some("acme"));
        assert_eq!(
            file_slug(r#"{"holdingSlug":"acme","holding\u0053lug":"evil"}"#),
            None
        );
        assert_eq!(
            file_slug(r#"{"holding\u0053lug":"evil","holdingSlug":"acme"}"#),
            None
        );
        assert_eq!(file_slug(r#"{"holdingSlug":""}"#), None);
        assert_eq!(file_slug(r#"{"baseUrl":"http://127.0.0.1:3100"}"#), None);
    }

    #[test]
    fn pinned_config_text_carries_no_trust_anchor_or_fingerprint() {
        let text = pinned_config_text("acme");
        assert_eq!(text, r#"{"version":1,"holdingSlug":"acme"}"#);
        assert!(!text.contains("trustAnchor"));
        assert!(!text.contains("Fingerprint"));
        assert!(!text.contains("baseUrl"));
        assert_eq!(file_slug(&text).as_deref(), Some("acme"));
    }

    #[test]
    fn pin_plan_needs_strip_despite_stale_vars_and_a_reset_base() {
        let lan = r#"{"version":1,"baseUrl":"https://192.168.1.20:8443","holdingSlug":"acme","trustAnchor":"https://192.168.1.20:8443"}"#;
        let local_arg = vec!["--mode=local".to_owned()];
        assert_eq!(
            pin_plan(&local_arg, None, None, LOCAL, true, Some(lan), None),
            (true, Some("acme".to_owned()))
        );
        assert_eq!(
            pin_plan(&[], None, None, LOCAL, true, Some(lan), None),
            (true, Some("acme".to_owned()))
        );
        assert_eq!(
            pin_plan(&[], Some("local"), None, LOCAL, true, Some(lan), None),
            (true, Some("acme".to_owned()))
        );
        assert_eq!(
            pin_plan(
                &local_arg,
                None,
                None,
                "http://localhost:3100",
                true,
                Some(lan),
                None
            ),
            (true, Some("acme".to_owned()))
        );
        assert_eq!(
            pin_plan(
                &[],
                None,
                None,
                "http://127.0.0.1:3320",
                true,
                Some(lan),
                None
            ),
            (true, Some("acme".to_owned()))
        );
        assert_eq!(
            pin_plan(
                &local_arg,
                None,
                None,
                "http://127.0.0.1:3101",
                true,
                Some(lan),
                None
            ),
            (false, None)
        );
        let escaped = r#"{"baseUrl":"http://127.0.0.1:3100","base\u0055rl":"https://192.168.1.20:8443","holdingSlug":"acme"}"#;
        assert_eq!(
            pin_plan(
                &local_arg,
                None,
                None,
                "http://localhost:3100",
                true,
                Some(escaped),
                Some("acme")
            ),
            (true, Some("acme".to_owned()))
        );
        let pinned = pinned_config_text("acme");
        assert_eq!(
            pin_plan(&[], Some("local"), None, LOCAL, true, Some(&pinned), None),
            (false, None)
        );
        assert!(is_pinned_config(Some(&pinned)));
        assert!(!is_pinned_config(Some(lan)));
        assert!(!is_pinned_config(Some(
            r#"{"version":1,"holdingSlug":"acme","trustAnchor":"http://127.0.0.1:3100"}"#
        )));
        assert!(!is_pinned_config(None));
    }

    #[test]
    fn pin_plan_stays_off_without_remembered_config_or_for_server_origin() {
        let lan = r#"{"version":1,"baseUrl":"https://192.168.1.20:8443","holdingSlug":"acme","trustAnchor":"https://192.168.1.20:8443"}"#;
        let local_arg = vec!["--mode=local".to_owned()];
        assert_eq!(
            pin_plan(&local_arg, None, None, LOCAL, false, Some(lan), None),
            (false, None)
        );
        assert_eq!(
            pin_plan(
                &[],
                Some("local"),
                None,
                "https://192.168.1.20:8443",
                true,
                Some(lan),
                None
            ),
            (false, None)
        );
        let matching = r#"{"baseUrl":"http://127.0.0.1:3100","holdingSlug":"acme","trustAnchor":"http://127.0.0.1:3100"}"#;
        assert_eq!(
            pin_plan(&[], None, None, LOCAL, true, Some(matching), None),
            (false, None)
        );
        assert_eq!(
            pin_plan(
                &[],
                None,
                None,
                LOCAL,
                true,
                Some(r#"{"baseUrl":"https://192.168.1.20:8443"}"#),
                None
            ),
            (true, None)
        );
        assert_eq!(
            pin_plan(&[], None, None, LOCAL, true, None, Some("acme")),
            (true, Some("acme".to_owned()))
        );
    }

    #[test]
    fn disabling_lan_sharing_without_a_usable_slug_drops_the_stale_config() {
        let local_arg = vec!["--mode=local".to_owned()];
        let lan_no_slug = r#"{"baseUrl":"https://192.168.1.20:8443"}"#;
        let (pin, strip) = pin_plan(&local_arg, None, None, LOCAL, true, Some(lan_no_slug), None);
        assert!(pin);
        assert_eq!(strip, None);
        assert!(drop_stale(pin, &strip, true));
        assert!(!drop_stale(pin, &strip, false));
        let lan_slug =
            r#"{"baseUrl":"https://192.168.1.20:8443","holdingSlug":"acme"}"#;
        let (pin, strip) = pin_plan(&local_arg, None, None, LOCAL, true, Some(lan_slug), None);
        assert_eq!(strip, Some("acme".to_owned()));
        assert!(!drop_stale(pin, &strip, true));
        let pinned = pinned_config_text("acme");
        let (pin, strip) = pin_plan(&local_arg, None, None, LOCAL, true, Some(&pinned), None);
        assert!(!pin);
        assert!(!drop_stale(pin, &strip, true));
        let (pin, strip) = pin_plan(&local_arg, None, None, LOCAL, false, Some(lan_no_slug), None);
        assert!(!drop_stale(pin, &strip, false));
    }

    #[test]
    fn stale_lan_drop_restart_plan_sets_skip_local_discovery_once() {
        assert_eq!(
            SKIP_LOCAL_DISCOVERY_ONCE_ENV,
            "ERPX_SKIP_LOCAL_DISCOVERY_ONCE"
        );
        assert_eq!(
            restart_envs(LOCAL, "local", &[], true, None),
            Some(vec![
                (BASE_ENV.to_owned(), Some(LOCAL.to_owned())),
                (MODE_ENV.to_owned(), Some("local".to_owned())),
                (CLIENT_CONFIG_ENV.to_owned(), None),
                (
                    SKIP_LOCAL_DISCOVERY_ONCE_ENV.to_owned(),
                    Some("1".to_owned())
                ),
            ])
        );
        assert_eq!(
            restart_envs("http://localhost:3100", "local", &[], true, None),
            Some(vec![
                (
                    BASE_ENV.to_owned(),
                    Some("http://localhost:3100".to_owned())
                ),
                (MODE_ENV.to_owned(), Some("local".to_owned())),
                (CLIENT_CONFIG_ENV.to_owned(), None),
                (
                    SKIP_LOCAL_DISCOVERY_ONCE_ENV.to_owned(),
                    Some("1".to_owned())
                ),
            ])
        );
        let vars = vec!["ERPX_FINANCE_BASE_URL".to_owned()];
        assert_eq!(
            restart_envs(LOCAL, "local", &vars, false, None),
            Some(vec![
                (BASE_ENV.to_owned(), Some(LOCAL.to_owned())),
                (MODE_ENV.to_owned(), Some("local".to_owned())),
                ("ERPX_FINANCE_BASE_URL".to_owned(), None),
            ])
        );
        assert_eq!(
            restart_envs(LOCAL, "local", &[], false, Some("acme")),
            Some(vec![
                (BASE_ENV.to_owned(), Some(LOCAL.to_owned())),
                (MODE_ENV.to_owned(), Some("local".to_owned())),
            ])
        );
        assert_eq!(
            restart_envs("https://192.168.1.20:8443", "server", &[], true, None),
            Some(vec![
                (
                    BASE_ENV.to_owned(),
                    Some("https://192.168.1.20:8443".to_owned())
                ),
                (MODE_ENV.to_owned(), Some("server".to_owned())),
            ])
        );
        assert_eq!(
            restart_envs("http://127.0.0.1:3101", "local", &[], true, None),
            None
        );
        assert_eq!(
            restart_envs("https://8.8.8.8:8443", "server", &[], false, None),
            None
        );
        assert_eq!(restart_envs("not a url", "local", &[], true, None), None);
        assert!(restart_envs("not a url", "local", &[], false, Some("acme")).is_some());
    }

    #[cfg(unix)]
    #[test]
    fn written_pinned_config_is_absolute_private_and_slug_only() {
        use std::os::unix::fs::PermissionsExt;
        let first = write_pinned_config("acme").expect("pinned config");
        let second = write_pinned_config("acme").expect("second pinned config");
        assert_ne!(first, second);
        for path in [&first, &second] {
            assert!(path.is_absolute(), "{path:?}");
            assert!(!path.as_os_str().is_empty(), "{path:?}");
            let meta = std::fs::metadata(path).expect("pinned config metadata");
            assert!(meta.is_file(), "{path:?}");
            assert_eq!(meta.permissions().mode() & 0o077, 0, "{path:?}");
            let text = std::fs::read_to_string(path).expect("pinned config text");
            assert_eq!(text, pinned_config_text("acme"));
            assert_eq!(file_slug(&text).as_deref(), Some("acme"));
        }
        let _ = std::fs::remove_file(&first);
        let _ = std::fs::remove_file(&second);
    }
}
