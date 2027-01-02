use erpx_platform_runtime_server::public::postgres::{
    DatabaseBinding, DatabaseConfig, DatabaseManifest, MigrationFile, MigrationTrack,
    load_migrations,
};
fn manifest() -> serde_json::Value {
    serde_json::json!({"version":1,"databases":{"CONTROL_DB":"postgres://user:private@localhost/control","CONTROL_READ_DB":"postgres://reader:private@localhost/control_read","CUSTOM_WRITE":"postgres://writer:private@localhost/holding","CUSTOM_READ":"postgres://reader:private@localhost/holding_read"},"slots":[{"id":"acme01","write":"CUSTOM_WRITE","read":"CUSTOM_READ","files":"CUSTOM_FILES"}]})
}
#[test]
fn manifest_binds_holding_slots_explicitly_and_never_derives_a_binding_from_the_id() {
    let manifest = DatabaseManifest::parse(&manifest().to_string()).unwrap();
    assert!(manifest.database(DatabaseBinding::ControlWrite).is_ok());
    assert!(
        manifest
            .database(DatabaseBinding::HoldingWrite("acme01".into()))
            .is_ok()
    );
    assert_eq!(
        manifest
            .database(DatabaseBinding::HoldingRead("ACME01".into()))
            .unwrap_err()
            .code,
        "RESOURCE_SLOT_UNKNOWN"
    );
    assert!(!format!("{manifest:?}").contains("private"));
    assert!(
        !format!(
            "{:?}",
            manifest.database(DatabaseBinding::ControlWrite).unwrap()
        )
        .contains("private")
    );
}
#[test]
fn invalid_manifest_and_duplicate_resource_bindings_fail_without_echoing_secrets() {
    for change in 0..4 {
        let mut value = manifest();
        let code = match change {
            0 => {
                value["version"] = 2.into();
                "INVALID_DATABASE_MANIFEST"
            }
            1 => {
                value["slots"].as_array_mut().unwrap().push(
                    serde_json::json!({"id":"acme02","write":"OTHER_WRITE","read":"OTHER_READ","files":"OTHER_FILES"}),
                );
                value["databases"]["OTHER_WRITE"] =
                    "postgresql://other:private@otherhost:5433/holding".into();
                value["databases"]["OTHER_READ"] =
                    "postgres://other:private@otherhost:5433/holding_other".into();
                "DUPLICATE_DATABASE_BINDING"
            }
            2 => {
                value["slots"][0]["id"] = "../bad".into();
                "INVALID_DATABASE_MANIFEST"
            }
            _ => {
                value["databases"]["CONTROL_DB"] = "private_password invalid url".into();
                "INVALID_DATABASE_URL"
            }
        };
        let error = DatabaseManifest::parse(&value.to_string()).unwrap_err();
        assert_eq!(error.code, code);
        assert!(!format!("{error:?}").contains("private_password"));
        assert!(!format!("{error:?}").contains("private"));
    }
    let mut value = manifest();
    value["databases"]["CONTROL_READ_DB"] =
        "postgresql://reader:private@otherhost:5433/control".into();
    value["databases"]["CUSTOM_READ"] =
        "postgresql://reader:private@otherhost:5433/holding".into();
    let parsed = DatabaseManifest::parse(&value.to_string()).unwrap();
    assert!(parsed.database(DatabaseBinding::ControlRead).is_ok());
    assert!(
        parsed
            .database(DatabaseBinding::HoldingRead("acme01".into()))
            .is_ok()
    );
    assert!(!format!("{parsed:?}").contains("private"));
    assert!(DatabaseConfig::from_url("postgres://user:private@localhost/").is_err());
}
#[tokio::test]
async fn manifest_and_migration_paths_require_explicit_absolute_configuration() {
    assert_eq!(
        DatabaseManifest::load("relative.json")
            .await
            .unwrap_err()
            .code,
        "ABSOLUTE_DATABASE_MANIFEST_REQUIRED"
    );
    assert_eq!(
        load_migrations("migrations", MigrationTrack::Control)
            .await
            .unwrap_err()
            .code,
        "ABSOLUTE_MIGRATION_ROOT_REQUIRED"
    );
}
#[test]
fn migration_hashes_preserve_raw_newline_bytes_and_reject_path_names() {
    let first = MigrationFile::from_sql("0001_test.sql", "SELECT 1;").unwrap();
    let second = MigrationFile::from_sql("0001_test.sql", "SELECT 1;\n").unwrap();
    assert_ne!(first.checksum(), second.checksum());
    assert_eq!(first.checksum().len(), 64);
    for name in ["../test.sql", "a/b.sql", ".hidden.sql", "a'quote.sql"] {
        assert!(MigrationFile::from_sql(name, "SELECT 1").is_err());
    }
}

#[test]
fn validated_manifest_cannot_deserialize_around_its_constructor_checks() {
    // If the public type implements DeserializeOwned, these two implementations
    // make the inferred marker ambiguous and this regression stops compiling.
    trait ValidatedBoundary<Marker> {
        fn public_type_requires_validation() {}
    }
    impl<T: ?Sized> ValidatedBoundary<()> for T {}
    struct UnvalidatedDeserialize;
    impl<T: serde::de::DeserializeOwned> ValidatedBoundary<UnvalidatedDeserialize> for T {}
    let _ = <DatabaseManifest as ValidatedBoundary<_>>::public_type_requires_validation;

    let mut value = manifest();
    value["unvalidatedExtra"] = true.into();
    assert_eq!(
        DatabaseManifest::parse(&value.to_string())
            .unwrap_err()
            .code,
        "INVALID_DATABASE_MANIFEST"
    );
    value.as_object_mut().unwrap().remove("unvalidatedExtra");
    value["version"] = 2.into();
    assert_eq!(
        DatabaseManifest::parse(&value.to_string())
            .unwrap_err()
            .code,
        "INVALID_DATABASE_MANIFEST"
    );
}

#[test]
fn disposable_worker_endpoint_requires_exact_local_token_and_rejects_ambient_production_shapes() {
    use erpx_platform_runtime_server::public::postgres::LeasedDevelopmentDatabase;
    let token = "00000000000000000000000000000000";
    let allowed =
        format!("postgres://erpx_test_admin:private@127.0.0.1:5432/erpx_dev_rust_{token}");
    assert!(LeasedDevelopmentDatabase::parse(&allowed, token).is_ok());
    for invalid in [
        allowed.replace("127.0.0.1", "localhost"),
        allowed.replace("127.0.0.1", "example.invalid"),
        allowed.replace(":5432/", ":3101/"),
        allowed.replace("erpx_test_admin:", "postgres:"),
        allowed.replace("erpx_dev_rust_", "erpx_"),
        allowed.replace(token, "ffffffffffffffffffffffffffffffff"),
    ] {
        assert!(LeasedDevelopmentDatabase::parse(&invalid, token).is_err());
    }
    for invalid in ["", "0123456789ABCDEF0123456789ABCDEF", "../../private"] {
        assert!(LeasedDevelopmentDatabase::parse(&allowed, invalid).is_err());
    }
    for suffix in [
        "?host=/tmp",
        "?hostaddr=192.0.2.1",
        "?options=-crole=postgres",
        "#ignored",
    ] {
        assert!(LeasedDevelopmentDatabase::parse(&format!("{allowed}{suffix}"), token).is_err());
    }
    assert!(
        !format!(
            "{:?}",
            LeasedDevelopmentDatabase::parse(&allowed, token).unwrap()
        )
        .contains("private")
    );
}
