use super::*;
use crate::adapters::transit_guard;

pub(super) async fn plan_guard(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let t = target(&state, &headers, &slug)?;
        if unique(&headers, ORIGIN_HEADER)?.is_some_and(|v| v != t.origin) {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            ));
        }
        let key = unique(&headers, KEY_HEADER)?
            .filter(|v| !v.is_empty())
            .ok_or_else(|| {
                BusinessError::invalid("COMMAND_KEY_REQUIRED", "Use a valid Idempotency-Key.")
            })
            .and_then(CommandKey::new)?;
        if request.uri().query().is_some() {
            return Err(invalid());
        }
        let body = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| invalid())?;
        let raw: Value = serde_json::from_slice(&body).map_err(|_| invalid())?;
        let mut command = bounded_command(&raw)?;
        if !command.kind.starts_with("inventory_guard_") {
            return Err(invalid());
        }
        let guard = crate::adapters::native_command_sql::guard_statement(&command.kind)
            .ok_or_else(invalid)?;
        if command.values.len() != guard.bind_count {
            return Err(invalid());
        }
        let step = command
            .operation
            .as_deref()
            .filter(|value| !value.is_empty() && value.chars().count() <= 180)
            .filter(|value| {
                value
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.'))
            })
            .ok_or_else(invalid)?
            .to_owned();
        let executor = state
            .plan_executor
            .as_ref()
            .ok_or_else(crate::adapters::inventory_plan_execute::unavailable)?;
        let scope = actor(&headers)?;
        transit_guard::require_guard(&command.kind, &scope, &command.values, None)?;
        transit_guard::pin_transit_guard_binds(&command.kind, &mut command.values, &scope);
        let sql = format!(
            "INSERT INTO command_assertions(command_id,step,ok) VALUES(?,?,CASE WHEN ({}) THEN 1 ELSE 0 END)",
            guard.condition
        );
        let mut values = Vec::with_capacity(command.values.len() + 2);
        values.push(Value::String(key.as_str().to_owned()));
        values.push(Value::String(step));
        values.extend(command.values.iter().cloned());
        let mut data = serde_json::json!({
            "statements": [{ "sql": sql, "values": values }]
        });
        let executed = executor
            .execute_plan(InventoryPlanExecuteRequest {
                host: &t.host,
                holding_slug: &t.holding_slug,
                company_id: &scope.company,
                headers: &headers,
                kind: &command.kind,
                values: &command.values,
                actor: Some(scope.clone()),
            })
            .await?;
        data = with_executed(data, executed)?;
        Ok(data)
    }
    .await;
    match result {
        Ok(data) => bounded(serde_json::json!({"data": data})),
        Err(e) => error_response(e),
    }
}

pub(super) async fn company_plan_guard(
    State(state): State<Arc<AppState>>,
    Path(company_id): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        if !state.companies.contains_key(&company_id) {
            return Err(missing());
        }
        let has_query = request.uri().query().is_some();
        let body = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| invalid())?;
        if transit_guard::transit_origin(&body) {
            match (
                state.company_origins.get(&company_id),
                unique(&headers, ORIGIN_HEADER)?,
            ) {
                (Some(expected), Some(origin)) if origin == expected.as_str() => {}
                _ => {
                    return Err(BusinessError::new(
                        FailureKind::Forbidden,
                        "ORIGIN_FORBIDDEN",
                        "Use the application origin.",
                    ));
                }
            }
        }
        let key = unique(&headers, KEY_HEADER)?
            .filter(|v| !v.is_empty())
            .ok_or_else(|| {
                BusinessError::invalid("COMMAND_KEY_REQUIRED", "Use a valid Idempotency-Key.")
            })
            .and_then(CommandKey::new)?;
        if has_query {
            return Err(invalid());
        }
        let raw: Value = serde_json::from_slice(&body).map_err(|_| invalid())?;
        let mut command = bounded_command(&raw)?;
        if !command.kind.starts_with("inventory_guard_") {
            return Err(invalid());
        }
        let guard = crate::adapters::native_command_sql::guard_statement(&command.kind)
            .ok_or_else(invalid)?;
        if command.values.len() != guard.bind_count {
            return Err(invalid());
        }
        let step = command
            .operation
            .as_deref()
            .filter(|value| !value.is_empty() && value.chars().count() <= 180)
            .filter(|value| {
                value
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.'))
            })
            .ok_or_else(invalid)?
            .to_owned();
        let executor = state
            .plan_executor
            .as_ref()
            .ok_or_else(crate::adapters::inventory_plan_execute::unavailable)?;
        let scope = actor(&headers)?;
        transit_guard::require_guard(&command.kind, &scope, &command.values, Some(&company_id))?;
        transit_guard::pin_transit_guard_binds(&command.kind, &mut command.values, &scope);
        let sql = format!(
            "INSERT INTO command_assertions(command_id,step,ok) VALUES(?,?,CASE WHEN ({}) THEN 1 ELSE 0 END)",
            guard.condition
        );
        let mut values = Vec::with_capacity(command.values.len() + 2);
        values.push(Value::String(key.as_str().to_owned()));
        values.push(Value::String(step));
        values.extend(command.values.iter().cloned());
        let mut data = serde_json::json!({
            "statements": [{ "sql": sql, "values": values }]
        });
        let executed = executor
            .execute_plan(InventoryPlanExecuteRequest {
                host: "",
                holding_slug: "",
                company_id: &company_id,
                headers: &headers,
                kind: &command.kind,
                values: &command.values,
                actor: Some(scope.clone()),
            })
            .await?;
        data = with_executed(data, executed)?;
        Ok(data)
    }
    .await;
    match result {
        Ok(data) => bounded(serde_json::json!({"data": data})),
        Err(e) => error_response(e),
    }
}
