//! Thin executable composition. Owner implementations never depend on this crate.
use erpx_platform_runtime_server::public::{
    EmbeddedMigrationInventory, inspect_migration, validate_foundation_address,
};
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
        _ => {
            let mut usage = String::from(
                "Usage: erpx-server owners | erpx-server api --listen 127.0.0.1:<disposable-port>",
            );
            if cfg!(feature = "legal-document-worker") {
                usage.push_str(" | erpx-server legal-worker --once --development-config /absolute/private.json | erpx-server legal-worker --once --runtime-config /absolute/private.json [--holding h001] | erpx-server legal-worker --loop --runtime-config /absolute/private.json | erpx-server legal-destruction-worker --once --runtime-config /absolute/private.json [--holding h001] | erpx-server legal-destruction-dispatch --once --runtime-config /absolute/private.json --kind <kind> --company <company> --item <item> --destruction <destruction> --keys <k1,k2> [--holding h001]");
            }
            if cfg!(feature = "private-field-api") {
                usage.push_str(
                    " | erpx-server private-api --development-config /absolute/private.json | erpx-server private-api --test-config /absolute/private.json | erpx-server support-sla-drain --once --development-config /absolute/private.json | erpx-server jobs --once --database-manifest /absolute/databases-jobs.json | erpx-server jobs --loop --database-manifest /absolute/databases-jobs.json",
                );
            }
            if cfg!(feature = "existing-business") {
                usage.push_str(
                    " | erpx-server sales-notification-worker --once --database-manifest /absolute/databases-jobs.json --holding h001 | erpx-server sales-notification-worker --once --notification <id> --database-manifest /absolute/databases-jobs.json | erpx-server customer-portal-invitation-worker --once --database-manifest /absolute/databases-jobs.json --holding h001 | erpx-server position-gpo-worker --once --database-manifest /absolute/databases-jobs.json --holding h001 | erpx-server user-management-worker --once --database-manifest /absolute/databases-jobs.json --company c001 | erpx-server request-ai-drain-worker --once --database-manifest /absolute/databases-jobs.json --holding h001 [--request <id>] | erpx-server executive-generation-worker --once --database-manifest /absolute/databases-jobs.json --holding h001",
                );
            }
            if cfg!(feature = "production-api") {
                usage.push_str(
                    " | erpx-server production-api --production-config /absolute/private.json | erpx-server production-worker --production-config /absolute/private.json",
                );
            }
            Err(usage)
        }
    }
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
