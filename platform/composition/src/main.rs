//! Thin executable composition. Owner implementations never depend on this crate.
#[cfg(feature = "existing-business")]
use erpx_identity_access_server::public::{
    Argon2Passwords, FirstAdmin, PostgresFirstAdmin, SystemAccountClock,
    SystemAuthenticationSecrets,
};
#[cfg(feature = "existing-business")]
use erpx_platform_runtime_server::public::postgres::{
    DatabaseConfig, DatabasePool, LeasedDevelopmentDatabase, PoolLimits, connect_pool,
};
use erpx_platform_runtime_server::public::{
    EmbeddedMigrationInventory, inspect_migration, validate_foundation_address,
};
#[cfg(feature = "existing-business")]
use erpx_platform_shared_server::public::Clock;
#[cfg(feature = "existing-business")]
use std::sync::Arc;
#[cfg(feature = "existing-business")]
mod restore_revocations;
#[tokio::main]
async fn main() -> std::process::ExitCode {
    match run_cli(std::env::args().skip(1)).await {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            std::process::ExitCode::FAILURE
        }
    }
}
pub async fn run_cli(arguments: impl IntoIterator<Item = String>) -> Result<(), String> {
    let arguments: Vec<_> = arguments.into_iter().collect();
    erpx_platform_composition::module_assembly::validate_build().map_err(str::to_owned)?;
    #[cfg(feature = "existing-business")]
    if arguments
        .first()
        .is_some_and(|argument| argument == "first-admin")
    {
        return run_first_admin(&arguments).await;
    }
    #[cfg(feature = "existing-business")]
    if arguments
        .first()
        .is_some_and(|argument| argument == "restore-revocations")
    {
        return restore_revocations::run(&arguments).await;
    }
    match arguments.as_slice() {
        #[cfg(feature = "legal-document-worker")]
        [command, once, option, path]
            if command == "legal-worker"
                && once == "--once"
                && option == "--development-config" =>
        {
            let outcome =
                erpx_platform_composition::legal_worker_bootstrap::run_once_file(std::path::Path::new(path))
                    .await
                    .map_err(str::to_owned)?;
            println!("{}", outcome);
            Ok(())
        }
        #[cfg(feature = "legal-document-worker")]
        [command, once, option, path]
            if command == "legal-worker" && once == "--once" && option == "--runtime-config" =>
        {
            let outcome =
                erpx_platform_composition::legal_runtime_worker::run_once_file(std::path::Path::new(path), None)
                    .await
                    .map_err(str::to_owned)?;
            println!("{outcome}");
            Ok(())
        }
        #[cfg(feature = "legal-document-worker")]
        [command, once, option, path, holding_flag, holding]
            if command == "legal-worker"
                && once == "--once"
                && option == "--runtime-config"
                && holding_flag == "--holding" =>
        {
            let outcome = erpx_platform_composition::legal_runtime_worker::run_once_file(
                std::path::Path::new(path),
                Some(holding),
            )
            .await
            .map_err(str::to_owned)?;
            println!("{outcome}");
            Ok(())
        }
        #[cfg(feature = "legal-document-worker")]
        [command, loop_flag, option, path]
            if command == "legal-worker" && loop_flag == "--loop" && option == "--runtime-config" =>
        {
            erpx_platform_composition::legal_runtime_worker::run_loop_file(
                std::path::Path::new(path),
                shutdown(),
            )
            .await
            .map_err(str::to_owned)
        }
        #[cfg(feature = "legal-document-worker")]
        [command, once, option, path]
            if command == "legal-destruction-worker"
                && once == "--once"
                && option == "--runtime-config" =>
        {
            let outcome = erpx_platform_composition::legal_destruction_worker::run_once_file(
                std::path::Path::new(path),
                None,
            )
            .await
            .map_err(str::to_owned)?;
            println!("{outcome}");
            Ok(())
        }
        #[cfg(feature = "legal-document-worker")]
        [command, once, option, path, holding_flag, holding]
            if command == "legal-destruction-worker"
                && once == "--once"
                && option == "--runtime-config"
                && holding_flag == "--holding" =>
        {
            let outcome = erpx_platform_composition::legal_destruction_worker::run_once_file(
                std::path::Path::new(path),
                Some(holding),
            )
            .await
            .map_err(str::to_owned)?;
            println!("{outcome}");
            Ok(())
        }
        #[cfg(feature = "legal-document-worker")]
        [command, once, option, path, kind_flag, kind, company_flag, company, item_flag, item, destruction_flag, destruction, keys_flag, keys]
            if command == "legal-destruction-dispatch"
                && once == "--once"
                && option == "--runtime-config"
                && kind_flag == "--kind"
                && company_flag == "--company"
                && item_flag == "--item"
                && destruction_flag == "--destruction"
                && keys_flag == "--keys" =>
        {
            let keys: Vec<String> = if keys.is_empty() {
                Vec::new()
            } else {
                keys.split(',').map(str::to_owned).collect()
            };
            let outcome = erpx_platform_composition::legal_destruction_worker::dispatch_once_file(
                std::path::Path::new(path),
                None,
                kind,
                company,
                item,
                destruction,
                &keys,
            )
            .await
            .map_err(str::to_owned)?;
            println!("{outcome}");
            Ok(())
        }
        #[cfg(feature = "legal-document-worker")]
        [command, once, option, path, kind_flag, kind, company_flag, company, item_flag, item, destruction_flag, destruction, keys_flag, keys, holding_flag, holding]
            if command == "legal-destruction-dispatch"
                && once == "--once"
                && option == "--runtime-config"
                && kind_flag == "--kind"
                && company_flag == "--company"
                && item_flag == "--item"
                && destruction_flag == "--destruction"
                && keys_flag == "--keys"
                && holding_flag == "--holding" =>
        {
            let keys: Vec<String> = if keys.is_empty() {
                Vec::new()
            } else {
                keys.split(',').map(str::to_owned).collect()
            };
            let outcome = erpx_platform_composition::legal_destruction_worker::dispatch_once_file(
                std::path::Path::new(path),
                Some(holding),
                kind,
                company,
                item,
                destruction,
                &keys,
            )
            .await
            .map_err(str::to_owned)?;
            println!("{outcome}");
            Ok(())
        }
        #[cfg(feature = "private-field-api")]
        [command, option, path] if command == "local-api" && option == "--local-config" => {
            erpx_platform_composition::private_development_api::run_local_api_file(
                std::path::Path::new(path),
                shutdown(),
            )
            .await
            .map_err(str::to_owned)
        }
        #[cfg(feature = "private-field-api")]
        [command, option, path] if command == "private-api" && option == "--test-config" => {
            erpx_platform_composition::private_development_api::run_test_api_file(
                std::path::Path::new(path),
                shutdown(),
            )
            .await
            .map_err(str::to_owned)
        }
        #[cfg(feature = "private-development-api")]
        [command, option, path] if command == "private-api" && option == "--oasis-demo-staging-config" => {
            erpx_platform_composition::private_development_api::run_oasis_demo_staging_api_file(
                std::path::Path::new(path),
                shutdown(),
            ).await.map_err(str::to_owned)
        }
        #[cfg(feature = "private-field-api")]
        [command, option, path] if command == "private-api" && option == "--development-config" => {
            erpx_platform_composition::private_development_api::run_development_api_file(
                std::path::Path::new(path),
                shutdown(),
            )
            .await
            .map_err(str::to_owned)
        }
        #[cfg(feature = "private-development-api")]
        [command, option, path]
            if command == "pos-stripe-worker" && option == "--development-config" =>
        {
            erpx_platform_composition::private_development_api::run_pos_stripe_worker_file(
                std::path::Path::new(path),
                shutdown(),
            )
            .await
            .map_err(str::to_owned)
        }
        #[cfg(feature = "private-field-api")]
        [command, once, option, path]
            if command == "support-sla-drain"
                && once == "--once"
                && option == "--development-config" =>
        {
            let outcome =
                erpx_platform_composition::private_development_api::run_support_sla_drain_file(
                    std::path::Path::new(path),
                )
                .await
                .map_err(str::to_owned)?;
            println!("{outcome}");
            Ok(())
        }
        #[cfg(feature = "production-api")]
        [command, option, path]
            if command == "production-api" && option == "--production-config" =>
        {
            erpx_platform_composition::private_development_api::run_production_api_file(
                std::path::Path::new(path),
                shutdown(),
            )
            .await
            .map_err(str::to_owned)
        }
        #[cfg(feature = "production-api")]
        [command, option, path]
            if command == "production-worker" && option == "--production-config" =>
        {
            erpx_platform_composition::private_development_api::run_production_workers_file(
                std::path::Path::new(path),
                shutdown(),
            )
            .await
            .map_err(str::to_owned)
        }
        #[cfg(all(feature = "files-scan-worker", feature = "private-field-api"))]
        [command, option, path]
            if command == "field-files-worker" && option == "--development-config" =>
        {
            erpx_platform_composition::private_development_api::run_field_files_worker_file(
                std::path::Path::new(path),
                shutdown(),
            )
            .await
            .map_err(str::to_owned)
        }
        #[cfg(feature = "private-field-api")]
        [command, option, path]
            if command == "field-dependency-worker" && option == "--development-config" =>
        {
            erpx_platform_composition::private_development_api::run_field_dependency_worker_file(
                std::path::Path::new(path),
                shutdown(),
            )
            .await
            .map_err(str::to_owned)
        }
        #[cfg(feature = "private-field-api")]
        [command, option, path, holding_flag, holding, event_flag, event, at_flag, at, reason_flag, reason]
            if command == "field-dependency-retry" && option == "--development-config"
                && holding_flag == "--holding" && event_flag == "--event"
                && at_flag == "--dead-letter-at" && reason_flag == "--reason" =>
        {
            let at=at.parse::<i64>().map_err(|_|"FIELD_RETRY_TIME_INVALID".to_owned())?;
            erpx_platform_composition::private_development_api::retry_field_dependency_worker_file(
                std::path::Path::new(path),holding,event,at,reason,
            ).await.map_err(str::to_owned)
        }
        #[cfg(feature = "private-field-api")]
        [command, option, path]
            if command == "position-move-worker" && option == "--development-config" =>
        {
            erpx_platform_composition::private_development_api::run_position_move_worker_file(
                std::path::Path::new(path),
                shutdown(),
            )
            .await
            .map_err(str::to_owned)
        }
        #[cfg(feature = "private-field-api")]
        [command, option, path]
            if command == "people-lifecycle-worker" && option == "--development-config" =>
        {
            erpx_platform_composition::private_development_api::run_people_lifecycle_worker_file(
                std::path::Path::new(path),
                shutdown(),
            )
            .await
            .map_err(str::to_owned)
        }
        #[cfg(feature = "private-field-api")]
        [command, option, path]
            if command == "routine-occurrence-worker" && option == "--development-config" =>
        {
            erpx_platform_composition::private_development_api::run_routine_occurrence_worker_file(
                std::path::Path::new(path),
                shutdown(),
            )
            .await
            .map_err(str::to_owned)
        }
        #[cfg(feature = "private-field-api")]
        [command, option, path]
            if command == "workflow-projection-worker" && option == "--development-config" =>
        {
            erpx_platform_composition::private_development_api::run_workflow_projection_worker_file(
                std::path::Path::new(path),
                shutdown(),
            )
            .await
            .map_err(str::to_owned)
        }
        #[cfg(feature = "private-field-api")]
        [command, option, path]
            if command == "service-count-worker" && option == "--development-config" =>
        {
            erpx_platform_composition::private_development_api::run_service_count_worker_file(
                std::path::Path::new(path),
                shutdown(),
            )
            .await
            .map_err(str::to_owned)
        }
        #[cfg(feature = "private-field-api")]
        [command, once, option, path]
            if command == "jobs"
                && once == "--once"
                && option == "--database-manifest" =>
        {
            let outcome =
                erpx_platform_composition::jobs::run_once_file(std::path::Path::new(path)).await?;
            println!("{outcome}");
            Ok(())
        }
        #[cfg(feature = "private-field-api")]
        [command, loop_flag, option, path]
            if command == "jobs" && loop_flag == "--loop" && option == "--database-manifest" =>
        {
            erpx_platform_composition::jobs::run_loop_file(
                std::path::Path::new(path),
                shutdown(),
            )
            .await
            .map_err(str::to_owned)
        }
        #[cfg(feature = "existing-business")]
        [command, once, option, path]
            if command == "beta-webhook-legacy-worker"
                && once == "--once"
                && option == "--database-manifest" =>
        {
            let outcome =
                erpx_platform_composition::beta_webhook::run_once_file(std::path::Path::new(path))
                    .await?;
            println!("{outcome}");
            Ok(())
        }
        #[cfg(feature = "existing-business")]
        [command, once, option, path, holding_flag, holding]
            if command == "customer-portal-invitation-worker"
                && once == "--once"
                && option == "--database-manifest"
                && holding_flag == "--holding" =>
        {
            let outcome = erpx_platform_composition::customer_portal_invitation_worker::run_once_file(
                std::path::Path::new(path),
                holding,
            )
            .await?;
            println!("{outcome}");
            Ok(())
        }
        #[cfg(feature = "existing-business")]
        [command, once, option, path, holding_flag, holding]
            if command == "position-gpo-worker"
                && once == "--once"
                && option == "--database-manifest"
                && holding_flag == "--holding" =>
        {
            let outcome = erpx_platform_composition::position_gpo_worker::run_once_file(
                std::path::Path::new(path),
                holding,
            )
            .await?;
            println!("{outcome}");
            Ok(())
        }
        #[cfg(feature = "existing-business")]
        [command, once, option, path, holding_flag, holding]
            if command == "pos-stripe-worker"
                && once == "--once"
                && option == "--database-manifest"
                && holding_flag == "--holding" =>
        {
            let outcome = erpx_platform_composition::pos_stripe_worker::run_once_file(
                std::path::Path::new(path),
                holding,
            )
            .await?;
            println!("{outcome}");
            Ok(())
        }
        #[cfg(feature = "existing-business")]
        [command, once, option, path, company_flag, company]
            if command == "user-management-worker"
                && once == "--once"
                && option == "--database-manifest"
                && company_flag == "--company" =>
        {
            let outcome = erpx_platform_composition::user_management_worker::run_once_file(
                std::path::Path::new(path),
                company,
            )
            .await?;
            println!("{outcome}");
            Ok(())
        }
        #[cfg(feature = "position-gpo-connector")]
        [command, once, option, path, company_flag, company]
            if command == "directory-operation-worker"
                && once == "--once"
                && option == "--database-manifest"
                && company_flag == "--company" =>
        {
            let outcome = erpx_platform_composition::directory_operation_worker::run_once_file(
                std::path::Path::new(path),
                company,
            )
            .await?;
            println!("{outcome}");
            Ok(())
        }
        #[cfg(feature = "existing-business")]
        [command, once, option, path, holding_flag, holding]
            if command == "sales-notification-worker"
                && once == "--once"
                && option == "--database-manifest"
                && holding_flag == "--holding" =>
        {
            let outcome = erpx_platform_composition::sales_notification_worker::run_once_file(
                std::path::Path::new(path),
                holding,
            )
            .await?;
            println!("{outcome}");
            Ok(())
        }
        #[cfg(feature = "existing-business")]
        [command, once, option, notification_id, manifest_flag, path]
            if command == "sales-notification-worker"
                && once == "--once"
                && option == "--notification"
                && manifest_flag == "--database-manifest" =>
        {
            let outcome = erpx_platform_composition::sales_notification_worker::run_once_notification_file(
                std::path::Path::new(path),
                notification_id,
            )
            .await?;
            println!("{outcome}");
            Ok(())
        }
        #[cfg(feature = "existing-business")]
        [command, once, option, path, holding_flag, holding]
            if command == "request-ai-drain-worker"
                && once == "--once"
                && option == "--database-manifest"
                && holding_flag == "--holding" =>
        {
            let outcome =
                erpx_platform_composition::records_request_ai::worker::run_once_file(
                    std::path::Path::new(path),
                    holding,
                    None,
                )
                .await?;
            println!("{outcome}");
            Ok(())
        }
        #[cfg(feature = "existing-business")]
        [command, once, option, path, holding_flag, holding, request_flag, request]
            if command == "request-ai-drain-worker"
                && once == "--once"
                && option == "--database-manifest"
                && holding_flag == "--holding"
                && request_flag == "--request" =>
        {
            let outcome =
                erpx_platform_composition::records_request_ai::worker::run_once_file(
                    std::path::Path::new(path),
                    holding,
                    Some(request),
                )
                .await?;
            println!("{outcome}");
            Ok(())
        }
        #[cfg(feature = "existing-business")]
        [command, once, option, path, holding_flag, holding]
            if command == "executive-generation-worker"
                && once == "--once"
                && option == "--database-manifest"
                && holding_flag == "--holding" =>
        {
            let outcome =
                erpx_platform_composition::executive_generation_worker::run_once_file(
                    std::path::Path::new(path),
                    holding,
                )
                .await?;
            println!("{outcome}");
            Ok(())
        }
        [command] if command == "owners" => {
            let (inventory, readiness) = inspect_migration(&EmbeddedMigrationInventory)?;
            println!(
                "{}",
                serde_json::to_string_pretty(
                    &serde_json::json!({"inventory":inventory,"readiness":readiness})
                )
                .map_err(|_| "RUST_INVENTORY_ENCODING_FAILED")?
            );
            Ok(())
        }
        [command, option, address] if command == "api" && option == "--listen" => {
            let address = validate_foundation_address(address)?;
            let router = erpx_platform_composition::module_assembly::assemble().map_err(str::to_owned)?;
            let listener = tokio::net::TcpListener::bind(address)
                .await
                .map_err(|_| "RUST_FOUNDATION_LISTEN_FAILED")?;
            eprintln!("Rust foundation listening on {address}; readiness remains unavailable.");
            axum::serve(listener, router)
                .with_graceful_shutdown(shutdown())
                .await
                .map_err(|_| "RUST_FOUNDATION_HTTP_FAILED".to_owned())
        }
        _ => Err(cli_usage()),
    }
}

