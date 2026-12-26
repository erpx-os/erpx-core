use std::collections::{BTreeMap, BTreeSet};

use erpx_catalog::{
    Error, Manifest, ProductId, Registry, Surface, TrustError, TrustPort, Version, WorkflowRef,
    compatible,
};

const SAMPLE: &str = include_str!("fixtures/external-product.json");
const DIGEST: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
const OTHER_DIGEST: &str = "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";

struct FakeTrust {
    signers: BTreeSet<String>,
    expired: BTreeSet<String>,
    revoked: BTreeSet<String>,
    digests: BTreeMap<String, String>,
}

impl FakeTrust {
    fn new() -> Self {
        Self {
            signers: BTreeSet::from(["example-kitchen-ci".to_string()]),
            expired: BTreeSet::new(),
            revoked: BTreeSet::new(),
            digests: BTreeMap::new(),
        }
    }

    fn revoking(signer: &str) -> Self {
        let mut trust = Self::new();
        trust.revoked.insert(signer.to_string());
        trust
    }
}

impl TrustPort for FakeTrust {
    fn verify(&self, manifest: &Manifest) -> Result<String, TrustError> {
        let signature = manifest.signature.as_deref().ok_or(TrustError::Unsigned)?;
        let signer = signature.strip_prefix("sig:").ok_or(TrustError::Unsigned)?;
        if self.revoked.contains(signer) {
            return Err(TrustError::Revoked);
        }
        if self.expired.contains(signer) {
            return Err(TrustError::Expired);
        }
        if !self.signers.contains(signer) {
            return Err(TrustError::UnknownSigner(signer.to_string()));
        }
        if self
            .digests
            .get(signer)
            .is_some_and(|digest| digest != &manifest.digest)
        {
            return Err(TrustError::DigestMismatch);
        }
        Ok(signer.to_string())
    }
}

fn sample() -> Manifest {
    Manifest::from_json(SAMPLE).unwrap()
}

fn test_registry() -> Registry {
    let mut registry = Registry::new(3);
    registry.add_module("pos", Version::new(3, 2, 0)).unwrap();
    registry.allow_permission("kitchen.read").unwrap();
    registry.allow_permission("kitchen.write").unwrap();
    registry.allow_permission("pos.sale.create").unwrap();
    registry
}

fn granted(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|item| item.to_string()).collect()
}

fn full_grant() -> BTreeSet<String> {
    granted(&["kitchen.read", "kitchen.write"])
}

fn product_id() -> ProductId {
    ProductId::new("external.example.kitchen").unwrap()
}

fn install_enabled(
    registry: &mut Registry,
    trust: &FakeTrust,
    command_id: &str,
    manifest: Manifest,
) {
    let id = manifest.product_id.clone();
    registry.install(trust, command_id, manifest).unwrap();
    registry.enable(trust, &id).unwrap();
}

#[test]
fn sample_external_manifest_has_explicit_validated_fields() {
    let manifest = sample();
    assert_eq!(manifest.product_id.as_str(), "external.example.kitchen");
    assert_eq!(manifest.owner, "kitchen-team");
    assert_eq!(manifest.version, Version::new(1, 4, 0));
    assert_eq!(manifest.digest, DIGEST);
    assert_eq!(manifest.provides_api_major, 3);
    assert_eq!(manifest.requires_api_major_min, 2);
    assert_eq!(manifest.surfaces.len(), 3);
    assert_eq!(manifest.entrypoint, "/kitchen");
    let with_unknown_field = SAMPLE.replace("\"schema\": 1", "\"schema\": 1, \"bogus\": true");
    assert!(matches!(
        Manifest::from_json(&with_unknown_field),
        Err(Error::InvalidManifest(_))
    ));
    let bad_version = SAMPLE.replace("\"1.4.0\"", "\"1.4\"");
    assert!(Manifest::from_json(&bad_version).is_err());
    assert!(ProductId::new("").is_err());
    assert!(ProductId::new("Bad Product").is_err());
    assert!(ProductId::new("a..b").is_err());
    assert!(Version::parse("1.2.3.4").is_err());
    assert!(Version::parse("1.2.x").is_err());
    let mut schema_two = sample();
    schema_two.schema = 2;
    assert_eq!(schema_two.validate(), Err(Error::UnsupportedSchema(2)));
}

