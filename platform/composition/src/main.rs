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
mod product_service;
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
    #[cfg(feature = "existing-business")]
    if arguments
        .first()
        .is_some_and(|argument| argument == "product-api")
    {
        return product_service::run(&arguments).await;
    }
    #[cfg(feature = "existing-business")]
    if arguments
        .first()
        .is_some_and(|argument| argument == "product-install")
    {
        return product_service::run_install(&arguments).await;
    }
    #[cfg(feature = "existing-business")]
    if arguments
        .first()
        .is_some_and(|argument| argument == "product-rollback")
    {
        return product_service::run_rollback(&arguments).await;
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
            if command == "provisioning-worker"
                && once == "--once"
                && option == "--database-manifest"
                && holding_flag == "--holding" =>
        {
            let outcome = erpx_platform_composition::provisioning_worker::run_once_file(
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
    if cfg!(feature = "existing-business") {
        usage.push_str(
            " | erpx-server product-api --product <product-id> --manifest /absolute/manifest.json --package /absolute/package.bin --trust /absolute/trust.json --listen 127.0.0.1:<disposable-port> [--database-manifest /absolute/databases.json --holding <slot> --company <company>] | erpx-server product-install --product <product-id> --manifest /absolute/manifest.json --package /absolute/package.bin --trust /absolute/trust.json --database-manifest /absolute/databases.json --holding <slot> --company <company> --registry /absolute/registry.json --command-id <command-id> [--host-major <n>] | erpx-server product-rollback --product <product-id> --trust /absolute/trust.json --database-manifest /absolute/databases.json --holding <slot> --company <company> --registry /absolute/registry.json --command-id <command-id>",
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
            first_admin_leased(url, token)?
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
fn first_admin_leased(url: &str, token: &str) -> Result<LeasedDevelopmentDatabase, String> {
    LeasedDevelopmentDatabase::parse_scoped(url, token, "control_db")
        .map_err(|_| "EXACT_LEASED_API_DATABASE_REQUIRED".to_owned())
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
        || !matches!(endpoint.port(), Some(5432) | Some(49152))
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
        && matches!(endpoint.port(), Some(5432) | Some(49152))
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

    #[test]
    fn usage_lists_optional_product_api_database_trio() {
        assert!(cli_usage().contains(
            "product-api --product <product-id> --manifest /absolute/manifest.json --package /absolute/package.bin --trust /absolute/trust.json --listen 127.0.0.1:<disposable-port> [--database-manifest /absolute/databases.json --holding <slot> --company <company>]"
        ));
    }

    #[test]
    fn usage_lists_product_rollback() {
        assert!(cli_usage().contains(
            "product-rollback --product <product-id> --trust /absolute/trust.json --database-manifest /absolute/databases.json --holding <slot> --company <company> --registry /absolute/registry.json --command-id <command-id>"
        ));
    }

    #[test]
    fn leased_first_admin_binds_control_slot() {
        let token = "0123456789abcdef0123456789abcdef";
        let url = format!("postgres://erpx_test_admin:fixture@127.0.0.1:5432/erpx_dev_rust_{token}");
        let leased = first_admin_leased(&url, token).expect("scoped control lease");
        assert_eq!(leased.lease_slot(), Some("control_db"));
        assert_eq!(leased.lease_token(), token);
        assert_eq!(
            first_admin_leased(&url, "bbbb0000000000000000000000000000").expect_err("token mismatch"),
            "EXACT_LEASED_API_DATABASE_REQUIRED"
        );
    }

    const PKG: &[u8] = b"example-kitchen-package-v1";
    const SAMPLE: &str = include_str!("../../catalog/tests/fixtures/external-product.json");

    fn pdir(tag: &str) -> std::path::PathBuf {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let next = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "erpx-main-product-api-{tag}-{}-{next}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        path
    }

    fn now() -> u64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs()
    }

    fn key() -> (erpx_catalog::SealKey, String) {
        use erpx_catalog::SealPort as _;
        let key = erpx_catalog::RingSeal.generate().unwrap();
        let hex = hex::encode(key.public_key());
        (key, hex)
    }

    fn ext() -> erpx_catalog::Manifest {
        let mut manifest = erpx_catalog::Manifest::from_json(SAMPLE).unwrap();
        manifest.digest = erpx_catalog::package_digest(PKG);
        manifest.signature = None;
        manifest
    }

    fn signed(
        key: &erpx_catalog::SealKey,
        manifest: &erpx_catalog::Manifest,
    ) -> erpx_catalog::Manifest {
        let mut out = manifest.clone();
        out.signature = Some(erpx_catalog::sign(key.pkcs8(), &out).unwrap());
        out
    }

    fn en(hex: &str, roots: Option<&[&str]>) -> serde_json::Value {
        let mut entry = serde_json::json!({
            "publisher": "Example Kitchen Ltd",
            "owner": "kitchen-team",
            "product_id": "external.example.kitchen",
            "public_key_hex": hex,
        });
        if let Some(roots) = roots {
            entry["approved_module_roots"] = serde_json::json!(roots);
        }
        entry
    }

    fn setup(
        dir: &std::path::Path,
        manifest: &erpx_catalog::Manifest,
        package: &[u8],
        entries: serde_json::Value,
        issued: u64,
    ) -> (std::path::PathBuf, std::path::PathBuf, std::path::PathBuf) {
        let mp = dir.join("manifest.json");
        let pp = dir.join("package.bin");
        let tp = dir.join("trust.json");
        std::fs::write(&mp, manifest.to_json().unwrap()).unwrap();
        std::fs::write(&pp, package).unwrap();
        std::fs::write(
            &tp,
            serde_json::json!({"issued_at_unix": issued, "max_age_secs": 3600, "entries": entries})
                .to_string(),
        )
        .unwrap();
        (mp, pp, tp)
    }

    fn verify(
        requested: &str,
        mp: &std::path::Path,
        pp: &std::path::Path,
        tp: &std::path::Path,
    ) -> Result<
        (
            erpx_catalog::Manifest,
            erpx_platform_composition::catalog_verify::TrustedPolicy,
        ),
        String,
    > {
        erpx_platform_composition::catalog_verify::verify_product_files_with_policy(
            requested, mp, pp, tp,
        )
    }

    fn select(
        manifest: &erpx_catalog::Manifest,
        policy: &erpx_platform_composition::catalog_verify::TrustedPolicy,
    ) -> Result<Vec<String>, String> {
        use erpx_platform_composition::module_assembly::{
            ApprovedBinding, resolve_bound_product_modules, resolve_product_modules,
        };
        let declared: Vec<&str> = manifest
            .depends_on
            .iter()
            .map(|dependency| dependency.module.as_str())
            .collect();
        let resolved = match policy.approved_roots(
            &manifest.publisher,
            &manifest.owner,
            &manifest.product_id,
        ) {
            Some(roots) => resolve_bound_product_modules(
                manifest.product_id.as_str(),
                &declared,
                &ApprovedBinding {
                    product_id: manifest.product_id.as_str().to_owned(),
                    modules: roots.iter().cloned().collect(),
                },
            ),
            None => resolve_product_modules(manifest.product_id.as_str(), &declared),
        };
        resolved.map_err(str::to_owned)
    }

    #[test]
    fn signed_external_restarts_offline_with_same_selection() {
        use erpx_platform_composition::module_assembly::{
            ApprovedBinding, assemble_bound_for_product,
        };
        let dir = pdir("external-restart");
        let (key, hex) = key();
        let issued = now();
        let manifest = signed(&key, &ext());
        let (mp, pp, tp) = setup(
            &dir,
            &manifest,
            PKG,
            serde_json::json!([en(&hex, Some(&["pos"]))]),
            issued,
        );
        let (first_manifest, policy) =
            verify("external.example.kitchen", &mp, &pp, &tp).expect("first startup");
        let first = select(&first_manifest, &policy).expect("first selection");
        assert!(first.contains(&"erpx-server-pos".to_string()));
        assert!(first.contains(&"erpx-server-runtime".to_string()));
        assert!(!first.contains(&"erpx-server-finance".to_string()));
        let roots = policy
            .approved_roots(
                &first_manifest.publisher,
                &first_manifest.owner,
                &first_manifest.product_id,
            )
            .expect("approved roots");
        let declared: Vec<&str> = first_manifest
            .depends_on
            .iter()
            .map(|dependency| dependency.module.as_str())
            .collect();
        let _ = assemble_bound_for_product(
            first_manifest.product_id.as_str(),
            &declared,
            &ApprovedBinding {
                product_id: first_manifest.product_id.as_str().to_owned(),
                modules: roots.iter().cloned().collect(),
            },
        )
        .expect("assemble bound");
        let (second_manifest, restarted) =
            verify("external.example.kitchen", &mp, &pp, &tp).expect("restart");
        assert_eq!(second_manifest, first_manifest);
        assert_eq!(
            select(&second_manifest, &restarted).expect("restart selection"),
            first
        );
        std::fs::write(&pp, b"tampered-package").unwrap();
        assert_eq!(
            verify("external.example.kitchen", &mp, &pp, &tp).err().expect("tampered restart"),
            "PRODUCT_DIGEST_MISMATCH"
        );
        std::fs::write(&pp, PKG).unwrap();
        assert!(verify("external.example.kitchen", &mp, &pp, &tp).is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn signed_canonical_restarts_offline_with_same_selection() {
        let dir = pdir("canonical-restart");
        let (key, hex) = key();
        let issued = now();
        let unsigned = erpx_catalog::Manifest {
            schema: 1,
            product_id: erpx_catalog::ProductId::new("finance").unwrap(),
            owner: "finance-team".to_string(),
            publisher: "ERPX".to_string(),
            version: erpx_catalog::Version::new(1, 0, 0),
            digest: erpx_catalog::package_digest(PKG),
            signature: None,
            provides_api_major: 3,
            requires_api_major_min: 2,
            surfaces: vec![erpx_catalog::Surface::Standalone],
            permissions: Vec::new(),
            routes: vec!["/finance".to_string()],
            entrypoint: "/finance".to_string(),
            depends_on: vec![erpx_catalog::Dependency {
                module: "finance".to_string(),
                min_version: erpx_catalog::Version::new(1, 0, 0),
            }],
            companies: vec!["company-1".to_string()],
            migration: erpx_catalog::Migration {
                id: "m1".to_string(),
                reversible: true,
            },
            default_workflow: Some(erpx_catalog::WorkflowRef::new("approve", 3).unwrap()),
        };
        let manifest = signed(&key, &unsigned);
        let entry = serde_json::json!({
            "publisher": "ERPX",
            "owner": "finance-team",
            "product_id": "finance",
            "public_key_hex": hex,
        });
        let (mp, pp, tp) = setup(&dir, &manifest, PKG, serde_json::json!([entry]), issued);
        let (first_manifest, policy) = verify("finance", &mp, &pp, &tp).expect("first startup");
        assert!(
            policy
                .approved_roots(
                    &first_manifest.publisher,
                    &first_manifest.owner,
                    &first_manifest.product_id,
                )
                .is_none()
        );
        let first = select(&first_manifest, &policy).expect("first selection");
        assert!(first.contains(&"erpx-server-finance".to_string()));
        assert!(!first.contains(&"erpx-server-legal".to_string()));
        let _ = erpx_platform_composition::module_assembly::assemble_for_product(
            "finance",
            &["finance"],
        )
        .expect("assemble canonical");
        let (second_manifest, restarted) = verify("finance", &mp, &pp, &tp).expect("restart");
        assert_eq!(second_manifest, first_manifest);
        assert_eq!(
            select(&second_manifest, &restarted).expect("restart selection"),
            first
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn startup_rejects_unsigned_tampered_and_foreign_signatures() {
        let (key, hex) = self::key();
        let issued = now();
        let dir = pdir("reject-unsigned");
        let (mp, pp, tp) = setup(
            &dir,
            &ext(),
            PKG,
            serde_json::json!([en(&hex, Some(&["pos"]))]),
            issued,
        );
        assert_eq!(
            verify("external.example.kitchen", &mp, &pp, &tp).err().expect("unsigned"),
            "PRODUCT_UNSIGNED"
        );
        let _ = std::fs::remove_dir_all(&dir);
        let dir = pdir("reject-tampered");
        let mut tampered = signed(&key, &ext());
        tampered.entrypoint = "/kitchen/orders".to_string();
        let (mp, pp, tp) = setup(
            &dir,
            &tampered,
            PKG,
            serde_json::json!([en(&hex, Some(&["pos"]))]),
            issued,
        );
        assert_eq!(
            verify("external.example.kitchen", &mp, &pp, &tp).err().expect("tampered"),
            "PRODUCT_BAD_SIGNATURE"
        );
        let _ = std::fs::remove_dir_all(&dir);
        let dir = pdir("reject-foreign");
        let (other, _) = self::key();
        let foreign = signed(&other, &ext());
        let (mp, pp, tp) = setup(
            &dir,
            &foreign,
            PKG,
            serde_json::json!([en(&hex, Some(&["pos"]))]),
            issued,
        );
        assert_eq!(
            verify("external.example.kitchen", &mp, &pp, &tp).err().expect("foreign signature"),
            "PRODUCT_BAD_SIGNATURE"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn startup_rejects_digest_revoked_expired_unknown_and_unapproved() {
        let (key, hex) = key();
        let issued = now();
        let manifest = signed(&key, &ext());
        let dir = pdir("reject-digest");
        let (mp, pp, tp) = setup(
            &dir,
            &manifest,
            b"example-kitchen-package-v2",
            serde_json::json!([en(&hex, Some(&["pos"]))]),
            issued,
        );
        assert_eq!(
            verify("external.example.kitchen", &mp, &pp, &tp).err().expect("digest mismatch"),
            "PRODUCT_DIGEST_MISMATCH"
        );
        let _ = std::fs::remove_dir_all(&dir);
        let dir = pdir("reject-revoked");
        let mut revoked = en(&hex, Some(&["pos"]));
        revoked["revoked"] = serde_json::json!(true);
        let (mp, pp, tp) = setup(&dir, &manifest, PKG, serde_json::json!([revoked]), issued);
        assert_eq!(
            verify("external.example.kitchen", &mp, &pp, &tp).err().expect("revoked signer"),
            "PRODUCT_REVOKED"
        );
        let _ = std::fs::remove_dir_all(&dir);
        let dir = pdir("reject-expired");
        let mut expired = en(&hex, Some(&["pos"]));
        expired["expires_at_unix"] = serde_json::json!(issued - 1);
        let (mp, pp, tp) = setup(&dir, &manifest, PKG, serde_json::json!([expired]), issued);
        assert_eq!(
            verify("external.example.kitchen", &mp, &pp, &tp).err().expect("expired signer"),
            "PRODUCT_EXPIRED"
        );
        let _ = std::fs::remove_dir_all(&dir);
        let dir = pdir("reject-unknown");
        let unknown = serde_json::json!({
            "publisher": "Other Kitchen",
            "owner": "kitchen-team",
            "product_id": "external.example.kitchen",
            "public_key_hex": hex.clone(),
        });
        let (mp, pp, tp) = setup(&dir, &manifest, PKG, serde_json::json!([unknown]), issued);
        assert_eq!(
            verify("external.example.kitchen", &mp, &pp, &tp).err().expect("unknown signer"),
            "PRODUCT_UNKNOWN"
        );
        let _ = std::fs::remove_dir_all(&dir);
        let dir = pdir("reject-unapproved");
        let (mp, pp, tp) = setup(
            &dir,
            &manifest,
            PKG,
            serde_json::json!([en(&hex, Some(&["finance"]))]),
            issued,
        );
        assert_eq!(
            verify("external.example.kitchen", &mp, &pp, &tp).err().expect("unapproved roots"),
            "PRODUCT_UNAPPROVED_MODULE"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn startup_rejects_stale_invalid_and_missing_files() {
        let (key, hex) = key();
        let issued = now();
        let manifest = signed(&key, &ext());
        let dir = pdir("reject-stale");
        let (mp, pp, tp) = setup(
            &dir,
            &manifest,
            PKG,
            serde_json::json!([en(&hex, Some(&["pos"]))]),
            issued - 7200,
        );
        assert_eq!(
            verify("external.example.kitchen", &mp, &pp, &tp).err().expect("stale snapshot"),
            "TRUST_SNAPSHOT_STALE"
        );
        assert_eq!(
            verify("Finance", &mp, &pp, &tp).err().expect("invalid product id"),
            "PRODUCT_INVALID_ID"
        );
        assert_eq!(
            verify("finance", &mp, &pp, &tp).err().expect("product mismatch"),
            "PRODUCT_MISMATCH"
        );
        assert_eq!(
            verify("external.example.kitchen", &dir.join("absent.json"), &pp, &tp)
                .err()
                .expect("missing manifest"),
            "PRODUCT_MANIFEST_UNAVAILABLE"
        );
        assert_eq!(
            verify("external.example.kitchen", &mp, &dir.join("absent.bin"), &tp)
                .err()
                .expect("missing package"),
            "PRODUCT_PACKAGE_UNAVAILABLE"
        );
        assert_eq!(
            verify("external.example.kitchen", &mp, &pp, &dir.join("absent.json"))
                .err()
                .expect("missing trust"),
            "TRUST_CONFIG_UNAVAILABLE"
        );
        std::fs::write(&tp, "not json").unwrap();
        assert_eq!(
            verify("external.example.kitchen", &mp, &pp, &tp).err().expect("corrupt trust"),
            "TRUST_CONFIG_INVALID"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn selection_rejects_unbound_external_and_unknown_roots() {
        let (key, hex) = key();
        let issued = now();
        let dir = pdir("select-unbound");
        let manifest = signed(&key, &ext());
        let (mp, pp, tp) = setup(
            &dir,
            &manifest,
            PKG,
            serde_json::json!([en(&hex, None)]),
            issued,
        );
        let (m, policy) =
            verify("external.example.kitchen", &mp, &pp, &tp).expect("verify unbound");
        assert_eq!(
            select(&m, &policy).expect_err("unbound external"),
            "PRODUCT_EXTERNAL_BINDING_REQUIRED"
        );
        let _ = std::fs::remove_dir_all(&dir);
        let dir = pdir("select-unknown");
        let mut unknown_base = ext();
        unknown_base.depends_on = vec![erpx_catalog::Dependency {
            module: "bogus".to_string(),
            min_version: erpx_catalog::Version::new(1, 0, 0),
        }];
        let unknown = signed(&key, &unknown_base);
        let (mp, pp, tp) = setup(
            &dir,
            &unknown,
            PKG,
            serde_json::json!([en(&hex, Some(&["bogus"]))]),
            issued,
        );
        let (m, policy) =
            verify("external.example.kitchen", &mp, &pp, &tp).expect("verify unknown root");
        assert_eq!(
            select(&m, &policy).expect_err("unknown root"),
            "PRODUCT_MODULE_UNKNOWN"
        );
        let _ = std::fs::remove_dir_all(&dir);
        let dir = pdir("select-empty");
        let mut empty_base = ext();
        empty_base.depends_on = Vec::new();
        let empty = signed(&key, &empty_base);
        let (mp, pp, tp) = setup(
            &dir,
            &empty,
            PKG,
            serde_json::json!([en(&hex, Some(&[] as &[&str]))]),
            issued,
        );
        let (m, policy) =
            verify("external.example.kitchen", &mp, &pp, &tp).expect("verify empty roots");
        assert_eq!(
            select(&m, &policy).expect_err("empty roots"),
            "PRODUCT_EXTERNAL_BINDING_REQUIRED"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn cli_rejects_signed_product_startup_failures() {
        let (key, hex) = key();
        let issued = now();
        let dir = pdir("cli-reject");
        let (mp, pp, tp) = setup(
            &dir,
            &ext(),
            PKG,
            serde_json::json!([en(&hex, Some(&["pos"]))]),
            issued,
        );
        let base = args(&[
            "product-api",
            "--product",
            "external.example.kitchen",
            "--manifest",
            mp.to_str().unwrap(),
            "--package",
            pp.to_str().unwrap(),
            "--trust",
            tp.to_str().unwrap(),
            "--listen",
            "127.0.0.1:43117",
        ]);
        assert_eq!(
            run_cli(base.clone()).await.expect_err("unsigned cli"),
            "PRODUCT_UNSIGNED"
        );
        let mut invocation = base.clone();
        invocation[4] = "relative/manifest.json".to_string();
        assert_eq!(
            run_cli(invocation).await.expect_err("relative cli"),
            "PRODUCT_PATH_NOT_ABSOLUTE"
        );
        let mut invocation = base.clone();
        invocation[10] = "127.0.0.1:3100".to_string();
        assert_eq!(
            run_cli(invocation).await.expect_err("reserved cli"),
            "DISPOSABLE_FOUNDATION_PORT_REQUIRED"
        );
        let signed_dir = pdir("cli-reject-digest");
        let manifest = signed(&key, &ext());
        let (mp, pp, tp) = setup(
            &signed_dir,
            &manifest,
            b"example-kitchen-package-v2",
            serde_json::json!([en(&hex, Some(&["pos"]))]),
            issued,
        );
        let invocation = args(&[
            "product-api",
            "--product",
            "external.example.kitchen",
            "--manifest",
            mp.to_str().unwrap(),
            "--package",
            pp.to_str().unwrap(),
            "--trust",
            tp.to_str().unwrap(),
            "--listen",
            "127.0.0.1:43117",
        ]);
        assert_eq!(
            run_cli(invocation).await.expect_err("digest cli"),
            "PRODUCT_DIGEST_MISMATCH"
        );
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&signed_dir);
    }

    #[tokio::test]
    async fn cli_routes_product_rollback() {
        let base = args(&[
            "product-rollback",
            "--product",
            "finance",
            "--trust",
            "/absolute/trust.json",
            "--database-manifest",
            "/absolute/databases.json",
            "--holding",
            "h001",
            "--company",
            "company-1",
            "--registry",
            "/absolute/registry.json",
            "--command-id",
            "rollback-1",
        ]);
        assert_eq!(
            run_cli(args(&["product-rollback"]))
                .await
                .expect_err("bare cli"),
            cli_usage()
        );
        let mut invocation = base.clone();
        invocation[12] = "relative/registry.json".to_string();
        assert_eq!(
            run_cli(invocation).await.expect_err("relative cli"),
            "PRODUCT_ROLLBACK_PATH_NOT_ABSOLUTE"
        );
        let dir = pdir("cli-rollback");
        let mut invocation = base;
        invocation[4] = dir
            .join("missing-trust.json")
            .to_str()
            .unwrap()
            .to_string();
        assert_eq!(
            run_cli(invocation).await.expect_err("missing trust cli"),
            "TRUST_CONFIG_UNAVAILABLE"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
