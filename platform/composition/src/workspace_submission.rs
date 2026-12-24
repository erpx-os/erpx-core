use erpx_agent_server::public::supplementary_menu::MenuFieldKind;
use erpx_agent_server::public::workspace_form::{
    MenuField, PgWorkspaceForm, ValidatedMenuSubmission, WorkspaceFormEditRequest,
    WorkspaceFormError, WorkspaceFormRequest, WorkspaceFormSubmitRequest,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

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
    approved: BTreeMap<String, BTreeSet<String>>,
}

fn scoped_fields(
    approved: &BTreeMap<String, BTreeSet<String>>,
    company_id: &str,
) -> Option<BTreeSet<String>> {
    approved.get(company_id).cloned()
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
    fn edit(
        &mut self,
        _request: &WorkspaceFormEditRequest,
    ) -> impl std::future::Future<Output = Result<ValidatedMenuSubmission, WorkspaceFormError>>
    + Send
    + '_ {
        std::future::ready(Err(unavailable().into()))
    }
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

    fn edit(
        &mut self,
        request: &WorkspaceFormEditRequest,
    ) -> impl std::future::Future<Output = Result<ValidatedMenuSubmission, WorkspaceFormError>>
    + Send
    + '_ {
        let request = request.clone();
        async move { PgWorkspaceForm::edit(self, &request).await }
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

fn kind_matches(field: &MenuField, value: &Value) -> bool {
    if value.is_null() {
        return !field.required;
    }
    match field.kind {
        MenuFieldKind::Text | MenuFieldKind::Date => value.is_string(),
        MenuFieldKind::Number | MenuFieldKind::Money => value.as_i64().is_some(),
        MenuFieldKind::Boolean => value.is_boolean(),
    }
}

async fn admit_values<P: FormPort>(
    port: &mut P,
    form: &WorkspaceFormRequest,
    submission: &Value,
) -> Result<Vec<MenuField>, WorkspaceFormError> {
    let permitted = port.fields(form).await?;
    let Some(object) = submission.as_object() else {
        return Err(invalid("Provide a supplementary workspace form submission object.").into());
    };
    let mut fields: BTreeMap<&str, &MenuField> = BTreeMap::new();
    let mut ambiguous: BTreeSet<&str> = BTreeSet::new();
    for field in &permitted {
        if fields.insert(field.name.as_str(), field).is_some() {
            ambiguous.insert(field.name.as_str());
        }
    }
    for (key, value) in object {
        let Some(field) = fields.get(key.as_str()) else {
            return Err(field_denied());
        };
        if ambiguous.contains(key.as_str())
            || matches!(value, Value::Object(_) | Value::Array(_))
            || !kind_matches(field, value)
        {
            return Err(field_denied());
        }
    }
    Ok(permitted)
}

fn response_admits(
    permitted: &[MenuField],
    submission: &ValidatedMenuSubmission,
) -> Result<(), WorkspaceFormError> {
    let mut names: BTreeSet<&str> = BTreeSet::new();
    let mut ambiguous_names: BTreeSet<&str> = BTreeSet::new();
    let mut extensions: BTreeSet<&str> = BTreeSet::new();
    let mut ambiguous_extensions: BTreeSet<&str> = BTreeSet::new();
    for field in permitted {
        if !names.insert(field.name.as_str()) {
            ambiguous_names.insert(field.name.as_str());
        }
        if !extensions.insert(field.extension_field.as_str()) {
            ambiguous_extensions.insert(field.extension_field.as_str());
        }
    }
    if submission
        .values
        .keys()
        .any(|name| ambiguous_names.contains(name.as_str()) || !names.contains(name.as_str()))
    {
        return Err(field_denied());
    }
    if submission.extension_values.keys().any(|name| {
        ambiguous_extensions.contains(name.as_str()) || !extensions.contains(name.as_str())
    }) {
        return Err(field_denied());
    }
    Ok(())
}

pub async fn admit<P: FormPort>(
    port: &mut P,
    request: &WorkspaceFormSubmitRequest,
) -> Result<(), WorkspaceFormError> {
    admit_values(port, &request.form, &request.submission).await?;
    Ok(())
}

pub(crate) async fn gated_submit<P: FormPort>(
    port: &mut P,
    request: &WorkspaceFormSubmitRequest,
) -> Result<ValidatedMenuSubmission, WorkspaceFormError> {
    let permitted = admit_values(port, &request.form, &request.submission).await?;
    let submitted = port.submit(request).await?;
    response_admits(&permitted, &submitted)?;
    Ok(submitted)
}

