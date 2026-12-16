//! Composition session and iam-bond binds for the native Holding
//! template publish/preview/adopt router. The authorizer proves the
//! Holding selection and the route permission inside its retained
//! transaction; the owner adapter re-checks scope and retains the
//! iam receipt/audit rows the retained TS iamCommand wrote.

use crate::business_http::BusinessScopeSlugs;
use erpx_identity_access_server::public::{
    account_inbound_http::parse_inbound_account_request,
    control_read_plan::plan,
    effective_authority::{
        AuthorizedWorkContext, HoldingWorkAuthorizer, HoldingWorkSourcePreparation,
        WorkAuthorizationRequest, WorkPermissionRequirement,
    },
    identity_write_generated::generated_sql,
    native_lane_12::{AttributeRead, PeopleTemplateRead, PgPeopleTemplateRead},
    work_context::{HoldingWorkspaceRequest, WorkScopeKind},
    AccountPolicy, DeviceProof, RequestAudience,
};
use erpx_people_payroll_server::public::people_templates::{
    adopt_holding_template, parse_adopt_input, parse_publish_input, preview_template_adoption,
    publish_holding_template, require_template_scope, PeopleTemplateActor,
    PeopleTemplateAttributePort, PeopleTemplateIamBond, TemplatesFuture,
};
use erpx_people_payroll_server::public::people_templates_http::{
    PeopleTemplatesHttpBackend, PeopleTemplatesHttpFuture, PeopleTemplatesHttpKind,
    PeopleTemplatesHttpRequest, PeopleTemplatesHttpResponse,
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgWorkFuture,
};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CommandKey, CompanyId, FailureKind, HoldingId,
};
use serde_json::Value;
use sqlx::{PgConnection, Row};
use std::collections::BTreeSet;
use std::sync::Arc;

type Error = PgTransactionError<BusinessError>;

fn scope() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "COMPANY_SCOPE_REQUIRED",
        "Use the selected Company workspace.",
    )
}

fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PEOPLE_PAYROLL_TEMPLATES_UNAVAILABLE",
        "The Holding template service is unavailable.",
    )
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

fn command_key(key: Option<CommandKey>) -> Result<CommandKey, BusinessError> {
    key.ok_or_else(|| {
        BusinessError::invalid("COMMAND_KEY_REQUIRED", "Idempotency-Key is required.")
    })
}

/// No owner source fences precede the retained template locks, which
/// the owner adapter takes inside the action (mirrors the retained
/// IamSourcesOnly preparation).
#[derive(Clone, Copy)]
struct TemplatesSources;

impl HoldingWorkSourcePreparation for TemplatesSources {
    fn prepare<'c>(
        &'c self,
        _connection: &'c mut PgConnection,
    ) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move { Ok(()) })
    }
}

fn templates_actor(current: &AuthorizedWorkContext) -> PeopleTemplateActor {
    let selected = current.selection();
    let workspace = selected.workspace();
    let assignment = selected.assignment();
    PeopleTemplateActor {
        user_id: current.user_id().as_str().to_owned(),
        assignment_id: assignment.id.as_str().to_owned(),
        role: assignment.role.clone(),
        company_id: workspace.company_id.as_str().to_owned(),
        holding_id: current.holding_id().as_str().to_owned(),
        scope_kind: match assignment.scope_kind {
            WorkScopeKind::Holding => "holding",
            WorkScopeKind::Branch => "branch",
            WorkScopeKind::Department => "department",
        }
        .to_owned(),
        role_revision: current.command_iam_metadata().role_revision,
        permissions: current
            .command_iam_metadata()
            .permissions
            .iter()
            .cloned()
            .collect(),
    }
}

/// Lane-12 attribute port on the Holding pool. Reads go through
/// PgPeopleTemplateRead (byte-identical lane-12 SQL on its own pool
/// connection, as the retained HTTP bridge did); writes execute the
/// identity write registry kinds on the caller's connection.
struct CompositionAttributePort {
    reader: PgPeopleTemplateRead,
}

