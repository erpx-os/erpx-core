use erpx_agent_server::public::workspace_form::{
    MenuField, PgWorkspaceForm, ValidatedMenuSubmission, WorkspaceFormEditRequest,
    WorkspaceFormError, WorkspaceFormRequest, WorkspaceFormSubmitRequest,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde_json::Value;

const MAX_SAFE: i64 = 9_007_199_254_740_991;
const MAX_DEPTH: usize = 32;
const MAX_VALUES: usize = 8192;
const MAX_CONTAINER: usize = 256;
const MAX_TEXT: usize = 8192;
const MAX_CHARS: usize = 1_048_576;

#[derive(Clone, Debug, PartialEq)]
pub struct Scope {
    pub company_id: String,
    pub actor_id: String,
    pub workspace_id: String,
    pub expected_menu_version: i64,
    pub expected_document_version: i64,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub form_id: Option<String>,
}

pub struct Service {
    pool: DatabasePool,
}

fn invalid(message: &'static str) -> BusinessError {
    BusinessError::invalid("WORKSPACE_SUBMISSION_INVALID", message)
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "WORKSPACE_SUBMISSION_UNAVAILABLE",
        "The workspace form submission service is unavailable.",
    )
}

fn business(error: WorkspaceFormError) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

pub trait FormPort {
    fn fields(
        &mut self,
        request: &WorkspaceFormRequest,
    ) -> impl std::future::Future<Output = Result<Vec<MenuField>, WorkspaceFormError>> + Send + '_;
    fn submit(
        &mut self,
        request: &WorkspaceFormSubmitRequest,
    ) -> impl std::future::Future<Output = Result<ValidatedMenuSubmission, WorkspaceFormError>>
    + Send
    + '_;
}

impl FormPort for PgWorkspaceForm<'_> {
    fn fields(
        &mut self,
        request: &WorkspaceFormRequest,
    ) -> impl std::future::Future<Output = Result<Vec<MenuField>, WorkspaceFormError>> + Send + '_ {
        let request = request.clone();
        async move { PgWorkspaceForm::fields(self, &request).await }
    }

    fn submit(
        &mut self,
        request: &WorkspaceFormSubmitRequest,
    ) -> impl std::future::Future<Output = Result<ValidatedMenuSubmission, WorkspaceFormError>>
    + Send
    + '_ {
        let request = request.clone();
        async move { PgWorkspaceForm::submit(self, &request).await }
    }
}

fn field_denied() -> WorkspaceFormError {
    BusinessError::new(
        FailureKind::Forbidden,
        "WORKSPACE_FORM_FIELD_NOT_PERMITTED",
        "The submission includes a field that is not a permitted workspace form field for this record.",
    )
    .into()
}

pub async fn admit<P: FormPort>(
    port: &mut P,
    request: &WorkspaceFormSubmitRequest,
) -> Result<(), WorkspaceFormError> {
    let permitted = port.fields(&request.form).await?;
    let Some(object) = request.submission.as_object() else {
        return Err(invalid("Provide a supplementary workspace form submission object.").into());
    };
    let names: Vec<&str> = permitted
        .iter()
        .map(|field| field.name.as_str())
        .collect();
    if object.keys().any(|key| !names.contains(&key.as_str())) {
        return Err(field_denied());
    }
    Ok(())
}

async fn gated_submit<P: FormPort>(
    port: &mut P,
    request: &WorkspaceFormSubmitRequest,
) -> Result<ValidatedMenuSubmission, WorkspaceFormError> {
    admit(port, request).await?;
    port.submit(request).await
}

fn bounded(value: &str, max: usize) -> bool {
    !value.trim().is_empty() && value.chars().count() <= max && !value.chars().any(char::is_control)
}

fn submit_key(key: &str) -> Result<String, BusinessError> {
    CommandKey::new(key.to_owned())
        .map(|validated| validated.as_str().to_owned())
        .map_err(|_| invalid("Provide a bounded supplementary workspace form idempotency key."))
}

