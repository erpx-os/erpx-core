use crate::adapters::collaboration_plan_execute::execute_statement;
use crate::adapters::inbox_pg::InboxTargetPort;
use crate::adapters::inbox_qualification::is_staff_notification_source_type;
use crate::adapters::inbox_targets::{
    encode_uri_component, retained_inbox_destination, source_record_label,
};
use crate::adapters::notification_statement::{
    NotificationStatement, NotificationStatementInput, plan_values_statement,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use sqlx::PgConnection;
use std::collections::BTreeMap;

pub const STAFF_NOTIFICATION_LIST_KIND: &str = "staff_notification_list";

#[derive(Clone, Debug, PartialEq)]
pub struct StaffNotificationActor {
    pub company_id: String,
    pub user_id: String,
    pub assignment_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub role: String,
    pub modules: Vec<String>,
    pub selected_at: Option<i64>,
}

impl StaffNotificationActor {
    fn validate(&self) -> Result<(), BusinessError> {
        if self.company_id.is_empty()
            || self.user_id.is_empty()
            || self.assignment_id.is_empty()
            || self.role.is_empty()
            || self
                .branch_id
                .as_ref()
                .is_some_and(|value| value.trim().is_empty())
            || self
                .department_id
                .as_ref()
                .is_some_and(|value| value.trim().is_empty())
        {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "STAFF_NOTIFICATION_ACTOR_UNPINNED",
                "This staff notification read requires the pinned current assignment.",
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct StaffNotificationScope {
    pub key: String,
    pub binds: Vec<Value>,
}

const SCOPE_PREFIXES: [&str; 21] = [
    "finance:",
    "commerce:",
    "payroll:",
    "people:",
    "count:",
    "procurement:",
    "transfer:",
    "project:",
    "quality:",
    "learning:",
    "assets:",
    "landed:",
    "manufacturing:",
    "talent:",
    "legal:",
    "crm:",
    "marketing:",
    "followup:",
    "workforce:",
    "benefits:",
    "work:",
];

fn actor_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "STAFF_NOTIFICATION_INPUT_INVALID",
        "Review the staff notification request.",
    )
}

#[derive(Clone, Debug, PartialEq)]
pub struct NativeStaffRow {
    id: String,
    record_type: String,
    record_id: String,
    record_version: i64,
    message: String,
    created_at: i64,
    read_at: Option<i64>,
    href: String,
}

fn native_href(source_type: &str, source_id: &str) -> Option<String> {
    let encoded = encode_uri_component(source_id);
    match source_type {
        "field_service_order" => Some(format!("/field-service/{encoded}")),
        "operational_exception" => Some(format!("/operations/{encoded}")),
        "support_ticket" => Some(format!("/field-service/support/{encoded}")),
        "journal" => Some(format!("/finance/journals/{encoded}")),
        "invoice" => Some(format!("/finance/invoices/{encoded}")),
        "stock_count" => Some(format!(
            "/services/field-service/settings/initial-stock/{encoded}"
        )),
        "collaboration_action" => Some("/collaboration".into()),
        _ => None,
    }
}

impl NativeStaffRow {
    pub fn from_native_inbox_row(
        actor: &StaffNotificationActor,
        row: &Value,
    ) -> Result<Self, BusinessError> {
        actor.validate()?;
        let text = |name: &str| {
            row.get(name)
                .and_then(Value::as_str)
                .filter(|value| !value.is_empty())
                .map(str::to_owned)
                .ok_or_else(actor_invalid)
        };
        if text("company_id")? != actor.company_id || text("user_id")? != actor.user_id {
            return Err(actor_invalid());
        }
        let record_type = text("source_type")?;
        let record_id = text("source_id")?;
        let href = native_href(&record_type, &record_id).ok_or_else(actor_invalid)?;
        let item_href = row
            .get("native_field_item")
            .and_then(|item| item.get("href"))
            .and_then(Value::as_str)
            .ok_or_else(actor_invalid)?;
        if item_href != href {
            return Err(actor_invalid());
        }
        let read_at = match row.get("read_at") {
            None | Some(Value::Null) => None,
            Some(value) => Some(value.as_i64().ok_or_else(actor_invalid)?),
        };
        Ok(Self {
            id: text("id")?,
            record_type,
            record_id,
            record_version: row
                .get("source_version")
                .and_then(Value::as_i64)
                .ok_or_else(actor_invalid)?,
            message: row
                .get("preview")
                .and_then(Value::as_str)
                .map(str::to_owned)
                .ok_or_else(actor_invalid)?,
            created_at: row
                .get("delivered_at")
                .and_then(Value::as_i64)
                .ok_or_else(actor_invalid)?,
            read_at,
            href,
        })
    }

    fn projected(&self, actor: &StaffNotificationActor) -> Value {
        json!({
            "id": self.id,
            "company_id": actor.company_id,
            "user_id": actor.user_id,
            "record_type": self.record_type,
            "record_id": self.record_id,
            "record_version": self.record_version,
            "message": self.message,
            "created_at": self.created_at,
            "read_at": self.read_at,
            "page_key": self.created_at.to_string(),
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum InitialStockDestinationKind {
    Sales,
    Manufacturing,
    Pos,
    Service,
}

#[derive(Clone, Debug, PartialEq)]
pub struct InitialStockDestination {
    record_id: String,
    kind: InitialStockDestinationKind,
}

impl InitialStockDestination {
    pub fn new(
        record_id: impl Into<String>,
        kind: InitialStockDestinationKind,
    ) -> Result<Self, BusinessError> {
        let record_id = record_id.into();
        if record_id.is_empty() {
            return Err(actor_invalid());
        }
        Ok(Self { record_id, kind })
    }

    fn href(&self) -> String {
        let encoded = encode_uri_component(&self.record_id);
        match self.kind {
            InitialStockDestinationKind::Service => {
                format!("/services/field-service/settings/initial-stock/{encoded}")
            }
            InitialStockDestinationKind::Pos => {
                format!("/pos/settings/initial-stock/{encoded}")
            }
            InitialStockDestinationKind::Manufacturing => {
                format!("/production/manufacturing/settings/initial-stock/{encoded}")
            }
            InitialStockDestinationKind::Sales => {
                format!("/customers-sales/sales/settings/initial-stock/{encoded}")
            }
        }
    }
}

#[derive(Clone, Debug)]
pub struct PreparedStaffNotificationList {
    actor: StaffNotificationActor,
    input: NotificationStatementInput,
    native_targets: BTreeMap<String, String>,
}

pub fn prepare_staff_notification_list(
    actor: &StaffNotificationActor,
    native_rows: &[NativeStaffRow],
    finance_clock: &str,
    scopes: &[StaffNotificationScope],
) -> Result<PreparedStaffNotificationList, BusinessError> {
    actor.validate()?;
    if scopes.len() != SCOPE_PREFIXES.len() {
        return Err(actor_invalid());
    }
    let mut binds: Vec<Value> = Vec::new();
    let mut keys: Vec<&str> = Vec::with_capacity(scopes.len());
    for (scope, prefix) in scopes.iter().zip(SCOPE_PREFIXES) {
        if !scope.key.starts_with(prefix)
            || scope.key.is_empty()
            || scope
                .key
                .chars()
                .any(|c| c.is_whitespace() || matches!(c, ',' | ';' | '\'' | '"'))
        {
            return Err(actor_invalid());
        }
        for bind in &scope.binds {
            if !(bind.is_null()
                || bind.is_string()
                || bind.is_number()
                || bind.is_boolean())
            {
                return Err(actor_invalid());
            }
            binds.push(bind.clone());
        }
        keys.push(&scope.key);
    }
    let cte_prefix = match finance_clock {
        "" => String::new(),
        "finance_notice_clock" => "finance_notice_clock".to_owned(),
        _ => return Err(actor_invalid()),
    };
    let mut native_targets = BTreeMap::new();
    let mut projected = Vec::with_capacity(native_rows.len());
    for row in native_rows {
        if native_targets.insert(row.id.clone(), row.href.clone()).is_some() {
            return Err(actor_invalid());
        }
        projected.push(row.projected(actor));
    }
    let native_rows_json = Value::Array(projected).to_string();
    let mut values = vec![
        Value::String(native_rows_json),
        Value::String(actor.company_id.clone()),
        Value::String(actor.user_id.clone()),
    ];
    values.extend(binds);
    Ok(PreparedStaffNotificationList {
        actor: actor.clone(),
        input: NotificationStatementInput {
            company_id: actor.company_id.clone(),
            user_id: actor.user_id.clone(),
            values_json: Some(Value::Array(values).to_string()),
            cte_prefix: Some(cte_prefix),
            runtime_predicate: Some(format!("keys:{}", keys.join(","))),
            ..Default::default()
        },
        native_targets,
    })
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct StaffNotificationCandidate {
    pub id: String,
    pub record_type: String,
    pub record_id: String,
    pub record_version: i64,
    pub message: String,
    pub created_at: i64,
    pub read_at: Option<i64>,
    pub native_target: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct StaffNotification {
    pub id: String,
    pub record_type: String,
    pub record_id: String,
    pub record_version: i64,
    pub message: String,
    pub created_at: i64,
    pub read_at: Option<i64>,
    pub href: String,
    pub source: Value,
}

impl StaffNotification {
    pub fn to_value(&self) -> Value {
        json!({
            "id": self.id,
            "record_type": self.record_type,
            "record_id": self.record_id,
            "record_version": self.record_version,
            "message": self.message,
            "created_at": self.created_at,
            "read_at": self.read_at,
            "href": self.href,
            "source": self.source,
        })
    }
}

pub fn has_staff_notification_resolver(source_type: &str) -> bool {
    is_staff_notification_source_type(source_type)
}

fn invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "NOTIFICATION_STATEMENT_INVALID",
        "Review the notification request.",
    )
}

fn row_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "STAFF_NOTIFICATION_ROW_INVALID",
        "The staff notification list is unavailable.",
    )
}

pub(crate) fn plan_staff_notification_list(
    input: &NotificationStatementInput,
) -> Result<NotificationStatement, BusinessError> {
    plan_values_statement(STAFF_NOTIFICATION_LIST_KIND, input)
        .ok_or_else(invalid)?
        .map_err(|_| invalid())
}

fn row_text(row: &Value, name: &str) -> Result<String, BusinessError> {
    row.get(name)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(row_invalid)
}

fn row_i64(row: &Value, name: &str) -> Result<i64, BusinessError> {
    row.get(name).and_then(Value::as_i64).ok_or_else(row_invalid)
}

pub fn staff_notification_candidate_from_row(
    row: &Value,
) -> Result<StaffNotificationCandidate, BusinessError> {
    let read_at = match row.get("read_at") {
        None | Some(Value::Null) => None,
        Some(value) => Some(value.as_i64().ok_or_else(row_invalid)?),
    };
    Ok(StaffNotificationCandidate {
        id: row_text(row, "id")?,
        record_type: row_text(row, "record_type")?,
        record_id: row_text(row, "record_id")?,
        record_version: row_i64(row, "record_version")?,
        message: row_text(row, "message")?,
        created_at: row_i64(row, "created_at")?,
        read_at,
        native_target: None,
    })
}

fn versioned(record_type: &str) -> bool {
    matches!(
        record_type,
        "handbook"
            | "handbook_article"
            | "invoice"
            | "journal"
            | "leave"
            | "leave_cancellation"
            | "expense"
            | "request"
            | "task"
            | "post"
    )
}

fn default_source(candidate: &StaffNotificationCandidate, href: &str) -> Value {
    let kind =
        retained_inbox_destination(&candidate.record_type, &candidate.record_id)
            .map(|destination| destination.source_kind)
            .unwrap_or_else(|| {
                if candidate.record_type == "task" {
                    "staff_task".to_owned()
                } else {
                    candidate.record_type.clone()
                }
            });
    let mut source = json!({
        "kind": kind,
        "id": candidate.record_id,
        "href": href,
        "label": source_record_label(&kind),
    });
    if versioned(&candidate.record_type) {
        source["version"] = json!(candidate.record_version);
    }
    source
}

fn with_version(candidate: &StaffNotificationCandidate, href: &str, source: Option<Value>) -> Value {
    let Some(mut source) = source else {
        return default_source(candidate, href);
    };
    if !source.is_object() {
        return default_source(candidate, href);
    }
    if versioned(&candidate.record_type)
        && !source.get("version").is_some_and(Value::is_number)
    {
        source["version"] = json!(candidate.record_version);
    }
    source
}

pub(crate) fn target_error_drops(error: &BusinessError) -> bool {
    matches!(error.kind, FailureKind::Forbidden | FailureKind::NotFound)
        || error.code == "INBOX_TARGET_SOURCE_UNSUPPORTED"
        || error.code == "INBOX_TARGET_PORT_UNAVAILABLE"
}

fn field_target_error_drops(record_type: &str, error: &BusinessError) -> bool {
    record_type == "field_service_order"
        && error.code == "FIELD_RECORD_SOURCE_NATIVE_UNIT_REQUIRED"
}

fn target_row_drops(record_type: &str, error: &BusinessError) -> bool {
    target_error_drops(error) || field_target_error_drops(record_type, error)
}

const PINNED_ASSIGNMENT_SQL: &str = "SELECT EXISTS(SELECT 1 FROM assignments a \
         WHERE a.company_id=$1 AND a.user_id=$2 AND a.id=$3 \
         AND a.revoked_at IS NULL \
         AND a.valid_from<=COALESCE($4,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) \
         AND a.valid_until>COALESCE($4,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) \
         AND iam_assignment_active(a.id,COALESCE($4,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)) \
         AND iam_principal_active(a.user_id,a.company_id,COALESCE($4,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)) \
         AND a.role=$5 AND EXISTS(SELECT 1 FROM iam_roles r JOIN iam_role_revisions v ON v.company_id=r.company_id AND v.role_id=r.id AND v.revision=r.published_revision WHERE r.id=a.role AND r.company_id IN ('*',a.company_id) AND r.status='active'))";

async fn require_pinned_assignment(
    connection: &mut PgConnection,
    actor: &StaffNotificationActor,
) -> Result<(), BusinessError> {
    actor.validate()?;
    let pinned: bool = sqlx::query_scalar(PINNED_ASSIGNMENT_SQL)
    .bind(&actor.company_id)
    .bind(&actor.user_id)
    .bind(&actor.assignment_id)
    .bind(actor.selected_at)
    .bind(&actor.role)
    .fetch_one(&mut *connection)
    .await
    .map_err(|_| {
        BusinessError::new(
            FailureKind::Unavailable,
            "STAFF_NOTIFICATION_ACTOR_CHECK_FAILED",
            "The staff notification list is unavailable.",
        )
    })?;
    if pinned {
        Ok(())
    } else {
        Err(BusinessError::new(
            FailureKind::Forbidden,
            "STAFF_NOTIFICATION_ACTOR_NOT_CURRENT",
            "This staff notification read requires the pinned current assignment.",
        ))
    }
}

fn notification(
    candidate: &StaffNotificationCandidate,
    href: String,
    source: Option<Value>,
) -> StaffNotification {
    StaffNotification {
        id: candidate.id.clone(),
        record_type: candidate.record_type.clone(),
        record_id: candidate.record_id.clone(),
        record_version: candidate.record_version,
        message: candidate.message.clone(),
        created_at: candidate.created_at,
        read_at: candidate.read_at,
        href: href.clone(),
        source: with_version(candidate, &href, source),
    }
}

pub(crate) async fn visible_staff_notifications(
    connection: &mut PgConnection,
    targets: &mut dyn InboxTargetPort,
    actor: &StaffNotificationActor,
    candidates: &[StaffNotificationCandidate],
) -> Result<Vec<StaffNotification>, BusinessError> {
    actor.validate()?;
    let mut visible = Vec::new();
    for candidate in candidates {
        if let Some(href) = &candidate.native_target {
            visible.push(notification(candidate, href.clone(), None));
            continue;
        }
        if !has_staff_notification_resolver(&candidate.record_type) {
            continue;
        }
        let target = match targets
            .target(
                connection,
                &actor.company_id,
                &actor.user_id,
                &candidate.record_type,
                &candidate.record_id,
                candidate.record_version,
            )
            .await
        {
            Ok(target) => target,
            Err(error) if target_row_drops(&candidate.record_type, &error) => {
                continue;
            }
            Err(error) => return Err(error),
        };
        let Some(target) = target else {
            continue;
        };
        let Some(href) = target.href else {
            continue;
        };
        if candidate.record_type == "quality_alert" && target.source.is_none() {
            continue;
        }
        visible.push(notification(candidate, href, target.source));
    }
    Ok(visible)
}

fn service_initial_stock_href(record_id: &str) -> String {
    format!(
        "/services/field-service/settings/initial-stock/{}",
        encode_uri_component(record_id)
    )
}

pub fn initial_stock_count_ids(items: &[StaffNotification]) -> Vec<String> {
    let mut ids: Vec<String> = Vec::new();
    for item in items {
        if item.record_type == "stock_count"
            && item.href != service_initial_stock_href(&item.record_id)
            && !ids.contains(&item.record_id)
        {
            ids.push(item.record_id.clone());
        }
    }
    ids
}

pub(crate) fn project_initial_count_notifications(
    items: Vec<StaffNotification>,
    destinations: &[InitialStockDestination],
) -> Vec<StaffNotification> {
    items
        .into_iter()
        .map(|mut item| {
            if item.record_type == "stock_count"
                && item.href != service_initial_stock_href(&item.record_id)
                && let Some(destination) = destinations
                    .iter()
                    .find(|destination| destination.record_id == item.record_id)
            {
                let href = destination.href();
                item.href = href.clone();
                if item.source.is_object() {
                    item.source["href"] = Value::String(href);
                }
            }
            item
        })
        .collect()
}

pub async fn list_staff_notifications(
    connection: &mut PgConnection,
    targets: &mut dyn InboxTargetPort,
    actor: &StaffNotificationActor,
    prepared: &PreparedStaffNotificationList,
    initial_destinations: &[InitialStockDestination],
) -> Result<Vec<Value>, BusinessError> {
    if prepared.actor != *actor {
        return Err(actor_invalid());
    }
    require_pinned_assignment(connection, actor).await?;
    let planned = plan_staff_notification_list(&prepared.input)?;
    let executed = execute_statement(connection, &planned).await?;
    let rows = executed
        .get("rows")
        .and_then(Value::as_array)
        .ok_or_else(row_invalid)?;
    let mut candidates = rows
        .iter()
        .map(staff_notification_candidate_from_row)
        .collect::<Result<Vec<_>, BusinessError>>()?;
    for candidate in &mut candidates {
        if let Some(href) = prepared.native_targets.get(&candidate.id) {
            candidate.native_target = Some(href.clone());
        }
    }
    let visible = visible_staff_notifications(connection, targets, actor, &candidates).await?;
    Ok(project_initial_count_notifications(visible, initial_destinations)
        .iter()
        .map(StaffNotification::to_value)
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn candidate(record_type: &str) -> StaffNotificationCandidate {
        StaffNotificationCandidate {
            id: "notice-1".into(),
            record_type: record_type.into(),
            record_id: "rec-1".into(),
            record_version: 3,
            message: "Review source".into(),
            created_at: 1_700_000_000_000,
            read_at: None,
            native_target: None,
        }
    }

    fn notification(record_type: &str, href: &str) -> StaffNotification {
        let candidate = candidate(record_type);
        StaffNotification {
            id: candidate.id.clone(),
            record_type: candidate.record_type.clone(),
            record_id: candidate.record_id.clone(),
            record_version: candidate.record_version,
            message: candidate.message.clone(),
            created_at: candidate.created_at,
            read_at: candidate.read_at,
            href: href.into(),
            source: json!({"kind": record_type, "id": "rec-1", "href": href, "label": "X"}),
        }
    }

    #[test]
    fn resolver_membership_matches_the_retained_source_types() {
        assert!(has_staff_notification_resolver("project_handoff"));
        assert!(has_staff_notification_resolver("stock_count"));
        assert!(has_staff_notification_resolver("field_service_order"));
        assert!(!has_staff_notification_resolver("unknown"));
        assert!(!has_staff_notification_resolver(""));
        assert!(!has_staff_notification_resolver("notice"));
    }

    #[test]
    fn candidate_row_requires_every_listed_column() {
        let row = json!({
            "id": "notice-1",
            "company_id": "company-1",
            "user_id": "user-1",
            "record_type": "post",
            "record_id": "rec-1",
            "record_version": 3,
            "message": "Review source",
            "created_at": 1_700_000_000_000_i64,
            "read_at": Value::Null,
        });
        let parsed = staff_notification_candidate_from_row(&row).unwrap();
        assert_eq!(parsed, candidate("post"));
        let mut missing = row.clone();
        missing.as_object_mut().unwrap().remove("message");
        assert_eq!(
            staff_notification_candidate_from_row(&missing).unwrap_err().code,
            "STAFF_NOTIFICATION_ROW_INVALID"
        );
    }

    #[test]
    fn default_source_uses_the_retained_kind_and_label() {
        let task = candidate("task");
        assert_eq!(
            default_source(&task, "/staff-tasks/rec-1"),
            json!({
                "kind": "staff_task",
                "id": "rec-1",
                "version": 3,
                "href": "/staff-tasks/rec-1",
                "label": "Task",
            })
        );
        let post = candidate("post");
        assert_eq!(default_source(&post, "/posts/rec-1")["label"], "Post");
        assert_eq!(default_source(&post, "/posts/rec-1")["kind"], "post");
        assert_eq!(default_source(&post, "/posts/rec-1")["version"], 3);
        assert!(default_source(&candidate("notice"), "/notices/rec-1").get("version").is_none());
    }

    #[test]
    fn initial_ids_are_distinct_and_skip_service_landings() {
        let service = "/services/field-service/settings/initial-stock/rec-1";
        let items = vec![
            notification("stock_count", "/stock-counts/rec-1"),
            notification("stock_count", "/stock-counts/rec-1"),
            notification("stock_count", service),
            notification("post", "/posts/rec-1"),
        ];
        assert_eq!(initial_stock_count_ids(&items), vec!["rec-1".to_owned()]);
        let items = vec![
            notification("stock_count", service),
            notification("post", "/posts/rec-1"),
        ];
        assert_eq!(initial_stock_count_ids(&items), Vec::<String>::new());
    }

    #[test]
    fn initial_projection_rewrites_href_and_source_href_only_for_counts() {
        let destinations = vec![InitialStockDestination::new(
            "rec-1",
            InitialStockDestinationKind::Pos,
        )
        .unwrap()];
        let projected = project_initial_count_notifications(
            vec![
                notification("stock_count", "/stock-counts/rec-1"),
                notification("post", "/posts/rec-1"),
            ],
            &destinations,
        );
        assert_eq!(projected[0].href, "/pos/settings/initial-stock/rec-1");
        assert_eq!(
            projected[0].source["href"],
            "/pos/settings/initial-stock/rec-1"
        );
        assert_eq!(projected[1].href, "/posts/rec-1");
        let missing = project_initial_count_notifications(
            vec![notification("stock_count", "/stock-counts/rec-1")],
            &[],
        );
        assert_eq!(missing[0].href, "/stock-counts/rec-1");
    }

    fn actor() -> StaffNotificationActor {
        StaffNotificationActor {
            company_id: "company-1".into(),
            user_id: "user-1".into(),
            assignment_id: "assignment-1".into(),
            branch_id: None,
            department_id: None,
            role: "staff".into(),
            modules: vec!["collaboration".into()],
            selected_at: None,
        }
    }

    fn scopes() -> Vec<StaffNotificationScope> {
        SCOPE_PREFIXES
            .iter()
            .map(|prefix| StaffNotificationScope {
                key: format!("{prefix}off"),
                binds: Vec::new(),
            })
            .collect()
    }

    #[test]
    fn builder_requires_pinned_actor_and_ordered_scopes() {
        let mut unpinned = actor();
        unpinned.assignment_id = String::new();
        assert_eq!(
            prepare_staff_notification_list(&unpinned, &[], "", &scopes()).unwrap_err().code,
            "STAFF_NOTIFICATION_ACTOR_UNPINNED"
        );
        let mut wrong_order = scopes();
        wrong_order.swap(0, 1);
        assert_eq!(
            prepare_staff_notification_list(&actor(), &[], "", &wrong_order).unwrap_err().code,
            "STAFF_NOTIFICATION_INPUT_INVALID"
        );
        assert!(prepare_staff_notification_list(&actor(), &[], "", &scopes()[..20]).is_err());
        let prepared =
            prepare_staff_notification_list(&actor(), &[], "finance_notice_clock", &scopes())
                .unwrap();
        let values: Value = serde_json::from_str(prepared.input.values_json.as_deref().unwrap())
            .unwrap();
        assert_eq!(values[0], "[]");
        assert_eq!(values[1], "company-1");
        assert_eq!(values[2], "user-1");
        assert_eq!(prepared.input.cte_prefix.as_deref(), Some("finance_notice_clock"));
        assert!(prepared
            .input
            .runtime_predicate
            .as_deref()
            .unwrap()
            .starts_with("keys:finance:off,commerce:off,"));
    }

    #[test]
    fn blank_branch_or_department_is_rejected_but_none_is_valid() {
        for blank in ["", " ", " \t\n"] {
            let mut branch = actor();
            branch.branch_id = Some(blank.to_owned());
            assert_eq!(
                prepare_staff_notification_list(&branch, &[], "", &scopes())
                    .unwrap_err()
                    .code,
                "STAFF_NOTIFICATION_ACTOR_UNPINNED"
            );
            let mut department = actor();
            department.department_id = Some(blank.to_owned());
            assert_eq!(
                prepare_staff_notification_list(&department, &[], "", &scopes())
                    .unwrap_err()
                    .code,
                "STAFF_NOTIFICATION_ACTOR_UNPINNED"
            );
        }
        assert!(prepare_staff_notification_list(&actor(), &[], "", &scopes()).is_ok());
        let mut present = actor();
        present.branch_id = Some("branch-1".into());
        present.department_id = Some("department-1".into());
        assert!(prepare_staff_notification_list(&present, &[], "", &scopes()).is_ok());
    }

    #[test]
    fn native_row_href_is_derived_not_caller_supplied() {
        let row = json!({
            "id": "notice-1",
            "company_id": "company-1",
            "user_id": "user-1",
            "source_type": "field_service_order",
            "source_id": "order 1",
            "source_version": 3,
            "preview": "Field order",
            "delivered_at": 1_700_000_000_000_i64,
            "read_at": Value::Null,
            "native_field_item": {"href": "https://evil.test/x"},
        });
        assert!(NativeStaffRow::from_native_inbox_row(&actor(), &row).is_err());
        let mut good = row.clone();
        good["native_field_item"]["href"] = json!("/field-service/order%201");
        let parsed = NativeStaffRow::from_native_inbox_row(&actor(), &good).unwrap();
        assert_eq!(parsed.href, "/field-service/order%201");
        let mut other_user = good.clone();
        other_user["user_id"] = json!("user-2");
        assert!(NativeStaffRow::from_native_inbox_row(&actor(), &other_user).is_err());
    }

    #[test]
    fn target_error_mapping_mirrors_the_inbox_precedent() {
        for code in [
            "INBOX_TARGET_SOURCE_UNSUPPORTED",
            "INBOX_TARGET_PORT_UNAVAILABLE",
        ] {
            let error = BusinessError::new(FailureKind::Unavailable, code, "x");
            assert!(target_error_drops(&error), "{code}");
        }
        for kind in [FailureKind::Forbidden, FailureKind::NotFound] {
            assert!(target_error_drops(&BusinessError::new(kind, "X", "x")));
        }
        assert!(!target_error_drops(&BusinessError::new(
            FailureKind::Unavailable,
            "INBOX_TARGET_QUERY_FAILED",
            "x"
        )));
    }

    #[test]
    fn legacy_field_row_drops_on_unresolved_target_without_failing_the_list() {
        let native_unit = BusinessError::new(
            FailureKind::Unavailable,
            "FIELD_RECORD_SOURCE_NATIVE_UNIT_REQUIRED",
            "x",
        );
        assert!(target_row_drops("field_service_order", &native_unit));
        assert!(!target_row_drops("post", &native_unit));
        for code in [
            "INBOX_TARGET_SOURCE_UNSUPPORTED",
            "INBOX_TARGET_PORT_UNAVAILABLE",
        ] {
            let error = BusinessError::new(FailureKind::Unavailable, code, "x");
            assert!(target_row_drops("field_service_order", &error), "{code}");
        }
        for kind in [FailureKind::Forbidden, FailureKind::NotFound] {
            let error = BusinessError::new(kind, "X", "x");
            assert!(target_row_drops("field_service_order", &error));
        }
        assert!(!target_row_drops(
            "field_service_order",
            &BusinessError::new(FailureKind::Unavailable, "INBOX_TARGET_QUERY_FAILED", "x")
        ));
        assert!(has_staff_notification_resolver("field_service_order"));
    }

    #[test]
    fn plan_renders_the_list_statement_and_rejects_bad_fragments() {
        let mut input = NotificationStatementInput {
            values_json: Some(json!(["[]", "company-1", "user-1"]).to_string()),
            cte_prefix: Some(String::new()),
            runtime_predicate: Some("keys:finance:off".into()),
            ..Default::default()
        };
        let planned = plan_staff_notification_list(&input).unwrap();
        assert!(planned.sql.contains("FROM staff_notifications"));
        assert_eq!(planned.values.len(), 3);
        input.runtime_predicate = Some("TRUE; SELECT 2".into());
        assert_eq!(
            plan_staff_notification_list(&input).unwrap_err().code,
            "NOTIFICATION_STATEMENT_INVALID"
        );
    }

    #[test]
    fn pinned_assignment_sql_fences_tenant_assignment_and_role_revision() {
        assert!(PINNED_ASSIGNMENT_SQL.contains("a.company_id=$1 AND a.user_id=$2 AND a.id=$3"));
        assert!(PINNED_ASSIGNMENT_SQL.contains("a.revoked_at IS NULL"));
        assert!(PINNED_ASSIGNMENT_SQL.contains("a.role=$5"));
        assert!(PINNED_ASSIGNMENT_SQL.contains("v.revision=r.published_revision"));
        assert!(PINNED_ASSIGNMENT_SQL.contains("r.status='active'"));
    }
}