#[test]
fn default_workflow_reference_is_optional_validated_and_omitted_when_absent() {
    let mut manifest = sample();
    assert_eq!(manifest.default_workflow, None);
    assert!(!manifest.to_json().unwrap().contains("default_workflow"));

    manifest.default_workflow = Some(WorkflowRef::new("kitchen-flow", 2).unwrap());
    let json = manifest.to_json().unwrap();
    assert!(json.contains("\"default_workflow\":{\"id\":\"kitchen-flow\",\"version\":2}"));
    let round_tripped = Manifest::from_json(&json).unwrap();
    assert_eq!(round_tripped.default_workflow, manifest.default_workflow);

    for invalid in [
        WorkflowRef {
            id: String::new(),
            version: 1,
        },
        WorkflowRef {
            id: "bad id".to_string(),
            version: 1,
        },
        WorkflowRef {
            id: "kitchen-flow".to_string(),
            version: 0,
        },
        WorkflowRef {
            id: "kitchen-flow".to_string(),
            version: -1,
        },
        WorkflowRef {
            id: "kitchen-flow".to_string(),
            version: 9_007_199_254_740_992,
        },
    ] {
        let mut candidate = sample();
        candidate.default_workflow = Some(invalid);
        assert!(matches!(
            candidate.validate(),
            Err(Error::InvalidManifest(_))
        ));
        assert!(matches!(
            Manifest::from_json(&candidate.to_json().unwrap()),
            Err(Error::InvalidManifest(_))
        ));
    }
    assert!(WorkflowRef::new("", 1).is_err());
    assert!(WorkflowRef::new("kitchen-flow", 0).is_err());
    assert!(WorkflowRef::new("kitchen-flow", 9_007_199_254_740_991).is_ok());
    assert!(WorkflowRef::new("kitchen-flow", 9_007_199_254_740_992).is_err());

    let unknown_field = SAMPLE.replace(
        "\"migration\":",
        "\"default_workflow\": {\"id\": \"x\", \"version\": 1, \"bogus\": true}, \"migration\":",
    );
    assert!(matches!(
        Manifest::from_json(&unknown_field),
        Err(Error::InvalidManifest(_))
    ));
}

#[test]
fn external_product_installs_onto_existing_core_without_changing_it() {
    let trust = FakeTrust::new();
    let mut registry = test_registry();
    let mut core = sample();
    core.product_id = ProductId::new("core.pos").unwrap();
    core.owner = "pos-team".to_string();
    core.version = Version::new(3, 2, 0);
    core.permissions = vec!["pos.sale.create".to_string()];
    core.companies = Vec::new();
    core.depends_on = Vec::new();
    install_enabled(&mut registry, &trust, "install-core-pos", core);
    let core_id = ProductId::new("core.pos").unwrap();
    let before = registry
        .open(
            &core_id,
            Surface::Standalone,
            &granted(&["pos.sale.create"]),
            None,
        )
        .unwrap();
    assert_eq!(before.version, Version::new(3, 2, 0));

    install_enabled(&mut registry, &trust, "install-kitchen-1", sample());

    assert_eq!(registry.host_api_major(), 3);
    assert_eq!(
        registry.active_version(&core_id),
        Some(Version::new(3, 2, 0))
    );
    let after = registry
        .open(
            &core_id,
            Surface::Standalone,
            &granted(&["pos.sale.create"]),
            None,
        )
        .unwrap();
    assert_eq!(after, before);
    for surface in [Surface::Standalone, Surface::Shell, Surface::Window] {
        let opened = registry
            .open(&product_id(), surface, &full_grant(), Some("acme"))
            .unwrap();
        assert_eq!(opened.version, Version::new(1, 4, 0));
        assert_eq!(opened.route, "/kitchen");
        assert_eq!(opened.surface, surface);
    }
    assert!(registry.visible(&product_id(), &full_grant(), Some("acme")));
}