fn cli_usage() -> String {
    let mut usage = String::from(
        "Usage: erpx-server owners | erpx-server api --listen 127.0.0.1:<disposable-port>",
    );
    if cfg!(feature = "legal-document-worker") {
        usage.push_str(" | erpx-server legal-worker --once --development-config /absolute/private.json | erpx-server legal-worker --once --runtime-config /absolute/private.json [--holding h001] | erpx-server legal-worker --loop --runtime-config /absolute/private.json | erpx-server legal-destruction-worker --once --runtime-config /absolute/private.json [--holding h001] | erpx-server legal-destruction-dispatch --once --runtime-config /absolute/private.json --kind <kind> --company <company> --item <item> --destruction <destruction> --keys <k1,k2> [--holding h001]");
    }
    if cfg!(feature = "private-field-api") {
        usage.push_str(
            " | erpx-server private-api --development-config /absolute/private.json | erpx-server private-api --test-config /absolute/private.json | erpx-server support-sla-drain --once --development-config /absolute/private.json | erpx-server jobs --once --database-manifest /absolute/databases-jobs.json | erpx-server jobs --loop --database-manifest /absolute/databases-jobs.json | erpx-server local-api --local-config /absolute/private.json",
        );
    }
    if cfg!(feature = "existing-business") {
        usage.push_str(
            " | erpx-server sales-notification-worker --once --database-manifest /absolute/databases-jobs.json --holding h001 | erpx-server sales-notification-worker --once --notification <id> --database-manifest /absolute/databases-jobs.json | erpx-server customer-portal-invitation-worker --once --database-manifest /absolute/databases-jobs.json --holding h001 | erpx-server position-gpo-worker --once --database-manifest /absolute/databases-jobs.json --holding h001 | erpx-server user-management-worker --once --database-manifest /absolute/databases-jobs.json --company c001 | erpx-server request-ai-drain-worker --once --database-manifest /absolute/databases-jobs.json --holding h001 [--request <id>] | erpx-server executive-generation-worker --once --database-manifest /absolute/databases-jobs.json --holding h001",
        );
    }
    if cfg!(feature = "existing-business") {
        usage.push_str(
            " | erpx-server restore-revocations [--verify|--apply] --config /absolute/private.json | erpx-server first-admin --development-config /absolute/private.json --email <addr> --name <name>",
        );
        if cfg!(feature = "private-field-api") {
            usage.push_str(
                " | erpx-server first-admin --local-config /absolute/private.json --email <addr> --name <name>",
            );
        }
    }
    if cfg!(feature = "production-api") {
        usage.push_str(
            " | erpx-server production-api --production-config /absolute/private.json | erpx-server production-worker --production-config /absolute/private.json",
        );
    }
    usage
}

