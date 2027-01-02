use super::*;

pub(super) async fn write(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let t = target(&state, &headers, &slug)?;
        let key = unique(&headers, KEY_HEADER)?
            .filter(|v| !v.is_empty())
            .ok_or_else(|| {
                BusinessError::invalid("COMMAND_KEY_REQUIRED", "Use a valid Idempotency-Key.")
            })
            .and_then(CommandKey::new)?;
        actor(&headers)?
            .require(crate::application::native_command::WRITE_PERMISSION)?;
        if request.uri().query().is_some() {
            return Err(invalid());
        }
        let body = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| invalid())?;
        let raw: Value = serde_json::from_slice(&body).map_err(|_| invalid())?;
        let command = decode(raw)?;
        t.backend
            .execute(NativeCommandHttpRequest {
                host: &t.host,
                holding_slug: &t.holding_slug,
                headers: &headers,
                command: &command,
                key: key.as_str(),
            })
            .await
    }
    .await;
    match result {
        Ok(v) => bounded(v),
        Err(e) => error_response(e),
    }
}
pub(super) async fn company_write(
    State(state): State<Arc<AppState>>,
    Path(company_id): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let backend = state.companies.get(&company_id).ok_or_else(missing)?;
        let key = unique(&headers, KEY_HEADER)?
            .filter(|v| !v.is_empty())
            .ok_or_else(|| {
                BusinessError::invalid("COMMAND_KEY_REQUIRED", "Use a valid Idempotency-Key.")
            })
            .and_then(CommandKey::new)?;
        let scope = actor(&headers)?;
        scope.check_company(&company_id)?;
        scope.require(crate::application::native_command::WRITE_PERMISSION)?;
        let body = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| invalid())?;
        let raw: Value = serde_json::from_slice(&body).map_err(|_| invalid())?;
        let command = decode(raw)?;
        backend
            .execute(NativeCommandHttpRequest {
                host: "",
                holding_slug: "",
                headers: &headers,
                command: &command,
                key: key.as_str(),
            })
            .await
    }
    .await;
    match result {
        Ok(v) => bounded(v),
        Err(e) => error_response(e),
    }
}

pub(super) async fn plan_read(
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
        if request.uri().query().is_some() {
            return Err(invalid());
        }
        let body = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| invalid())?;
        let raw: Value = serde_json::from_slice(&body).map_err(|_| invalid())?;
        let command = bounded_command(&raw)?;
        let is_read = crate::adapters::native_command_sql::read_statement(&command.kind).is_some();
        let statement = crate::adapters::native_command_sql::read_statement(&command.kind)
            .or_else(|| crate::adapters::native_command_sql::write_statement(&command.kind))
            .ok_or_else(invalid)?;
        if command.values.len() != statement.bind_count {
            return Err(invalid());
        }
        let scope = actor(&headers)?;
        scope.require(if is_read {
            crate::application::native_command::READ_PERMISSION
        } else {
            crate::application::native_command::WRITE_PERMISSION
        })?;
        let mut data = serde_json::json!({
            "statements": [{ "sql": statement.sql, "values": command.values }]
        });
        if crate::adapters::inventory_plan_execute::executes_read(&command.kind) {
            let executor = state
                .plan_executor
                .as_ref()
                .ok_or_else(crate::adapters::inventory_plan_execute::unavailable)?;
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
        }
        Ok(data)
    }
    .await;
    match result {
        Ok(data) => bounded(serde_json::json!({"data": data})),
        Err(e) => error_response(e),
    }
}

pub(super) async fn company_plan_read(
    State(state): State<Arc<AppState>>,
    Path(company_id): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        if !state.companies.contains_key(&company_id) {
            return Err(missing());
        }
        if request.uri().query().is_some() {
            return Err(invalid());
        }
        let body = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| invalid())?;
        let raw: Value = serde_json::from_slice(&body).map_err(|_| invalid())?;
        let command = bounded_command(&raw)?;
        let is_read = crate::adapters::native_command_sql::read_statement(&command.kind).is_some();
        let statement = crate::adapters::native_command_sql::read_statement(&command.kind)
            .or_else(|| crate::adapters::native_command_sql::write_statement(&command.kind))
            .ok_or_else(invalid)?;
        if command.values.len() != statement.bind_count {
            return Err(invalid());
        }
        let scope = actor(&headers)?;
        scope.check_company(&company_id)?;
        scope.require(if is_read {
            crate::application::native_command::READ_PERMISSION
        } else {
            crate::application::native_command::WRITE_PERMISSION
        })?;
        let mut data = serde_json::json!({
            "statements": [{ "sql": statement.sql, "values": command.values }]
        });
        if crate::adapters::inventory_plan_execute::executes_read(&command.kind) {
            let executor = state
                .plan_executor
                .as_ref()
                .ok_or_else(crate::adapters::inventory_plan_execute::unavailable)?;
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
        }
        Ok(data)
    }
    .await;
    match result {
        Ok(data) => bounded(serde_json::json!({"data": data})),
        Err(e) => error_response(e),
    }
}

pub(super) async fn plan_lock(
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
        if request.uri().query().is_some() {
            return Err(invalid());
        }
        let body = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| invalid())?;
        let raw: Value = serde_json::from_slice(&body).map_err(|_| invalid())?;
        let command = bounded_command(&raw)?;
        if !command.kind.starts_with("inventory_lock_") {
            return Err(invalid());
        }
        let lock = crate::adapters::native_command_sql::lock_statement(&command.kind)
            .ok_or_else(invalid)?;
        if command.values.len() != lock.bind_count {
            return Err(invalid());
        }
        let executor = state
            .plan_executor
            .as_ref()
            .ok_or_else(crate::adapters::inventory_plan_execute::unavailable)?;
        let scope = actor(&headers)?;
        scope.require(crate::application::native_command::READ_PERMISSION)?;
        let mut data = serde_json::json!({
            "statements": [{ "sql": lock.sql, "values": command.values }]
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

pub(super) async fn company_plan_lock(
    State(state): State<Arc<AppState>>,
    Path(company_id): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        if !state.companies.contains_key(&company_id) {
            return Err(missing());
        }
        if request.uri().query().is_some() {
            return Err(invalid());
        }
        let body = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| invalid())?;
        let raw: Value = serde_json::from_slice(&body).map_err(|_| invalid())?;
        let command = bounded_command(&raw)?;
        if !command.kind.starts_with("inventory_lock_") {
            return Err(invalid());
        }
        let lock = crate::adapters::native_command_sql::lock_statement(&command.kind)
            .ok_or_else(invalid)?;
        if command.values.len() != lock.bind_count {
            return Err(invalid());
        }
        let executor = state
            .plan_executor
            .as_ref()
            .ok_or_else(crate::adapters::inventory_plan_execute::unavailable)?;
        let scope = actor(&headers)?;
        scope.check_company(&company_id)?;
        scope.require(crate::application::native_command::READ_PERMISSION)?;
        let mut data = serde_json::json!({
            "statements": [{ "sql": lock.sql, "values": command.values }]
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
