#[path = "../../../scripts/testing/rust-architecture.rs"]
mod architecture;

#[test]
fn implemented_rust_owners_keep_portable_layers_and_public_facades() {
    let workspace = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(3)
        .unwrap();
    let mut checked = 0;
    let mut issues = Vec::new();
    for area in ["modules", "platform", "products"] {
        for entry in std::fs::read_dir(workspace.join(area)).unwrap() {
            let server = entry.unwrap().path().join("server");
            if server.join("Cargo.toml").is_file() {
                checked += 1;
                issues.extend(architecture::inspect_crate(&server).unwrap());
            }
        }
    }
    issues.sort();
    assert!(
        checked >= 3,
        "expected implemented shared/runtime/legal owner crates"
    );
    assert!(issues.is_empty(), "{}", issues.join("\n"));
}

#[test]
fn rejects_aliased_nested_and_qualified_effects_in_portable_core() {
    for source in [
        "use std::{fs as storage};",
        "use sqlx::PgPool as Store;",
        "fn x(){std::env::var(\"SECRET\");}",
        "use tokio::{net::TcpStream};",
        "fn x(){std::time::SystemTime::now();}",
    ] {
        assert!(
            !architecture::inspect_source(source, "application/commands.rs")
                .unwrap()
                .is_empty(),
            "accepted {source}"
        );
    }
    assert!(
        architecture::inspect_source(
            "use std::{future::Future, pin::Pin}; use crate::domain::Amount;",
            "application/ports.rs"
        )
        .unwrap()
        .is_empty()
    );
}

#[test]
fn rejects_layer_backdoors_and_private_cross_owner_imports() {
    for (source, path) in [
        ("use crate::adapters::store;", "application/command.rs"),
        (
            "use super::super::adapters::store;",
            "application/command.rs",
        ),
        ("use crate::application::Service;", "domain/model.rs"),
        ("use crate::public::runtime;", "domain/model.rs"),
        ("use crate::public::runtime;", "application/command.rs"),
        (
            "use erpx_finance_server::adapters::sql;",
            "adapters/query.rs",
        ),
    ] {
        assert!(
            !architecture::inspect_source(source, path)
                .unwrap()
                .is_empty(),
            "accepted {source}"
        );
    }
    assert!(
        architecture::inspect_source(
            "use erpx_platform_shared_server::public::BusinessError;",
            "application/command.rs"
        )
        .unwrap()
        .is_empty()
    );
}

#[test]
fn rejects_unexamined_core_macros_and_source_path_injection() {
    for source in [
        "const ROOT:&str=env!(\"HOME\");",
        "include!(\"hidden.rs\");",
        "const DATA:&str=include_str!(\"config\");",
        "custom_effect!();",
        "macro_rules! hidden {()=>{std::fs::read(\"x\")}}",
        "#[path=\"../adapters/io.rs\"] mod hidden;",
    ] {
        assert!(
            !architecture::inspect_source(source, "domain/model.rs")
                .unwrap()
                .is_empty(),
            "accepted {source}"
        );
    }
}

