//! Self-contained native R3 overtime composition slice.
//!
//! It mounts the two owner routers whose transport already landed:
//! the `GET .../overtime-requests[/{id}]` reads
//! (`native_r3_overtime_requests`, real People-owned Pg readers via
//! `OvertimePorts::with_pg`) and the `POST|PATCH .../overtime-requests[...]`
//! commands (`native_r3_overtime_commands`). Reads keep the
//! header-actor owner ports (the expenses reads precedent).
//!
//! The commands router binds the landed owner Pg ports:
//! `PgOvertimeCreate` serves root `POST|PATCH` create (gateway-pinned),
//! and `PgOvertimePreview` is bound but unpinned until its purchased-read
//! gate parity lands. The `command` / `eligibility` arms of
//! `PgOvertimeCreate` stay fail-closed (`503
//! PEOPLE_PAYROLL_OVERTIME_COMMAND_UNAVAILABLE`) until slices C/D land,
//! so the retained TypeScript catch-all keeps serving the
//! preview / `{id}`-command / eligibility subpaths. Root create runs
//! with the thin header actor (no purchased-command gate bound); pinning
//! is accepted in `disabled` enforcement only until the authority
//! envelope extension lands — TS-written idempotency receipts will not
//! replay against Rust and vice versa in the interim.
//!
//! Lead integration line:
//!
//! `router = crate::overtime_r3::mount(router, config, pools)?;`

use crate::private_development_api::DevelopmentApiConfiguration;
use axum::Router;
use erpx_people_payroll_server::public::native_r3_overtime_commands::{
    OvertimeActor as CommandActor, OvertimeCommandPort, OvertimeCommandPorts,
    OvertimeTarget as CommandTarget, PgOvertimeCreate, PgOvertimePreview,
    router as commands_router,
};
use erpx_people_payroll_server::public::native_r3_overtime_requests::{
    OvertimePorts, OvertimeTarget as ReadTarget, router as reads_router,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use std::{collections::BTreeSet, sync::Arc};

#[derive(Clone, Debug, Eq, PartialEq)]
struct OvertimeMountTarget {
    host: String,
    holding_slug: String,
}

fn build_targets(
    config: &DevelopmentApiConfiguration,
    pools: &[DatabasePool],
) -> Result<Vec<OvertimeMountTarget>, &'static str> {
    if pools.len() != config.holdings.len() + 1 {
        return Err("PRIVATE_API_OVERTIME_R3_POOL_MISMATCH");
    }
    let mut seen = BTreeSet::new();
    let mut targets = Vec::with_capacity(config.holdings.len());
    for holding in &config.holdings {
        let host = holding.host.clone();
        let holding_slug = holding.registration.slug.clone();
        if host.is_empty()
            || holding_slug.is_empty()
            || holding_slug.len() > 128
            || !holding_slug.bytes().all(|byte| {
                byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
            })
            || !seen.insert((host.clone(), holding_slug.clone()))
        {
            return Err("PRIVATE_API_OVERTIME_R3_TARGET_INVALID");
        }
        targets.push(OvertimeMountTarget { host, holding_slug });
    }
    if targets.is_empty() {
        return Err("PRIVATE_API_OVERTIME_R3_TARGET_INVALID");
    }
    Ok(targets)
}

/// Transport-only validation, repeated by both owner routers on every
/// request (the leave `validate_targets` twin).
fn validate_targets(targets: &[OvertimeMountTarget]) -> Result<(), &'static str> {
    let mut seen = BTreeSet::new();
    for target in targets {
        if target.host.is_empty()
            || target.holding_slug.is_empty()
            || format!("https://{}", target.host).len() <= 8
            || !seen.insert((target.host.clone(), target.holding_slug.clone()))
        {
            return Err("PRIVATE_API_OVERTIME_R3_TARGET_INVALID");
        }
    }
    if seen.is_empty() {
        return Err("PRIVATE_API_OVERTIME_R3_TARGET_INVALID");
    }
    Ok(())
}