fn form(scope: &Scope) -> Result<WorkspaceFormRequest, BusinessError> {
    let pair = scope.branch_id.is_some() == scope.department_id.is_some()
        && scope
            .branch_id
            .as_deref()
            .map_or(true, |value| bounded(value, 180))
        && scope
            .department_id
            .as_deref()
            .map_or(true, |value| bounded(value, 180));
    let form_valid = scope
        .form_id
        .as_deref()
        .map_or(true, |value| bounded(value, 180));
    if !bounded(&scope.company_id, 180)
        || !bounded(&scope.actor_id, 180)
        || !bounded(&scope.workspace_id, 180)
        || !(1..=MAX_SAFE).contains(&scope.expected_menu_version)
        || !(1..=MAX_SAFE).contains(&scope.expected_document_version)
        || !pair
        || !form_valid
    {
        return Err(invalid(
            "Provide a bounded scoped supplementary workspace form request.",
        ));
    }
    Ok(WorkspaceFormRequest {
        company_id: scope.company_id.clone(),
        workspace_id: scope.workspace_id.clone(),
        actor_id: scope.actor_id.clone(),
        expected_menu_version: scope.expected_menu_version,
        expected_document_version: scope.expected_document_version,
        branch_id: scope.branch_id.clone(),
        department_id: scope.department_id.clone(),
        form_id: scope.form_id.clone(),
    })
}

fn check(submission: &Value) -> Result<(), BusinessError> {
    let Some(object) = submission.as_object() else {
        return Err(invalid(
            "Provide a supplementary workspace form submission object.",
        ));
    };
    if object.len() > MAX_CONTAINER
        || object
            .keys()
            .any(|key| key.trim().is_empty() || key.chars().count() > 180 || key.chars().any(char::is_control))
    {
        return Err(invalid(
            "Provide bounded supplementary workspace form submission fields.",
        ));
    }
    let mut values = MAX_VALUES;
    let mut chars = MAX_CHARS;
    let mut walk: Vec<(&Value, usize)> = object.values().map(|value| (value, 1)).collect();
    while let Some((value, depth)) = walk.pop() {
        if depth > MAX_DEPTH || values == 0 {
            return Err(invalid(
                "Provide bounded supplementary workspace form submission values.",
            ));
        }
        values -= 1;
        match value {
            Value::Object(nested) => {
                if nested.len() > MAX_CONTAINER {
                    return Err(invalid(
                        "Provide bounded supplementary workspace form submission values.",
                    ));
                }
                for (key, item) in nested {
                    let key_len = key.chars().count();
                    if key.trim().is_empty()
                        || key_len > 180
                        || key.chars().any(char::is_control)
                        || chars <= key_len
                    {
                        return Err(invalid(
                            "Provide bounded supplementary workspace form submission fields.",
                        ));
                    }
                    chars -= key_len;
                    walk.push((item, depth + 1));
                }
            }
            Value::Array(items) => {
                if items.len() > MAX_CONTAINER {
                    return Err(invalid(
                        "Provide bounded supplementary workspace form submission values.",
                    ));
                }
                for item in items {
                    walk.push((item, depth + 1));
                }
            }
            Value::String(text) => {
                let len = text.chars().count();
                if len > MAX_TEXT || chars <= len {
                    return Err(invalid(
                        "Provide bounded supplementary workspace form submission values.",
                    ));
                }
                chars -= len;
            }
            _ => {}
        }
    }
    Ok(())
}

