//! Real outer assembly and explicit module contract checks.
use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use erpx_platform_runtime_server::public::module_contracts::{ModuleCatalog, validate};
use tower::ServiceExt;
const MANIFEST: &str = include_str!("../../../contracts/modules/backend-modules.json");
fn catalog() -> ModuleCatalog {
    serde_json::from_str(MANIFEST).unwrap()
}
#[tokio::test]
async fn field_selection_reports_its_actual_closure_without_other_business_owners() {
    let response = erpx_platform_composition::module_assembly::assemble()
        .unwrap()
        .oneshot(
            Request::builder()
                .uri("/api/modules")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let bytes = axum::body::to_bytes(response.into_body(), 128 * 1024)
        .await
        .unwrap();
    let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let ids = body["data"]["compiledModules"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["id"].as_str().unwrap())
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(
        ids.contains("erpx-server-field-service"),
        cfg!(feature = "field-service")
    );
    if cfg!(all(
        feature = "field-service",
        not(feature = "existing-business")
    )) {
        assert!(ids.contains("erpx-field-service-composition"));
        assert!(ids.contains("erpx-server-finance"));
        assert!(!ids.contains("erpx-server-legal"));
        assert!(ids.contains("erpx-server-work-projection"));
        assert!(ids.contains("erpx-server-maintenance"));
        // Initial Count preserves the scheduled-module release gate through
        // PMS/Platform, and Records owns its evidence planning.
        assert!(ids.contains("erpx-server-pms"));
        assert!(ids.contains("erpx-server-platform-administration"));
        assert!(ids.contains("erpx-server-records"));
    }
}
#[tokio::test]
async fn real_outer_router_keeps_core_health_and_optional_route() {
    let router = erpx_platform_composition::module_assembly::assemble().unwrap();
    for (path, status) in [
        ("/api/health", StatusCode::OK),
        ("/api/ready", StatusCode::SERVICE_UNAVAILABLE),
        ("/api/modules", StatusCode::OK),
        (
            "/api/modules/example",
            if cfg!(feature = "module-example") {
                StatusCode::OK
            } else {
                StatusCode::NOT_FOUND
            },
        ),
    ] {
        let response = router
            .clone()
            .oneshot(Request::builder().uri(path).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), status, "{path}");
    }
}
#[test]
fn required_api_and_event_versions_and_external_boundary_are_checked() {
    let core = ["erpx-server-shared", "erpx-server-runtime", "erpx-example"];
    let mut c = catalog();
    assert!(validate(&c, &core).is_ok());
    assert_eq!(
        validate(&c, &["erpx-server-runtime", "erpx-example"]),
        Err("MODULE_CONTRACT_MISSING")
    );
    let example = c
        .modules
        .iter_mut()
        .find(|m| m.id == "erpx-example")
        .unwrap();
    example.requires[0].range = ">=9.0.0".into();
    assert_eq!(validate(&c, &core), Err("MODULE_CONTRACT_INCOMPATIBLE"));
    let mut c = catalog();
    c.modules
        .iter_mut()
        .find(|m| m.id == "erpx-example")
        .unwrap()
        .requires[0]
        .range = "*".into();
    assert_eq!(validate(&c, &core), Err("MODULE_RANGE_INVALID"));
    let mut c = catalog();
    let example = c
        .modules
        .iter_mut()
        .find(|m| m.id == "erpx-example")
        .unwrap();
    example.requires_events.push(
        erpx_platform_runtime_server::public::module_contracts::RequiredContract {
            name: "erpx.example.observed".into(),
            range: ">=2.0.0".into(),
        },
    );
    assert_eq!(validate(&c, &core), Err("MODULE_CONTRACT_INCOMPATIBLE"));
    let mut c = catalog();
    c.modules
        .iter_mut()
        .find(|m| m.id == "erpx-example")
        .unwrap()
        .provides[0]
        .version = "2.0.0".into();
    assert_eq!(validate(&c, &core), Err("MODULE_CONTRACT_INCOMPATIBLE"));
    let mut c = catalog();
    let external:erpx_platform_runtime_server::public::module_contracts::ExternalDescriptor=serde_json::from_value(serde_json::json!({"id":"external","api":[{"name":"external.api","version":"1.0.0"}],"events":[{"name":"external.event","version":"2.0.0"}]})).unwrap();
    c.external.push(external);
    let example = c
        .modules
        .iter_mut()
        .find(|m| m.id == "erpx-example")
        .unwrap();
    example.requires.push(
        erpx_platform_runtime_server::public::module_contracts::RequiredContract {
            name: "external.api".into(),
            range: ">=1.0.0, <2.0.0".into(),
        },
    );
    example.requires_events.push(
        erpx_platform_runtime_server::public::module_contracts::RequiredContract {
            name: "external.event".into(),
            range: ">=2.0.0, <3.0.0".into(),
        },
    );
    assert!(validate(&c, &core).is_ok());
    let mut impersonation = c.clone();
    impersonation.external[0].api[0].name = "erpx-server-shared::public".into();
    assert_eq!(
        validate(&impersonation, &core),
        Err("MODULE_DESCRIPTOR_INVALID")
    );
    for prohibited in ["databaseBinding", "transactionHandle", "localFactory"] {
        let mut json =
            serde_json::to_value(serde_json::json!({"id":"external","api":[],"events":[]}))
                .unwrap();
        json[prohibited] = serde_json::json!("not-allowed");
        assert!(
            serde_json::from_value::<
                erpx_platform_runtime_server::public::module_contracts::ExternalDescriptor,
            >(json)
            .is_err()
        );
    }
}

