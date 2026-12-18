use super::files_wave1b_http::{
    FilesCommandBackend, FilesCommandFuture, FilesCommandPlanFuture, FilesCommandRequest,
    unique_header, valid_slug,
};
use crate::adapters::files_wave1b_postgres::{PostgresFilesCommandPort, plan};
use crate::application::files_wave1b::{unit_error, validate};
use crate::domain::files_wave1b::{guard_statement, invalid, is_read};
use erpx_platform_runtime_server::public::http_support::HeaderName;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind};
use std::collections::BTreeMap;

const CONTEXT_COMPANY: &str = "x-erpx-context-company";
const CONTEXT_USER: &str = "x-erpx-context-user";
const CONTEXT_ASSIGNMENT: &str = "x-erpx-context-assignment";

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "FILES_COMMAND_CONFIGURATION_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

fn context_mismatch() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "FILES_COMMAND_CONTEXT_MISMATCH",
        "The command context does not match the selected Company.",
    )
}

fn company(input: &crate::application::files_wave1b::FilesCommandInput) -> Result<CompanyId, BusinessError> {
    CompanyId::new(input.company_id.as_str()).map_err(|_| invalid())
}

pub struct PgFilesCommandBackend {
    pools: BTreeMap<(String, String), DatabasePool>,
}

impl PgFilesCommandBackend {
    pub fn new(
        targets: Vec<(String, String, DatabasePool)>,
    ) -> Result<Self, BusinessError> {
        let mut pools = BTreeMap::new();
        for (host, holding_slug, pool) in targets {
            if host.is_empty()
                || !valid_slug(&holding_slug)
                || pools.insert((host, holding_slug), pool).is_some()
            {
                return Err(configuration_invalid());
            }
        }
        if pools.is_empty() {
            return Err(configuration_invalid());
        }
        Ok(Self { pools })
    }

    fn pool(&self, host: &str, holding_slug: &str) -> Result<DatabasePool, BusinessError> {
        self.pools
            .get(&(host.to_owned(), holding_slug.to_owned()))
            .cloned()
            .ok_or_else(missing)
    }
}

