use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use crate::domain::native_command::invalid;

pub(crate) fn transit_guard(kind: &str) -> bool {
    matches!(
        kind,
        crate::adapters::native_command_sql::GUARD_ATTACHMENT_OWNER_TRANSIT
            | crate::adapters::native_command_sql::GUARD_TRANSIT_FILE_OWNER
            | crate::adapters::native_command_sql::GUARD_TRANSIT_AUTHORITY
            | crate::adapters::native_command_sql::GUARD_ATTACHMENT_OWNER_TRANSFERS_TRANSIT_PARENT
    )
}
pub(crate) fn transit_origin(body: &[u8]) -> bool {
    serde_json::from_slice::<Value>(body)
        .ok()
        .and_then(|v| v.get("kind").and_then(Value::as_str).map(transit_guard))
        .unwrap_or(false)
}
pub(crate) fn require_guard(
    kind: &str,
    scope: &crate::domain::native_command::ActorScope,
    values: &[Value],
    company: Option<&str>,
) -> Result<(), BusinessError> {
    if let Some(company) = company {
        scope.check_company(company)?;
    }
    if !transit_guard(kind) {
        return scope.require(crate::application::native_command::WRITE_PERMISSION);
    }
    let authority = kind == crate::adapters::native_command_sql::GUARD_TRANSIT_AUTHORITY;
    scope.require(crate::application::native_command::READ_PERMISSION)?;
    if authority {
        if !scope.has(crate::application::native_command::PREPARE_PERMISSION)
            && !scope.has(crate::application::native_command::TRANSFER_REVIEW_PERMISSION)
            && !scope.has(crate::application::native_command::FINANCE_APPROVE_PERMISSION)
        {
            return Err(crate::domain::native_command::forbidden());
        }
    } else {
        scope.require(crate::application::native_command::PREPARE_PERMISSION)?;
    }
    if kind == crate::adapters::native_command_sql::GUARD_ATTACHMENT_OWNER_TRANSFERS_TRANSIT_PARENT
    {
        for index in [0, 3] {
            match values.get(index).and_then(Value::as_str) {
                Some(value) if !value.is_empty() => {}
                _ => return Err(invalid()),
            }
        }
        for index in [2, 4] {
            if values.get(index).and_then(Value::as_i64).is_none() {
                return Err(invalid());
            }
        }
    }
    if authority {
        let target = values.get(0).and_then(Value::as_str).ok_or_else(invalid)?;
        let duplicate = values.get(1).and_then(Value::as_str).ok_or_else(invalid)?;
        if target != duplicate {
            return Err(crate::domain::native_command::forbidden());
        }
    }
    let bind_company = if authority {
        values.get(2)
    } else {
        values.get(1)
    }
    .and_then(Value::as_str)
    .ok_or_else(invalid)?;
    scope.check_company(bind_company)?;
    if kind == crate::adapters::native_command_sql::GUARD_ATTACHMENT_OWNER_TRANSFERS_TRANSIT_PARENT
    {
        for index in [5, 6] {
            match (scope.branch.as_deref(), values.get(index)) {
                (Some(branch), Some(value)) if value.as_str() == Some(branch) => {}
                (None, Some(value)) if value.is_null() => {}
                (_, Some(value)) if value.is_null() || value.is_string() => {
                    return Err(crate::domain::native_command::forbidden());
                }
                _ => return Err(invalid()),
            }
        }
        let assignment = values
            .get(7)
            .and_then(Value::as_str)
            .ok_or_else(invalid)?;
        if assignment != scope.assignment {
            return Err(crate::domain::native_command::forbidden());
        }
        let user = values
            .get(8)
            .and_then(Value::as_str)
            .ok_or_else(invalid)?;
        if user != scope.user {
            return Err(crate::domain::native_command::forbidden());
        }
        let version = values
            .get(9)
            .and_then(Value::as_i64)
            .ok_or_else(invalid)?;
        if version != scope.assignment_version {
            return Err(crate::domain::native_command::forbidden());
        }
    }
    if kind == crate::adapters::native_command_sql::GUARD_ATTACHMENT_OWNER_TRANSIT {
        let assignment = values
            .get(3)
            .and_then(Value::as_str)
            .ok_or_else(invalid)?;
        if assignment != scope.assignment {
            return Err(crate::domain::native_command::forbidden());
        }
        let user = values
            .get(4)
            .and_then(Value::as_str)
            .ok_or_else(invalid)?;
        if user != scope.user {
            return Err(crate::domain::native_command::forbidden());
        }
        if values.get(5).and_then(Value::as_str).is_none() {
            return Err(invalid());
        }
        let version = values
            .get(6)
            .and_then(Value::as_i64)
            .ok_or_else(invalid)?;
        if version != scope.assignment_version {
            return Err(crate::domain::native_command::forbidden());
        }
    }
    if authority {
        if !matches!(values.get(5), Some(value) if value.is_null()) {
            return Err(invalid());
        }
        for index in [3, 4] {
            match (scope.branch.as_deref(), values.get(index)) {
                (Some(branch), Some(value)) if value.as_str() == Some(branch) => {}
                (None, Some(value)) if value.is_null() => {}
                (_, Some(value)) if value.is_null() || value.is_string() => {
                    return Err(crate::domain::native_command::forbidden());
                }
                _ => return Err(invalid()),
            }
        }
        for index in [6, 9, 12, 15] {
            let assignment = values
                .get(index)
                .and_then(Value::as_str)
                .ok_or_else(invalid)?;
            if assignment != scope.assignment {
                return Err(crate::domain::native_command::forbidden());
            }
        }
        for index in [7, 10, 13, 16] {
            let user = values
                .get(index)
                .and_then(Value::as_str)
                .ok_or_else(invalid)?;
            if user != scope.user {
                return Err(crate::domain::native_command::forbidden());
            }
        }
    }
    Ok(())
}
pub(crate) fn pin_transit_guard_binds(
    kind: &str,
    values: &mut Vec<Value>,
    scope: &crate::domain::native_command::ActorScope,
) {
    match kind {
        crate::adapters::native_command_sql::GUARD_ATTACHMENT_OWNER_TRANSIT => {
            values[1] = Value::String(scope.company.clone());
            values[3] = Value::String(scope.assignment.clone());
            values[4] = Value::String(scope.user.clone());
            values[6] = Value::from(scope.assignment_version);
        }
        crate::adapters::native_command_sql::GUARD_ATTACHMENT_OWNER_TRANSFERS_TRANSIT_PARENT => {
            values[1] = Value::String(scope.company.clone());
            let branch = match &scope.branch {
                Some(branch) => Value::String(branch.clone()),
                None => Value::Null,
            };
            values[5] = branch.clone();
            values[6] = branch;
            values[7] = Value::String(scope.assignment.clone());
            values[8] = Value::String(scope.user.clone());
            values[9] = Value::from(scope.assignment_version);
        }
        crate::adapters::native_command_sql::GUARD_TRANSIT_FILE_OWNER => {
            values[1] = Value::String(scope.company.clone());
        }
        crate::adapters::native_command_sql::GUARD_TRANSIT_AUTHORITY => {
            values[2] = Value::String(scope.company.clone());
            let branch = match &scope.branch {
                Some(branch) => Value::String(branch.clone()),
                None => Value::Null,
            };
            values[3] = branch.clone();
            values[4] = branch;
            for index in [6, 9, 12, 15] {
                values[index] = Value::String(scope.assignment.clone());
            }
            for index in [7, 10, 13, 16] {
                values[index] = Value::String(scope.user.clone());
            }
        }
        _ => {}
    }
}
