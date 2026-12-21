pub const LOCAL: &str = "http://127.0.0.1:3100";
pub const MODE_ENV: &str = "ERPX_RUN_MODE";
pub const ORIGIN_ENV: &str = "ERPX_SERVER_ORIGIN";
pub const BASE_ENV: &str = "ERPX_INBOX_BASE_URL";
const COOKIE_ENV: &str = "ERPX_INBOX_COOKIE";

const DENIED_HOSTS: [&str; 2] = ["erpx.jesadakorn.com", "console-erpx.jesadakorn.com"];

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
    match host.parse::<std::net::IpAddr>() {
        Ok(std::net::IpAddr::V4(ip)) if loopback(&host) || ip.is_private() => Ok(origin),
        Ok(std::net::IpAddr::V6(ip)) if ip.is_loopback() => Ok(origin),
        Ok(_) => Err("server endpoint must be a loopback or private LAN address".to_owned()),
        Err(_) => Ok(origin),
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

pub fn select() -> Result<Mode, String> {
    let args: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    resolve_for(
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
) -> Vec<&'static str> {
    let always: &[&str] = match selection {
        crate::select::Selection::Product(crate::select::Product::Booking)
        | crate::select::Selection::Saved(crate::select::Product::Booking) => {
            &[COOKIE_ENV, "ERPX_BOOKING_HOST"]
        }
        crate::select::Selection::Product(crate::select::Product::Forms)
        | crate::select::Selection::Saved(crate::select::Product::Forms) => {
            &[COOKIE_ENV, "ERPX_FORMS_HOST"]
        }
        _ => &[],
    };
    let mut vars: Vec<&'static str> = always
        .iter()
        .copied()
        .filter(|name| setting(name).is_some())
        .collect();
    let base_name = match selection {
        crate::select::Selection::Product(crate::select::Product::Booking)
        | crate::select::Selection::Saved(crate::select::Product::Booking) => {
            Some("ERPX_BOOKING_BASE_URL")
        }
        crate::select::Selection::Product(crate::select::Product::Forms)
        | crate::select::Selection::Saved(crate::select::Product::Forms) => {
            Some("ERPX_FORMS_BASE_URL")
        }
        _ => None,
    };
    if let Some(name) = base_name {
        if setting(name).is_some_and(|value| valid(&value).ok().as_deref() != Some(origin)) {
            vars.push(name);
        }
    }
    if setting(ORIGIN_ENV).is_some_and(|value| valid(&value).ok().as_deref() != Some(origin)) {
        vars.push(ORIGIN_ENV);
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

fn must_pin(
    args: &[String],
    mode_env: Option<&str>,
    base: Option<&str>,
    origin: &str,
    remembered: bool,
) -> bool {
    remembered && base.is_none() && origin == LOCAL && explicit_local(args, mode_env)
}

pub fn apply() -> Result<(), String> {
    let mode = select()?;
    let origin = mode.origin();
    let vars = inherited_env(crate::select::selection(), origin, &|name| {
        crate::select::setting(name)
    });
    let current = crate::select::setting(BASE_ENV);
    if vars.is_empty() {
        if current.as_deref() == Some(origin) {
            return Ok(());
        }
        if current.is_none() && origin == LOCAL {
            let args: Vec<String> = std::env::args_os()
                .skip(1)
                .map(|arg| arg.to_string_lossy().into_owned())
                .collect();
            let pinned = must_pin(
                &args,
                crate::select::setting(MODE_ENV).as_deref(),
                current.as_deref(),
                origin,
                crate::select::setting("ERPX_CLIENT_CONFIG").is_some(),
            );
            if !pinned {
                return Ok(());
            }
        }
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        let exe =
            std::env::current_exe().map_err(|error| format!("restart the launcher: {error}"))?;
        let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
        let mut command = std::process::Command::new(exe);
        command.args(args).env(BASE_ENV, origin).env(MODE_ENV, mode.name());
        for var in vars {
            command.env_remove(var);
        }
        let error = command.exec();
        Err(format!(
            "restart the launcher to apply the selected run mode: {error}"
        ))
    }
    #[cfg(not(unix))]
    {
        Err(format!(
            "restart the launcher with {BASE_ENV}={origin} to apply the selected run mode"
        ))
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
        for (selection, host, base) in [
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
                vec!["ERPX_INBOX_COOKIE", host, base],
                "{selection:?}"
            );
            assert_eq!(
                inherited_env(selection, LOCAL, &setting),
                vec!["ERPX_INBOX_COOKIE", host, base],
                "{selection:?}"
            );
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
                vec![ORIGIN_ENV],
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
        assert!(must_pin(&local_arg, None, None, LOCAL, true));
        assert!(must_pin(&[], Some("local"), None, LOCAL, true));
        assert!(must_pin(
            &["--mode".to_owned(), "local".to_owned()],
            Some("server"),
            None,
            LOCAL,
            true
        ));
        assert!(!must_pin(&[], None, None, LOCAL, true));
        assert!(!must_pin(&local_arg, None, None, LOCAL, false));
        assert!(!must_pin(&local_arg, None, Some(LOCAL), LOCAL, true));
        assert!(!must_pin(
            &local_arg,
            None,
            None,
            "http://localhost:3100",
            true
        ));
        assert!(!must_pin(
            &["--mode=server".to_owned()],
            Some("local"),
            None,
            LOCAL,
            true
        ));
    }
}