impl PeopleTemplateAttributePort for CompositionAttributePort {
    fn attributes<'a>(
        &'a self,
        company_id: &'a str,
    ) -> TemplatesFuture<
        'a,
        Vec<erpx_people_payroll_server::public::people_templates::AttributeStampRow>,
    > {
        Box::pin(async move {
            let page = self
                .reader
                .read(&AttributeRead::Attributes {
                    company_id: company_id.to_owned(),
                })
                .await?;
            let mut rows = Vec::with_capacity(page.rows.len());
            for row in page.rows {
                let id = row
                    .get("id")
                    .and_then(Value::as_str)
                    .ok_or_else(unavailable)?
                    .to_owned();
                let version = row
                    .get("version")
                    .and_then(Value::as_i64)
                    .ok_or_else(unavailable)?;
                let definition = row.get("definition").cloned().ok_or_else(unavailable)?;
                rows.push(
                    erpx_people_payroll_server::public::people_templates::AttributeStampRow {
                        id,
                        version,
                        definition,
                    },
                );
            }
            Ok(rows)
        })
    }

    fn active_role<'a>(&'a self, company_id: &'a str, role: &'a str) -> TemplatesFuture<'a, bool> {
        Box::pin(async move {
            let page = self
                .reader
                .read(&AttributeRead::ActiveRole {
                    company_id: company_id.to_owned(),
                    role: role.to_owned(),
                })
                .await?;
            Ok(page.row_count > 0)
        })
    }

    fn group_references<'a>(
        &'a self,
        company_id: &'a str,
        value: &'a str,
    ) -> TemplatesFuture<'a, bool> {
        Box::pin(async move {
            let page = self
                .reader
                .read(&AttributeRead::GroupReferences {
                    company_id: company_id.to_owned(),
                    value: value.to_owned(),
                })
                .await?;
            Ok(page.row_count > 0)
        })
    }

    fn upsert_attribute<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        id: &'a str,
        config_json: &'a str,
    ) -> TemplatesFuture<'a, ()> {
        Box::pin(async move {
            let sql = generated_sql("w_e1b9831be77a").ok_or_else(unavailable)?;
            let definition: Value = serde_json::from_str(config_json).map_err(|_| unavailable())?;
            sqlx::query(sql)
                .bind(company_id)
                .bind(id)
                .bind(definition)
                .execute(&mut *connection)
                .await
                .map_err(|_| unavailable())?;
            Ok(())
        })
    }

    fn attribute_history<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        id: &'a str,
        version: i64,
        config_json: &'a str,
        now: i64,
    ) -> TemplatesFuture<'a, ()> {
        Box::pin(async move {
            let sql = generated_sql("w_1044fec8e863").ok_or_else(unavailable)?;
            let definition: Value = serde_json::from_str(config_json).map_err(|_| unavailable())?;
            sqlx::query(sql)
                .bind(company_id)
                .bind(id)
                .bind(version)
                .bind(definition)
                .bind(now)
                .execute(&mut *connection)
                .await
                .map_err(|_| unavailable())?;
            Ok(())
        })
    }
}

/// Retained iamCommand receipt/audit bond over the control-read-plan
/// kinds, executed on the caller's Holding transaction connection.
struct CompositionIamBond;

impl PeopleTemplateIamBond for CompositionIamBond {
    fn receipt<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        key: &'a str,
    ) -> TemplatesFuture<'a, Option<(String, Value)>> {
        Box::pin(async move {
            let planned = plan("pc_transaction_receipt", &[Value::String(key.to_owned())])
                .map_err(|_| unavailable())?;
            let rows = sqlx::query(planned.sql)
                .bind(key)
                .fetch_all(&mut *connection)
                .await
                .map_err(|_| unavailable())?;
            let Some(row) = rows.first() else {
                return Ok(None);
            };
            let hash: String = row.try_get("request_hash").map_err(|_| unavailable())?;
            let result: Value = row.try_get("result").map_err(|_| unavailable())?;
            Ok(Some((hash, result)))
        })
    }

    fn recovery_exists<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        now: i64,
    ) -> TemplatesFuture<'a, bool> {
        Box::pin(async move {
            let planned = plan(
                "pc_recovery_authority_company",
                &[
                    Value::String(company_id.to_owned()),
                    Value::String("holding_owner".to_owned()),
                    Value::Number(now.into()),
                ],
            )
            .map_err(|_| unavailable())?;
            let rows = sqlx::query(planned.sql)
                .bind(company_id)
                .bind("holding_owner")
                .bind(now)
                .fetch_all(&mut *connection)
                .await
                .map_err(|_| unavailable())?;
            Ok(!rows.is_empty())
        })
    }

    fn record_receipt<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        key: &'a str,
        company_id: &'a str,
        user_id: &'a str,
        digest: &'a str,
        result_json: &'a str,
        now: i64,
    ) -> TemplatesFuture<'a, ()> {
        Box::pin(async move {
            let planned = plan(
                "pc_transaction_receipt_record",
                &[
                    Value::String(key.to_owned()),
                    Value::String(company_id.to_owned()),
                    Value::String(user_id.to_owned()),
                    Value::String(digest.to_owned()),
                    Value::String(result_json.to_owned()),
                    Value::Number(now.into()),
                ],
            )
            .map_err(|_| unavailable())?;
            sqlx::query(planned.sql)
                .bind(key)
                .bind(company_id)
                .bind(user_id)
                .bind(digest)
                .bind(result_json)
                .bind(now)
                .execute(&mut *connection)
                .await
                .map_err(|_| unavailable())?;
            Ok(())
        })
    }

    fn record_audit<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        audit_id: &'a str,
        company_id: &'a str,
        user_id: &'a str,
        assignment_id: &'a str,
        operation: &'a str,
        key: &'a str,
        audit_json: &'a str,
        now: i64,
    ) -> TemplatesFuture<'a, ()> {
        Box::pin(async move {
            let sql = generated_sql("w_4db5f896c556").ok_or_else(unavailable)?;
            sqlx::query(sql)
                .bind(audit_id)
                .bind(company_id)
                .bind(user_id)
                .bind(assignment_id)
                .bind(operation)
                .bind(key)
                .bind(audit_json)
                .bind(now)
                .execute(&mut *connection)
                .await
                .map_err(|_| unavailable())?;
            Ok(())
        })
    }
}

