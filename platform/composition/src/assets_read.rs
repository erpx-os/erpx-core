use erpx_assets_server::public::native_read::{
    BindField, invalid, is_owner_read, plan as registry_plan,
};
use erpx_assets_server::public::native_read_http::{
    NativeReadActorFuture, NativeReadActorPort, NativeReadPlanBackend, NativeReadPlanFuture,
    NativeReadPlanRequest, NativeReadPlanScope, NativeReadPlanTarget, ValidatedActor,
    native_assets_read_router, plan,
};
use erpx_assets_server::public::{ReadScope, bind};
use erpx_platform_runtime_server::public::http_support::{HeaderMap, HeaderName, Router};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Map, Value};
use sqlx::postgres::{PgArguments, PgRow};
use sqlx::query::Query;
use sqlx::{AssertSqlSafe, Column, PgConnection, Row, TypeInfo};
use std::sync::Arc;

pub struct AssetsReadPlanBackend;

impl NativeReadPlanBackend for AssetsReadPlanBackend {
    fn plan<'a>(&'a self, request: NativeReadPlanRequest<'a>) -> NativeReadPlanFuture<'a> {
        let result = plan(request.kind, request.scope, request.actor);
        Box::pin(async move { result })
    }
}

pub struct AssetsReadExecuteBackend {
    pool: DatabasePool,
}

impl AssetsReadExecuteBackend {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

pub struct HeaderAssetsReadActor;

const BRANCH_HEADERS: &[&'static str] = &[
    "x-erpx-workspace-branch",
    "x-erpx-context-branch",
    "x-erpx-context-branch-id",
];
const DEPARTMENT_HEADERS: &[&'static str] = &[
    "x-erpx-workspace-department",
    "x-erpx-context-department",
    "x-erpx-context-department-id",
];

fn unauthenticated() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "UNAUTHENTICATED",
        "Sign in to continue.",
    )
}

fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<String>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(unauthenticated());
    }
    match first {
        None => Ok(None),
        Some(value) => value
            .to_str()
            .map(str::to_owned)
            .map(Some)
            .map_err(|_| unauthenticated()),
    }
}

fn valid_value(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 200
        && !value.bytes().any(|b| b <= b' ' || b == 0x7f)
}

fn required_header(headers: &HeaderMap, name: HeaderName) -> Result<String, BusinessError> {
    unique_header(headers, name)?
        .filter(|value| valid_value(value))
        .ok_or_else(unauthenticated)
}

fn optional_header(
    headers: &HeaderMap,
    name: HeaderName,
) -> Result<Option<String>, BusinessError> {
    match unique_header(headers, name)? {
        None => Ok(None),
        Some(value) if valid_value(&value) => Ok(Some(value)),
        Some(_) => Err(unauthenticated()),
    }
}

fn optional_node(
    headers: &HeaderMap,
    names: &[&'static str],
) -> Result<Option<String>, BusinessError> {
    let mut found: Option<String> = None;
    for &name in names {
        if let Some(value) = optional_header(headers, HeaderName::from_static(name))? {
            match &found {
                None => found = Some(value),
                Some(existing) if *existing == value => {}
                Some(_) => return Err(unauthenticated()),
            }
        }
    }
    Ok(found)
}

fn optional_number(headers: &HeaderMap, name: HeaderName) -> Result<Option<i64>, BusinessError> {
    match unique_header(headers, name)? {
        None => Ok(None),
        Some(value) => value
            .parse::<i64>()
            .map(Some)
            .map_err(|_| unauthenticated()),
    }
}

impl NativeReadActorPort for HeaderAssetsReadActor {
    fn actor<'a>(
        &'a self,
        _host: &'a str,
        _holding_slug: &'a str,
        headers: &'a HeaderMap,
    ) -> NativeReadActorFuture<'a> {
        Box::pin(async move {
            let company_id = required_header(
                headers,
                HeaderName::from_static("x-erpx-context-company"),
            )?;
            let user_id = optional_header(headers, HeaderName::from_static("x-erpx-context-user"))?;
            let assignment_id = optional_header(
                headers,
                HeaderName::from_static("x-erpx-context-assignment"),
            )?;
            let role = optional_header(headers, HeaderName::from_static("x-erpx-context-role"))?;
            let trio = [
                user_id.is_some(),
                assignment_id.is_some(),
                role.is_some(),
            ];
            if trio.iter().any(|present| *present) && !trio.iter().all(|present| *present) {
                return Err(unauthenticated());
            }
            Ok(ValidatedActor {
                company_id,
                assignment_id,
                user_id,
                role,
                branch_id: optional_node(headers, BRANCH_HEADERS)?,
                department_id: optional_node(headers, DEPARTMENT_HEADERS)?,
                assignment_version: optional_number(
                    headers,
                    HeaderName::from_static("x-erpx-context-assignment-version"),
                )?,
                role_revision: None,
                session_id: optional_header(
                    headers,
                    HeaderName::from_static("x-erpx-context-session"),
                )?,
                identity_version: None,
                emergency_until: None,
                revision: optional_number(
                    headers,
                    HeaderName::from_static("x-erpx-context-revision"),
                )?,
                hr_appointment_version: None,
            })
        })
    }
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ASSETS_READ_PLAN_UNAVAILABLE",
        "The Assets read service is unavailable.",
    )
}