#[test]
fn failed_upgrade_keeps_previous_version_and_rollback_restores_it() {
    let trust = FakeTrust::new();
    let mut registry = test_registry();
    install_enabled(&mut registry, &trust, "install-v1", sample());

    let mut upgrade = sample();
    upgrade.version = Version::new(1, 5, 0);
    upgrade.digest = OTHER_DIGEST.to_string();
    upgrade.entrypoint = "/kitchen/orders".to_string();
    registry.install(&trust, "install-v2", upgrade).unwrap();
    assert_eq!(
        registry.active_version(&product_id()),
        Some(Version::new(1, 4, 0))
    );
    assert_eq!(
        registry.staged_version(&product_id()),
        Some(Version::new(1, 5, 0))
    );

    let revoked = FakeTrust::revoking("example-kitchen-ci");
    assert_eq!(
        registry.enable(&revoked, &product_id()),
        Err(Error::Trust(TrustError::Revoked))
    );
    assert_eq!(
        registry.active_version(&product_id()),
        Some(Version::new(1, 4, 0))
    );
    let still_open = registry
        .open(&product_id(), Surface::Shell, &full_grant(), Some("acme"))
        .unwrap();
    assert_eq!(still_open.version, Version::new(1, 4, 0));
    assert_eq!(still_open.route, "/kitchen");

    registry.enable(&trust, &product_id()).unwrap();
    let upgraded = registry
        .open(&product_id(), Surface::Shell, &full_grant(), Some("acme"))
        .unwrap();
    assert_eq!(upgraded.version, Version::new(1, 5, 0));
    assert_eq!(upgraded.route, "/kitchen/orders");

    assert_eq!(
        registry.rollback(&FakeTrust::revoking("example-kitchen-ci"), &product_id()),
        Err(Error::Trust(TrustError::Revoked))
    );
    assert_eq!(
        registry.active_version(&product_id()),
        Some(Version::new(1, 5, 0))
    );
    let rolled_back = registry.rollback(&trust, &product_id()).unwrap();
    assert_eq!(rolled_back.version, Version::new(1, 4, 0));
    assert_eq!(
        registry.active_version(&product_id()),
        Some(Version::new(1, 4, 0))
    );
    assert_eq!(
        registry.rollback(&trust, &product_id()),
        Err(Error::NothingToRollBack(product_id()))
    );
}

#[test]
fn access_is_rejected_without_permission_company_or_enabled_state() {
    let trust = FakeTrust::new();
    let mut registry = test_registry();
    install_enabled(&mut registry, &trust, "install-v1", sample());

    assert_eq!(
        registry.open(&product_id(), Surface::Shell, &granted(&[]), Some("acme")),
        Err(Error::AccessDenied {
            product: product_id(),
            reason: "missing_permission"
        })
    );
    assert_eq!(
        registry.open(
            &product_id(),
            Surface::Shell,
            &granted(&["kitchen.read"]),
            Some("acme")
        ),
        Err(Error::AccessDenied {
            product: product_id(),
            reason: "missing_permission"
        })
    );
    assert_eq!(
        registry.open(&product_id(), Surface::Shell, &full_grant(), Some("other")),
        Err(Error::AccessDenied {
            product: product_id(),
            reason: "company_not_allowed"
        })
    );
    assert_eq!(
        registry.open(&product_id(), Surface::Shell, &full_grant(), None),
        Err(Error::AccessDenied {
            product: product_id(),
            reason: "company_not_allowed"
        })
    );
    assert!(!registry.visible(&product_id(), &granted(&[]), Some("acme")));

    registry.disable(&product_id()).unwrap();
    assert_eq!(
        registry.open(&product_id(), Surface::Shell, &full_grant(), Some("acme")),
        Err(Error::NotEnabled(product_id()))
    );
    assert!(!registry.visible(&product_id(), &full_grant(), Some("acme")));

    let unknown = ProductId::new("external.example.unknown").unwrap();
    assert_eq!(
        registry.open(&unknown, Surface::Shell, &full_grant(), Some("acme")),
        Err(Error::NotFound(unknown.clone()))
    );
    assert!(!registry.visible(&unknown, &full_grant(), Some("acme")));

    install_enabled(&mut registry, &trust, "install-v2", {
        let mut manifest = sample();
        manifest.version = Version::new(1, 5, 0);
        manifest.digest = OTHER_DIGEST.to_string();
        manifest.surfaces = vec![Surface::Standalone];
        manifest
    });
    assert_eq!(
        registry.open(&product_id(), Surface::Window, &full_grant(), Some("acme")),
        Err(Error::AccessDenied {
            product: product_id(),
            reason: "surface_not_declared"
        })
    );
}