#[test]
fn contract_metadata_is_fully_examined_and_cannot_hide_effects_or_other_attributes() {
    for attr in [
        "derive(ts_rs::TS, utoipa::ToSchema)",
        "derive(ts_rs::TS)",
        "derive(utoipa::ToSchema)",
        "ts(optional)",
        "ts(type = \"number\")",
        "ts(type = \"number | null\")",
        "ts(type = \"0\")",
        "ts(type = \"\\\"customer\\\"\")",
        "ts(optional, type = \"number | null\")",
        "schema(value_type = Option<i64>, minimum = 1, maximum = 9_007_199_254_740_991_i64)",
        "schema(value_type = i64, minimum = 1, maximum = 9_007_199_254_740_991_i64)",
        "schema(value_type = i64, minimum = -9_007_199_254_740_991_i64, maximum = 9_007_199_254_740_991_i64)",
    ] {
        let source =
            format!("#[cfg_attr(feature = \"contracts\", {attr})] struct Item {{ value: i64 }}");
        assert!(
            architecture::inspect_source(&source, "domain/model.rs")
                .unwrap()
                .is_empty(),
            "rejected {source}"
        );
    }
    for attr in [
        "feature = \"other\", derive(ts_rs::TS)",
        "any(feature = \"contracts\"), derive(ts_rs::TS)",
        "all(feature = \"contracts\"), derive(ts_rs::TS)",
        "not(feature = \"contracts\"), derive(ts_rs::TS)",
        "feature = \"contracts\", derive(ts_rs::TS, unknown::Effect)",
        "feature = \"contracts\", derive(ts_rs::TS, ts_rs::TS)",
        "feature = \"contracts\", derive(ts_rs::TS), path = \"../adapters/io.rs\"",
        "feature = \"contracts\", cfg_attr(feature = \"other\", path = \"x\")",
        "feature = \"contracts\", ts(optional, optional)",
        "feature = \"contracts\", ts(type = \"number\", optional)",
        "feature = \"other\", ts(optional, type = \"number | null\")",
        "feature = \"contracts\", ts(optional, type = \"number\")",
        "feature = \"contracts\", ts(type = \"number | null\", optional)",
        "feature = \"contracts\", ts(optional, type = \"number | null\", optional)",
        "feature = \"contracts\", ts(type = \"number | null | string\")",
        "feature = \"contracts\", ts(optional, type = include_str!(\"x\"))",
        "feature = \"contracts\", schema(value_type = Option<Option<i64>>, minimum = 1, maximum = 2)",
        "feature = \"contracts\", schema(value_type = Option<std::fs::File>, minimum = 1, maximum = 2)",
        "feature = \"contracts\", schema(value_type = std::option::Option<i64>, minimum = 1, maximum = 2)",
        "feature = \"contracts\", schema(value_type = Option<i64, i64>, minimum = 1, maximum = 2)",
        "feature = \"contracts\", schema(value_type = Option<i64>, minimum = 1, maximum = 2, example = 3)",
        "feature = \"contracts\", schema(value_type = Option<i64>, minimum = 1, maximum = include!(\"x\"))",
        "feature = \"contracts\", ts(type = std::fs::read(\"x\"))",
        "feature = \"contracts\", ts(type = \"number\"), allow(dead_code)",
        "feature = \"contracts\", schema(value_type = std::fs::File, minimum = 1, maximum = 2)",
        "feature = \"contracts\", schema(value_type = i64, minimum = std::fs::read(\"x\"), maximum = 2)",
        "feature = \"contracts\", schema(value_type = i64, minimum = 1, maximum = 2, example = std::fs::read(\"x\"))",
        "feature = \"contracts\", schema(value_type = i64, minimum = 1, maximum = 2, maximum = 3)",
        "feature = \"contracts\", schema(value_type = i64, minimum = 1, maximum = include!(\"x\"))",
        "feature = \"contracts\", schema(value_type = i64, minimum = 1, maximum = 2) trailing",
    ] {
        let source = format!("#[cfg_attr({attr})] struct Item {{ value: i64 }}");
        let result = architecture::inspect_source(&source, "domain/model.rs");
        assert!(
            result.is_err() || !result.unwrap().is_empty(),
            "accepted {source}"
        );
    }
    let source =
        "#[cfg_attr(feature = \"contracts\", derive(ts_rs::TS))] fn f() { std::fs::read(\"x\"); }";
    assert!(
        architecture::inspect_source(source, "application/check.rs")
            .unwrap()
            .iter()
            .any(|issue| issue.starts_with("portable-core-effect:std::fs"))
    );
    let source = "#[cfg_attr(feature = \"contracts\", derive(ts_rs::TS))] fn f() { include!(\"hidden.rs\"); }";
    assert!(
        architecture::inspect_source(source, "application/check.rs")
            .unwrap()
            .iter()
            .any(|issue| issue == "portable-core-macro-not-approved:include")
    );
}

#[test]
fn approved_macros_do_not_hide_effectful_arguments() {
    for source in [
        "fn x(){format!(\"{:?}\",std::fs::read(\"x\"));}",
        "fn x(){vec![std::env::var(\"SECRET\");2];}",
        "fn x(){matches!(value, Some(_) if std::fs::read(\"x\").is_ok());}",
    ] {
        assert!(
            !architecture::inspect_source(source, "domain/model.rs")
                .unwrap()
                .is_empty(),
            "accepted {source}"
        );
    }
    assert!(
        architecture::inspect_source(
            "fn x(){matches!(value, Some(_) | None); vec![1;2]; format!(\"{}\",1);}",
            "domain/model.rs"
        )
        .unwrap()
        .is_empty()
    );
}

#[test]
fn crate_roots_export_only_the_named_public_facade() {
    assert!(
        architecture::inspect_source(
            "mod domain; mod application; mod adapters; pub mod public;",
            "lib.rs"
        )
        .unwrap()
        .is_empty()
    );
    for source in [
        "pub mod domain; pub mod public;",
        "pub use adapters::store; pub mod public;",
        "mod domain;",
    ] {
        assert!(
            !architecture::inspect_source(source, "lib.rs")
                .unwrap()
                .is_empty(),
            "accepted {source}"
        );
    }
}