fn executes(kind: &str) -> bool {
    is_owner_read(kind)
}

fn integer_field(field: BindField) -> bool {
    matches!(
        field,
        BindField::FromMs
            | BindField::ToMs
            | BindField::AssignmentVersion
            | BindField::RoleRevision
            | BindField::IdentityVersion
            | BindField::EmergencyUntil
            | BindField::Revision
            | BindField::HrAppointmentVersion
    )
}

fn renumber_placeholders(sql: &str, bind_count: usize) -> Result<String, BusinessError> {
    let mut out = String::with_capacity(sql.len() + bind_count * 2);
    let mut index = 0usize;
    for ch in sql.chars() {
        if ch == '?' {
            index += 1;
            out.push('$');
            out.push_str(&index.to_string());
        } else {
            out.push(ch);
        }
    }
    if index != bind_count {
        return Err(unavailable());
    }
    Ok(out)
}

fn scope_of<'a>(scope: &'a NativeReadPlanScope, actor: &'a ValidatedActor) -> ReadScope<'a> {
    ReadScope {
        asset_id: scope.asset_id.as_deref(),
        company_id: Some(actor.company_id.as_str()),
        is_base: scope.is_base,
        target_id: scope.target_id.as_deref(),
        assignment_id: actor.assignment_id.as_deref(),
        user_id: actor.user_id.as_deref(),
        role: actor.role.as_deref(),
        branch_id: actor.branch_id.as_deref(),
        department_id: actor.department_id.as_deref(),
        finance_asset_id: scope.finance_asset_id.as_deref(),
        witness: scope.witness.as_deref(),
        from_ms: scope.from_ms,
        to_ms: scope.to_ms,
        assignment_version: actor.assignment_version,
        role_revision: actor.role_revision,
        session_id: actor.session_id.as_deref(),
        identity_version: actor.identity_version,
        emergency_until: actor.emergency_until,
        revision: actor.revision,
        hr_appointment_version: actor.hr_appointment_version,
    }
}

type BoundQuery<'q> = Query<'q, sqlx::Postgres, PgArguments>;

fn bind_query<'q>(
    mut query: BoundQuery<'q>,
    fields: &[BindField],
    binds: &'q [Option<String>],
) -> BoundQuery<'q> {
    for (field, value) in fields.iter().zip(binds.iter()) {
        if integer_field(*field) {
            let parsed = value.as_deref().and_then(|raw| raw.parse::<i64>().ok());
            query = query.bind(parsed);
        } else {
            query = query.bind(value.as_deref());
        }
    }
    query
}

