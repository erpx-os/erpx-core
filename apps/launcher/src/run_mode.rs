pub const LOCAL: &str = "http://127.0.0.1:3100";
pub const MODE_ENV: &str = "ERPX_RUN_MODE";
pub const ORIGIN_ENV: &str = "ERPX_SERVER_ORIGIN";
pub const BASE_ENV: &str = "ERPX_INBOX_BASE_URL";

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
    if matches!(port, Some(3101 | 3103)) {
        return Err("local endpoint is a staging or production port".to_owned());
    }
    if loopback(&host) {
        Ok(origin)
    } else {
        Err("local mode requires a loopback endpoint".to_owned())
    }
}

fn pick(args: &[String], name: &str) -> Option<Option<String>> {
    let flag = format!("{name}=");
    let mut index = 0;
    while index < args.len() {
        if args[index] == name {
            return Some(args.get(index + 1).cloned());
        }
        if let Some(value) = args[index].strip_prefix(&flag) {
            return Some(Some(value.to_owned()));
        }
        index += 1;
    }
    None
}

fn picked(args: &[String], name: &str) -> Result<Option<String>, String> {
    match pick(args, name) {
        Some(Some(value)) => Ok(Some(value)),
        Some(None) => Err(format!("{name} needs a value")),
        None => Ok(None),
    }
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
    let origin_in = match picked(args, "--server-origin")? {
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
                    Ok(Mode::Server(server_origin(&raw)?))
                }
            }
        },
    }
}

pub fn select() -> Result<Mode, String> {
    let args: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    resolve(
        &args,
        crate::select::setting(MODE_ENV).as_deref(),
        crate::select::setting(ORIGIN_ENV).as_deref(),
        crate::select::setting(BASE_ENV).as_deref(),
    )
}

pub fn apply() -> Result<(), String> {
    let mode = select()?;
    let origin = mode.origin();
    let current = crate::select::setting(BASE_ENV);
    if current.as_deref() == Some(origin) {
        return Ok(());
    }
    if current.is_none() && origin == LOCAL {
        return Ok(());
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        let exe =
            std::env::current_exe().map_err(|error| format!("restart the launcher: {error}"))?;
        let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
        let error = std::process::Command::new(exe)
            .args(args)
            .env(BASE_ENV, origin)
            .env(MODE_ENV, mode.name())
            .exec();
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
        assert_eq!(
            resolve(&args, mode, origin, Some("https://192.168.1.20:8443")),
            Ok(Mode::Server("https://192.168.1.20:8443".to_owned()))
        );
        assert_eq!(
            resolve(&args, mode, origin, Some("https://server.example:8443")),
            Ok(Mode::Server("https://server.example:8443".to_owned()))
        );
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
}