#[test]
fn duplicate_installs_and_command_replay_cannot_change_state_twice() {
    let trust = FakeTrust::new();
    let mut registry = test_registry();
    let receipt = registry.install(&trust, "cmd-1", sample()).unwrap();
    assert_eq!(receipt.version, Version::new(1, 4, 0));

    let replay = registry.install(&trust, "cmd-1", sample()).unwrap();
    assert_eq!(replay, receipt);
    let mut changed = sample();
    changed.companies.push("another-company".into());
    assert_eq!(
        registry.install(&trust, "cmd-1", changed),
        Err(Error::CommandConflict("cmd-1".into()))
    );
    assert_eq!(
        registry.staged_version(&product_id()),
        Some(Version::new(1, 4, 0))
    );

    assert_eq!(
        registry.install(&trust, "cmd-2", sample()),
        Err(Error::DuplicateInstall {
            product: product_id(),
            version: Version::new(1, 4, 0)
        })
    );

    let mut tampered = sample();
    tampered.digest = OTHER_DIGEST.to_string();
    assert_eq!(
        registry.install(&trust, "cmd-3", tampered),
        Err(Error::IdentityConflict {
            product: product_id(),
            version: Version::new(1, 4, 0)
        })
    );

    let mut other_owner = sample();
    other_owner.owner = "other-team".to_string();
    assert_eq!(
        registry.install(&trust, "cmd-4", other_owner),
        Err(Error::IdentityConflict {
            product: product_id(),
            version: Version::new(1, 4, 0)
        })
    );

    let mut reused_command = sample();
    reused_command.version = Version::new(1, 9, 0);
    assert_eq!(
        registry.install(&trust, "cmd-1", reused_command),
        Err(Error::CommandConflict("cmd-1".to_string()))
    );

    registry.enable(&trust, &product_id()).unwrap();
    assert_eq!(
        registry.active_version(&product_id()),
        Some(Version::new(1, 4, 0))
    );
}

#[test]
fn only_n_and_n_minus_1_api_majors_are_supported() {
    assert!(compatible(3, 3, 3));
    assert!(compatible(3, 2, 3));
    assert!(compatible(3, 2, 2));
    assert!(!compatible(3, 3, 2));
    assert!(!compatible(3, 1, 3));
    assert!(!compatible(3, 3, 1));
    assert!(!compatible(3, 2, 4));
    assert!(!compatible(3, 4, 4));

    let trust = FakeTrust::new();
    for (provides, requires) in [(1u32, 2u32), (4, 2), (3, 1), (3, 4)] {
        let mut registry = test_registry();
        let mut manifest = sample();
        manifest.provides_api_major = provides;
        manifest.requires_api_major_min = requires;
        let result = registry.install(&trust, "cmd-compat", manifest);
        assert!(
            matches!(result, Err(Error::UnsupportedApiMajor { .. })),
            "provides {provides} requires {requires} was accepted: {result:?}"
        );
    }

    let mut registry = test_registry();
    let mut manifest = sample();
    manifest.provides_api_major = 2;
    manifest.requires_api_major_min = 2;
    registry.install(&trust, "cmd-n-minus-1", manifest).unwrap();
}