impl FilesCommandBackend for PgFilesCommandBackend {
    fn execute<'a>(
        &'a self,
        request: FilesCommandRequest<'a>,
    ) -> FilesCommandFuture<'a> {
        Box::pin(async move {
            let pool = self.pool(request.host, request.holding_slug)?;
            validate(request.input)?;
            let company = company(request.input)?;
            if request.input.has_envelope()
                || is_read(&request.input.kind)
                || guard_statement(&request.input.kind).is_some()
            {
                return Err(invalid());
            }
            let company_id = company.as_str().to_owned();
            let key = request.key.as_str().to_owned();
            let operation = format!("files.command.{}", request.input.kind);
            let kind = request.input.kind.clone();
            let values = request.input.values.clone();
            let now = request.input.now;
            PgUnitOfWork::new(pool)
                .run_once::<_, BusinessError, _>(TransactionOptions::default(), move |c| {
                    Box::pin(async move {
                        let company =
                            CompanyId::new(company_id.as_str()).map_err(|_| invalid())?;
                        PostgresFilesCommandPort::execute(
                            c, &company, &key, &operation, &kind, &values, now,
                        )
                        .await
                    })
                })
                .await
                .map_err(unit_error)
        })
    }

    fn plan<'a>(
        &'a self,
        request: FilesCommandRequest<'a>,
    ) -> FilesCommandPlanFuture<'a> {
        Box::pin(async move {
            self.pool(request.host, request.holding_slug)?;
            let company = company(request.input)?;
            if let Some(context) =
                unique_header(request.headers, HeaderName::from_static(CONTEXT_COMPANY))?
                && context != request.input.company_id
            {
                return Err(context_mismatch());
            }
            if !request.input.has_envelope() {
                return plan(&company, "", "", request.key.as_str(), request.input);
            }
            let user = unique_header(request.headers, HeaderName::from_static(CONTEXT_USER))?
                .filter(|value| !value.is_empty())
                .ok_or_else(invalid)?
                .to_owned();
            let assignment =
                unique_header(request.headers, HeaderName::from_static(CONTEXT_ASSIGNMENT))?
                    .filter(|value| !value.is_empty())
                    .ok_or_else(invalid)?
                    .to_owned();
            plan(
                &company,
                &user,
                &assignment,
                request.key.as_str(),
                request.input,
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::files_wave1b::FilesCommandInput;
    use crate::domain::files_wave1b::{
        COMMAND_RECEIPT_KIND, FILES_GUARD_SOCIAL_PUBLISH_IMAGE, RD_FILES_SET_BY_ID,
    };
    use erpx_platform_runtime_server::public::http_support::{HeaderMap, HeaderValue};
    use erpx_platform_shared_server::public::CommandKey;
    use serde_json::Value;
    use std::time::Duration;

    fn lazy_pool() -> DatabasePool {
        use erpx_platform_runtime_server::public::postgres::{
            DatabaseConfig, PoolLimits, connect_pool_lazy,
        };
        let config = DatabaseConfig::from_url("postgres://unused.invalid/erpx").unwrap();
        connect_pool_lazy(
            &config,
            PoolLimits {
                max_connections: 1,
                acquire_timeout: Duration::from_secs(1),
            },
        )
        .unwrap()
    }

    fn backend() -> PgFilesCommandBackend {
        PgFilesCommandBackend::new(vec![(
            "acme.example.test".to_owned(),
            "acme".to_owned(),
            lazy_pool(),
        )])
        .unwrap()
    }

    fn input(kind: &str, values: Vec<Value>) -> FilesCommandInput {
        FilesCommandInput {
            kind: kind.to_owned(),
            values,
            now: 1,
            company_id: "company-1".to_owned(),
            operation: None,
            record_id: None,
            request_hash: None,
            result: None,
            authority: None,
        }
    }

    fn receipt_input() -> FilesCommandInput {
        FilesCommandInput {
            kind: COMMAND_RECEIPT_KIND.to_owned(),
            values: vec![
                Value::String("expense.document.render".to_owned()),
                Value::String("expense-1".to_owned()),
                Value::String("a".repeat(64)),
                Value::String(r#"{"id":"d","page":1}"#.to_owned()),
                Value::String(r#"{"companyId":"company-1"}"#.to_owned()),
                Value::String("1".to_owned()),
                Value::String("user-1".to_owned()),
                Value::String("files-backend-test-1".to_owned()),
            ],
            now: 1,
            company_id: "company-1".to_owned(),
            operation: Some("expense.document.render".to_owned()),
            record_id: Some("expense-1".to_owned()),
            request_hash: Some("a".repeat(64)),
            result: Some(serde_json::json!({"id": "d", "page": 1})),
            authority: Some(serde_json::json!({"companyId": "company-1"})),
        }
    }

    fn key() -> CommandKey {
        CommandKey::new("files-backend-test-1").unwrap()
    }

    fn set_read() -> FilesCommandInput {
        input(
            RD_FILES_SET_BY_ID,
            vec![
                Value::String("set-1".to_owned()),
                Value::String("company-1".to_owned()),
            ],
        )
    }

    fn context_headers(company: Option<&str>, user: bool, assignment: bool) -> HeaderMap {
        let mut headers = HeaderMap::new();
        if let Some(value) = company {
            headers.insert(
                HeaderName::from_static(CONTEXT_COMPANY),
                HeaderValue::from_str(value).unwrap(),
            );
        }
        if user {
            headers.insert(
                HeaderName::from_static(CONTEXT_USER),
                HeaderValue::from_str("user-1").unwrap(),
            );
        }
        if assignment {
            headers.insert(
                HeaderName::from_static(CONTEXT_ASSIGNMENT),
                HeaderValue::from_str("assignment-1").unwrap(),
            );
        }
        headers
    }

    #[tokio::test]
    async fn configuration_requires_exact_distinct_targets() {
        assert_eq!(
            PgFilesCommandBackend::new(vec![]).err().unwrap().code,
            "FILES_COMMAND_CONFIGURATION_INVALID"
        );
        assert_eq!(
            PgFilesCommandBackend::new(vec![
                ("acme.example.test".to_owned(), "acme".to_owned(), lazy_pool()),
                ("acme.example.test".to_owned(), "acme".to_owned(), lazy_pool()),
            ])
            .err().unwrap()
            .code,
            "FILES_COMMAND_CONFIGURATION_INVALID"
        );
        assert_eq!(
            PgFilesCommandBackend::new(vec![(
                "acme.example.test".to_owned(),
                "Bad Slug".to_owned(),
                lazy_pool(),
            )])
            .err().unwrap()
            .code,
            "FILES_COMMAND_CONFIGURATION_INVALID"
        );
        assert_eq!(
            PgFilesCommandBackend::new(vec![("".to_owned(), "acme".to_owned(), lazy_pool())])
                .err()
                .unwrap()
                .code,
            "FILES_COMMAND_CONFIGURATION_INVALID"
        );
    }

    #[tokio::test]
    async fn execute_unknown_target_is_not_found() {
        let backend = backend();
        let headers = HeaderMap::new();
        let command_key = key();
        let command_input = set_read();
        let error = backend
            .execute(FilesCommandRequest {
                host: "other.example.test",
                holding_slug: "acme",
                headers: &headers,
                input: &command_input,
                key: &command_key,
            })
            .await
            .unwrap_err();
        assert_eq!(error.code, "NOT_FOUND");
        assert_eq!(error.kind, FailureKind::NotFound);
    }

    #[tokio::test]
    async fn execute_refuses_read_envelope_and_guard_before_the_pool() {
        let backend = backend();
        let headers = HeaderMap::new();
        let command_key = key();
        let mut guard = input(FILES_GUARD_SOCIAL_PUBLISH_IMAGE, vec![]);
        guard.operation = Some("files.guard.test".to_owned());
        for command_input in [set_read(), receipt_input(), guard] {
            let error = backend
                .execute(FilesCommandRequest {
                    host: "acme.example.test",
                    holding_slug: "acme",
                    headers: &headers,
                    input: &command_input,
                    key: &command_key,
                })
                .await
                .unwrap_err();
            assert_eq!(error.code, "FILES_COMMAND_INVALID", "{}", command_input.kind);
            assert_eq!(error.kind, FailureKind::InvalidInput);
        }
        let mut no_company = set_read();
        no_company.company_id = String::new();
        let error = backend
            .execute(FilesCommandRequest {
                host: "acme.example.test",
                holding_slug: "acme",
                headers: &headers,
                input: &no_company,
                key: &command_key,
            })
            .await
            .unwrap_err();
        assert_eq!(error.code, "FILES_COMMAND_INVALID");
    }

    #[tokio::test]
    async fn plan_delegates_the_owner_read_without_a_ledger() {
        let backend = backend();
        let headers = HeaderMap::new();
        let command_key = key();
        let command_input = set_read();
        let statements = backend
            .plan(FilesCommandRequest {
                host: "acme.example.test",
                holding_slug: "acme",
                headers: &headers,
                input: &command_input,
                key: &command_key,
            })
            .await
            .unwrap();
        let company = CompanyId::new("company-1").unwrap();
        let direct = plan(&company, "", "", "files-backend-test-1", &command_input).unwrap();
        assert_eq!(statements.len(), 1);
        assert_eq!(statements.len(), direct.len());
        assert_eq!(statements[0].sql, direct[0].sql);
        assert_eq!(statements[0].values, direct[0].values);
        assert!(statements[0].sql.starts_with("SELECT"));
    }

    #[tokio::test]
    async fn plan_envelope_requires_actor_headers_and_matching_company() {
        let backend = backend();
        let command_key = key();
        let command_input = receipt_input();
        let bare = HeaderMap::new();
        let error = backend
            .plan(FilesCommandRequest {
                host: "acme.example.test",
                holding_slug: "acme",
                headers: &bare,
                input: &command_input,
                key: &command_key,
            })
            .await
            .unwrap_err();
        assert_eq!(error.code, "FILES_COMMAND_INVALID");

        let matched = context_headers(Some("company-1"), true, true);
        let statements = backend
            .plan(FilesCommandRequest {
                host: "acme.example.test",
                holding_slug: "acme",
                headers: &matched,
                input: &command_input,
                key: &command_key,
            })
            .await
            .unwrap();
        assert_eq!(statements.len(), 4);
        assert!(statements[1].sql.contains("INSERT INTO command_receipts"));
        assert!(statements[1].sql.contains("files-backend-test-1"));

        let foreign = context_headers(Some("company-2"), true, true);
        let error = backend
            .plan(FilesCommandRequest {
                host: "acme.example.test",
                holding_slug: "acme",
                headers: &foreign,
                input: &command_input,
                key: &command_key,
            })
            .await
            .unwrap_err();
        assert_eq!(error.code, "FILES_COMMAND_CONTEXT_MISMATCH");
        assert_eq!(error.kind, FailureKind::Forbidden);
    }

    #[tokio::test]
    async fn plan_unknown_target_is_not_found() {
        let backend = backend();
        let headers = HeaderMap::new();
        let command_key = key();
        let command_input = set_read();
        let error = backend
            .plan(FilesCommandRequest {
                host: "acme.example.test",
                holding_slug: "other",
                headers: &headers,
                input: &command_input,
                key: &command_key,
            })
            .await
            .unwrap_err();
        assert_eq!(error.code, "NOT_FOUND");
    }
}
