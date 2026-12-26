#[path = "../../support/runtime/private-session-config.rs"]
mod configuration;
#[path = "../../support/rust-postgres.rs"]
mod database;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, load_migrations, migrate_database,
};
use sqlx::Row;
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::process::Stdio;
use std::time::Duration;

const PASSWORD: &str = "synthetic-first-admin-password";

async fn setup(
    control: &DatabasePool,
    holdings: &[DatabasePool; 2],
) -> (tempfile::TempDir, std::path::PathBuf) {
    let files = load_migrations(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../migrations/postgres"),
        MigrationTrack::Control,
    )
    .await
    .unwrap();
    migrate_database(control, MigrationTrack::Control, &files)
        .await
        .unwrap();
    let document = configuration::document(control, holdings).await;
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("development.json");
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .mode(0o600)
        .open(&path)
        .unwrap();
    file.write_all(document.to_string().as_bytes()).unwrap();
    drop(file);
    (directory, path)
}

async fn run_cli(config: &std::path::Path, email: &str, name: &str) -> std::process::Output {
    run_cli_with(config, email, name, Some(PASSWORD)).await
}

async fn run_cli_with(
    config: &std::path::Path,
    email: &str,
    name: &str,
    password: Option<&str>,
) -> std::process::Output {
    let mut command = tokio::process::Command::new(env!("CARGO_BIN_EXE_erpx-server"));
    command
        .env_clear()
        .env("PATH", std::env::var("PATH").unwrap_or_default())
        .args(["first-admin", "--development-config"])
        .arg(config)
        .args(["--email", email, "--name", name])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    if let Some(password) = password {
        command.env("ERPX_FIRST_ADMIN_PASSWORD", password);
    }
    let child = command.spawn().unwrap();
    tokio::time::timeout(Duration::from_secs(60), child.wait_with_output())
        .await
        .expect("first-admin CLI timed out")
        .unwrap()
}

