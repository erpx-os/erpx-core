//! One native `staff_task_alert_worker::run_once` sweep for the TS fixture.
//! Env: `ERPX_STAFF_TASK_ALERT_DATABASE_URL`, `ERPX_STAFF_TASK_ALERT_NOW` (ms).
//! `NODE_ENV` and `ERPX_*_PACKAGE_ENFORCEMENT` are read by the worker itself.
//! Prints `{"dueSoon":N,"overdue":N}`; on error prints
//! `{"code":...,"message":...}` to stderr and exits 1.
use erpx_platform_composition::staff_task_alert_worker::run_once;
use std::process::ExitCode;

fn fail(code: &str, message: &str) -> ExitCode {
    eprintln!("{}", serde_json::json!({ "code": code, "message": message }));
    ExitCode::FAILURE
}

#[tokio::main]
async fn main() -> ExitCode {
    let Ok(url) = std::env::var("ERPX_STAFF_TASK_ALERT_DATABASE_URL") else {
        return fail(
            "STAFF_TASK_ALERT_FIXTURE_ENV_REQUIRED",
            "ERPX_STAFF_TASK_ALERT_DATABASE_URL is required.",
        );
    };
    let now: i64 = match std::env::var("ERPX_STAFF_TASK_ALERT_NOW").ok().and_then(|v| v.parse().ok()) {
        Some(now) => now,
        None => {
            return fail(
                "STAFF_TASK_ALERT_FIXTURE_ENV_REQUIRED",
                "ERPX_STAFF_TASK_ALERT_NOW is required.",
            )
        }
    };
    let pool = match sqlx::postgres::PgPoolOptions::new()
        .max_connections(2)
        .connect(&url)
        .await
    {
        Ok(pool) => pool,
        Err(_) => return fail("STAFF_TASK_ALERTS_UNAVAILABLE", "The scheduled Staff Work alert sweep is unavailable."),
    };
    let shaped = match run_once(&pool, now).await {
        Ok((due_soon, overdue)) => {
            println!("{}", serde_json::json!({ "dueSoon": due_soon, "overdue": overdue }));
            ExitCode::SUCCESS
        }
        Err(error) => fail(&error.code, &error.message),
    };
    pool.close().await;
    shaped
}
