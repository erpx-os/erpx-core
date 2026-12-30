use crate::domain::{
    command_json::{CommandJson, OrderedJson},
    record_identity::WorkflowRecordIdentity,
    source_ordered_json::{
        ScopedWorkAuthority, SourceOrderedFingerprintActor, SourceOrderedJson,
        source_ordered_fingerprint_metadata,
    },
};
use erpx_platform_shared_server::public::{AssignmentId, BusinessError, CompanyId, UserId};
use sha2::{Digest, Sha256};
pub use crate::domain::command_json::CommandField;
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WorkAuthority {
    pub session_id: String,
    pub revision: i64,
    pub assignment_version: i64,
}
/// Current adapter data. This type is not request-deserializable and grants no
/// work; the required owner/Identity policy validates it in the protected unit.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CommandActor {
    pub user_id: UserId,
    pub assignment_id: AssignmentId,
    pub role: String,
    pub company_id: CompanyId,
    pub branch_id: CommandField<String>,
    pub department_id: CommandField<String>,
    pub authority: CommandField<WorkAuthority>,
    pub iam: CommandField<CommandJson>,
    pub assignment_scope_kind: String,
    pub assignment_scope_node_id: Option<String>,
}
impl CommandActor {
    pub fn validate(&self) -> Result<(), BusinessError> {
        if self.role.is_empty()
            || self.role.chars().count() > 128
            || self.role.chars().any(char::is_control)
            || !matches!(
                self.assignment_scope_kind.as_str(),
                "platform" | "holding" | "branch" | "department"
            )
        {
            return Err(invalid_actor());
        }
        if let CommandField::Value(a) = &self.authority
            && (a.session_id.is_empty()
                || a.revision < 1
                || a.assignment_version < 1
                || a.revision > 9_007_199_254_740_991
                || a.assignment_version > 9_007_199_254_740_991)
        {
            return Err(invalid_actor());
        }
        Ok(())
    }
    fn authority_fields(&self) -> Result<Vec<(String, OrderedJson)>, BusinessError> {
        let mut values = vec![
            ("role".into(), OrderedJson::text(self.role.clone())),
            (
                "assignmentId".into(),
                OrderedJson::text(self.assignment_id.as_str()),
            ),
        ];
        add_json(&mut values, "iam", &self.iam)?;
        if let CommandField::Value(a) = &self.authority {
            values.extend(authority_value(a));
        }
        Ok(values)
    }
    pub fn receipt_authority(&self) -> Result<CommandJson, BusinessError> {
        self.validate()?;
        let mut values = self.authority_fields()?;
        values.push((
            "companyId".into(),
            OrderedJson::text(self.company_id.as_str()),
        ));
        add_string(&mut values, "branchId", &self.branch_id);
        add_string(&mut values, "departmentId", &self.department_id);
        values.push((
            "scopeKind".into(),
            OrderedJson::text(self.assignment_scope_kind.clone()),
        ));
        values.push((
            "scopeNodeId".into(),
            self.assignment_scope_node_id
                .as_ref()
                .map(|s| OrderedJson::text(s.clone()))
                .unwrap_or(OrderedJson::Null),
        ));
        CommandJson::from_value(OrderedJson::object(values))
    }
    pub fn outbox_payload(
        &self,
        record: &str,
        version: i64,
        state: Option<&str>,
        scope: &CommandEventScope,
    ) -> Result<CommandJson, BusinessError> {
        self.outbox_payload_value(OrderedJson::text(record), version, state, scope)
    }
    pub fn outbox_payload_source_ordered(
        &self,
        record: &WorkflowRecordIdentity,
        version: i64,
        state: Option<&str>,
        scope: &CommandEventScope,
    ) -> Result<CommandJson, BusinessError> {
        self.outbox_payload_value(record.logical_json()?.value()?, version, state, scope)
    }
    fn outbox_payload_value(
        &self,
        record: OrderedJson,
        version: i64,
        state: Option<&str>,
        scope: &CommandEventScope,
    ) -> Result<CommandJson, BusinessError> {
        let mut values = vec![
            (
                "authority".into(),
                OrderedJson::object(self.authority_fields()?),
            ),
            ("id".into(), record),
        ];
        if let Some(state) = state {
            values.push(("state".into(), OrderedJson::text(state)));
        }
        values.push((
            "companyId".into(),
            OrderedJson::text(scope.company_id.as_str()),
        ));
        add_string(&mut values, "branchId", &scope.branch_id);
        add_string(&mut values, "departmentId", &scope.department_id);
        values.push(("version".into(), OrderedJson::Number(version as f64)));
        CommandJson::from_value(OrderedJson::object(values))
    }
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CommandEventScope {
    pub company_id: CompanyId,
    pub branch_id: CommandField<String>,
    pub department_id: CommandField<String>,
}
impl From<&CommandActor> for CommandEventScope {
    fn from(a: &CommandActor) -> Self {
        Self {
            company_id: a.company_id.clone(),
            branch_id: a.branch_id.clone(),
            department_id: a.department_id.clone(),
        }
    }
}
fn authority_value(a: &WorkAuthority) -> Vec<(String, OrderedJson)> {
    vec![
        ("sessionId".into(), OrderedJson::text(a.session_id.clone())),
        ("revision".into(), OrderedJson::Number(a.revision as f64)),
        (
            "assignmentVersion".into(),
            OrderedJson::Number(a.assignment_version as f64),
        ),
    ]
}
fn add_string(values: &mut Vec<(String, OrderedJson)>, key: &str, value: &CommandField<String>) {
    match value {
        CommandField::Omitted => {}
        CommandField::Null => values.push((key.into(), OrderedJson::Null)),
        CommandField::Value(s) => values.push((key.into(), OrderedJson::text(s.clone()))),
    }
}
fn add_json(
    values: &mut Vec<(String, OrderedJson)>,
    key: &str,
    value: &CommandField<CommandJson>,
) -> Result<(), BusinessError> {
    match value {
        CommandField::Omitted => {}
        CommandField::Null => values.push((key.into(), OrderedJson::Null)),
        CommandField::Value(s) => values.push((key.into(), s.value()?)),
    }
    Ok(())
}
pub fn command_fingerprint(
    actor: &CommandActor,
    operation: &str,
    record_id: &str,
    input: &CommandJson,
) -> Result<String, BusinessError> {
    command_fingerprint_value(actor, operation, OrderedJson::text(record_id), input)
}
pub fn command_fingerprint_source_ordered(
    actor: &CommandActor,
    operation: &str,
    record_id: &WorkflowRecordIdentity,
    input: &CommandJson,
) -> Result<String, BusinessError> {
    command_fingerprint_value(actor, operation, record_id.logical_json()?.value()?, input)
}
/// Fingerprint metadata in the retained Workflow property order. A
/// `CommandActor` is metadata, not proof of authority: composition must obtain
/// it from the current Identity owner and validate it in the protected unit.
pub fn source_ordered_command_fingerprint(
    actor: &CommandActor,
    operation: &str,
    record_id: &str,
    input: &SourceOrderedJson,
) -> Result<String, BusinessError> {
    actor.validate()?;
    let branch = match &actor.branch_id {
        CommandField::Omitted => CommandField::Omitted,
        CommandField::Null => CommandField::Null,
        CommandField::Value(v) => CommandField::Value(v.as_str()),
    };
    let department = match &actor.department_id {
        CommandField::Omitted => CommandField::Omitted,
        CommandField::Null => CommandField::Null,
        CommandField::Value(v) => CommandField::Value(v.as_str()),
    };
    let authority = match &actor.authority {
        CommandField::Omitted => CommandField::Omitted,
        CommandField::Null => CommandField::Null,
        CommandField::Value(a) => CommandField::Value(ScopedWorkAuthority {
            session_id: &a.session_id,
            revision: a.revision,
            assignment_version: a.assignment_version,
        }),
    };
    Ok(source_ordered_fingerprint_metadata(
        &SourceOrderedFingerprintActor {
            user_id: actor.user_id.as_str(),
            assignment_id: actor.assignment_id.as_str(),
            role: &actor.role,
            company_id: actor.company_id.as_str(),
            branch,
            department,
            authority,
        },
        operation,
        record_id,
        input,
    ))
}

fn command_fingerprint_value(
    actor: &CommandActor,
    operation: &str,
    record_id: OrderedJson,
    input: &CommandJson,
) -> Result<String, BusinessError> {
    actor.validate()?;
    let mut values = vec![
        ("actor".into(), OrderedJson::text(actor.user_id.as_str())),
        (
            "assignment".into(),
            OrderedJson::text(actor.assignment_id.as_str()),
        ),
        ("role".into(), OrderedJson::text(actor.role.clone())),
    ];
    match &actor.authority {
        CommandField::Omitted => {}
        CommandField::Null => values.push(("authority".into(), OrderedJson::Null)),
        CommandField::Value(a) => {
            values.push(("authority".into(), OrderedJson::object(authority_value(a))))
        }
    }
    values.push((
        "company".into(),
        OrderedJson::text(actor.company_id.as_str()),
    ));
    add_string(&mut values, "branch", &actor.branch_id);
    add_string(&mut values, "department", &actor.department_id);
    values.push(("operation".into(), OrderedJson::text(operation)));
    values.push(("recordId".into(), record_id));
    values.push(("input".into(), input.value()?));
    Ok(hex::encode(Sha256::digest(
        OrderedJson::object(values).encode()?,
    )))
}
fn invalid_actor() -> BusinessError {
    BusinessError::invalid(
        "COMMAND_ACTOR_INVALID",
        "A current trusted command actor is required.",
    )
}

/// Reconstruct only the saved fingerprint fields for the explicit terminology
/// bridge; the ledger independently validates current authority before replay.
pub(crate) fn historical_actor(actor: &CommandActor, saved: &CommandJson) -> Option<CommandActor> {
    let value = saved.value().ok()?;
    if value.get("role")?.string()? != actor.role
        || value.get("assignmentId")?.string()? != actor.assignment_id.as_str()
        || value.get("companyId")?.string()? != actor.company_id.as_str()
    {
        return None;
    }
    fn same(value: Option<&OrderedJson>, field: &CommandField<String>) -> bool {
        match (field, value) {
            (CommandField::Omitted, None) | (CommandField::Null, Some(OrderedJson::Null)) => true,
            (CommandField::Value(a), Some(v)) => v.string() == Some(a.as_str()),
            _ => false,
        }
    }
    if !same(value.get("branchId"), &actor.branch_id)
        || !same(value.get("departmentId"), &actor.department_id)
    {
        return None;
    }
    let CommandField::Value(_) = actor.authority else {
        return None;
    };
    let number = |key: &str| -> Option<i64> {
        let OrderedJson::Number(v) = value.get(key)? else {
            return None;
        };
        if !v.is_finite() || v.fract() != 0.0 || *v < 1.0 || *v > 9_007_199_254_740_991.0 {
            return None;
        }
        Some(*v as i64)
    };
    let mut result = actor.clone();
    result.authority = CommandField::Value(WorkAuthority {
        session_id: value.get("sessionId")?.string()?.into(),
        revision: number("revision")?,
        assignment_version: number("assignmentVersion")?,
    });
    Some(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn role_bound_counts_unicode_scalars() {
        let actor = |role: String| CommandActor {
            user_id: UserId::new("user-1").unwrap(),
            assignment_id: AssignmentId::new("assignment").unwrap(),
            role,
            company_id: CompanyId::new("company-1").unwrap(),
            branch_id: CommandField::Omitted,
            department_id: CommandField::Omitted,
            authority: CommandField::Omitted,
            iam: CommandField::Omitted,
            assignment_scope_kind: "branch".into(),
            assignment_scope_node_id: None,
        };
        assert!(actor("é".repeat(128)).validate().is_ok());
        assert!(actor("é".repeat(129)).validate().is_err());
    }
}