#[test]
fn unknown_permissions_missing_dependencies_and_bad_trust_are_denied() {
    let trust = FakeTrust::new();

    let mut registry = test_registry();
    let mut manifest = sample();
    manifest.permissions.push("kitchen.admin".to_string());
    assert_eq!(
        registry.install(&trust, "cmd-perm", manifest),
        Err(Error::UnknownPermission("kitchen.admin".to_string()))
    );

    let mut registry = Registry::new(3);
    registry.allow_permission("kitchen.read").unwrap();
    registry.allow_permission("kitchen.write").unwrap();
    assert_eq!(
        registry.install(&trust, "cmd-dep", sample()),
        Err(Error::MissingDependency {
            module: "pos".to_string(),
            required: Version::new(2, 0, 0),
            found: None,
        })
    );

    let mut registry = test_registry();
    registry.add_module("pos", Version::new(1, 0, 0)).unwrap();
    assert_eq!(
        registry.install(&trust, "cmd-dep-low", sample()),
        Err(Error::MissingDependency {
            module: "pos".to_string(),
            required: Version::new(2, 0, 0),
            found: Some(Version::new(1, 0, 0)),
        })
    );

    let mut registry = test_registry();
    let mut unsigned = sample();
    unsigned.signature = None;
    assert_eq!(
        registry.install(&trust, "cmd-unsigned", unsigned),
        Err(Error::Trust(TrustError::Unsigned))
    );

    let mut registry = test_registry();
    let mut stranger = sample();
    stranger.signature = Some("sig:stranger".to_string());
    assert_eq!(
        registry.install(&trust, "cmd-stranger", stranger),
        Err(Error::Trust(TrustError::UnknownSigner(
            "stranger".to_string()
        )))
    );

    let mut expired_trust = FakeTrust::new();
    expired_trust
        .expired
        .insert("example-kitchen-ci".to_string());
    let mut registry = test_registry();
    assert_eq!(
        registry.install(&expired_trust, "cmd-expired", sample()),
        Err(Error::Trust(TrustError::Expired))
    );

    let mut pinned_trust = FakeTrust::new();
    pinned_trust
        .digests
        .insert("example-kitchen-ci".to_string(), DIGEST.to_string());
    let mut registry = test_registry();
    let mut wrong_digest = sample();
    wrong_digest.digest = OTHER_DIGEST.to_string();
    assert_eq!(
        registry.install(&pinned_trust, "cmd-digest", wrong_digest),
        Err(Error::Trust(TrustError::DigestMismatch))
    );
}

#[test]
fn unsafe_entrypoints_are_rejected_before_install() {
    let trust = FakeTrust::new();
    for route in [
        "https://evil.example/kitchen",
        "//evil.example/kitchen",
        "/kitchen/../secret",
        "/kitchen/%2e%2e/secret",
        "/kitchen\\orders",
        "/kitchen orders",
        "kitchen",
        "",
    ] {
        let mut registry = test_registry();
        let mut manifest = sample();
        manifest.routes = vec![route.to_string()];
        manifest.entrypoint = route.to_string();
        assert_eq!(
            registry.install(&trust, "cmd-route", manifest),
            Err(Error::UnsafeRoute(route.to_string())),
            "route {route:?} was accepted"
        );
    }

    let mut registry = test_registry();
    let mut manifest = sample();
    manifest.entrypoint = "/not-declared".to_string();
    assert!(matches!(
        registry.install(&trust, "cmd-entrypoint", manifest),
        Err(Error::InvalidManifest(_))
    ));
}

#[test]
fn uninstall_requires_an_explicit_data_choice_and_removes_access() {
    let trust = FakeTrust::new();
    let mut registry = test_registry();
    install_enabled(&mut registry, &trust, "install-v1", sample());

    let receipt = registry.uninstall(&product_id(), true).unwrap();
    assert!(receipt.keep_data);
    assert_eq!(receipt.version, Version::new(1, 4, 0));
    assert_eq!(
        registry.open(&product_id(), Surface::Shell, &full_grant(), Some("acme")),
        Err(Error::NotFound(product_id()))
    );
    assert_eq!(
        registry.uninstall(&product_id(), false),
        Err(Error::NotFound(product_id()))
    );

    let mut registry = test_registry();
    install_enabled(&mut registry, &trust, "install-v1", sample());
    let receipt = registry.uninstall(&product_id(), false).unwrap();
    assert!(!receipt.keep_data);
}