async fn shutdown() {
    #[cfg(unix)]
    {
        let Ok(mut terminate) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        else {
            let _ = tokio::signal::ctrl_c().await;
            return;
        };
        tokio::select! { _ = tokio::signal::ctrl_c() => {}, _ = terminate.recv() => {} }
    }
    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
    }
}
#[cfg(feature = "existing-business")]
#[cfg_attr(not(feature = "private-field-api"), allow(dead_code))]
#[derive(Debug)]
enum FirstAdminConfig {
    Development(std::path::PathBuf),
    Local(std::path::PathBuf),
}
#[cfg(feature = "existing-business")]
fn valid_value(value: &str) -> bool {
    !value.trim().is_empty() && !value.starts_with("--")
}
#[cfg(feature = "existing-business")]
fn parse_first_admin(
    arguments: &[String],
) -> Result<Option<(FirstAdminConfig, String, String)>, String> {
    if arguments
        .first()
        .is_none_or(|argument| argument != "first-admin")
    {
        return Ok(None);
    }
    let invalid = cli_usage();
    let (config, email, name) = match arguments {
        [_, flag, path, email_flag, email, name_flag, name]
            if email_flag.as_str() == "--email"
                && name_flag.as_str() == "--name"
                && valid_value(path)
                && valid_value(email)
                && valid_value(name) =>
        {
            let config = match flag.as_str() {
                "--development-config" => {
                    FirstAdminConfig::Development(std::path::PathBuf::from(path.as_str()))
                }
                "--local-config" => {
                    FirstAdminConfig::Local(std::path::PathBuf::from(path.as_str()))
                }
                _ => return Err(invalid),
            };
            (config, email.clone(), name.clone())
        }
        _ => return Err(invalid),
    };
    Ok(Some((config, email, name)))
}
#[cfg(feature = "existing-business")]
async fn run_first_admin(arguments: &[String]) -> Result<(), String> {
    let Some((config, email, name)) = parse_first_admin(arguments)? else {
        return Err(cli_usage());
    };
    match config {
        FirstAdminConfig::Development(path) => run_first_admin_file(&path, &email, &name).await,
        #[cfg(feature = "private-field-api")]
        FirstAdminConfig::Local(path) => run_first_admin_local(&path, &email, &name).await,
        #[cfg(not(feature = "private-field-api"))]
        FirstAdminConfig::Local(_) => Err(cli_usage()),
    }
}
#[cfg(all(feature = "existing-business", feature = "private-field-api"))]
async fn run_first_admin_local(
    path: &std::path::Path,
    email: &str,
    name: &str,
) -> Result<(), String> {
    let created = erpx_platform_composition::private_development_api::run_first_admin_local_file(
        path, email, name,
    )
    .await?;
    println!(
        "{}",
        serde_json::json!({"user_id": created.user_id, "assignment_id": created.assignment_id})
    );
    Ok(())
}
#[cfg(feature = "existing-business")]
async fn run_first_admin_file(
    path: &std::path::Path,
    email: &str,
    name: &str,
) -> Result<(), String> {
    let password = std::env::var("ERPX_FIRST_ADMIN_PASSWORD")
        .map_err(|_| "FIRST_ADMIN_PASSWORD_REQUIRED".to_owned())?;
    if password.is_empty() {
        return Err("FIRST_ADMIN_PASSWORD_REQUIRED".to_owned());
    }
    let json = first_admin_config_text(path)?;
    let document: serde_json::Value =
        serde_json::from_str(&json).map_err(|_| "PRIVATE_API_CONFIGURATION_INVALID".to_owned())?;
    let mode = document
        .get("mode")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| "PRIVATE_API_CONFIGURATION_INVALID".to_owned())?;
    #[cfg(feature = "private-field-api")]
    match mode {
        "development" => {
            let _ = erpx_platform_composition::private_development_api::DevelopmentApiConfiguration::from_file(path)
                .map_err(str::to_owned)?;
        }
        "test" => {
            let _ = erpx_platform_composition::private_development_api::DevelopmentApiConfiguration::from_test_file(path)
                .map_err(str::to_owned)?;
        }
        _ => {}
    }
    let environment = match (
        mode,
        document
            .get("environment")
            .and_then(serde_json::Value::as_str),
    ) {
        ("development", None | Some("development")) => "development",
        ("test", Some("development")) => "development",
        _ => return Err("PRIVATE_API_ENVIRONMENT_INVALID".to_owned()),
    };
    let workers = document
        .get("passwordWorkers")
        .and_then(serde_json::Value::as_u64)
        .ok_or_else(|| "PRIVATE_API_CONFIGURATION_INVALID".to_owned())?;
    let workers =
        usize::try_from(workers).map_err(|_| "PRIVATE_API_CONFIGURATION_INVALID".to_owned())?;
    if !(1..=8).contains(&workers) {
        return Err("PRIVATE_API_CONFIGURATION_INVALID".to_owned());
    }
    let control = document
        .get("control")
        .ok_or_else(|| "PRIVATE_API_CONFIGURATION_INVALID".to_owned())?;
    let url = control
        .get("url")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| "PRIVATE_API_CONFIGURATION_INVALID".to_owned())?;
    let lease_token = control
        .get("leaseToken")
        .and_then(serde_json::Value::as_str);
    let direct = control
        .get("direct")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);
    let browser = control
        .get("browser")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);
    let limits = PoolLimits {
        max_connections: 3,
        acquire_timeout: std::time::Duration::from_secs(5),
    };
    let pool = match mode {
        "test" => {
            if lease_token.is_some() || direct || browser || !first_admin_test_control(url) {
                return Err("EXACT_TEST_DATABASE_REQUIRED".to_owned());
            }
            first_admin_durable_pool(url, limits, "EXACT_TEST_DATABASE_REQUIRED").await?
        }
        "development" if browser => {
            if direct || lease_token.is_some() {
                return Err("DEVELOPMENT_DATABASE_SELECTION_CONFLICT".to_owned());
            }
            if !first_admin_browser_control(url)? {
                return Err("EXACT_BROWSER_DATABASE_REQUIRED".to_owned());
            }
            first_admin_durable_pool(url, limits, "EXACT_BROWSER_DATABASE_REQUIRED").await?
        }
        "development" if direct => {
            if lease_token.is_some() {
                return Err("DEVELOPMENT_DATABASE_SELECTION_CONFLICT".to_owned());
            }
            if !first_admin_direct_control(url) {
                return Err("EXACT_DEVELOPMENT_DATABASE_REQUIRED".to_owned());
            }
            first_admin_durable_pool(url, limits, "EXACT_DEVELOPMENT_DATABASE_REQUIRED").await?
        }
        "development" => {
            let token =
                lease_token.ok_or_else(|| "EXACT_LEASED_API_DATABASE_REQUIRED".to_owned())?;
            LeasedDevelopmentDatabase::parse(url, token)
                .map_err(|_| "EXACT_LEASED_API_DATABASE_REQUIRED".to_owned())?
                .connect(limits)
                .await
                .map_err(|_| "PRIVATE_API_DATABASE_UNAVAILABLE".to_owned())?
        }
        "production" => return Err("EXPLICIT_PRIVATE_PRODUCTION_API_REQUIRED".to_owned()),
        _ => return Err("EXPLICIT_LEASED_DEVELOPMENT_API_REQUIRED".to_owned()),
    };
    let clock: Arc<dyn Clock + Send + Sync> = Arc::new(SystemAccountClock);
    let passwords = Arc::new(Argon2Passwords::new(workers).map_err(|error| error.code.to_owned())?);
    let repository = Arc::new(
        PostgresFirstAdmin::from_control_database(
            pool.clone(),
            environment.to_owned(),
            clock.clone(),
        )
        .map_err(|error| error.code.to_owned())?,
    );
    let first_admin = FirstAdmin::new(
        repository,
        passwords,
        Arc::new(SystemAuthenticationSecrets),
        clock,
    );
    let created = first_admin
        .create(name.to_owned(), email, password)
        .await
        .map_err(|error| error.code.to_owned())?;
    println!(
        "{}",
        serde_json::json!({"user_id": created.user_id, "assignment_id": created.assignment_id})
    );
    pool.close().await;
    Ok(())
}
#[cfg(feature = "existing-business")]
fn first_admin_config_text(path: &std::path::Path) -> Result<String, String> {
    use std::io::Read;
    if !path.is_absolute() {
        return Err("PRIVATE_ABSOLUTE_API_CONFIGURATION_REQUIRED".to_owned());
    }
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(nix::fcntl::OFlag::O_NOFOLLOW.bits());
    }
    let file = options
        .open(path)
        .map_err(|_| "PRIVATE_API_CONFIGURATION_REQUIRED".to_owned())?;
    let meta = file
        .metadata()
        .map_err(|_| "PRIVATE_API_CONFIGURATION_REQUIRED".to_owned())?;
    if !meta.is_file() || meta.len() > 32 * 1024 {
        return Err("PRIVATE_API_CONFIGURATION_REQUIRED".to_owned());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if meta.permissions().mode() & 0o077 != 0 {
            return Err("PRIVATE_API_CONFIGURATION_REQUIRED".to_owned());
        }
    }
    let mut json = String::new();
    file.take(32 * 1024 + 1)
        .read_to_string(&mut json)
        .map_err(|_| "PRIVATE_API_CONFIGURATION_INVALID".to_owned())?;
    Ok(json)
}
#[cfg(feature = "existing-business")]
async fn first_admin_durable_pool(
    url: &str,
    limits: PoolLimits,
    invalid_code: &str,
) -> Result<DatabasePool, String> {
    let configuration = DatabaseConfig::from_url(url).map_err(|_| invalid_code.to_owned())?;
    connect_pool(&configuration, limits)
        .await
        .map_err(|_| "PRIVATE_API_DATABASE_UNAVAILABLE".to_owned())
}
#[cfg(feature = "existing-business")]
fn first_admin_endpoint(url: &str, user: &str) -> Option<url::Url> {
    let endpoint = url::Url::parse(url).ok()?;
    if !matches!(endpoint.scheme(), "postgres" | "postgresql")
        || endpoint.host_str() != Some("127.0.0.1")
        || endpoint.port() != Some(5432)
        || endpoint.username() != user
        || endpoint.password().is_none_or(str::is_empty)
        || endpoint.query().is_some()
        || endpoint.fragment().is_some()
    {
        return None;
    }
    Some(endpoint)
}
#[cfg(feature = "existing-business")]
fn first_admin_test_control(url: &str) -> bool {
    let Some(endpoint) = first_admin_endpoint(url, "erpx_test_admin") else {
        return false;
    };
    let database = endpoint.path().trim_matches('/');
    let Some(rest) = database.strip_prefix("erpx_test_") else {
        return false;
    };
    let Some((token, slot)) = rest.split_once('_') else {
        return false;
    };
    token.len() == 10 && token.bytes().all(|byte| byte.is_ascii_hexdigit()) && slot == "control_db"
}
#[cfg(feature = "existing-business")]
fn first_admin_direct_control(url: &str) -> bool {
    let Ok(endpoint) = url::Url::parse(url) else {
        return false;
    };
    let database = endpoint.path().trim_matches('/');
    let role = endpoint.username();
    let role_allowed = role == format!("{database}_app")
        || (database.ends_with("_read") && role == format!("{database}_jobs"));
    let exact_database = matches!(
        database,
        "erpx_dev_control"
            | "erpx_dev_control_read"
            | "erpx_dev_h001_write"
            | "erpx_dev_h001_read"
            | "erpx_dev_h002_write"
            | "erpx_dev_h002_read"
            | "erpx_dev_h003_write"
            | "erpx_dev_h003_read"
            | "erpx_dev_h004_write"
            | "erpx_dev_h004_read"
    );
    matches!(endpoint.scheme(), "postgres" | "postgresql")
        && endpoint.host_str() == Some("127.0.0.1")
        && endpoint.port() == Some(5432)
        && role_allowed
        && !endpoint.password().is_none_or(str::is_empty)
        && exact_database
        && endpoint.query().is_none()
        && endpoint.fragment().is_none()
}
#[cfg(feature = "existing-business")]
fn first_admin_browser_control(url: &str) -> Result<bool, String> {
    let run = std::env::var("ERPX_BROWSER_SIMULATION_RUN_ID")
        .map_err(|_| "EXACT_BROWSER_DATABASE_RUN_REQUIRED".to_owned())?;
    if run.len() != 12
        || !run
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
    {
        return Err("EXACT_BROWSER_DATABASE_RUN_REQUIRED".to_owned());
    }
    let Some(endpoint) = first_admin_endpoint(url, "erpx_test_admin") else {
        return Ok(false);
    };
    Ok(endpoint.path().trim_matches('/') == format!("erpx_browser_{run}_control_db"))
}
#[cfg(all(test, feature = "existing-business"))]
mod tests {
    use super::*;