pub(crate) async fn gated_edit<P: FormPort>(
    port: &mut P,
    request: &WorkspaceFormEditRequest,
) -> Result<ValidatedMenuSubmission, WorkspaceFormError> {
    let permitted = admit_values(port, &request.form, &request.submission).await?;
    let edited = port.edit(request).await?;
    response_admits(&permitted, &edited)?;
    Ok(edited)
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
        Self {
            pool,
            approved: BTreeMap::new(),
        }
    }

    pub fn with_approved_fields(mut self, company_id: &str, fields: BTreeSet<String>) -> Self {
        self.approved.insert(company_id.to_owned(), fields);
        self
    }

    fn approved_for(&self, company_id: &str) -> Option<BTreeSet<String>> {
        scoped_fields(&self.approved, company_id)
    }

    pub async fn fields(&self, scope: &Scope) -> Result<Vec<MenuField>, BusinessError> {
        let request = form(scope)?;
        let company_id = scope.company_id.clone();
        let approved = self.approved_for(&scope.company_id);
        PgUnitOfWork::new(self.pool.clone())
            .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let request = request.clone();
                let approved = approved.clone();
                let company_id = company_id.clone();
                Box::pin(async move {
                    let mut port = PgWorkspaceForm::new(&mut *connection);
                    if let Some(fields) = approved {
                        port = port.with_approved_fields(&company_id, fields);
                    }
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
        let company_id = form.company_id.clone();
        let approved = self.approved_for(&form.company_id);
        let request = WorkspaceFormSubmitRequest {
            form,
            submission,
            idempotency_key,
        };
        PgUnitOfWork::new(self.pool.clone())
            .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let request = request.clone();
                let approved = approved.clone();
                let company_id = company_id.clone();
                Box::pin(async move {
                    let mut port = PgWorkspaceForm::new(&mut *connection);
                    if let Some(fields) = approved {
                        port = port.with_approved_fields(&company_id, fields);
                    }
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
        let company_id = form.company_id.clone();
        let approved = self.approved_for(&form.company_id);
        let request = WorkspaceFormEditRequest {
            form,
            submission,
            submission_id,
        };
        PgUnitOfWork::new(self.pool.clone())
            .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let request = request.clone();
                let approved = approved.clone();
                let company_id = company_id.clone();
                Box::pin(async move {
                    let mut port = PgWorkspaceForm::new(&mut *connection);
                    if let Some(fields) = approved {
                        port = port.with_approved_fields(&company_id, fields);
                    }
                    gated_edit(&mut port, &request).await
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
    fn scoped_fields_bind_the_trusted_grant_to_its_company_only() {
        let approved = BTreeMap::from([(
            "company-a".to_owned(),
            BTreeSet::from(["shift.note".to_owned()]),
        )]);
        assert_eq!(
            scoped_fields(&approved, "company-a"),
            Some(BTreeSet::from(["shift.note".to_owned()]))
        );
        assert_eq!(scoped_fields(&approved, "company-b"), None);
    }

    #[test]
    fn scoped_fields_distinguish_registered_empty_grant_from_missing_grant() {
        let empty_grant = BTreeMap::from([("company-a".to_owned(), BTreeSet::new())]);
        assert_eq!(
            scoped_fields(&empty_grant, "company-a"),
            Some(BTreeSet::new())
        );
        assert_eq!(scoped_fields(&BTreeMap::new(), "company-a"), None);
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

    use erpx_agent_server::public::supplementary_menu::{MenuFieldKind, MenuSubmissionValue};
    use std::collections::BTreeMap;

    struct Fake {
        fields_calls: usize,
        submit_calls: usize,
        submit_keys: Vec<String>,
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
            request: &WorkspaceFormSubmitRequest,
        ) -> impl std::future::Future<Output = Result<ValidatedMenuSubmission, WorkspaceFormError>>
        + Send
        + '_ {
            self.submit_calls += 1;
            self.submit_keys.push(request.idempotency_key.clone());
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
            submit_keys: Vec::new(),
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
            submit_keys: Vec::new(),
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
    async fn nested_field_outside_record_scope_never_reaches_submit() {
        for submission in [
            json!({ "note": { "secret": "forged-secret-value" } }),
            json!({ "note": [{ "extra": "forged" }] }),
            json!({ "note": { "core_note": "forged" } }),
            json!({ "note": { "actorId": "victim" } }),
            json!({ "note": { "deep": { "deeper": { "unknown_field": 1 } } } }),
            json!({ "note": [[[{ "core_hours": 1 }]]] }),
        ] {
            let mut fake = Fake {
                fields_calls: 0,
                submit_calls: 0,
                submit_keys: Vec::new(),
                permitted: vec![field("note"), field("hours")],
                denied: false,
            };
            let request = submit_request(submission);
            let error = business_code(gated_submit(&mut fake, &request).await.unwrap_err());
            assert_eq!(error.code, "WORKSPACE_FORM_FIELD_NOT_PERMITTED");
            assert_eq!(error.kind, FailureKind::Forbidden);
            assert_eq!(fake.fields_calls, 1);
            assert_eq!(fake.submit_calls, 0);
        }
    }

    #[tokio::test]
    async fn permitted_field_reaches_submit_once_after_authorization() {
        let mut fake = Fake {
            fields_calls: 0,
            submit_calls: 0,
            submit_keys: Vec::new(),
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
                submit_keys: Vec::new(),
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
            submit_keys: Vec::new(),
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
            submit_keys: Vec::new(),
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
            submit_keys: Vec::new(),
            permitted: vec![field("note")],
            denied: false,
        };
        let request = submit_request(json!({ "note": "hi" }));
        admit(&mut permitted, &request).await.unwrap();
        assert_eq!(permitted.fields_calls, 1);
        assert_eq!(permitted.submit_calls, 0);
    }

    #[tokio::test]
    async fn edit_values_with_denied_field_are_denied_before_any_edit() {
        let form = form(&scope()).unwrap();
        let mut fake = Fake {
            fields_calls: 0,
            submit_calls: 0,
            submit_keys: Vec::new(),
            permitted: vec![field("note")],
            denied: false,
        };
        let denied_values = json!({ "salary": 1 });
        let error = business_code(
            admit_values(&mut fake, &form, &denied_values)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "WORKSPACE_FORM_FIELD_NOT_PERMITTED");
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(fake.fields_calls, 1);
        assert_eq!(fake.submit_calls, 0);
        let mut denied = Fake {
            fields_calls: 0,
            submit_calls: 0,
            submit_keys: Vec::new(),
            permitted: Vec::new(),
            denied: true,
        };
        let error = business_code(
            admit_values(&mut denied, &form, &denied_values)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "WORKSPACE_FORM_ACTOR_DENIED");
        assert_eq!(denied.fields_calls, 1);
        assert_eq!(denied.submit_calls, 0);
        let mut permitted = Fake {
            fields_calls: 0,
            submit_calls: 0,
            submit_keys: Vec::new(),
            permitted: vec![field("note")],
            denied: false,
        };
        let permitted_values = json!({ "note": "hi" });
        admit_values(&mut permitted, &form, &permitted_values)
            .await
            .unwrap();
        assert_eq!(permitted.fields_calls, 1);
        assert_eq!(permitted.submit_calls, 0);
    }

    #[tokio::test]
    async fn nested_edit_value_with_denied_field_is_denied_before_any_edit() {
        let form = form(&scope()).unwrap();
        for submission in [
            json!({ "note": { "secret": "forged" } }),
            json!({ "note": [{ "salary": 1 }] }),
            json!({ "note": { "core_hours": 1 } }),
        ] {
            let mut fake = Fake {
                fields_calls: 0,
                submit_calls: 0,
                submit_keys: Vec::new(),
                permitted: vec![field("note")],
                denied: false,
            };
            let error =
                business_code(admit_values(&mut fake, &form, &submission).await.unwrap_err());
            assert_eq!(error.code, "WORKSPACE_FORM_FIELD_NOT_PERMITTED");
            assert_eq!(error.kind, FailureKind::Forbidden);
            assert_eq!(fake.fields_calls, 1);
            assert_eq!(fake.submit_calls, 0);
        }
    }

    #[tokio::test]
    async fn retry_reuses_exact_idempotency_key_and_denied_retry_never_reaches_submit() {
        let mut fake = Fake {
            fields_calls: 0,
            submit_calls: 0,
            submit_keys: Vec::new(),
            permitted: vec![field("note")],
            denied: false,
        };
        let request = submit_request(json!({ "note": "hi" }));
        gated_submit(&mut fake, &request).await.unwrap();
        gated_submit(&mut fake, &request).await.unwrap();
        assert_eq!(
            fake.submit_keys,
            vec![
                "submission-key-001".to_owned(),
                "submission-key-001".to_owned()
            ]
        );
        let denied_retry = submit_request(json!({ "salary": 1 }));
        let error = business_code(gated_submit(&mut fake, &denied_retry).await.unwrap_err());
        assert_eq!(error.code, "WORKSPACE_FORM_FIELD_NOT_PERMITTED");
        assert_eq!(fake.submit_calls, 2);
        assert_eq!(fake.fields_calls, 3);
    }

    struct EditFake {
        fields_calls: usize,
        submit_calls: usize,
        submit_keys: Vec<String>,
        submit_submissions: Vec<Value>,
        edit_calls: usize,
        edit_ids: Vec<i64>,
        edit_submissions: Vec<Value>,
        permitted: Vec<MenuField>,
        denied: bool,
        stale: bool,
    }

    impl FormPort for EditFake {
        fn fields(
            &mut self,
            _request: &WorkspaceFormRequest,
        ) -> impl std::future::Future<Output = Result<Vec<MenuField>, WorkspaceFormError>> + Send + '_
        {
            self.fields_calls += 1;
            if self.stale {
                return std::future::ready(Err(BusinessError::new(
                    FailureKind::Conflict,
                    "WORKSPACE_FORM_MENU_VERSION_MISMATCH",
                    "Stale.",
                )
                .into()));
            }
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
            request: &WorkspaceFormSubmitRequest,
        ) -> impl std::future::Future<Output = Result<ValidatedMenuSubmission, WorkspaceFormError>>
        + Send
        + '_ {
            self.submit_calls += 1;
            self.submit_keys.push(request.idempotency_key.clone());
            self.submit_submissions.push(request.submission.clone());
            std::future::ready(Ok(ValidatedMenuSubmission {
                menu_id: "menu-shift-record".to_owned(),
                company_id: "company".to_owned(),
                version: 1,
                collection: "ext_shift_records".to_owned(),
                values: BTreeMap::new(),
                extension_values: BTreeMap::new(),
            }))
        }

        fn edit(
            &mut self,
            request: &WorkspaceFormEditRequest,
        ) -> impl std::future::Future<Output = Result<ValidatedMenuSubmission, WorkspaceFormError>>
        + Send
        + '_ {
            self.edit_calls += 1;
            self.edit_ids.push(request.submission_id);
            self.edit_submissions.push(request.submission.clone());
            let values: BTreeMap<String, MenuSubmissionValue> = request
                .submission
                .as_object()
                .map(|object| {
                    object
                        .iter()
                        .filter_map(|(name, value)| {
                            let converted = match value {
                                Value::String(text) => {
                                    Some(MenuSubmissionValue::Text(text.clone()))
                                }
                                Value::Bool(flag) => Some(MenuSubmissionValue::Boolean(*flag)),
                                Value::Number(number) => {
                                    number.as_i64().map(MenuSubmissionValue::Number)
                                }
                                _ => None,
                            };
                            converted.map(|converted| (name.clone(), converted))
                        })
                        .collect()
                })
                .unwrap_or_default();
            std::future::ready(Ok(ValidatedMenuSubmission {
                menu_id: "menu-shift-record".to_owned(),
                company_id: "company".to_owned(),
                version: 1,
                collection: "ext_shift_records".to_owned(),
                values,
                extension_values: BTreeMap::new(),
            }))
        }
    }

    fn edit_fake(permitted: Vec<MenuField>) -> EditFake {
        EditFake {
            fields_calls: 0,
            submit_calls: 0,
            submit_keys: Vec::new(),
            submit_submissions: Vec::new(),
            edit_calls: 0,
            edit_ids: Vec::new(),
            edit_submissions: Vec::new(),
            permitted,
            denied: false,
            stale: false,
        }
    }

    fn edit_request(submission: Value) -> WorkspaceFormEditRequest {
        WorkspaceFormEditRequest {
            form: form(&scope()).unwrap(),
            submission,
            submission_id: 7,
        }
    }

    #[tokio::test]
    async fn stale_draft_never_reaches_submit_or_edit() {
        let mut fake = edit_fake(vec![field("note")]);
        fake.stale = true;
        let submit = submit_request(json!({ "note": "hi" }));
        let error = business_code(gated_submit(&mut fake, &submit).await.unwrap_err());
        assert_eq!(error.code, "WORKSPACE_FORM_MENU_VERSION_MISMATCH");
        assert_eq!(error.kind, FailureKind::Conflict);
        let edit = edit_request(json!({ "note": "hi" }));
        let error = business_code(gated_edit(&mut fake, &edit).await.unwrap_err());
        assert_eq!(error.code, "WORKSPACE_FORM_MENU_VERSION_MISMATCH");
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(fake.fields_calls, 2);
        assert_eq!(fake.submit_calls, 0);
        assert_eq!(fake.edit_calls, 0);
    }

    #[tokio::test]
    async fn revoked_or_denied_edit_never_reaches_edit() {
        let mut fake = edit_fake(vec![field("note")]);
        let denied_edit = edit_request(json!({ "salary": 1 }));
        let error = business_code(gated_edit(&mut fake, &denied_edit).await.unwrap_err());
        assert_eq!(error.code, "WORKSPACE_FORM_FIELD_NOT_PERMITTED");
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(fake.edit_calls, 0);
        fake.denied = true;
        let permitted_edit = edit_request(json!({ "note": "hi" }));
        let error = business_code(gated_edit(&mut fake, &permitted_edit).await.unwrap_err());
        assert_eq!(error.code, "WORKSPACE_FORM_ACTOR_DENIED");
        assert_eq!(fake.edit_calls, 0);
        fake.denied = false;
        gated_edit(&mut fake, &permitted_edit).await.unwrap();
        assert_eq!(fake.fields_calls, 3);
        assert_eq!(fake.edit_calls, 1);
        assert_eq!(fake.edit_ids, vec![7]);
    }

    #[tokio::test]
    async fn nested_denied_edit_never_reaches_edit() {
        let mut fake = edit_fake(vec![field("note")]);
        let edit = edit_request(json!({ "note": { "secret": "forged" } }));
        let error = business_code(gated_edit(&mut fake, &edit).await.unwrap_err());
        assert_eq!(error.code, "WORKSPACE_FORM_FIELD_NOT_PERMITTED");
        assert_eq!(fake.fields_calls, 1);
        assert_eq!(fake.edit_calls, 0);
    }

    #[tokio::test]
    async fn duplicate_edit_receipts_reconcile_after_reauthorization() {
        let mut fake = edit_fake(vec![field("note")]);
        let edit = edit_request(json!({ "note": "hi" }));
        let first = gated_edit(&mut fake, &edit).await.unwrap();
        let second = gated_edit(&mut fake, &edit).await.unwrap();
        assert_eq!(first, second);
        assert_eq!(fake.edit_ids, vec![7, 7]);
        assert_eq!(fake.edit_calls, 2);
        assert_eq!(fake.fields_calls, 2);
        fake.denied = true;
        let error = business_code(gated_edit(&mut fake, &edit).await.unwrap_err());
        assert_eq!(error.code, "WORKSPACE_FORM_ACTOR_DENIED");
        assert_eq!(fake.edit_calls, 2);
        assert_eq!(fake.fields_calls, 3);
    }

    #[tokio::test]
    async fn vip_reward_recipient_smuggle_never_reaches_submit_or_edit() {
        let mut note = field("reward_note");
        note.extension_field = "vip.reward_note".to_owned();
        let mut source = field("source_record_id");
        source.extension_field = "vip.source_record_id".to_owned();
        for submission in [
            json!({ "reward_recipient": "customer-victim" }),
            json!({ "vip.reward_recipient": "customer-victim" }),
            json!({ "vip.reward_note": "customer-victim" }),
            json!({ "reward_note": { "reward_recipient": "customer-victim" } }),
            json!({ "reward_note": { "reward_note": "customer-victim" } }),
            json!({ "reward_note": [{ "reward_recipient": "customer-victim" }] }),
            json!({ "reward_note": { "source_record_id": "pos-txn-other" } }),
            json!({ "approver_id": "manager-victim" }),
            json!({ "reward_note": { "approver_id": "manager-victim" } }),
        ] {
            let mut fake = Fake {
                fields_calls: 0,
                submit_calls: 0,
                submit_keys: Vec::new(),
                permitted: vec![note.clone(), source.clone()],
                denied: false,
            };
            let request = submit_request(submission.clone());
            let error = business_code(gated_submit(&mut fake, &request).await.unwrap_err());
            assert_eq!(error.code, "WORKSPACE_FORM_FIELD_NOT_PERMITTED");
            assert_eq!(error.kind, FailureKind::Forbidden);
            assert_eq!(fake.fields_calls, 1);
            assert_eq!(fake.submit_calls, 0);
            let mut edit = edit_fake(vec![note.clone(), source.clone()]);
            let request = edit_request(submission);
            let error = business_code(gated_edit(&mut edit, &request).await.unwrap_err());
            assert_eq!(error.code, "WORKSPACE_FORM_FIELD_NOT_PERMITTED");
            assert_eq!(error.kind, FailureKind::Forbidden);
            assert_eq!(edit.fields_calls, 1);
            assert_eq!(edit.edit_calls, 0);
        }
        let mut fake = Fake {
            fields_calls: 0,
            submit_calls: 0,
            submit_keys: Vec::new(),
            permitted: vec![note, source],
            denied: false,
        };
        let request = submit_request(json!({
            "reward_note": "approved",
            "source_record_id": "pos-txn-1"
        }));
        gated_submit(&mut fake, &request).await.unwrap();
        assert_eq!(fake.fields_calls, 1);
        assert_eq!(fake.submit_calls, 1);
    }

    #[tokio::test]
    async fn changed_trigger_kind_and_ambiguous_binding_never_reach_submit_or_edit() {
        let mut note = field("reward_note");
        note.extension_field = "vip.reward_note".to_owned();
        let mut source = field("source_record_id");
        source.extension_field = "vip.source_record_id".to_owned();
        let mut trigger = field("issue_reward");
        trigger.kind = MenuFieldKind::Boolean;
        trigger.extension_field = "vip.issue_reward".to_owned();
        let mut amount = field("reward_amount");
        amount.kind = MenuFieldKind::Money;
        amount.extension_field = "vip.reward_amount".to_owned();
        let permitted = vec![note.clone(), source.clone(), trigger.clone(), amount.clone()];
        for submission in [
            json!({ "issue_reward": "true" }),
            json!({ "issue_reward": 1 }),
            json!({ "reward_amount": "100" }),
            json!({ "reward_amount": 10.5 }),
            json!({ "reward_note": 42 }),
            json!({ "source_record_id": true }),
            json!({ "reward_note": "approved", "issue_reward": "customer-victim" }),
        ] {
            let mut fake = Fake {
                fields_calls: 0,
                submit_calls: 0,
                submit_keys: Vec::new(),
                permitted: permitted.clone(),
                denied: false,
            };
            let request = submit_request(submission.clone());
            let error = business_code(gated_submit(&mut fake, &request).await.unwrap_err());
            assert_eq!(error.code, "WORKSPACE_FORM_FIELD_NOT_PERMITTED");
            assert_eq!(error.kind, FailureKind::Forbidden);
            assert_eq!(fake.fields_calls, 1);
            assert_eq!(fake.submit_calls, 0);
            let mut edit = edit_fake(permitted.clone());
            let request = edit_request(submission);
            let error = business_code(gated_edit(&mut edit, &request).await.unwrap_err());
            assert_eq!(error.code, "WORKSPACE_FORM_FIELD_NOT_PERMITTED");
            assert_eq!(error.kind, FailureKind::Forbidden);
            assert_eq!(edit.fields_calls, 1);
            assert_eq!(edit.edit_calls, 0);
        }
        let mut rebound = field("reward_note");
        rebound.extension_field = "vip.reward_recipient".to_owned();
        let ambiguous = vec![note.clone(), rebound];
        let mut fake = Fake {
            fields_calls: 0,
            submit_calls: 0,
            submit_keys: Vec::new(),
            permitted: ambiguous.clone(),
            denied: false,
        };
        let request = submit_request(json!({ "reward_note": "customer-victim" }));
        let error = business_code(gated_submit(&mut fake, &request).await.unwrap_err());
        assert_eq!(error.code, "WORKSPACE_FORM_FIELD_NOT_PERMITTED");
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(fake.fields_calls, 1);
        assert_eq!(fake.submit_calls, 0);
        let mut edit = edit_fake(ambiguous);
        let request = edit_request(json!({ "reward_note": "customer-victim" }));
        let error = business_code(gated_edit(&mut edit, &request).await.unwrap_err());
        assert_eq!(error.code, "WORKSPACE_FORM_FIELD_NOT_PERMITTED");
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(edit.fields_calls, 1);
        assert_eq!(edit.edit_calls, 0);
        let mut fake = Fake {
            fields_calls: 0,
            submit_calls: 0,
            submit_keys: Vec::new(),
            permitted: permitted.clone(),
            denied: false,
        };
        let request = submit_request(json!({
            "reward_note": "approved",
            "source_record_id": "pos-txn-1",
            "issue_reward": true,
            "reward_amount": 100
        }));
        gated_submit(&mut fake, &request).await.unwrap();
        assert_eq!(fake.fields_calls, 1);
        assert_eq!(fake.submit_calls, 1);
        let mut edit = edit_fake(permitted);
        let request = edit_request(json!({ "issue_reward": false, "reward_amount": 0 }));
        gated_edit(&mut edit, &request).await.unwrap();
        assert_eq!(edit.fields_calls, 1);
        assert_eq!(edit.edit_calls, 1);
    }

    struct ReplayFake {
        fields_calls: usize,
        submit_calls: usize,
        edit_calls: usize,
        permitted: Vec<MenuField>,
        current: Vec<MenuField>,
        response: ValidatedMenuSubmission,
    }

    impl FormPort for ReplayFake {
        fn fields(
            &mut self,
            _request: &WorkspaceFormRequest,
        ) -> impl std::future::Future<Output = Result<Vec<MenuField>, WorkspaceFormError>> + Send + '_
        {
            self.fields_calls += 1;
            std::future::ready(Ok(
                if self.fields_calls == 1 {
                    self.permitted.clone()
                } else {
                    self.current.clone()
                },
            ))
        }

        fn submit(
            &mut self,
            _request: &WorkspaceFormSubmitRequest,
        ) -> impl std::future::Future<Output = Result<ValidatedMenuSubmission, WorkspaceFormError>>
        + Send
        + '_ {
            self.submit_calls += 1;
            std::future::ready(Ok(self.response.clone()))
        }

        fn edit(
            &mut self,
            _request: &WorkspaceFormEditRequest,
        ) -> impl std::future::Future<Output = Result<ValidatedMenuSubmission, WorkspaceFormError>>
        + Send
        + '_ {
            self.edit_calls += 1;
            std::future::ready(Ok(self.response.clone()))
        }
    }

    fn replay_response(hidden: bool) -> ValidatedMenuSubmission {
        let mut values = BTreeMap::from([(
            "note".to_owned(),
            MenuSubmissionValue::Text("hi".to_owned()),
        )]);
        let mut extension_values = BTreeMap::from([(
            "shift.note".to_owned(),
            MenuSubmissionValue::Text("hi".to_owned()),
        )]);
        if hidden {
            values.insert(
                "salary".to_owned(),
                MenuSubmissionValue::Text("9".to_owned()),
            );
            extension_values.insert(
                "shift.salary".to_owned(),
                MenuSubmissionValue::Text("9".to_owned()),
            );
        }
        ValidatedMenuSubmission {
            menu_id: "menu-shift-record".to_owned(),
            company_id: "company".to_owned(),
            version: 1,
            collection: "ext_shift_records".to_owned(),
            values,
            extension_values,
        }
    }

    #[tokio::test]
    async fn replay_response_outside_admitted_grant_is_denied() {
        let mut fake = ReplayFake {
            fields_calls: 0,
            submit_calls: 0,
            edit_calls: 0,
            permitted: vec![field("note")],
            current: vec![field("note")],
            response: replay_response(true),
        };
        let request = submit_request(json!({ "note": "hi" }));
        let error = business_code(gated_submit(&mut fake, &request).await.unwrap_err());
        assert_eq!(error.code, "WORKSPACE_FORM_FIELD_NOT_PERMITTED");
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(fake.submit_calls, 1);
        assert_eq!(fake.fields_calls, 1);
    }

    #[tokio::test]
    async fn replay_response_outside_admitted_extension_grant_is_denied() {
        let mut response = replay_response(false);
        response.extension_values.insert(
            "shift.salary".to_owned(),
            MenuSubmissionValue::Text("9".to_owned()),
        );
        let mut fake = ReplayFake {
            fields_calls: 0,
            submit_calls: 0,
            edit_calls: 0,
            permitted: vec![field("note")],
            current: vec![field("note")],
            response,
        };
        let request = submit_request(json!({ "note": "hi" }));
        let error = business_code(gated_submit(&mut fake, &request).await.unwrap_err());
        assert_eq!(error.code, "WORKSPACE_FORM_FIELD_NOT_PERMITTED");
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(fake.submit_calls, 1);
        assert_eq!(fake.fields_calls, 1);
    }

    #[tokio::test]
    async fn admitted_grant_governs_response_across_form_version_change() {
        let mut fake = ReplayFake {
            fields_calls: 0,
            submit_calls: 0,
            edit_calls: 0,
            permitted: vec![field("note"), field("salary")],
            current: vec![field("note")],
            response: replay_response(true),
        };
        let request = submit_request(json!({ "note": "hi", "salary": "9" }));
        let submitted = gated_submit(&mut fake, &request).await.unwrap();
        assert_eq!(submitted, replay_response(true));
        assert_eq!(fake.submit_calls, 1);
        assert_eq!(fake.fields_calls, 1);
        let mut expanded = ReplayFake {
            fields_calls: 0,
            submit_calls: 0,
            edit_calls: 0,
            permitted: vec![field("note")],
            current: vec![field("note"), field("salary")],
            response: replay_response(true),
        };
        let request = submit_request(json!({ "note": "hi" }));
        let error = business_code(gated_submit(&mut expanded, &request).await.unwrap_err());
        assert_eq!(error.code, "WORKSPACE_FORM_FIELD_NOT_PERMITTED");
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(expanded.submit_calls, 1);
        assert_eq!(expanded.fields_calls, 1);
    }

    #[tokio::test]
    async fn replay_edit_response_with_now_hidden_field_is_denied() {
        let mut fake = ReplayFake {
            fields_calls: 0,
            submit_calls: 0,
            edit_calls: 0,
            permitted: vec![field("note")],
            current: vec![field("note")],
            response: replay_response(true),
        };
        let request = edit_request(json!({ "note": "hi" }));
        let error = business_code(gated_edit(&mut fake, &request).await.unwrap_err());
        assert_eq!(error.code, "WORKSPACE_FORM_FIELD_NOT_PERMITTED");
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(fake.edit_calls, 1);
        assert_eq!(fake.fields_calls, 1);
    }

    #[tokio::test]
    async fn replay_response_within_current_grant_is_returned() {
        let mut fake = ReplayFake {
            fields_calls: 0,
            submit_calls: 0,
            edit_calls: 0,
            permitted: vec![field("note")],
            current: vec![field("note")],
            response: replay_response(false),
        };
        let request = submit_request(json!({ "note": "hi" }));
        let submitted = gated_submit(&mut fake, &request).await.unwrap();
        assert_eq!(submitted, replay_response(false));
        assert_eq!(fake.submit_calls, 1);
        assert_eq!(fake.fields_calls, 1);
    }

    #[tokio::test]
    async fn nullable_clears_survive_submit_and_edit_without_touching_omitted_fields() {
        let mut hours = field("hours");
        hours.kind = MenuFieldKind::Number;
        let mut reviewed = field("reviewed");
        reviewed.kind = MenuFieldKind::Boolean;
        let mut fake = edit_fake(vec![field("note"), hours, reviewed]);
        let cleared = json!({ "note": null, "hours": null, "reviewed": true });
        let request = submit_request(cleared.clone());
        gated_submit(&mut fake, &request).await.unwrap();
        gated_submit(&mut fake, &request).await.unwrap();
        assert_eq!(fake.submit_submissions, vec![cleared.clone(), cleared]);
        assert_eq!(
            fake.submit_keys,
            vec![
                "submission-key-001".to_owned(),
                "submission-key-001".to_owned()
            ]
        );
        let edit = edit_request(json!({ "note": null }));
        gated_edit(&mut fake, &edit).await.unwrap();
        let omitted = edit_request(json!({ "reviewed": false }));
        gated_edit(&mut fake, &omitted).await.unwrap();
        assert_eq!(
            fake.edit_submissions,
            vec![json!({ "note": null }), json!({ "reviewed": false })]
        );
        assert_eq!(fake.submit_calls, 2);
        assert_eq!(fake.edit_calls, 2);
        assert_eq!(fake.fields_calls, 4);
    }

    #[tokio::test]
    async fn required_and_unpermitted_clears_never_reach_submit_or_edit() {
        let mut note = field("note");
        note.required = true;
        let permitted = vec![note, field("hours")];
        for submission in [json!({ "note": null }), json!({ "salary": null })] {
            let mut fake = edit_fake(permitted.clone());
            let request = submit_request(submission.clone());
            let error = business_code(gated_submit(&mut fake, &request).await.unwrap_err());
            assert_eq!(error.code, "WORKSPACE_FORM_FIELD_NOT_PERMITTED");
            assert_eq!(error.kind, FailureKind::Forbidden);
            assert_eq!(fake.fields_calls, 1);
            assert_eq!(fake.submit_calls, 0);
            let mut edit = edit_fake(permitted.clone());
            let request = edit_request(submission);
            let error = business_code(gated_edit(&mut edit, &request).await.unwrap_err());
            assert_eq!(error.code, "WORKSPACE_FORM_FIELD_NOT_PERMITTED");
            assert_eq!(error.kind, FailureKind::Forbidden);
            assert_eq!(edit.fields_calls, 1);
            assert_eq!(edit.edit_calls, 0);
        }
        let mut fake = edit_fake(permitted);
        let request = submit_request(json!({ "hours": null }));
        gated_submit(&mut fake, &request).await.unwrap();
        assert_eq!(fake.submit_submissions, vec![json!({ "hours": null })]);
        assert_eq!(fake.fields_calls, 1);
        assert_eq!(fake.submit_calls, 1);
    }
}