fn row_json(row: &PgRow) -> Value {
    fn int<T>(row: &PgRow, name: &str) -> Option<Value>
    where
        T: for<'r> sqlx::Decode<'r, sqlx::Postgres> + sqlx::Type<sqlx::Postgres>,
        i64: From<T>,
    {
        row.try_get::<Option<T>, _>(name)
            .ok()
            .flatten()
            .map(|value| Value::from(i64::from(value)))
    }
    let mut object = Map::new();
    for column in row.columns() {
        let name = column.name();
        let value = match column.type_info().name() {
            "INT2" => int::<i16>(row, name),
            "INT4" => int::<i32>(row, name),
            "INT8" => int::<i64>(row, name),
            "FLOAT4" => row
                .try_get::<Option<f32>, _>(name)
                .ok()
                .flatten()
                .map(|value| Value::from(f64::from(value))),
            "FLOAT8" => row
                .try_get::<Option<f64>, _>(name)
                .ok()
                .flatten()
                .map(Value::from),
            "BOOL" => row
                .try_get::<Option<bool>, _>(name)
                .ok()
                .flatten()
                .map(Value::from),
            "JSON" | "JSONB" => row
                .try_get::<Option<sqlx::types::Json<Value>>, _>(name)
                .ok()
                .flatten()
                .map(|json| json.0),
            "TEXT" | "VARCHAR" | "BPCHAR" | "NAME" | "CHAR" => row
                .try_get::<Option<String>, _>(name)
                .ok()
                .flatten()
                .map(Value::from),
            _ => row
                .try_get::<Option<i64>, _>(name)
                .ok()
                .flatten()
                .map(Value::from)
                .or_else(|| {
                    row.try_get::<Option<f64>, _>(name)
                        .ok()
                        .flatten()
                        .map(Value::from)
                })
                .or_else(|| {
                    row.try_get::<Option<bool>, _>(name)
                        .ok()
                        .flatten()
                        .map(Value::from)
                })
                .or_else(|| {
                    row.try_get::<Option<String>, _>(name)
                        .ok()
                        .flatten()
                        .map(Value::from)
                })
                .or_else(|| {
                    row.try_get::<Option<sqlx::types::Json<Value>>, _>(name)
                        .ok()
                        .flatten()
                        .map(|json| json.0)
                }),
        }
        .unwrap_or(Value::Null);
        object.insert(name.to_owned(), value);
    }
    Value::Object(object)
}

async fn fetch_rows(
    connection: &mut PgConnection,
    sql: String,
    fields: Vec<BindField>,
    binds: Vec<Option<String>>,
) -> Result<Vec<Value>, BusinessError> {
    let query = bind_query(sqlx::query(AssertSqlSafe(sql)), &fields, &binds);
    let rows = query
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    Ok(rows.iter().map(row_json).collect())
}

impl NativeReadPlanBackend for AssetsReadExecuteBackend {
    fn plan<'a>(&'a self, request: NativeReadPlanRequest<'a>) -> NativeReadPlanFuture<'a> {
        Box::pin(async move {
            if !executes(request.kind) {
                return plan(request.kind, request.scope, request.actor);
            }
            let planned = plan(request.kind, request.scope, request.actor)?;
            let caller = planned
                .get("caller")
                .and_then(Value::as_str)
                .ok_or_else(invalid)?
                .to_owned();
            let bound = bind(request.kind, &scope_of(request.scope, request.actor))?;
            let entry = registry_plan(request.kind).ok_or_else(invalid)?;
            let fields = entry.binds.to_vec();
            let sql = renumber_placeholders(bound.sql, bound.binds.len())?;
            let kind = bound.kind;
            let binds = bound.binds.clone();
            let unit = PgUnitOfWork::new(self.pool.clone());
            let rows = unit
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let sql = sql.clone();
                    let fields = fields.clone();
                    let binds = binds.clone();
                    Box::pin(async move {
                        fetch_rows(connection, sql, fields, binds)
                            .await
                            .map_err(PgTransactionError::from)
                    })
                })
                .await
                .map_err(|error| match error {
                    PgTransactionError::Business(error) => error,
                    PgTransactionError::Persistence(_) => unavailable(),
                })?;
            Ok(serde_json::json!({
                "kind": kind,
                "caller": caller,
                "rows": rows,
            }))
        })
    }
}

pub fn assets_read_composed_router(
    host: impl Into<String>,
    holding_slug: impl Into<String>,
    origin: impl Into<String>,
) -> Result<Router, BusinessError> {
    native_assets_read_router(vec![NativeReadPlanTarget {
        host: host.into(),
        holding_slug: holding_slug.into(),
        origin: origin.into(),
        backend: Arc::new(AssetsReadPlanBackend),
        actor: Some(Arc::new(HeaderAssetsReadActor)),
    }])
}

pub fn assets_read_all_composed_router(
    targets: Vec<(String, String, String)>,
) -> Result<Router, BusinessError> {
    native_assets_read_router(
        targets
            .into_iter()
            .map(|(host, holding_slug, origin)| NativeReadPlanTarget {
                host,
                holding_slug,
                origin,
                backend: Arc::new(AssetsReadPlanBackend),
                actor: Some(Arc::new(HeaderAssetsReadActor)),
            })
            .collect(),
    )
}

pub fn assets_read_execute_composed_router(
    host: impl Into<String>,
    holding_slug: impl Into<String>,
    origin: impl Into<String>,
    pool: DatabasePool,
) -> Result<Router, BusinessError> {
    native_assets_read_router(vec![NativeReadPlanTarget {
        host: host.into(),
        holding_slug: holding_slug.into(),
        origin: origin.into(),
        backend: Arc::new(AssetsReadExecuteBackend::new(pool)),
        actor: Some(Arc::new(HeaderAssetsReadActor)),
    }])
}