#[test]
fn test_only_code_and_pure_json_values_do_not_expand_the_portable_core() {
    for source in [
        "fn x(){ let _ = json!({\"id\": id, \"status\": \"open\"}); }",
        "fn x(){ let _ = serde_json::json!({\"nested\": {\"value\": 1}}); }",
        "#[cfg(test)] mod tests { fn helper(){ std::fs::read(\"x\"); } #[test] fn run(){ let _ = sqlx::query(\"x\"); } }",
        "#[cfg(test)] fn helper(){ std::env::var(\"X\"); }",
        "#[test] fn run(){ let _ = tokio::runtime::Runtime::new(); }",
    ] {
        assert!(
            architecture::inspect_source(source, "domain/model.rs")
                .unwrap()
                .is_empty(),
            "rejected {source}"
        );
    }
    for source in [
        "fn x(){ let _ = json!({\"path\": std::env::var(\"SECRET\")}); }",
        "fn x(){ let _ = json!({\"path\": sqlx::query(\"x\")}); }",
        "fn x(){ let _ = json!({\"path\": erpx_workflow_server::public::commands::CommandJson::parse(\"x\")}); }",
        "fn x(){ let _ = json!({\"path\": env!(\"HOME\")}); }",
        "#[cfg(any(test, feature = \"x\"))] fn helper(){ std::env::var(\"X\"); }",
        "#[cfg(not(test))] fn helper(){ std::env::var(\"X\"); }",
    ] {
        assert!(
            !architecture::inspect_source(source, "domain/model.rs")
                .unwrap()
                .is_empty(),
            "accepted {source}"
        );
    }
}

#[test]
fn feature_use_cases_accept_flat_and_nested_inward_dependencies() {
    for (path, source) in [
        (
            "receipts.rs",
            "pub fn issue(amount: u64) -> bool { amount > 0 }",
        ),
        (
            "invoices/approve.rs",
            "use super::{model::Invoice, ports::Ledger, rules::may_approve};",
        ),
        (
            "invoices/create/command.rs",
            "use super::super::model::Invoice;",
        ),
        (
            "invoices/queries/detail.rs",
            "use crate::invoices::ports::Read;",
        ),
        ("invoices/rules.rs", "use crate::invoices::model::Invoice;"),
        (
            "invoices/adapters/postgres.rs",
            "use sqlx::PgPool; use crate::invoices::ports::Ledger;",
        ),
        (
            "invoices/http.rs",
            "use axum::Router; use crate::payments::public::Refund;",
        ),
        (
            "invoices.rs",
            "mod rules { use super::model::Invoice; } mod http { use axum::Router; }",
        ),
        ("invoices/rules.rs", "use crate::payments::public::Refund;"),
        ("invoices/rules.rs", "use crate::invoices::Invoice;"),
        ("domain/model.rs", "use crate::payments::public::Refund;"),
        ("invoices/approve/adapters/rules.rs", "use sqlx::PgPool;"),
        ("invoices/adapters/model.rs", "use sqlx::PgPool;"),
        ("invoices/http/rules.rs", "use axum::Router;"),
        (
            "invoices/approve.rs",
            "mod rules { use super::super::model::Invoice; }",
        ),
        (
            "invoices.rs",
            "mod approve { use super::model::Invoice; } mod model { pub struct Invoice; }",
        ),
    ] {
        let issues = architecture::inspect_source(source, path).unwrap();
        assert!(issues.is_empty(), "{path}: {issues:?}");
    }
}