pub struct PeopleTemplatesBackend<C> {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    authorizer: Arc<HoldingWorkAuthorizer>,
    holding: HoldingId,
    company: CompanyId,
    attributes: Arc<CompositionAttributePort>,
    clock: Arc<C>,
}

impl<C: Clock + Send + Sync + 'static> PeopleTemplatesBackend<C> {
    pub fn new(
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        authorizer: Arc<HoldingWorkAuthorizer>,
        holding: HoldingId,
        company: CompanyId,
        holding_pool: DatabasePool,
        clock: Arc<C>,
    ) -> Self {
        Self {
            policy,
            scopes,
            authorizer,
            holding,
            company,
            attributes: Arc::new(CompositionAttributePort {
                reader: PgPeopleTemplateRead::new(holding_pool),
            }),
            clock,
        }
    }

    fn access(kind: PeopleTemplatesHttpKind) -> WorkAuthorizationRequest {
        let permission = match kind {
            PeopleTemplatesHttpKind::Publish => "iam.roles.manage",
            PeopleTemplatesHttpKind::Preview | PeopleTemplatesHttpKind::Adopt => {
                "organization.manage"
            }
        };
        WorkAuthorizationRequest {
            permission: WorkPermissionRequirement::Exact(permission.to_owned()),
            module: Some("people_payroll".into()),
            destination: kind.destination().to_owned(),
            api: true,
        }
    }

    fn context(
        &self,
        headers: &HeaderMap,
    ) -> Result<(DeviceProof, HoldingWorkspaceRequest), BusinessError> {
        let inbound = parse_inbound_account_request(&self.policy, headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(not_found());
        }
        let (branch, department) = self.scopes.slugs(headers)?;
        Ok((
            inbound.into_proof(),
            HoldingWorkspaceRequest {
                company_id: self.company.clone(),
                branch_slug: branch,
                department_slug: department,
                expected: None,
                mutation: false,
            },
        ))
    }

    async fn execute(
        &self,
        host: &str,
        proof: DeviceProof,
        selection: HoldingWorkspaceRequest,
        kind: PeopleTemplatesHttpKind,
        body: Value,
        key: Option<CommandKey>,
    ) -> Result<PeopleTemplatesHttpResponse, Error> {
        let holding = self.holding.clone();
        let company = self.company.clone();
        let expected = company.clone();
        let clock = self.clock.clone();
        let attributes = self.attributes.clone();
        let mutation = kind.is_mutation();
        let input = move || {
            let mut request = selection;
            if request.company_id != expected {
                return Err(scope());
            }
            request.mutation = mutation;
            Ok(request)
        };
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                input,
                Self::access(kind),
                TemplatesSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let attributes = attributes.clone();
                    let body = body.clone();
                    let key = key.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        let actor = templates_actor(current);
                        let now = clock.now().get();
                        let bond = CompositionIamBond;
                        let data = match kind {
                            PeopleTemplatesHttpKind::Publish => {
                                require_template_scope(&actor)?;
                                let input = parse_publish_input(&body)?;
                                let key = command_key(key)?;
                                let result = publish_holding_template(
                                    connection,
                                    &bond,
                                    &actor,
                                    &input,
                                    key.as_str(),
                                    now,
                                )
                                .await?;
                                serde_json::to_value(result).map_err(|_| unavailable())?
                            }
                            PeopleTemplatesHttpKind::Preview => {
                                let input = parse_adopt_input(&body)?;
                                let result = preview_template_adoption(
                                    connection,
                                    attributes.as_ref(),
                                    &actor,
                                    &input,
                                )
                                .await?;
                                serde_json::to_value(result).map_err(|_| unavailable())?
                            }
                            PeopleTemplatesHttpKind::Adopt => {
                                let input = parse_adopt_input(&body)?;
                                let key = command_key(key)?;
                                let result = adopt_holding_template(
                                    connection,
                                    &bond,
                                    attributes.as_ref(),
                                    &actor,
                                    &input,
                                    key.as_str(),
                                    now,
                                )
                                .await?;
                                serde_json::to_value(result).map_err(|_| unavailable())?
                            }
                        };
                        Ok(PeopleTemplatesHttpResponse { data })
                    })
                },
            )
            .await
    }
}

impl<C: Clock + Send + Sync + 'static> PeopleTemplatesHttpBackend for PeopleTemplatesBackend<C> {
    fn command<'a>(
        &'a self,
        request: PeopleTemplatesHttpRequest<'a>,
    ) -> PeopleTemplatesHttpFuture<'a, PeopleTemplatesHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            self.execute(
                request.host,
                proof,
                selection,
                request.kind,
                request.body.clone(),
                request.key.cloned(),
            )
            .await
            .map_err(business)
        })
    }
}