    fn args(values: &[&str]) -> Vec<String> {
        values.iter().copied().map(str::to_owned).collect()
    }

    #[test]
    fn parses_development_first_admin() {
        let parsed = parse_first_admin(&args(&[
            "first-admin",
            "--development-config",
            "/absolute/development.json",
            "--email",
            "admin@example.com",
            "--name",
            "Admin",
        ]))
        .expect("development first-admin")
        .expect("first-admin invocation");
        let FirstAdminConfig::Development(path) = parsed.0 else {
            panic!("development config");
        };
        assert_eq!(path, std::path::PathBuf::from("/absolute/development.json"));
        assert_eq!(parsed.1, "admin@example.com");
        assert_eq!(parsed.2, "Admin");
    }

    #[cfg(feature = "private-field-api")]
    #[test]
    fn parses_local_first_admin() {
        let parsed = parse_first_admin(&args(&[
            "first-admin",
            "--local-config",
            "/absolute/local.json",
            "--email",
            "admin@example.com",
            "--name",
            "Admin",
        ]))
        .expect("local first-admin")
        .expect("first-admin invocation");
        let FirstAdminConfig::Local(path) = parsed.0 else {
            panic!("local config");
        };
        assert_eq!(path, std::path::PathBuf::from("/absolute/local.json"));
        assert_eq!(parsed.1, "admin@example.com");
        assert_eq!(parsed.2, "Admin");
    }

