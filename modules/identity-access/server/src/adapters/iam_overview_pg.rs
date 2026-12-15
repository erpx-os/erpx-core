//! Pg-backed `IamOverviewPort` for the people-core HR settings
//! (`native_r3_people_core`, lifecycle `owners` branch).
//!
//! The people-payroll trait carries only `(company, user)`; the
//! retained `iamOverview(actor, self)` additionally needs the
//! session actor (assignment, scope node, permissions, session id).
//! This adapter derives the actor facts that trait call can prove
//! from the holding database — the user's own company assignments
//! and their published role permissions — then runs the retained
//! `application::iam_console::iam_overview` over the existing
//! `PgIamConsole` read ports (plus the lane-45 session source), so
//! SQL, gating, the active predicate and the output shape stay the
//! single retained implementation. A user with no assignment, or
//! whose roles do not grant `iam.read`, fails closed at that
//! authorize step exactly as in TypeScript. The people-core branch
//! already gates on `iam.read` before calling; this adapter does
//! not take that gate on trust.
use super::iam_console_postgres::PgIamConsole;
use super::iam_overview_sources::{ConsoleReadsWithSessions, PgConsoleSessionSource};
use super::permission_catalog::permission_catalog;
use crate::application::iam_console::{iam_overview, IamConsoleReadPorts};
use crate::domain::iam_console::{permission_required, string_list, text_of, IamConsoleActor};
use erpx_people_payroll_server::public::native_r3_people_core::{CoreFuture, IamOverviewPort};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::time::{SystemTime, UNIX_EPOCH};

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|value| value.as_millis() as i64)
        .unwrap_or_default()
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "IAM_CONSOLE_PERSISTENCE_UNAVAILABLE",
        "Identity storage is unavailable.",
    )
}

fn check_ids(company: &str, user: &str) -> Result<(), BusinessError> {
    if company.is_empty() || user.is_empty() {
        Err(permission_required())
    } else {
        Ok(())
    }
}

fn push_unique(list: &mut Vec<String>, values: Vec<String>) {
    for value in values {
        if !list.contains(&value) {
            list.push(value);
        }
    }
}

/// Company-wide holding actor from the user's own assignment rows
/// and their published role rows (order preserved, first row wins
/// for the single-valued fields). No session fact exists on this
/// trait, so `session_id` stays empty and `assignment_id` is the
/// first assignment's id in the retained `ORDER BY user_id, role`
/// read order; people-core consumes only `users`, `assignments`
/// and `roles` from the result.
fn actor_from_facts(
    company: &str,
    user: &str,
    assignments: &[Value],
    roles: &[Value],
) -> IamConsoleActor {
    let first = assignments.first();
    let mut permissions = Vec::new();
    let mut grantable = Vec::new();
    for role in roles {
        let perms = match role.get("permissions") {
            Some(Value::Array(_)) => string_list(role, "permissions"),
            _ => string_list(role, "permissions_json"),
        };
        push_unique(&mut permissions, perms);
        push_unique(&mut grantable, string_list(role, "grantable_json"));
    }
    let person_id = first
        .map(|row| text_of(row, "person_id"))
        .filter(|value| !value.is_empty());
    IamConsoleActor {
        user_id: user.to_owned(),
        assignment_id: first.map(|row| text_of(row, "id")).unwrap_or_default(),
        company_id: company.to_owned(),
        session_id: String::new(),
        holding_id: None,
        scope_kind: "holding".to_owned(),
        scope_node_id: None,
        branch_id: None,
        department_id: None,
        platform: false,
        role: first.map(|row| text_of(row, "role")).unwrap_or_default(),
        permissions,
        grantable_permissions: grantable,
        person_id,
        fresh_until: None,
    }
}

/// Pool-backed `IamOverviewPort`: `holding` serves the company
/// reads, `control` the account/MFA/session reads.
pub struct PgIamOverview {
    holding: DatabasePool,
    control: DatabasePool,
}

impl PgIamOverview {
    pub fn new(holding: DatabasePool, control: DatabasePool) -> Self {
        Self { holding, control }
    }
}

impl IamOverviewPort for PgIamOverview {
    fn overview(&self, company: &str, user: &str) -> CoreFuture<'_, Value> {
        let company = company.to_owned();
        let user = user.to_owned();
        Box::pin(async move {
            check_ids(&company, &user)?;
            let definitions = permission_catalog()?.definitions().to_vec();
            let mut holding_conn = self
                .holding
                .raw()
                .acquire()
                .await
                .map_err(|_| unavailable())?;
            let mut control_conn = self
                .control
                .raw()
                .acquire()
                .await
                .map_err(|_| unavailable())?;
            let console = PgIamConsole::with_control(&mut holding_conn, &mut control_conn);
            let mut ports = ConsoleReadsWithSessions::new(
                console,
                PgConsoleSessionSource::pg(self.control.clone()),
            );
            let provisional = actor_from_facts(&company, &user, &[], &[]);
            let own = ports.assignments(&provisional, true).await?;
            let mut role_ids: Vec<String> = Vec::new();
            for row in &own {
                let role_id = text_of(row, "role");
                if !role_ids.contains(&role_id) {
                    role_ids.push(role_id);
                }
            }
            let mut roles = Vec::new();
            for role_id in &role_ids {
                if let Some(role) = ports.role(&company, role_id).await? {
                    roles.push(role);
                }
            }
            let actor = actor_from_facts(&company, &user, &own, &roles);
            iam_overview(&definitions, &mut ports, &actor, false, now_ms()).await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn empty_ids_fail_closed() {
        assert!(check_ids("", "u-1").is_err());
        assert!(check_ids("c-1", "").is_err());
        assert!(check_ids("c-1", "u-1").is_ok());
    }

    #[test]
    fn actor_unions_role_permissions_in_order() {
        let assignments = vec![json!({
            "id": "a-1", "role": "r-1", "person_id": "p-1",
        })];
        let roles = vec![
            json!({
                "id": "r-1",
                "permissions": ["iam.read", "iam.manage"],
                "grantable_json": ["iam.read"],
            }),
            json!({
                "id": "r-2",
                "permissions_json": "[\"iam.manage\",\"iam.review\"]",
                "grantable_json": [],
            }),
        ];
        let actor = actor_from_facts("c-1", "u-1", &assignments, &roles);
        assert_eq!(actor.company_id, "c-1");
        assert_eq!(actor.user_id, "u-1");
        assert_eq!(actor.assignment_id, "a-1");
        assert_eq!(actor.role, "r-1");
        assert_eq!(actor.scope_kind, "holding");
        assert!(!actor.platform);
        assert_eq!(actor.person_id.as_deref(), Some("p-1"));
        assert_eq!(
            actor.permissions,
            vec![
                "iam.read".to_owned(),
                "iam.manage".to_owned(),
                "iam.review".to_owned()
            ]
        );
        assert_eq!(actor.grantable_permissions, vec!["iam.read".to_owned()]);
    }

    #[test]
    fn actor_without_assignments_has_no_permissions() {
        let actor = actor_from_facts("c-1", "u-1", &[], &[]);
        assert!(actor.permissions.is_empty());
        assert!(actor.assignment_id.is_empty());
        assert!(actor.role.is_empty());
        assert!(actor.person_id.is_none());
    }
}