#[test]
fn feature_use_cases_reject_effects_and_private_dependencies() {
    for (path, source, issue) in [
        (
            "invoices/model.rs",
            "use dioxus::prelude::*;",
            "portable-core-effect",
        ),
        (
            "invoices/rules.rs",
            "use axum::Router;",
            "portable-core-effect",
        ),
        (
            "invoices/domain/invoice.rs",
            "use sqlx::PgPool;",
            "portable-core-effect",
        ),
        (
            "receipts.rs",
            "mod model { use std::net::TcpStream; }",
            "portable-core-effect",
        ),
        (
            "invoices/approve.rs",
            "use super::postgres::Connection;",
            "inward-layer-violation",
        ),
        (
            "invoices/create/command.rs",
            "use crate::invoices::adapters::http;",
            "inward-layer-violation",
        ),
        (
            "invoices/queries/list.rs",
            "use sqlx::query;",
            "portable-core-effect",
        ),
        (
            "invoices/rules.rs",
            "use super::approve::run;",
            "inward-layer-violation",
        ),
        (
            "invoices/rules.rs",
            "use super::ports::Ledger;",
            "inward-layer-violation",
        ),
        (
            "invoices/ports.rs",
            "use crate::payments::rules::refund;",
            "feature-private-import",
        ),
        (
            "invoices/http.rs",
            "use super::super::payments::model;",
            "feature-private-import",
        ),
        (
            "invoices/postgres.rs",
            "use erpx_commercial_server::packages::model::Plan;",
            "owner-private-import",
        ),
        (
            "invoices/http.rs",
            "use erpx_server_finance::adapters::sql;",
            "owner-private-import",
        ),
        (
            "invoices/model.rs",
            "use super::approve;",
            "inward-layer-violation",
        ),
        (
            "invoices.rs",
            "mod rules { use super::approve; }",
            "inward-layer-violation",
        ),
        (
            "invoices/rules.rs",
            "use crate::invoices::approve;",
            "inward-layer-violation",
        ),
        (
            "invoices/http.rs",
            "use crate::payments::approve;",
            "feature-private-import",
        ),
        (
            "invoices/rules.rs",
            "use super::approve::adapters::postgres::Connection;",
            "inward-layer-violation",
        ),
        (
            "domain/model.rs",
            "use crate::adapters::sql::run;",
            "inward-layer-violation",
        ),
        (
            "invoices/rules.rs",
            "mod postgres { use sqlx::PgPool; }",
            "portable-core-effect",
        ),
        (
            "invoices/rules.rs",
            "mod http { use axum::Router; }",
            "portable-core-effect",
        ),
        (
            "invoices/model.rs",
            "mod jobs { use sqlx::PgPool; }",
            "portable-core-effect",
        ),
        (
            "invoices/rules.rs",
            "mod public { use axum::Router; }",
            "portable-core-effect",
        ),
        (
            "invoices/domain/invoice.rs",
            "mod http { use axum::Router; }",
            "portable-core-effect",
        ),
        (
            "domain/model.rs",
            "mod http { use axum::Router; }",
            "portable-core-effect",
        ),
    ] {
        let issues = architecture::inspect_source(source, path).unwrap();
        assert!(
            issues.iter().any(|found| found.starts_with(issue)),
            "{path}: {issues:?}"
        );
    }
}

#[test]
fn product_ui_feature_views_accept_owner_ports_and_pure_helpers() {
    for (path, source) in [
        (
            "finance/ui/src/invoices/void.rs",
            "use std::sync::Arc; use dioxus::prelude::*; use crate::port::{FinanceError, FinancePort, InvoiceDetail, Voided, command_key}; use super::{VoidPort, error_line}; use crate::invoices::model::Invoice; pub fn can_void(detail: &InvoiceDetail) -> bool { detail.version > 0 } fn view(port: Arc<dyn FinancePort>) {}",
        ),
        (
            "commercial/ui/src/plans/revise.rs",
            "use erpx_client::wire::command_key; use crate::port::{CatalogPlan, CatalogPort, CatalogWorkspace}; pub fn latest(plans: &[CatalogPlan], id: &str) -> Option<i64> { plans.iter().map(|plan| plan.revision).max() }",
        ),
        (
            "commercial/ui/src/port/http.rs",
            "use erpx_client::{Context, Transport}; use super::model::CatalogWorkspace; use super::traits::CatalogQuery; pub struct HttpCatalogPort<T: Transport> { transport: T } impl<T: Transport> HttpCatalogPort<T> { pub fn fetch(&self) {} }",
        ),
        (
            "finance/ui/src/port.rs",
            "use erpx_client::{Transport, TransportResponse}; pub struct HttpFinancePort<T: Transport> { transport: T } impl<T: Transport> HttpFinancePort<T> { pub fn get(&self) -> Result<TransportResponse, String> { self.transport.get(\"\", &[]) } }",
        ),
        (
            "apps/ui-dioxus/src/calendar.rs",
            "use erpx_client::{Context, Transport}; use crate::port::AppsPort; pub fn fetch_milestones<T: Transport>(transport: &T) {}",
        ),
        (
            "customer/ui/src/booking.rs",
            "use std::sync::Arc; use erpx_client::Transport; use crate::port::CustomerError; pub trait BookingPort {} pub struct HttpBookingPort<T: Transport> { transport: T } impl<T: Transport> HttpBookingPort<T> {} fn view(port: Arc<dyn BookingPort>) {}",
        ),
        (
            "finance/ui/src/screens.rs",
            "use std::sync::Arc; use dioxus::prelude::*; use crate::port::FinancePort; pub fn Screen(port: Arc<dyn FinancePort>) {}",
        ),
        (
            "commercial/ui/src/pages/catalog.rs",
            "use std::sync::Arc; use dioxus::prelude::*; use super::plan_revision::ReviseView; use crate::port::CatalogPort; pub fn Catalog(port: Arc<dyn CatalogPort>) {}",
        ),
        (
            "commercial/ui/src/plans/revise.rs",
            "use crate::port::CatalogPort; use erpx_finance_product_ui::public::Receipt; use erpx_platform_shared_server::public::BusinessError; use crate::payments::public::Refund;",
        ),
        (
            "marketing/ui-dioxus/src/asset_port.rs",
            "use erpx_client::Transport; pub struct HttpMarketingAssetPort<T: Transport> { transport: T }",
        ),
        (
            "finance/ui/src/invoices/void.rs",
            "fn f() { let _ = crate::port::PaymentListFilters::default(); }",
        ),
        (
            "finance/ui/src/invoices/void.rs",
            "fn f(kind: crate::port::PendingKind) -> bool { matches!(kind, crate::port::PendingKind::Upload) }",
        ),
        (
            "finance/ui/src/invoices/void.rs",
            "const CSS: &str = include_str!(\"void.css\");",
        ),
    ] {
        let issues = architecture::inspect_ui_source(source, path).unwrap();
        assert!(issues.is_empty(), "{path}: {issues:?}");
    }
}

