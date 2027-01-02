use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::{SystemTime, UNIX_EPOCH};

use erpx_catalog::{
    Ed25519Trust, FileStore, Manifest, ProductId, Registry, RegistryStore, TrustError, TrustPort,
    TrustSnapshot, TrustedEntry, Version,
};
use serde::Deserialize;

const MAX_TRUST: usize = 1_048_576;
const USAGE: &str = "Usage: erpx-catalog --registry PATH [--trust PATH] [--now UNIX] [--host-major N] [--module NAME@X.Y.Z] [--permission NAME] <install|enable|rollback|uninstall|status> [options]\n  install   --command-id ID --manifest FILE --package FILE [--enable]\n  enable    --product ID\n  rollback  --product ID\n  uninstall --product ID (--keep-data | --drop-data)\n  status    --product ID";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    issued_at_unix: u64,
    max_age_secs: u64,
    entries: Vec<Entry>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    publisher: String,
    owner: String,
    product_id: String,
    public_key_hex: String,
    #[serde(default)]
    revoked: bool,
    #[serde(default)]
    expires_at_unix: Option<u64>,
}

struct Trust<'a>(&'a Ed25519Trust);

impl TrustPort for Trust<'_> {
    fn verify(&self, manifest: &Manifest) -> Result<String, TrustError> {
        self.0.verify(manifest)
    }
}

enum Cmd {
    Install {
        command_id: String,
        manifest: PathBuf,
        package: PathBuf,
        enable: bool,
    },
    Enable {
        product: ProductId,
    },
    Rollback {
        product: ProductId,
    },
    Uninstall {
        product: ProductId,
        keep_data: bool,
    },
    Status {
        product: ProductId,
    },
}