    #[test]
    fn ignores_other_commands() {
        assert!(
            parse_first_admin(&args(&["owners"]))
                .expect("other command")
                .is_none()
        );
        assert!(
            parse_first_admin(&args(&[]))
                .expect("empty arguments")
                .is_none()
        );
    }

    #[test]
    fn invalid_first_admin_fails_with_usage() {
        let error = parse_first_admin(&args(&["first-admin"])).expect_err("invalid invocation");
        assert_eq!(error, cli_usage());
    }

    #[test]
    fn rejects_both_configs() {
        let result = parse_first_admin(&args(&[
            "first-admin",
            "--development-config",
            "/absolute/development.json",
            "--local-config",
            "/absolute/local.json",
            "--email",
            "admin@example.com",
            "--name",
            "Admin",
        ]));
        assert_eq!(result.expect_err("both configs"), cli_usage());
    }

    #[test]
    fn rejects_malformed_first_admin() {
        let cases: [&[&str]; 8] = [
            &[
                "first-admin",
                "--development-config",
                "/absolute/development.json",
                "--email",
                "admin@example.com",
            ],
            &[
                "first-admin",
                "--local-config",
                "/absolute/local.json",
                "--local-config",
                "/absolute/local.json",
                "--email",
                "admin@example.com",
                "--name",
                "Admin",
            ],
            &[
                "first-admin",
                "--production-config",
                "/absolute/production.json",
                "--email",
                "admin@example.com",
                "--name",
                "Admin",
            ],
            &[
                "first-admin",
                "--development-config",
                "/absolute/development.json",
                "--email",
                "--name",
                "--name",
                "Admin",
            ],
            &[
                "first-admin",
                "--development-config",
                "/absolute/development.json",
                "--email",
                "",
                "--name",
                "Admin",
            ],
            &[
                "first-admin",
                "--development-config",
                "/absolute/development.json",
                "--email",
                "admin@example.com",
                "--name",
                "  ",
            ],
            &[
                "first-admin",
                "--email",
                "admin@example.com",
                "--development-config",
                "/absolute/development.json",
                "--name",
                "Admin",
            ],
            &[
                "first-admin",
                "--development-config",
                "/absolute/development.json",
                "--email",
                "admin@example.com",
                "--name",
                "Admin",
                "extra",
            ],
        ];
        for case in cases {
            assert_eq!(
                parse_first_admin(&args(case)).expect_err("malformed invocation"),
                cli_usage()
            );
        }
    }

    #[test]
    fn usage_lists_development_first_admin_without_password() {
        let usage = cli_usage();
        assert!(usage.contains("first-admin --development-config"));
        assert!(!usage.to_lowercase().contains("password"));
    }

    #[cfg(feature = "private-field-api")]
    #[test]
    fn usage_lists_local_first_admin() {
        assert!(cli_usage().contains("first-admin --local-config"));
    }
}