#[test]
fn product_ui_views_reject_direct_transport_effects_and_private_imports() {
    for (path, source, issue) in [
        (
            "finance/ui/src/invoices/void.rs",
            "use reqwest::Client;",
            "ui-direct-effect",
        ),
        (
            "finance/ui/src/invoices/void.rs",
            "use std::net::TcpStream;",
            "ui-direct-effect",
        ),
        (
            "finance/ui/src/invoices/void.rs",
            "fn f() { let _ = std::fs::read(\"x\"); }",
            "ui-direct-effect",
        ),
        (
            "finance/ui/src/invoices/void.rs",
            "fn f() { let _ = env!(\"HOME\"); }",
            "ui-direct-effect",
        ),
        (
            "finance/ui/src/invoices/void.rs",
            "use erpx_client::Transport; fn view(transport: &dyn Transport) {}",
            "ui-direct-transport",
        ),
        (
            "finance/ui/src/invoices/void.rs",
            "fn view(port: crate::port::HttpFinancePort<()>) {}",
            "ui-direct-http-port",
        ),
        (
            "finance/ui/src/invoices/void.rs",
            "use crate::payments::model::Refund;",
            "ui-cross-feature-private",
        ),
        (
            "finance/ui/src/invoices/void.rs",
            "use crate::payments::model;",
            "ui-cross-feature-private",
        ),
        (
            "finance/ui/src/invoices/void.rs",
            "use crate::port::http::client;",
            "ui-adapter-private-import",
        ),
        (
            "finance/ui/src/invoices/void.rs",
            "use crate::port::http::private;",
            "ui-adapter-private-import",
        ),
        (
            "finance/ui/src/invoices/void.rs",
            "const SRC: &str = include_str!(\"void.rs\");",
            "ui-direct-effect",
        ),
        (
            "commercial/ui/src/plans/revise.rs",
            "use erpx_finance_product_ui::invoices::void::can_void;",
            "ui-cross-product-private",
        ),
        (
            "commercial/ui/src/plans/revise.rs",
            "use erpx_finance_server::invoices::model::Invoice;",
            "ui-cross-product-private",
        ),
        (
            "finance/ui/src/screens.rs",
            "use reqwest::Client;",
            "ui-direct-effect",
        ),
        (
            "commercial/ui-dioxus/src/plans/revise.rs",
            "use tokio::net::TcpStream;",
            "ui-direct-effect",
        ),
    ] {
        let issues = architecture::inspect_ui_source(source, path).unwrap();
        assert!(
            issues.iter().any(|found| found.starts_with(issue)),
            "{path}: {issues:?}"
        );
    }
}

#[test]
fn product_ui_crates_keep_views_on_owner_ports() {
    let workspace = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(3)
        .unwrap();
    let mut checked = 0;
    let mut issues = Vec::new();
    for entry in std::fs::read_dir(workspace.join("products")).unwrap() {
        let product = entry.unwrap().path();
        for layout in ["ui", "ui-dioxus"] {
            let ui = product.join(layout);
            if ui.join("src").is_dir() {
                checked += 1;
                issues.extend(architecture::inspect_ui_crate(&ui).unwrap());
            }
        }
    }
    issues.sort();
    assert!(checked >= 20, "expected product ui crates, found {checked}");
    assert!(issues.is_empty(), "{}", issues.join("\n"));
}

#[test]
fn application_jobs_accept_bare_self_and_reject_adapter_paths() {
    let issues = architecture::inspect_source(
        "pub struct Runner { done: bool } impl Runner { pub fn run(&self) -> bool { self.done } }",
        "application/jobs.rs",
    )
    .unwrap();
    assert!(issues.is_empty(), "application/jobs.rs: {issues:?}");
    for source in [
        "pub fn run() { crate::adapters::sql::run(); }",
        "use self::adapters::sql::run;",
        "pub fn run() { self::adapters::sql::run(); }",
    ] {
        let issues =
            architecture::inspect_source(source, "application/jobs.rs").unwrap();
        assert!(
            issues
                .iter()
                .any(|found| found.starts_with("inward-layer-violation")),
            "application/jobs.rs: {source}: {issues:?}"
        );
    }
}