struct Args {
    registry: PathBuf,
    trust: Option<PathBuf>,
    host_major: u32,
    now: u64,
    modules: Vec<(String, Version)>,
    permissions: Vec<String>,
    cmd: Cmd,
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

fn parse_args(argv: &[String]) -> Result<Args, String> {
    let mut flags: Vec<(String, Option<String>)> = Vec::new();
    let mut positional: Vec<String> = Vec::new();
    let mut index = 0;
    while index < argv.len() {
        let arg = &argv[index];
        if let Some(name) = arg.strip_prefix("--") {
            match name {
                "enable" | "keep-data" | "drop-data" | "help" => {
                    flags.push((name.to_string(), None));
                }
                "registry" | "trust" | "host-major" | "now" | "module" | "permission"
                | "command-id" | "manifest" | "package" | "product" => {
                    let value = argv
                        .get(index + 1)
                        .filter(|value| !value.is_empty())
                        .ok_or_else(|| format!("--{name} needs a value"))?;
                    flags.push((name.to_string(), Some(value.clone())));
                    index += 1;
                }
                _ => return Err(format!("unknown option: --{name}")),
            }
        } else if arg == "-h" {
            flags.push(("help".to_string(), None));
        } else if arg.starts_with('-') {
            return Err(format!("unknown option: {arg}"));
        } else {
            positional.push(arg.clone());
        }
        index += 1;
    }
    if flags.iter().any(|(name, _)| name == "help") {
        return Err("help".to_string());
    }
    let single = |name: &str| -> Result<Option<String>, String> {
        let mut found: Option<String> = None;
        for (key, value) in &flags {
            if key == name {
                if found.is_some() {
                    return Err(format!("duplicate option: --{name}"));
                }
                found = value.clone();
            }
        }
        Ok(found)
    };
    let present = |name: &str| flags.iter().any(|(key, _)| key == name);
    let required = |name: &str| -> Result<String, String> {
        single(name)?.ok_or_else(|| format!("--{name} is required"))
    };
    let multi = |name: &str| -> Vec<String> {
        flags
            .iter()
            .filter(|(key, _)| key == name)
            .filter_map(|(_, value)| value.clone())
            .collect()
    };
    if positional.len() != 1 {
        return Err(format!(
            "expected exactly one subcommand, got {}",
            positional.len()
        ));
    }
    let registry = PathBuf::from(required("registry")?);
    let trust = single("trust")?.map(PathBuf::from);
    let host_major: u32 = single("host-major")?
        .map(|value| value.parse())
        .transpose()
        .map_err(|_| "--host-major must be a positive integer".to_string())?
        .unwrap_or(3);
    let now: u64 = single("now")?
        .map(|value| value.parse())
        .transpose()
        .map_err(|_| "--now must be unix seconds".to_string())?
        .unwrap_or_else(now_unix);
    let mut modules = Vec::new();
    for raw in multi("module") {
        let (name, version) = raw
            .split_once('@')
            .ok_or_else(|| format!("--module needs NAME@X.Y.Z: {raw}"))?;
        let version = Version::try_from(version.to_string())
            .map_err(|error| format!("--module {raw}: {error}"))?;
        modules.push((name.to_string(), version));
    }
    let permissions = multi("permission");
    let product = || -> Result<ProductId, String> {
        let raw = required("product")?;
        ProductId::new(raw).map_err(|error| error.to_string())
    };
    let cmd = match positional[0].as_str() {
        "install" => Cmd::Install {
            command_id: required("command-id")?,
            manifest: PathBuf::from(required("manifest")?),
            package: PathBuf::from(required("package")?),
            enable: present("enable"),
        },
        "enable" => Cmd::Enable {
            product: product()?,
        },
        "rollback" => Cmd::Rollback {
            product: product()?,
        },
        "uninstall" => {
            let keep = present("keep-data");
            let drop = present("drop-data");
            if keep == drop {
                return Err("uninstall needs exactly one of --keep-data or --drop-data".to_string());
            }
            Cmd::Uninstall {
                product: product()?,
                keep_data: keep,
            }
        }
        "status" => Cmd::Status {
            product: product()?,
        },
        other => return Err(format!("unknown subcommand: {other}")),
    };
    Ok(Args {
        registry,
        trust,
        host_major,
        now,
        modules,
        permissions,
        cmd,
    })
}

fn load_trust(args: &Args) -> Result<Ed25519Trust, String> {
    let path = args
        .trust
        .as_ref()
        .ok_or_else(|| "--trust PATH is required for this subcommand".to_string())?;
    let bytes =
        fs::read(path).map_err(|error| format!("trust config {}: {error}", path.display()))?;
    if bytes.len() > MAX_TRUST {
        return Err(format!(
            "trust config {} exceeds {MAX_TRUST} bytes",
            path.display()
        ));
    }
    let snapshot: Snapshot =
        serde_json::from_slice(&bytes).map_err(|error| format!("trust config invalid: {error}"))?;
    let mut entries = Vec::with_capacity(snapshot.entries.len());
    for entry in snapshot.entries {
        let product_id = ProductId::new(entry.product_id).map_err(|error| error.to_string())?;
        let mut trusted = TrustedEntry::new(
            entry.publisher,
            entry.owner,
            product_id,
            &entry.public_key_hex,
        )
        .map_err(|error| error.to_string())?;
        if entry.revoked {
            trusted = trusted.revoked();
        }
        if let Some(expires_at) = entry.expires_at_unix {
            trusted = trusted.expires_at(expires_at);
        }
        entries.push(trusted);
    }
    Ed25519Trust::from_snapshot(
        TrustSnapshot::new(entries, snapshot.issued_at_unix, snapshot.max_age_secs),
        args.now,
    )
    .map_err(|error| format!("trust config refused: {error}"))
}

fn load_registry(store: &FileStore, args: &Args) -> Result<Registry, String> {
    match store.load() {
        Ok(Some(registry)) => {
            if !args.modules.is_empty() || !args.permissions.is_empty() {
                return Err(
                    "--module/--permission apply only when creating a new registry".to_string(),
                );
            }
            Ok(registry)
        }
        Ok(None) => {
            let mut registry = Registry::new(args.host_major);
            for (name, version) in &args.modules {
                registry
                    .add_module(name.clone(), *version)
                    .map_err(|error| error.to_string())?;
            }
            for permission in &args.permissions {
                registry
                    .allow_permission(permission.clone())
                    .map_err(|error| error.to_string())?;
            }
            Ok(registry)
        }
        Err(error) => Err(error.to_string()),
    }
}

fn save(store: &FileStore, registry: &Registry) -> Result<(), String> {
    store.save(registry).map_err(|error| error.to_string())
}

fn run(args: Args) -> Result<Vec<String>, String> {
    let store = FileStore::new(args.registry.clone());
    let mut registry = load_registry(&store, &args)?;
    let mut lines = Vec::new();
    match &args.cmd {
        Cmd::Install {
            command_id,
            manifest,
            package,
            enable,
        } => {
            let text = fs::read_to_string(manifest)
                .map_err(|error| format!("manifest {}: {error}", manifest.display()))?;
            let manifest = Manifest::from_json(&text).map_err(|error| error.to_string())?;
            let bytes = fs::read(package)
                .map_err(|error| format!("package {}: {error}", package.display()))?;
            let trust = load_trust(&args)?;
            let package_trust = trust.package(&bytes);
            let product_id = manifest.product_id.clone();
            let receipt = registry
                .install(&package_trust, command_id, manifest)
                .map_err(|error| error.to_string())?;
            lines.push(format!(
                "installed {} {} {}",
                receipt.product_id, receipt.version, receipt.digest
            ));
            if *enable {
                let enabled = registry
                    .enable(&package_trust, &product_id)
                    .map_err(|error| error.to_string())?;
                lines.push(format!(
                    "enabled {} {}",
                    enabled.product_id, enabled.version
                ));
            }
            save(&store, &registry)?;
        }
        Cmd::Enable { product } => {
            let trust = load_trust(&args)?;
            let enabled = registry
                .enable(&Trust(&trust), product)
                .map_err(|error| error.to_string())?;
            lines.push(format!(
                "enabled {} {}",
                enabled.product_id, enabled.version
            ));
            save(&store, &registry)?;
        }
        Cmd::Rollback { product } => {
            let trust = load_trust(&args)?;
            let restored = registry
                .rollback(&Trust(&trust), product)
                .map_err(|error| error.to_string())?;
            lines.push(format!(
                "rolled-back {} {}",
                restored.product_id, restored.version
            ));
            save(&store, &registry)?;
        }
        Cmd::Uninstall { product, keep_data } => {
            let receipt = registry
                .uninstall(product, *keep_data)
                .map_err(|error| error.to_string())?;
            lines.push(format!(
                "uninstalled {} {} keep-data={}",
                receipt.product_id, receipt.version, receipt.keep_data
            ));
            save(&store, &registry)?;
        }
        Cmd::Status { product } => {
            lines.push(format!("host-api-major {}", registry.host_api_major()));
            lines.push(format!(
                "active {}",
                registry
                    .active_version(product)
                    .map(|version| version.to_string())
                    .unwrap_or_else(|| "none".to_string())
            ));
            lines.push(format!(
                "staged {}",
                registry
                    .staged_version(product)
                    .map(|version| version.to_string())
                    .unwrap_or_else(|| "none".to_string())
            ));
        }
    }
    Ok(lines)
}

fn main() -> ExitCode {
    let argv: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    let args = match parse_args(&argv) {
        Ok(args) => args,
        Err(error) if error == "help" => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        Err(error) => {
            eprintln!("ERROR: {error}\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    match run(args) {
        Ok(lines) => {
            for line in lines {
                println!("{line}");
            }
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("ERROR: {error}");
            ExitCode::FAILURE
        }
    }
}