pub fn assets_read_execute_all_composed_router(
    targets: Vec<(String, String, String, DatabasePool)>,
) -> Result<Router, BusinessError> {
    native_assets_read_router(
        targets
            .into_iter()
            .map(|(host, holding_slug, origin, pool)| NativeReadPlanTarget {
                host,
                holding_slug,
                origin,
                backend: Arc::new(AssetsReadExecuteBackend::new(pool)),
                actor: Some(Arc::new(HeaderAssetsReadActor)),
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_assets_server::public::native_read::{
        LK_ASSIGNMENT, RD_ATTACHMENT_DESCRIPTOR, guard_kinds, kinds, lock_kinds, predicate_kinds,
    };
    use erpx_platform_runtime_server::public::http_support::{
        Body, HeaderMap, Request, StatusCode, body::to_bytes,
    };
    use tower::ServiceExt;

    fn scope() -> NativeReadPlanScope {
        NativeReadPlanScope {
            asset_id: Some("asset-1".into()),
            is_base: Some(true),
            target_id: Some("target-1".into()),
            finance_asset_id: Some("finance-1".into()),
            witness: Some("witness-1".into()),
            from_ms: Some(1_704_067_200_000),
            to_ms: Some(1_735_689_600_000),
        }
    }

    fn actor() -> ValidatedActor {
        ValidatedActor {
            company_id: "company-1".into(),
            assignment_id: Some("assignment-1".into()),
            user_id: Some("user-1".into()),
            role: Some("owner".into()),
            branch_id: None,
            department_id: Some("department-1".into()),
            assignment_version: Some(7),
            role_revision: Some(3),
            session_id: Some("session-1".into()),
            identity_version: Some(2),
            emergency_until: Some(9_999_999_999_999),
            revision: Some(5),
            hr_appointment_version: Some(11),
        }
    }

    #[test]
    fn renumber_rejects_placeholder_drift() {
        assert_eq!(
            renumber_placeholders("SELECT ? , ?", 2).unwrap(),
            "SELECT $1 , $2"
        );
        assert_eq!(
            renumber_placeholders("SELECT ?", 2).unwrap_err().code,
            "ASSETS_READ_PLAN_UNAVAILABLE"
        );
    }

    #[test]
    fn integer_binds_are_numeric_channels_only() {
        let all = [
            BindField::AssetId,
            BindField::CompanyId,
            BindField::IsBase,
            BindField::TargetId,
            BindField::AssignmentId,
            BindField::UserId,
            BindField::Role,
            BindField::BranchId,
            BindField::DepartmentId,
            BindField::FinanceAssetId,
            BindField::Witness,
            BindField::FromMs,
            BindField::ToMs,
            BindField::AssignmentVersion,
            BindField::RoleRevision,
            BindField::SessionId,
            BindField::IdentityVersion,
            BindField::EmergencyUntil,
            BindField::Revision,
            BindField::HrAppointmentVersion,
        ];
        let flags: Vec<bool> = all.iter().map(|field| integer_field(*field)).collect();
        assert_eq!(
            flags,
            vec![
                false, false, false, false, false, false, false, false, false, false, false,
                true, true, true, true, false, true, true, true, true,
            ]
        );
        assert!(!integer_field(BindField::CompanyId));
        assert!(!integer_field(BindField::IsBase));
        assert!(!integer_field(BindField::SessionId));
    }

    #[test]
    fn execute_dispatch_covers_owner_reads_only() {
        assert!(kinds().count() > 0);
        for kind in kinds() {
            assert!(executes(kind), "{kind}");
        }
        for kind in guard_kinds().chain(lock_kinds()).chain(predicate_kinds()) {
            assert!(!executes(kind), "{kind}");
        }
        assert!(!executes("bogus.read"));
        assert!(!executes(""));
    }

    #[tokio::test]
    async fn plan_backend_still_returns_exact_statements() {
        let headers = HeaderMap::new();
        let scope = scope();
        let actor = actor();
        let backend = AssetsReadPlanBackend;
        let read = backend
            .plan(NativeReadPlanRequest {
                host: "acme.example.test",
                holding_slug: "acme",
                headers: &headers,
                kind: RD_ATTACHMENT_DESCRIPTOR,
                scope: &scope,
                actor: &actor,
            })
            .await
            .unwrap();
        assert_eq!(read["kind"], RD_ATTACHMENT_DESCRIPTOR);
        assert!(read.get("statement").is_none());
        assert_eq!(
            read["caller"],
            registry_plan(RD_ATTACHMENT_DESCRIPTOR).unwrap().caller
        );
        assert_eq!(
            bind(RD_ATTACHMENT_DESCRIPTOR, &scope_of(&scope, &actor))
                .unwrap()
                .binds,
            vec![Some("target-1".to_owned()), Some("company-1".to_owned())]
        );
        let lock = backend
            .plan(NativeReadPlanRequest {
                host: "acme.example.test",
                holding_slug: "acme",
                headers: &headers,
                kind: LK_ASSIGNMENT,
                scope: &scope,
                actor: &actor,
            })
            .await
            .unwrap();
        assert!(lock.get("statement").is_none());
        assert_eq!(lock["caller"], registry_plan(LK_ASSIGNMENT).unwrap().caller);
        assert_eq!(
            bind(LK_ASSIGNMENT, &scope_of(&scope, &actor)).unwrap().binds,
            vec![Some("assignment-1".to_owned()), Some("company-1".to_owned())]
        );
        let error = backend
            .plan(NativeReadPlanRequest {
                host: "acme.example.test",
                holding_slug: "acme",
                headers: &headers,
                kind: "bogus.read",
                scope: &scope,
                actor: &actor,
            })
            .await
            .unwrap_err();
        assert_eq!(error.code, "ASSETS_READ_PLAN_INVALID");
    }

    #[test]
    fn composed_router_rejects_invalid_target_configuration() {
        let duplicate = (
            "acme.example.test".to_owned(),
            "acme".to_owned(),
            "https://acme.example.test".to_owned(),
        );
        assert_eq!(
            assets_read_all_composed_router(vec![duplicate.clone(), duplicate])
                .unwrap_err()
                .code,
            "ASSETS_READ_ROUTE_CONFIG_INVALID"
        );
        assert!(
            assets_read_all_composed_router(vec![(
                "acme.example.test".into(),
                "acme".into(),
                "https://acme.example.test".into(),
            )])
            .is_ok()
        );
    }

    async fn post(path: &str, origin: &str, body: &str) -> (StatusCode, Value) {
        let router =
            assets_read_composed_router("acme.example.test", "acme", "https://acme.example.test")
                .unwrap();
        let request = Request::builder()
            .method("POST")
            .uri(path)
            .header("host", "acme.example.test")
            .header("origin", origin)
            .header("content-type", "application/json")
            .header("x-erpx-context-company", "company-1")
            .header("x-erpx-context-user", "user-1")
            .header("x-erpx-context-assignment", "assignment-1")
            .header("x-erpx-context-role", "owner")
            .body(Body::from(body.to_owned()))
            .unwrap();
        let response = router.oneshot(request).await.unwrap();
        let status = response.status();
        let bytes = to_bytes(response.into_body(), 8192).await.unwrap();
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }

    #[tokio::test]
    async fn route_preserves_not_found_and_origin_semantics() {
        let body = r#"{"kind":"asset-attachment-descriptor","scope":{"targetId":"target-1"}}"#;
        let (status, payload) = post(
            "/api/v1/holdings/unknown/assets/read-plan",
            "https://acme.example.test",
            body,
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(payload["error"]["code"], "NOT_FOUND");
        let (status, payload) = post(
            "/api/v1/holdings/acme/assets/read-plan",
            "https://evil.example.test",
            body,
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(payload["error"]["code"], "ORIGIN_FORBIDDEN");
        let (status, payload) = post(
            "/api/v1/holdings/acme/assets/guard-plan",
            "https://acme.example.test",
            body,
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(payload["error"]["code"], "ASSETS_READ_PLAN_INVALID");
        let (status, payload) = post(
            "/api/v1/holdings/acme/assets/read-plan",
            "https://acme.example.test",
            body,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(payload["data"]["kind"], RD_ATTACHMENT_DESCRIPTOR);
        assert!(payload["data"].get("statement").is_none());
        assert_eq!(
            payload["data"]["caller"],
            registry_plan(RD_ATTACHMENT_DESCRIPTOR).unwrap().caller
        );
        assert_eq!(
            bind(RD_ATTACHMENT_DESCRIPTOR, &scope_of(&scope(), &actor()))
                .unwrap()
                .binds,
            vec![Some("target-1".to_owned()), Some("company-1".to_owned())]
        );
    }
}