#[test]
fn ui_typed_values_accept_port_same_feature_and_public_reject_cross_feature() {
    for source in [
        "fn f() { let _ = crate::port::PendingKind::Upload; }",
        "fn f() { let _ = crate::invoices::Invoice::default(); }",
        "fn f() { let _ = crate::payments::public::Refund::default(); }",
    ] {
        let issues =
            architecture::inspect_ui_source(source, "finance/ui/src/invoices/void.rs").unwrap();
        assert!(issues.is_empty(), "{source}: {issues:?}");
    }
    for (source, issue) in [
        (
            "fn f() { let _ = crate::payments::Refund::default(); }",
            "ui-cross-feature-private",
        ),
        (
            "fn f() { let _ = crate::payments::Refund::Other; }",
            "ui-cross-feature-private",
        ),
        (
            "fn f() { let _ = super::super::payments::Refund::default(); }",
            "ui-cross-feature-private",
        ),
        (
            "fn f() { let _ = crate::port::http::Client::default(); }",
            "ui-adapter-private-import",
        ),
    ] {
        let issues =
            architecture::inspect_ui_source(source, "finance/ui/src/invoices/void.rs").unwrap();
        assert!(
            issues.iter().any(|found| found.starts_with(issue)),
            "{source}: {issues:?}"
        );
    }
}

#[test]
fn ui_matches_macro_bodies_do_not_hide_paths_or_effects() {
    let issues = architecture::inspect_ui_source(
        "fn f(k: crate::port::PendingKind) -> bool { matches!(k, crate::port::PendingKind::Upload | crate::port::PendingKind::Download) }",
        "finance/ui/src/invoices/void.rs",
    )
    .unwrap();
    assert!(issues.is_empty(), "{issues:?}");
    for (source, issue) in [
        (
            "fn f(k: crate::port::PendingKind) -> bool { matches!(k, crate::payments::Refund::Other) }",
            "ui-cross-feature-private",
        ),
        (
            "fn f(k: u8) -> bool { matches!(k, 0 if std::fs::read(\"x\").is_ok()) }",
            "ui-direct-effect",
        ),
    ] {
        let issues =
            architecture::inspect_ui_source(source, "finance/ui/src/invoices/void.rs").unwrap();
        assert!(
            issues.iter().any(|found| found.starts_with(issue)),
            "{source}: {issues:?}"
        );
    }
}

#[test]
fn portable_matches_verify_scrutinee_guard_and_nested_macros() {
    for source in [
        "fn x(){matches!(std::fs::read(\"x\"), Ok(_));}",
        "fn x(){matches!(v, Some(_) if format!(\"{}\", std::env::var(\"X\")).is_empty());}",
        "fn x(){matches!(v, Some(_) if matches!(std::fs::read(\"x\"), Ok(_)));}",
        "fn x(){matches!();}",
    ] {
        assert!(
            !architecture::inspect_source(source, "domain/model.rs")
                .unwrap()
                .is_empty(),
            "accepted {source}"
        );
    }
    for source in [
        "fn x(){matches!(v, Some(_) if matches!(w, Some(_) | None));}",
        "fn x(){matches!(v, Some(ref inner) if inner.is_empty());}",
    ] {
        assert!(
            architecture::inspect_source(source, "domain/model.rs")
                .unwrap()
                .is_empty(),
            "rejected {source}"
        );
    }
}

#[test]
fn ui_same_directory_css_assets_are_the_only_style_includes() {
    for (path, source) in [
        (
            "finance/ui/src/invoices/view.rs",
            "const CSS: &str = include_str!(\"view.css\");",
        ),
        (
            "it/ui/src/screens.rs",
            "const CSS: &str = concat!(include_str!(\"it.css\"), include_str!(\"administration.css\"));",
        ),
        (
            "crm/ui/src/screens.rs",
            "const CSS: &str = concat!(include_str!(\"crm.css\"), \"body {}\");",
        ),
    ] {
        let issues = architecture::inspect_ui_source(source, path).unwrap();
        assert!(issues.is_empty(), "{path}: {issues:?}");
    }
    for (path, source) in [
        (
            "finance/ui/src/invoices/view.rs",
            "const CSS: &str = include_str!(\"../outside.css\");",
        ),
        (
            "finance/ui/src/invoices/view.rs",
            "const CSS: &str = include_str!(concat!(\"view\", \".rs\"));",
        ),
        (
            "crm/ui/src/screens.rs",
            "const CSS: &str = concat!(include_str!(\"crm.css\"), env!(\"X\"));",
        ),
        (
            "crm/ui/src/screens.rs",
            "const CSS: &str = concat!(include_str!(\"crm.css\"), include_str!(\"notes.txt\"));",
        ),
    ] {
        let issues = architecture::inspect_ui_source(source, path).unwrap();
        assert!(
            issues.iter().any(|found| found.starts_with("ui-direct-effect")),
            "{path}: {issues:?}"
        );
    }
}