#[test]
fn field_composition_cannot_validate_without_its_owner_contracts() {
    let c = catalog();
    assert_eq!(
        validate(
            &c,
            &[
                "erpx-server-shared",
                "erpx-server-runtime",
                "erpx-field-service-composition",
            ],
        ),
        Err("MODULE_CONTRACT_MISSING")
    );
}
#[test]
fn declared_owner_contracts_and_dependencies_match_actual_workspace_packages() {
    fn ws_deps<'a>(
        pkg: &'a serde_json::Value,
        packages: &std::collections::BTreeMap<&'a str, &'a serde_json::Value>,
    ) -> Vec<&'a serde_json::Value> {
        pkg["dependencies"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|d| d["kind"].is_null())
            .filter_map(|d| packages.get(d["name"].as_str().unwrap()).copied())
            .collect()
    }
    let manifest_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let output = std::process::Command::new(env!("CARGO"))
        .args([
            "metadata",
            "--offline",
            "--locked",
            "--no-deps",
            "--format-version=1",
            "--manifest-path",
        ])
        .arg(manifest_dir.join("Cargo.toml"))
        .output()
        .unwrap();
    assert!(output.status.success());
    let meta: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let ws = std::path::PathBuf::from(meta["workspace_root"].as_str().unwrap());
    let packages = meta["packages"].as_array().unwrap();
    let members = meta["workspace_members"].as_array().unwrap();
    let ws_packages = packages
        .iter()
        .filter(|p| members.iter().any(|m| m == &p["id"]))
        .map(|p| (p["name"].as_str().unwrap(), p))
        .collect::<std::collections::BTreeMap<_, _>>();
    let c = catalog();
    let mut pkg_of = std::collections::BTreeMap::new();
    let mut id_of = std::collections::BTreeMap::new();
    for module in &c.modules {
        let Some(public) = module
            .provides
            .iter()
            .find(|p| p.name == format!("{}::public", module.id))
        else {
            continue;
        };
        let mut dir = ws.join(&public.source);
        let pkg = loop {
            assert!(dir.pop(), "owner source without package manifest");
            let manifest = dir.join("Cargo.toml");
            if manifest.is_file() {
                break packages
                    .iter()
                    .find(|p| {
                        std::path::PathBuf::from(p["manifest_path"].as_str().unwrap()) == manifest
                    })
                    .expect("owner source package");
            }
        };
        let name = pkg["name"].as_str().unwrap().to_owned();
        assert_eq!(
            pkg_of.insert(module.id.clone(), name.clone()),
            None,
            "duplicate owner package"
        );
        assert_eq!(
            id_of.insert(name, module.id.clone()),
            None,
            "duplicate owner package"
        );
    }
    let root_pkg = packages
        .iter()
        .find(|p| {
            std::path::PathBuf::from(p["manifest_path"].as_str().unwrap())
                == manifest_dir.join("Cargo.toml")
        })
        .expect("composition package");
    let mut seen = std::collections::BTreeSet::new();
    let mut actual = std::collections::BTreeSet::new();
    let mut unregistered = std::collections::BTreeSet::new();
    let mut pending = vec![root_pkg["name"].as_str().unwrap().to_owned()];
    while let Some(name) = pending.pop() {
        if !seen.insert(name.clone()) {
            continue;
        }
        for dep in ws_deps(ws_packages[name.as_str()], &ws_packages) {
            let dep_name = dep["name"].as_str().unwrap();
            if let Some(id) = id_of.get(dep_name) {
                actual.insert(id.clone());
            } else if std::path::Path::new(dep["manifest_path"].as_str().unwrap())
                .parent()
                .unwrap()
                .join("src/public/mod.rs")
                .is_file()
            {
                unregistered.insert(dep_name.to_owned());
            }
            if !seen.contains(dep_name) {
                pending.push(dep_name.to_owned());
            }
        }
    }
    let declared = pkg_of
        .keys()
        .cloned()
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(
        declared, actual,
        "catalog must cover the actual owner dependency closure"
    );
    assert!(
        unregistered.is_empty(),
        "closure owner packages without catalog registration: {unregistered:?}"
    );
    for module in c.modules.iter().filter(|m| pkg_of.contains_key(&m.id)) {
        let pkg = ws_packages[pkg_of[&module.id].as_str()];
        assert_eq!(pkg["version"], module.version);
        let public = module
            .provides
            .iter()
            .find(|p| p.name == format!("{}::public", module.id))
            .expect("explicit public contract");
        assert_eq!(public.version, module.version);
        for contract in &module.provides {
            assert!(ws.join(&contract.source).is_file());
        }
        let expected = ws_deps(pkg, &ws_packages)
            .iter()
            .filter_map(|d| id_of.get(d["name"].as_str().unwrap()))
            .map(|id| format!("{id}::public"))
            .collect::<std::collections::BTreeSet<_>>();
        let declared = module
            .requires
            .iter()
            .map(|r| r.name.clone())
            .collect::<std::collections::BTreeSet<_>>();
        assert_eq!(
            declared, expected,
            "{} dependency contract drift",
            module.id
        );
    }
    let composition = c
        .modules
        .iter()
        .find(|m| m.id == "erpx-existing-business-composition")
        .expect("technical compatibility composition");
    for dep in ws_deps(root_pkg, &ws_packages) {
        let Some(id) = id_of.get(dep["name"].as_str().unwrap()) else {
            continue;
        };
        if ["erpx-server-shared", "erpx-server-runtime"].contains(&id.as_str()) {
            continue;
        }
        assert!(
            composition
                .requires
                .iter()
                .any(|r| r.name == format!("{id}::public")),
            "composition contract for {id}"
        );
    }
    for public in [
        "erpx-server-field-service::public::reservation_read",
        "erpx-server-workflow::public::commands",
        "erpx-server-commercial::public::purchases",
    ] {
        assert!(
            composition.requires.iter().any(|r| r.name == public),
            "specific owner port {public}"
        );
    }
}