impl Service {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }

    pub async fn fields(&self, scope: &Scope) -> Result<Vec<MenuField>, BusinessError> {
        let request = form(scope)?;
        PgUnitOfWork::new(self.pool.clone())
            .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let request = request.clone();
                Box::pin(async move {
                    let mut port = PgWorkspaceForm::new(&mut *connection);
                    port.fields(&request).await
                })
            })
            .await
            .map_err(business)
    }

    pub async fn submit(
        &self,
        scope: &Scope,
        submission: Value,
        idempotency_key: &str,
    ) -> Result<ValidatedMenuSubmission, BusinessError> {
        let form = form(scope)?;
        check(&submission)?;
        let idempotency_key = submit_key(idempotency_key)?;
        let request = WorkspaceFormSubmitRequest {
            form,
            submission,
            idempotency_key,
        };
        PgUnitOfWork::new(self.pool.clone())
            .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let request = request.clone();
                Box::pin(async move {
                    let mut port = PgWorkspaceForm::new(&mut *connection);
                    gated_submit(&mut port, &request).await
                })
            })
            .await
            .map_err(business)
    }

    pub async fn edit(
        &self,
        scope: &Scope,
        submission_id: i64,
        submission: Value,
    ) -> Result<ValidatedMenuSubmission, BusinessError> {
        let form = form(scope)?;
        check(&submission)?;
        if !(1..=MAX_SAFE).contains(&submission_id) {
            return Err(invalid(
                "Provide a bounded supplementary menu submission edit.",
            ));
        }
        let request = WorkspaceFormEditRequest {
            form,
            submission,
            submission_id,
        };
        PgUnitOfWork::new(self.pool.clone())
            .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let request = request.clone();
                Box::pin(async move {
                    let mut port = PgWorkspaceForm::new(&mut *connection);
                    port.edit(&request).await
                })
            })
            .await
            .map_err(business)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::postgres::PersistenceError;
    use serde_json::json;

    fn scope() -> Scope {
        Scope {
            company_id: "company".to_owned(),
            actor_id: "editor-1".to_owned(),
            workspace_id: "workspace-shift".to_owned(),
            expected_menu_version: 1,
            expected_document_version: 1,
            branch_id: Some("branch-1".to_owned()),
            department_id: Some("department-1".to_owned()),
            form_id: Some("form-shift".to_owned()),
        }
    }

    #[test]
    fn valid_scope_builds_port_request() {
        let request = form(&scope()).unwrap();
        assert_eq!(request.company_id, "company");
        assert_eq!(request.actor_id, "editor-1");
        assert_eq!(request.workspace_id, "workspace-shift");
        assert_eq!(request.branch_id.as_deref(), Some("branch-1"));
        assert_eq!(request.department_id.as_deref(), Some("department-1"));
        assert_eq!(request.form_id.as_deref(), Some("form-shift"));
    }

    #[test]
    fn explicit_form_id_is_preserved_without_defaulting() {
        let mut value = scope();
        value.form_id = None;
        assert_eq!(form(&value).unwrap().form_id, None);
        let mut value = scope();
        value.form_id = Some("Form-Shift_2".to_owned());
        assert_eq!(
            form(&value).unwrap().form_id.as_deref(),
            Some("Form-Shift_2")
        );
    }

    #[test]
    fn invalid_explicit_form_id_is_rejected() {
        for form_id in [
            "".to_owned(),
            "   ".to_owned(),
            "f".repeat(181),
            "form\nshift".to_owned(),
            "form\u{1f}shift".to_owned(),
        ] {
            let mut value = scope();
            value.form_id = Some(form_id);
            let error = form(&value).unwrap_err();
            assert_eq!(error.code, "WORKSPACE_SUBMISSION_INVALID");
            assert_eq!(error.kind, FailureKind::InvalidInput);
        }
        let mut value = scope();
        value.form_id = Some("f".repeat(180));
        assert!(form(&value).is_ok());
    }

    #[test]
    fn scope_without_placement_builds_port_request() {
        let mut scope = scope();
        scope.branch_id = None;
        scope.department_id = None;
        assert!(form(&scope).is_ok());
    }

    #[test]
    fn half_placement_is_rejected_before_any_transaction() {
        let mut scope = scope();
        scope.department_id = None;
        let error = form(&scope).unwrap_err();
        assert_eq!(error.code, "WORKSPACE_SUBMISSION_INVALID");
        assert_eq!(error.kind, FailureKind::InvalidInput);
    }

    #[test]
    fn unbounded_scope_is_rejected() {
        let mut value = scope();
        value.company_id = "c".repeat(181);
        assert_eq!(
            form(&value).unwrap_err().code,
            "WORKSPACE_SUBMISSION_INVALID"
        );
        let mut value = scope();
        value.expected_menu_version = 0;
        assert_eq!(
            form(&value).unwrap_err().code,
            "WORKSPACE_SUBMISSION_INVALID"
        );
        let mut value = scope();
        value.expected_document_version = MAX_SAFE + 1;
        assert_eq!(
            form(&value).unwrap_err().code,
            "WORKSPACE_SUBMISSION_INVALID"
        );
    }

    #[test]
    fn non_object_submission_is_rejected() {
        assert_eq!(
            check(&json!(["note"])).unwrap_err().code,
            "WORKSPACE_SUBMISSION_INVALID"
        );
        assert_eq!(
            check(&json!("note")).unwrap_err().code,
            "WORKSPACE_SUBMISSION_INVALID"
        );
        assert!(check(&json!({ "note": "ok" })).is_ok());
    }

    #[test]
    fn unbounded_field_key_is_rejected() {
        let key = "k".repeat(181);
        assert_eq!(
            check(&json!({ key: 1 })).unwrap_err().code,
            "WORKSPACE_SUBMISSION_INVALID"
        );
    }

    #[test]
    fn nested_depth_beyond_limit_is_rejected() {
        let mut within = json!("ok");
        for _ in 0..31 {
            within = json!([within]);
        }
        assert!(check(&json!({ "a": within })).is_ok());
        let mut beyond = json!("ok");
        for _ in 0..32 {
            beyond = json!([beyond]);
        }
        assert_eq!(
            check(&json!({ "a": beyond })).unwrap_err().code,
            "WORKSPACE_SUBMISSION_INVALID"
        );
        let mut deep = json!("ok");
        for _ in 0..100 {
            deep = json!({ "a": deep });
        }
        assert_eq!(
            check(&json!({ "a": deep })).unwrap_err().code,
            "WORKSPACE_SUBMISSION_INVALID"
        );
    }

    #[test]
    fn nested_containers_and_keys_are_bounded() {
        assert!(check(&json!({ "a": { "b": 1 } })).is_ok());
        assert!(check(&json!({ "a": Value::Array(vec![Value::from(0); 256]) })).is_ok());
        assert_eq!(
            check(&json!({ "a": Value::Array(vec![Value::from(0); 257]) }))
                .unwrap_err()
                .code,
            "WORKSPACE_SUBMISSION_INVALID"
        );
        let mut wide = serde_json::Map::new();
        for index in 0..257 {
            wide.insert(format!("k{index}"), json!(0));
        }
        assert_eq!(
            check(&json!({ "a": Value::Object(wide) }))
                .unwrap_err()
                .code,
            "WORKSPACE_SUBMISSION_INVALID"
        );
        let long_key = "k".repeat(181);
        assert_eq!(
            check(&json!({ "a": { long_key: 1 } })).unwrap_err().code,
            "WORKSPACE_SUBMISSION_INVALID"
        );
    }

    #[test]
    fn nested_text_and_value_budgets_are_rejected() {
        assert!(check(&json!({ "a": "x".repeat(8192) })).is_ok());
        assert_eq!(
            check(&json!({ "a": "x".repeat(8193) })).unwrap_err().code,
            "WORKSPACE_SUBMISSION_INVALID"
        );
        let inner = Value::Array(vec![Value::from(0); 256]);
        let wide: Vec<Value> = (0..40).map(|_| inner.clone()).collect();
        assert_eq!(
            check(&json!({ "a": Value::Array(wide) })).unwrap_err().code,
            "WORKSPACE_SUBMISSION_INVALID"
        );
        let text = Value::String("x".repeat(8192));
        let many: Vec<Value> = (0..129).map(|_| text.clone()).collect();
        assert_eq!(
            check(&json!({ "a": Value::Array(many) })).unwrap_err().code,
            "WORKSPACE_SUBMISSION_INVALID"
        );
    }

    #[test]
    fn persistence_failure_maps_to_unavailable_without_leaking_detail() {
        let error = business(PgTransactionError::Persistence(PersistenceError::new(
            "WORKSPACE_FORM_TRANSACTION_REQUIRED",
        )));
        assert_eq!(error.code, "WORKSPACE_SUBMISSION_UNAVAILABLE");
        assert_eq!(error.kind, FailureKind::Unavailable);
    }

    #[test]
    fn business_failure_passes_through_unchanged() {
        let denied = BusinessError::new(
            FailureKind::Forbidden,
            "WORKSPACE_FORM_FIELD_NOT_PERMITTED",
            "Denied.",
        );
        let error = business(PgTransactionError::Business(denied.clone()));
        assert_eq!(error, denied);
    }

    #[test]
    fn submit_key_accepts_command_key_contract() {
        assert_eq!(
            submit_key("submission-key-001").unwrap(),
            "submission-key-001"
        );
        assert_eq!(submit_key("abc:1234").unwrap(), "abc:1234");
        assert_eq!(submit_key("a_b-c.d12").unwrap(), "a_b-c.d12");
    }

    #[test]
    fn submit_key_rejects_keys_outside_command_key_contract() {
        for key in [
            "",
            "short",
            "has space-key",
            " submission-key-001",
            "submission-key-001 ",
            "key-with-\u{fc}-123",
        ] {
            let error = submit_key(key).unwrap_err();
            assert_eq!(error.code, "WORKSPACE_SUBMISSION_INVALID", "{key:?}");
            assert_eq!(error.kind, FailureKind::InvalidInput, "{key:?}");
        }
        let error = submit_key(&"k".repeat(181)).unwrap_err();
        assert_eq!(error.code, "WORKSPACE_SUBMISSION_INVALID");
        assert_eq!(error.kind, FailureKind::InvalidInput);
    }

    #[test]
    fn submit_key_preserves_exact_retry_identity() {
        let first = submit_key("Retry-Key_01").unwrap();
        assert_eq!(first, submit_key("Retry-Key_01").unwrap());
        assert_eq!(first, "Retry-Key_01");
        assert_ne!(first, submit_key("retry-key_01").unwrap());
    }

    #[test]
    fn idempotency_conflict_passes_through_unchanged() {
        let conflict = BusinessError::new(
            FailureKind::Conflict,
            "MENU_SUBMISSION_IDEMPOTENCY_CONFLICT",
            "This submission was already recorded with different content.",
        );
        let error = business(PgTransactionError::Business(conflict.clone()));
        assert_eq!(error, conflict);
        assert_eq!(error.kind, FailureKind::Conflict);
    }

    use erpx_agent_server::public::supplementary_menu::MenuFieldKind;
    use std::collections::BTreeMap;

    struct Fake {
        fields_calls: usize,
        submit_calls: usize,
        permitted: Vec<MenuField>,
        denied: bool,
    }

    impl FormPort for Fake {
        fn fields(
            &mut self,
            _request: &WorkspaceFormRequest,
        ) -> impl std::future::Future<Output = Result<Vec<MenuField>, WorkspaceFormError>> + Send + '_
        {
            self.fields_calls += 1;
            if self.denied {
                return std::future::ready(Err(BusinessError::new(
                    FailureKind::Forbidden,
                    "WORKSPACE_FORM_ACTOR_DENIED",
                    "Denied.",
                )
                .into()));
            }
            std::future::ready(Ok(self.permitted.clone()))
        }

        fn submit(
            &mut self,
            _request: &WorkspaceFormSubmitRequest,
        ) -> impl std::future::Future<Output = Result<ValidatedMenuSubmission, WorkspaceFormError>>
        + Send
        + '_ {
            self.submit_calls += 1;
            std::future::ready(Ok(ValidatedMenuSubmission {
                menu_id: "menu-shift-record".to_owned(),
                company_id: "company".to_owned(),
                version: 1,
                collection: "ext_shift_records".to_owned(),
                values: BTreeMap::new(),
                extension_values: BTreeMap::new(),
            }))
        }
    }

    fn field(name: &str) -> MenuField {
        MenuField {
            name: name.to_owned(),
            label: name.to_owned(),
            kind: MenuFieldKind::Text,
            required: false,
            validation: None,
            default: None,
            audience: Vec::new(),
            read_audience: Vec::new(),
            export_audience: Vec::new(),
            extension_field: format!("shift.{name}"),
        }
    }

    fn submit_request(submission: Value) -> WorkspaceFormSubmitRequest {
        WorkspaceFormSubmitRequest {
            form: form(&scope()).unwrap(),
            submission,
            idempotency_key: "submission-key-001".to_owned(),
        }
    }

    fn business_code(error: WorkspaceFormError) -> BusinessError {
        match error {
            PgTransactionError::Business(error) => error,
            PgTransactionError::Persistence(_) => panic!("persistence error"),
        }
    }

    #[tokio::test]
    async fn revoked_submit_rights_never_reach_replay_lookup() {
        let mut fake = Fake {
            fields_calls: 0,
            submit_calls: 0,
            permitted: Vec::new(),
            denied: true,
        };
        let request = submit_request(json!({ "note": "hi" }));
        let error = gated_submit(&mut fake, &request).await.unwrap_err();
        assert_eq!(business_code(error).code, "WORKSPACE_FORM_ACTOR_DENIED");
        assert_eq!(fake.fields_calls, 1);
        assert_eq!(fake.submit_calls, 0);
    }

    #[tokio::test]
    async fn field_outside_record_scope_never_reaches_replay_lookup() {
        let mut fake = Fake {
            fields_calls: 0,
            submit_calls: 0,
            permitted: vec![field("note")],
            denied: false,
        };
        let request = submit_request(json!({ "hours": 1 }));
        let error = gated_submit(&mut fake, &request).await.unwrap_err();
        let error = business_code(error);
        assert_eq!(error.code, "WORKSPACE_FORM_FIELD_NOT_PERMITTED");
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(fake.fields_calls, 1);
        assert_eq!(fake.submit_calls, 0);
    }

    #[tokio::test]
    async fn permitted_field_reaches_submit_once_after_authorization() {
        let mut fake = Fake {
            fields_calls: 0,
            submit_calls: 0,
            permitted: vec![field("note")],
            denied: false,
        };
        let request = submit_request(json!({ "note": "hi" }));
        gated_submit(&mut fake, &request).await.unwrap();
        assert_eq!(fake.fields_calls, 1);
        assert_eq!(fake.submit_calls, 1);
    }

    #[tokio::test]
    async fn non_object_payload_never_reaches_submit() {
        for submission in [
            json!(["note"]),
            json!("note"),
            json!(1),
            json!(true),
            Value::Null,
        ] {
            let mut fake = Fake {
                fields_calls: 0,
                submit_calls: 0,
                permitted: vec![field("note")],
                denied: false,
            };
            let request = submit_request(submission);
            let error = business_code(gated_submit(&mut fake, &request).await.unwrap_err());
            assert_eq!(error.code, "WORKSPACE_SUBMISSION_INVALID");
            assert_eq!(error.kind, FailureKind::InvalidInput);
            assert_eq!(fake.fields_calls, 1);
            assert_eq!(fake.submit_calls, 0);
        }
    }

    #[tokio::test]
    async fn admit_rejects_non_object_and_denied_actor_fields_first() {
        let mut fake = Fake {
            fields_calls: 0,
            submit_calls: 0,
            permitted: vec![field("note")],
            denied: false,
        };
        let request = submit_request(json!(["note"]));
        let error = business_code(admit(&mut fake, &request).await.unwrap_err());
        assert_eq!(error.code, "WORKSPACE_SUBMISSION_INVALID");
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert_eq!(fake.fields_calls, 1);
        assert_eq!(fake.submit_calls, 0);
        let mut denied = Fake {
            fields_calls: 0,
            submit_calls: 0,
            permitted: Vec::new(),
            denied: true,
        };
        let error = business_code(admit(&mut denied, &request).await.unwrap_err());
        assert_eq!(error.code, "WORKSPACE_FORM_ACTOR_DENIED");
        assert_eq!(denied.fields_calls, 1);
        assert_eq!(denied.submit_calls, 0);
        let mut permitted = Fake {
            fields_calls: 0,
            submit_calls: 0,
            permitted: vec![field("note")],
            denied: false,
        };
        let request = submit_request(json!({ "note": "hi" }));
        admit(&mut permitted, &request).await.unwrap();
        assert_eq!(permitted.fields_calls, 1);
        assert_eq!(permitted.submit_calls, 0);
    }
}