#[test]
fn cfg_test_items_are_excluded_but_runtime_items_are_not() {
    for source in [
        "#[cfg(test)] fn helper() { let _ = std::fs::read(\"x\"); }",
        "#[cfg(all(test, feature = \"x\"))] fn helper() { let _ = std::env::var(\"X\"); }",
        "#[cfg(test)] mod tests { fn helper() { let _ = reqwest::Client::new(); } }",
    ] {
        let issues =
            architecture::inspect_ui_source(source, "finance/ui/src/invoices/void.rs").unwrap();
        assert!(issues.is_empty(), "{source}: {issues:?}");
    }
    assert!(
        architecture::inspect_source(
            "#[cfg(all(test, feature = \"x\"))] fn helper() { std::env::var(\"X\"); }",
            "domain/model.rs"
        )
        .unwrap()
        .is_empty()
    );
    for source in [
        "#[cfg(not(test))] fn helper() { let _ = std::fs::read(\"x\"); }",
        "#[cfg(test)] fn helper() { let _ = std::fs::read(\"x\"); } fn runtime() { let _ = std::fs::read(\"y\"); }",
    ] {
        let issues =
            architecture::inspect_ui_source(source, "finance/ui/src/invoices/void.rs").unwrap();
        assert!(
            issues.iter().any(|found| found.starts_with("ui-direct-effect")),
            "{source}: {issues:?}"
        );
    }
}