fn stderr_of(output: &std::process::Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn assert_refused(output: &std::process::Output, code: &str) {
    assert!(!output.status.success());
    assert!(
        stderr_of(output).contains(code),
        "refusal must name {}, got: {}",
        code,
        stderr_of(output)
    );
}

#[tokio::test]
async fn development_config_cli_creates_first_admin() {
    database::with_database_scoped(2, "control_db", |control| async move {
        database::with_database_scoped(2, "h001_db", move |h1| async move {
            database::with_database_scoped(2, "h002_db", move |h2| async move {
                let (_directory, config) = setup(&control, &[h1, h2]).await;
                let output =
                    run_cli(&config, "first-admin@example.test", "First Admin").await;
                assert!(
                    output.status.success(),
                    "first-admin CLI failed: {}",
                    stderr_of(&output)
                );
                let stdout = String::from_utf8(output.stdout).unwrap();
                let created: serde_json::Value = serde_json::from_str(stdout.trim()).unwrap();
                let user_id = created["user_id"].as_str().unwrap();
                let assignment_id = created["assignment_id"].as_str().unwrap();
                assert!(user_id.starts_with("usr_first_admin_"));
                assert!(!assignment_id.is_empty());
                let verified: i64 =
                    sqlx::query_scalar("SELECT \"emailVerified\" FROM \"user\" WHERE id=$1")
                        .bind(user_id)
                        .fetch_one(control.raw())
                        .await
                        .unwrap();
                assert_eq!(verified, 1);
                let stored: String =
                    sqlx::query_scalar("SELECT password FROM account WHERE \"userId\"=$1")
                        .bind(user_id)
                        .fetch_one(control.raw())
                        .await
                        .unwrap();
                assert!(stored.starts_with("$argon2id$v=19$"));
                let principal: String =
                    sqlx::query_scalar("SELECT status FROM principals WHERE user_id=$1")
                        .bind(user_id)
                        .fetch_one(control.raw())
                        .await
                        .unwrap();
                assert_eq!(principal, "active");
                let row = sqlx::query(
                    "SELECT role,modules_json,valid_from,valid_until FROM platform_assignments WHERE id=$1",
                )
                .bind(assignment_id)
                .fetch_one(control.raw())
                .await
                .unwrap();
                assert_eq!(row.get::<String, _>("role"), "platform_admin");
                let modules: Vec<String> =
                    serde_json::from_str(&row.get::<String, _>("modules_json")).unwrap();
                assert!(!modules.is_empty());
                assert!(modules.contains(&"identity_access".to_string()));
                assert!(modules.contains(&"platform_administration".to_string()));
                assert_eq!(
                    modules
                        .iter()
                        .collect::<std::collections::HashSet<_>>()
                        .len(),
                    modules.len()
                );
                assert_eq!(
                    row.get::<i64, _>("valid_until") - row.get::<i64, _>("valid_from"),
                    365 * 86_400_000
                );
                let now = i64::try_from(
                    std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .unwrap()
                        .as_millis(),
                )
                .unwrap();
                let active: bool = sqlx::query_scalar("SELECT iam_assignment_active($1,$2)")
                    .bind(assignment_id)
                    .bind(now)
                    .fetch_one(control.raw())
                    .await
                    .unwrap();
                assert!(active);
                let members: i64 = sqlx::query_scalar(
                    "SELECT count(*) FROM iam_members WHERE company_id='platform' AND user_id=$1 AND status='active' AND login_policy='local'",
                )
                .bind(user_id)
                .fetch_one(control.raw())
                .await
                .unwrap();
                assert_eq!(members, 1);
            })
            .await;
        })
        .await;
    })
    .await;
}

#[tokio::test]
async fn development_config_cli_refuses_second_first_admin() {
    database::with_database_scoped(2, "control_db", |control| async move {
        database::with_database_scoped(2, "h001_db", move |h1| async move {
            database::with_database_scoped(2, "h002_db", move |h2| async move {
                let (_directory, config) = setup(&control, &[h1, h2]).await;
                let created = run_cli(&config, "first-admin@example.test", "First Admin").await;
                assert!(
                    created.status.success(),
                    "first-admin CLI failed: {}",
                    stderr_of(&created)
                );
                let second = run_cli(&config, "second-admin@example.test", "Second Admin").await;
                assert!(!second.status.success());
                assert!(
                    stderr_of(&second).contains("FIRST_ADMIN_EXISTS"),
                    "second refusal must name FIRST_ADMIN_EXISTS, got: {}",
                    stderr_of(&second)
                );
                let users: i64 = sqlx::query_scalar("SELECT count(*) FROM \"user\"")
                    .fetch_one(control.raw())
                    .await
                    .unwrap();
                assert_eq!(users, 1);
                let second_email: i64 = sqlx::query_scalar(
                    "SELECT count(*) FROM \"user\" WHERE lower(email)='second-admin@example.test'",
                )
                .fetch_one(control.raw())
                .await
                .unwrap();
                assert_eq!(second_email, 0);
                let assignments: i64 =
                    sqlx::query_scalar("SELECT count(*) FROM platform_assignments")
                        .fetch_one(control.raw())
                        .await
                        .unwrap();
                assert_eq!(assignments, 1);
                let members: i64 = sqlx::query_scalar("SELECT count(*) FROM iam_members")
                    .fetch_one(control.raw())
                    .await
                    .unwrap();
                assert_eq!(members, 1);
            })
            .await;
        })
        .await;
    })
    .await;
}

#[tokio::test]
async fn development_config_cli_refuses_when_platform_admin_preexists() {
    database::with_database_scoped(2, "control_db", |control| async move {
        database::with_database_scoped(2, "h001_db", move |h1| async move {
            database::with_database_scoped(2, "h002_db", move |h2| async move {
                let (_directory, config) = setup(&control, &[h1, h2]).await;
                let now = i64::try_from(
                    std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .unwrap()
                        .as_millis(),
                )
                .unwrap();
                sqlx::query("INSERT INTO \"user\"(id,name,email,\"emailVerified\",\"createdAt\",\"updatedAt\") VALUES('seeded-admin','Seeded Admin','seeded-admin@example.test',1,$1,$1)")
                    .bind(now)
                    .execute(control.raw())
                    .await
                    .unwrap();
                sqlx::query("INSERT INTO platform_assignments(id,user_id,role,modules_json,valid_from,valid_until,version) VALUES('bootstrap-admin-seeded-admin','seeded-admin','platform_admin','[]',$1,$2,1)")
                    .bind(now - 86_400_000)
                    .bind(now + 86_400_000)
                    .execute(control.raw())
                    .await
                    .unwrap();
                let refused =
                    run_cli(&config, "first-admin@example.test", "First Admin").await;
                assert!(!refused.status.success());
                assert!(
                    stderr_of(&refused).contains("FIRST_ADMIN_EXISTS"),
                    "preexisting refusal must name FIRST_ADMIN_EXISTS, got: {}",
                    stderr_of(&refused)
                );
                let attempted: i64 = sqlx::query_scalar(
                    "SELECT count(*) FROM \"user\" WHERE lower(email)='first-admin@example.test'",
                )
                .fetch_one(control.raw())
                .await
                .unwrap();
                assert_eq!(attempted, 0);
                let assignments: i64 =
                    sqlx::query_scalar("SELECT count(*) FROM platform_assignments")
                        .fetch_one(control.raw())
                        .await
                        .unwrap();
                assert_eq!(assignments, 1);
            })
            .await;
        })
        .await;
    })
    .await;
}

#[tokio::test]
async fn development_config_cli_guards_password_and_path_before_writes() {
    database::with_database_scoped(2, "control_db", |control| async move {
        database::with_database_scoped(2, "h001_db", move |h1| async move {
            database::with_database_scoped(2, "h002_db", move |h2| async move {
                let (_directory, config) = setup(&control, &[h1, h2]).await;
                let unset = run_cli_with(
                    &config,
                    "first-admin@example.test",
                    "First Admin",
                    None,
                )
                .await;
                assert_refused(&unset, "FIRST_ADMIN_PASSWORD_REQUIRED");
                let empty = run_cli_with(
                    &config,
                    "first-admin@example.test",
                    "First Admin",
                    Some(""),
                )
                .await;
                assert_refused(&empty, "FIRST_ADMIN_PASSWORD_REQUIRED");
                let relative = run_cli_with(
                    std::path::Path::new("development.json"),
                    "first-admin@example.test",
                    "First Admin",
                    Some(PASSWORD),
                )
                .await;
                assert_refused(&relative, "PRIVATE_ABSOLUTE_API_CONFIGURATION_REQUIRED");
                let users: i64 = sqlx::query_scalar("SELECT count(*) FROM \"user\"")
                    .fetch_one(control.raw())
                    .await
                    .unwrap();
                assert_eq!(users, 0);
                let assignments: i64 =
                    sqlx::query_scalar("SELECT count(*) FROM platform_assignments")
                        .fetch_one(control.raw())
                        .await
                        .unwrap();
                assert_eq!(assignments, 0);
                let members: i64 = sqlx::query_scalar("SELECT count(*) FROM iam_members")
                    .fetch_one(control.raw())
                    .await
                    .unwrap();
                assert_eq!(members, 0);
            })
            .await;
        })
        .await;
    })
    .await;
}

#[tokio::test]
async fn development_config_cli_refuses_existing_email_without_admin() {
    database::with_database_scoped(2, "control_db", |control| async move {
        database::with_database_scoped(2, "h001_db", move |h1| async move {
            database::with_database_scoped(2, "h002_db", move |h2| async move {
                let (_directory, config) = setup(&control, &[h1, h2]).await;
                let now = i64::try_from(
                    std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .unwrap()
                        .as_millis(),
                )
                .unwrap();
                sqlx::query("INSERT INTO \"user\"(id,name,email,\"emailVerified\",\"createdAt\",\"updatedAt\") VALUES('seeded-user','Seeded User','first-admin@example.test',1,$1,$1)")
                    .bind(now)
                    .execute(control.raw())
                    .await
                    .unwrap();
                let refused =
                    run_cli(&config, "First-Admin@Example.Test", "First Admin").await;
                assert_refused(&refused, "FIRST_ADMIN_EMAIL_EXISTS");
                let users: i64 = sqlx::query_scalar("SELECT count(*) FROM \"user\"")
                    .fetch_one(control.raw())
                    .await
                    .unwrap();
                assert_eq!(users, 1);
                let assignments: i64 =
                    sqlx::query_scalar("SELECT count(*) FROM platform_assignments")
                        .fetch_one(control.raw())
                        .await
                        .unwrap();
                assert_eq!(assignments, 0);
                let members: i64 = sqlx::query_scalar("SELECT count(*) FROM iam_members")
                    .fetch_one(control.raw())
                    .await
                    .unwrap();
                assert_eq!(members, 0);
            })
            .await;
        })
        .await;
    })
    .await;
}