/// Merge the native overtime reads + commands routers. `pools[0]` is
/// the Control pool; `pools[i + 1]` is the registered Holding pool for
/// `config.holdings[i]`. Root create is gateway-pinned; the
/// preview/command/eligibility subpaths stay on the retained TypeScript
/// catch-all until slices C/D land (see module docs).
pub fn mount(
    router: Router,
    config: &DevelopmentApiConfiguration,
    pools: &[DatabasePool],
) -> Result<Router, &'static str> {
    let targets = build_targets(config, pools)?;
    validate_targets(&targets)?;
    let reads = reads_router(
        targets
            .iter()
            .enumerate()
            .map(|(index, target)| {
                (
                    ReadTarget {
                        host: target.host.clone(),
                        holding_slug: target.holding_slug.clone(),
                    },
                    OvertimePorts::with_pg(pools[index + 1].clone()),
                )
            })
            .collect(),
    )
    .map_err(|_| "PRIVATE_API_OVERTIME_R3_READS_INVALID")?;
    let commands = commands_router(
        targets
            .iter()
            .enumerate()
            .map(|(index, target)| {
                (
                    CommandTarget {
                        host: target.host.clone(),
                        holding_slug: target.holding_slug.clone(),
                        origin: format!("https://{}", target.host),
                    },
                    OvertimeCommandPorts::with_pg(
                        pools[index + 1].clone(),
                        Arc::new(PgOvertimePreview::new(pools[index + 1].clone())),
                        Arc::new(PgOvertimeCreate::new(pools[index + 1].clone())),
                    ),
                )
            })
            .collect(),
    )
    .map_err(|_| "PRIVATE_API_OVERTIME_R3_COMMANDS_INVALID")?;
    Ok(router.merge(reads).merge(commands))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::future::Future;

    fn block_on<F: Future>(future: F) -> F::Output {
        tokio::runtime::Runtime::new().unwrap().block_on(future)
    }

    fn target(host: &str, slug: &str) -> OvertimeMountTarget {
        OvertimeMountTarget {
            host: host.to_owned(),
            holding_slug: slug.to_owned(),
        }
    }

    fn actor() -> CommandActor {
        CommandActor {
            company_id: "acme-co".into(),
            user_id: "u-1".into(),
            assignment_id: "a-1".into(),
            permissions: Vec::new(),
        }
    }

    #[test]
    fn targets_are_exact_and_distinct() {
        assert!(validate_targets(&[target("acme.jesadakorn.com", "acme")]).is_ok());
        for invalid in [
            vec![],
            vec![target("acme.jesadakorn.com", "acme"); 2],
            vec![target("", "acme")],
            vec![target("acme.jesadakorn.com", "")],
        ] {
            assert_eq!(
                validate_targets(&invalid),
                Err("PRIVATE_API_OVERTIME_R3_TARGET_INVALID")
            );
        }
    }

    #[test]
    fn pg_command_arms_stay_fail_closed_until_slices_land() {
        use std::str::FromStr;
        let (command, eligibility) = block_on(async {
            let options = sqlx::postgres::PgConnectOptions::from_str(
                "postgres://erpx_test_admin@127.0.0.1:5432/postgres",
            )
            .unwrap();
            let config =
                erpx_platform_runtime_server::public::postgres::DatabaseConfig::from_options(
                    options,
                )
                .unwrap();
            let pool = erpx_platform_runtime_server::public::postgres::connect_pool_lazy(
                &config,
                erpx_platform_runtime_server::public::postgres::PoolLimits::default(),
            )
            .unwrap();
            let port = PgOvertimeCreate::new(pool);
            let who = actor();
            let body = serde_json::json!({});
            let command = port.command(&who, "ot-1", &body, "k-1").await;
            let eligibility = port.eligibility(&who, &body, "k-1").await;
            (command, eligibility)
        });
        let expect_unavailable = |error: erpx_platform_shared_server::public::BusinessError| {
            assert_eq!(error.code, "PEOPLE_PAYROLL_OVERTIME_COMMAND_UNAVAILABLE");
            assert_eq!(
                error.kind,
                erpx_platform_shared_server::public::FailureKind::Unavailable
            );
        };
        expect_unavailable(command.unwrap_err());
        expect_unavailable(eligibility.unwrap_err());
    }
}