#[test]
fn ui_test_only_out_of_line_files_are_excluded_runtime_files_are_not() {
    let root = std::env::temp_dir().join(format!(
        "erpx-arch-ui-cfg-test-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&root);
    let test_only = root.join("testonly").join("ui").join("src");
    let runtime = root.join("runtime").join("ui").join("src");
    std::fs::create_dir_all(&test_only).unwrap();
    std::fs::create_dir_all(&runtime).unwrap();
    std::fs::write(
        test_only.join("lib.rs"),
        "#[cfg(test)]\n#[path = \"helper.rs\"]\nmod helper;\npub fn view() {}\n",
    )
    .unwrap();
    std::fs::write(
        test_only.join("helper.rs"),
        "pub fn f() { let _ = reqwest::Client::new(); }\n",
    )
    .unwrap();
    std::fs::write(runtime.join("lib.rs"), "mod runtime;\npub fn view() {}\n").unwrap();
    std::fs::write(
        runtime.join("runtime.rs"),
        "pub fn f() { let _ = reqwest::Client::new(); }\n",
    )
    .unwrap();
    let test_only_issues = architecture::inspect_ui_crate(&root.join("testonly").join("ui")).unwrap();
    let runtime_issues = architecture::inspect_ui_crate(&root.join("runtime").join("ui")).unwrap();
    let _ = std::fs::remove_dir_all(&root);
    assert!(test_only_issues.is_empty(), "{test_only_issues:?}");
    assert!(
        runtime_issues
            .iter()
            .any(|found| found.contains("ui-direct-effect")),
        "{runtime_issues:?}"
    );
}

#[test]
fn literal_time_format_and_public_json_value_are_pure_domain_inputs() {
    for source in [
        "fn x(){let _=time::macros::format_description!(\"[year]-[month]-[day]\");}",
        "use erpx_platform_runtime_server::public::http_support::serde_json::Value; pub struct Dto { pub value: Value }",
    ] {
        assert!(
            architecture::inspect_source(source, "domain/model.rs")
                .unwrap()
                .is_empty(),
            "rejected {source}"
        );
    }
    for source in [
        "fn x(){let _=time::macros::format_description!(env!(\"HOME\"));}",
        "fn x(){let _=time::macros::format_description!(\"[year]\", \"[month]\");}",
        "fn x(){let _=time::format_description!(\"[year]\");}",
        "fn x(){let _=mytime::macros::format_description!(\"[year]\");}",
        "use erpx_platform_runtime_server::public::http_support::HeaderMap;",
        "use axum::http::HeaderMap;",
        "use http::HeaderMap;",
        "fn x(r: sqlx::PgRow){}",
        "use erpx_platform_runtime_server::adapters::http_support::serde_json::Value;",
        "use erpx_platform_runtime_server::public_http::serde_json::Value;",
    ] {
        assert!(
            !architecture::inspect_source(source, "domain/model.rs")
                .unwrap()
                .is_empty(),
            "accepted {source}"
        );
    }
}

#[test]
fn public_json_io_functions_are_not_pure_domain_inputs() {
    let json = "erpx_platform_runtime_server::public::http_support::serde_json";
    for source in [
        format!("use {json}::from_reader;"),
        format!("use {json}::to_writer;"),
        format!("use {json}::to_writer_pretty;"),
        format!("use {json}::{{from_reader, to_writer, to_writer_pretty}};"),
        format!("use {json};"),
        format!("use {json}::self;"),
        format!("use {json}::{{self}};"),
        format!("use {json}::*;"),
        format!("use {json}::from_reader as read_json;"),
        format!("use {json}::to_writer as write_json;"),
        format!("use {json}::to_writer_pretty as write_json_pretty;"),
        format!("use {json} as platform_json;"),
        format!("use {json} as platform_json; fn x(){{let _=platform_json::to_writer(w,&v);}}"),
        format!("fn x(){{let _={json}::from_reader(r);}}"),
        format!("fn x(){{let _={json}::to_writer(w,&v);}}"),
        format!("fn x(){{let _={json}::to_writer_pretty(w,&v);}}"),
    ] {
        assert!(
            !architecture::inspect_source(&source, "domain/model.rs")
                .unwrap()
                .is_empty(),
            "accepted {source}"
        );
    }
}

#[test]
fn adapter_alias_declarations_legal_feature_calls_rejected() {
    for (path, source) in [
        (
            "pms/ui/src/booking/mod.rs",
            "pub use crate::port::HttpReservationChangePort;",
        ),
        (
            "it/ui/src/readiness.rs",
            "pub type HttpReadiness<T> = crate::port::HttpReadinessPort<T>;",
        ),
    ] {
        let issues = architecture::inspect_ui_source(source, path).unwrap();
        assert!(issues.is_empty(), "{path}: {issues:?}");
    }
    for (path, source) in [
        (
            "pms/ui/src/booking/mod.rs",
            "fn f() { let _ = HttpReservationChangePort::new(fake); }",
        ),
        (
            "pms/ui/src/booking/mod.rs",
            "fn f() { let _ = crate::port::HttpReservationChangePort::new(fake); }",
        ),
        (
            "it/ui/src/readiness.rs",
            "pub type HttpReadiness<T> = crate::port::HttpReadinessPort<T>; fn f() { let _ = HttpReadiness::new(fake); }",
        ),
        (
            "it/ui/src/readiness.rs",
            "fn f() { let _ = crate::port::HttpReadinessPort::new(fake); }",
        ),
    ] {
        let issues = architecture::inspect_ui_source(source, path).unwrap();
        assert!(
            issues
                .iter()
                .any(|found| found.starts_with("ui-direct-http-port")),
            "{path}: {issues:?}"
        );
    }
}

#[test]
fn http_alias_chains_and_use_bindings_flag_calls() {
    for source in [
        "pub type A<T> = B<T>; pub type B<T> = crate::port::HttpReadinessPort<T>; fn f() { let _ = A::new(fake); }",
        "pub type A<T> = B<T>; use crate::port::HttpReadinessPort as B; fn f() { let _ = A::new(fake); }",
        "pub type B<T> = crate::port::HttpReadinessPort<T>; pub type A<T> = B<T>; fn f() { let _ = A::new(fake); }",
    ] {
        let issues =
            architecture::inspect_ui_source(source, "it/ui/src/readiness.rs").unwrap();
        assert!(
            issues
                .iter()
                .any(|found| found.starts_with("ui-direct-http-port:A::new")),
            "{source}: {issues:?}"
        );
    }
    for (source, call) in [
        (
            "use crate::port::HttpReadinessPort as Renamed; fn f() { let _ = Renamed::new(fake); }",
            "ui-direct-http-port:Renamed::new",
        ),
        (
            "use crate::port::{HttpReadinessPort as Renamed}; fn f() { let _ = Renamed::new(fake); }",
            "ui-direct-http-port:Renamed::new",
        ),
        (
            "use crate::port::{HttpReadinessPort}; fn f() { let _ = HttpReadinessPort::new(fake); }",
            "ui-direct-http-port:HttpReadinessPort",
        ),
        (
            "use crate::port::HttpReadinessPort; fn f() { let _ = HttpReadinessPort::new(fake); }",
            "ui-direct-http-port:HttpReadinessPort",
        ),
    ] {
        let issues =
            architecture::inspect_ui_source(source, "it/ui/src/readiness.rs").unwrap();
        assert!(
            issues.iter().any(|found| found.starts_with(call)),
            "{source}: {issues:?}"
        );
    }
}
