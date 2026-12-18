use crate::adapters::portal_binding_http::{
    PortalBindingBackend, PortalBindingCommand, PortalBindingHttpFuture, PortalBindingReply,
    PortalBindingRequest,
};
use crate::adapters::portal_binding_postgres::PgPortalBinding;
use crate::application::portal_binding::{
    PortalBindingFuture, PortalBindingSource, portal_attachment_withdraw_proof,
    read_portal_binding_facts, read_portal_binding_scope,
};
use crate::adapters::portal_enrollment_http::session_cookie;
use crate::adapters::portal_session::PgPortalEnrollment;
use crate::application::portal_session::{
    PortalSessionFuture, PortalSessionVerifier, resolve_portal_customer,
};
use crate::domain::portal_binding::{
    BindingFactsQuery, BindingScopeQuery, PortalBindingFacts, PortalBindingScope,
    PortalPurchaseMode, WithdrawActor, WithdrawLink, link_not_found, unavailable,
};
use crate::domain::portal_session::{
    PortalCustomerProof, PortalCustomerRequest, PortalSessionEvidence, normalize_email,
    session_required,
};
use erpx_identity_access_server::public::portal_session::{
    PortalSessionReadRequest, verify_portal_session,
};
use erpx_platform_runtime_server::public::postgres::{DatabasePool, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, Clock, FailureKind};
use sqlx::{PgConnection, Postgres, Row, Transaction};
use std::collections::BTreeMap;
use std::sync::Arc;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PortalBindingActor {
    pub user_id: String,
    pub email: String,
    pub holding_id: String,
    pub company_id: String,
    pub assignment_id: String,
    pub role: String,
}

pub trait PortalBindingActorPort: Send + Sync {
    fn resolve<'a>(
        &'a self,
        request: &'a PortalBindingRequest<'a>,
    ) -> PortalBindingHttpFuture<'a, PortalBindingActor>;
}

pub type PortalBindingSourceBox = Box<dyn PortalBindingSource + Send>;

pub trait PortalBindingSourceFactory: Send + Sync {
    fn begin<'a>(
        &'a self,
        holding_slug: &'a str,
    ) -> PortalBindingHttpFuture<'a, PortalBindingSourceBox>;
}

pub struct PortalBindingHttpBackend<R, F> {
    resolver: R,
    factory: F,
    clock: Arc<dyn Clock + Send + Sync>,
    mode: PortalPurchaseMode,
}

impl<R, F> PortalBindingHttpBackend<R, F> {
    pub fn new(
        resolver: R,
        factory: F,
        clock: Arc<dyn Clock + Send + Sync>,
        mode: PortalPurchaseMode,
    ) -> Self {
        Self {
            resolver,
            factory,
            clock,
            mode,
        }
    }
}

impl<R, F> PortalBindingBackend for PortalBindingHttpBackend<R, F>
where
    R: PortalBindingActorPort,
    F: PortalBindingSourceFactory,
{
    fn execute<'a>(
        &'a self,
        request: PortalBindingRequest<'a>,
    ) -> PortalBindingHttpFuture<'a, PortalBindingReply> {
        Box::pin(async move {
            let actor = self.resolver.resolve(&request).await?;
            let mut source = self.factory.begin(request.holding_slug).await?;
            let now = self.clock.now().get();
            match request.command {
                PortalBindingCommand::BindingScope { binding_id } => {
                    let query = BindingScopeQuery {
                        user_id: actor.user_id,
                        email: actor.email,
                        binding_id,
                        now,
                    };
                    let row = read_portal_binding_scope(&mut *source, self.mode, query).await?;
                    Ok(PortalBindingReply::Scope(row))
                }
                PortalBindingCommand::BindingFacts {
                    binding_id,
                    external,
                } => {
                    let query = if external {
                        BindingFactsQuery::External {
                            user_id: actor.user_id,
                            email: actor.email,
                            binding_id,
                            company_id: actor.company_id,
                            now,
                        }
                    } else {
                        BindingFactsQuery::Staff {
                            binding_id,
                            company_id: actor.company_id,
                        }
                    };
                    let row = read_portal_binding_facts(&mut *source, self.mode, query).await?;
                    Ok(PortalBindingReply::Facts(row))
                }
                PortalBindingCommand::WithdrawProof { link_id } => {
                    let actor = WithdrawActor {
                        user_id: actor.user_id,
                        email: actor.email,
                        holding_id: actor.holding_id,
                        company_id: actor.company_id,
                        assignment_id: actor.assignment_id,
                        role: actor.role,
                    };
                    let proof =
                        portal_attachment_withdraw_proof(&mut *source, actor, &link_id).await?;
                    Ok(PortalBindingReply::WithdrawProof(proof))
                }
            }
        })
    }
}

pub struct PgPortalBindingSources {
    holdings: BTreeMap<String, DatabasePool>,
}

impl PgPortalBindingSources {
    pub fn new(holdings: BTreeMap<String, DatabasePool>) -> Self {
        Self { holdings }
    }

    fn pool(&self, holding_slug: &str) -> Result<DatabasePool, BusinessError> {
        self.holdings
            .get(holding_slug)
            .cloned()
            .ok_or_else(unavailable)
    }
}

impl PortalBindingSourceFactory for PgPortalBindingSources {
    fn begin<'a>(
        &'a self,
        holding_slug: &'a str,
    ) -> PortalBindingHttpFuture<'a, PortalBindingSourceBox> {
        Box::pin(async move {
            let pool = self.pool(holding_slug)?;
            let tx = pool.raw().begin().await.map_err(|_| unavailable())?;
            Ok(Box::new(PgPortalBindingSource { tx }) as PortalBindingSourceBox)
        })
    }
}

struct PgPortalBindingSource {
    tx: Transaction<'static, Postgres>,
}

impl PortalBindingSource for PgPortalBindingSource {
    fn binding_scope<'a>(
        &'a mut self,
        query: &'a BindingScopeQuery,
    ) -> PortalBindingFuture<'a, Option<PortalBindingScope>> {
        Box::pin(async move {
            let mut source = PgPortalBinding::new(&mut self.tx);
            source.binding_scope(query).await
        })
    }

    fn binding_facts<'a>(
        &'a mut self,
        query: &'a BindingFactsQuery,
    ) -> PortalBindingFuture<'a, Option<PortalBindingFacts>> {
        Box::pin(async move {
            let mut source = PgPortalBinding::new(&mut self.tx);
            source.binding_facts(query).await
        })
    }

    fn withdraw_link<'a>(
        &'a mut self,
        company_id: &'a str,
        link_id: &'a str,
    ) -> PortalBindingFuture<'a, Option<WithdrawLink>> {
        Box::pin(async move {
            let mut source = PgPortalBinding::new(&mut self.tx);
            source.withdraw_link(company_id, link_id).await
        })
    }

    fn identity_current<'a>(
        &'a mut self,
        binding_id: &'a str,
        company_id: &'a str,
        user_id: &'a str,
        email: &'a str,
    ) -> PortalBindingFuture<'a, bool> {
        Box::pin(async move {
            let mut source = PgPortalBinding::new(&mut self.tx);
            source
                .identity_current(binding_id, company_id, user_id, email)
                .await
        })
    }

    fn purchase_allowed_read<'a>(
        &'a mut self,
        kind: &'a str,
        company_id: &'a str,
    ) -> PortalBindingFuture<'a, bool> {
        Box::pin(async move {
            let mut source = PgPortalBinding::new(&mut self.tx);
            source.purchase_allowed_read(kind, company_id).await
        })
    }

    fn release_allowed<'a>(&'a mut self, company_id: &'a str) -> PortalBindingFuture<'a, bool> {
        Box::pin(async move {
            let mut source = PgPortalBinding::new(&mut self.tx);
            source.release_allowed(company_id).await
        })
    }

    fn binding_version_current<'a>(
        &'a mut self,
        binding_id: &'a str,
        company_id: &'a str,
        version: i64,
    ) -> PortalBindingFuture<'a, bool> {
        Box::pin(async move {
            let mut source = PgPortalBinding::new(&mut self.tx);
            source
                .binding_version_current(binding_id, company_id, version)
                .await
        })
    }
}

struct BindingSessionVerifier<'c> {
    connection: &'c mut PgConnection,
}

impl PortalSessionVerifier for BindingSessionVerifier<'_> {
    type Error = PgTransactionError<BusinessError>;

    fn verify_session<'a>(
        &'a mut self,
        request: &'a PortalCustomerRequest<'_>,
        now: i64,
    ) -> PortalSessionFuture<'a, Option<PortalSessionEvidence>, Self::Error> {
        Box::pin(async move {
            let read = PortalSessionReadRequest {
                token: request.token,
                audience: request.audience,
                environment: request.environment,
            };
            let proof = verify_portal_session(&mut *self.connection, &read, now).await?;
            Ok(proof.map(|proof| PortalSessionEvidence {
                session_id: proof.session_id,
                user_id: proof.user_id,
                email: proof.email,
                email_verified: proof.email_verified,
                authenticated_at: proof.authenticated_at,
                expires_at: proof.expires_at,
            }))
        })
    }
}

fn binding_error(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

fn staff_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "CUSTOMER_PORTAL_BINDING_FORBIDDEN",
        "This sign-in cannot read this customer binding.",
    )
}

fn external_actor(
    proof: &PortalCustomerProof,
    company_id: Option<String>,
    binding_id: Option<&str>,
) -> PortalBindingActor {
    PortalBindingActor {
        user_id: proof.user_id.clone(),
        email: proof.email.clone(),
        holding_id: proof.holding_id.clone().unwrap_or_default(),
        company_id: company_id.unwrap_or_default(),
        assignment_id: binding_id.map_or_else(String::new, |binding_id| {
            format!("customer-portal:{binding_id}")
        }),
        role: "external_customer".into(),
    }
}

fn staff_actor(
    user_id: String,
    email: String,
    holding_id: String,
    company_id: String,
    assignment_id: String,
    role: String,
) -> PortalBindingActor {
    PortalBindingActor {
        user_id,
        email,
        holding_id,
        company_id,
        assignment_id,
        role,
    }
}

async fn external_company(
    connection: &mut PgConnection,
    proof: &PortalCustomerProof,
    binding_id: &str,
) -> Result<Option<String>, BusinessError> {
    let email = normalize_email(&proof.email).ok_or_else(unavailable)?;
    sqlx::query_scalar(
        "SELECT b.company_id FROM customer_access_bindings b \
         JOIN customer_access_identities i ON i.binding_id=b.id AND i.user_id=$1 AND i.email=$2 \
         WHERE b.id=$3 AND b.email=$2",
    )
    .bind(&proof.user_id)
    .bind(email)
    .bind(binding_id)
    .fetch_optional(&mut *connection)
    .await
    .map_err(|_| unavailable())
}

async fn withdraw_scope(
    connection: &mut PgConnection,
    link_id: &str,
) -> Result<(String, String), BusinessError> {
    let row = sqlx::query(
        "SELECT s.company_id,s.target_id binding_id FROM attachment_links l \
         JOIN attachment_sets s ON s.id=l.set_id \
         WHERE l.id=$1 AND s.target_type='customer_access_binding'",
    )
    .bind(link_id)
    .fetch_optional(&mut *connection)
    .await
    .map_err(|_| unavailable())?;
    row.map(|row| {
        Ok((
            row.try_get("company_id").map_err(|_| unavailable())?,
            row.try_get("binding_id").map_err(|_| unavailable())?,
        ))
    })
    .transpose()?
    .ok_or_else(link_not_found)
}

pub struct PgPortalBindingActors {
    control: DatabasePool,
    holdings: BTreeMap<String, DatabasePool>,
    audiences: BTreeMap<String, String>,
    environment: String,
    clock: Arc<dyn Clock + Send + Sync>,
}

impl PgPortalBindingActors {
    pub fn new(
        control: DatabasePool,
        holdings: BTreeMap<String, DatabasePool>,
        audiences: BTreeMap<String, String>,
        environment: String,
        clock: Arc<dyn Clock + Send + Sync>,
    ) -> Self {
        Self {
            control,
            holdings,
            audiences,
            environment,
            clock,
        }
    }

    async fn staff_actor(
        &self,
        control: &mut PgConnection,
        holding: &mut PgConnection,
        customer: &PortalCustomerRequest<'_>,
        holding_id: &str,
        binding_id: &str,
        now: i64,
    ) -> Result<PortalBindingActor, BusinessError> {
        let evidence = {
            let mut verifier = BindingSessionVerifier {
                connection: control,
            };
            verifier
                .verify_session(customer, now)
                .await
                .map_err(binding_error)?
        }
        .ok_or_else(session_required)?;
        if evidence.expires_at <= now
            || evidence.authenticated_at > now
            || evidence.session_id.is_empty()
            || evidence.user_id.is_empty()
        {
            return Err(session_required());
        }
        let company_id: Option<String> =
            sqlx::query_scalar("SELECT company_id FROM customer_access_bindings WHERE id=$1")
                .bind(binding_id)
                .fetch_optional(&mut *holding)
                .await
                .map_err(|_| unavailable())?;
        let Some(company_id) = company_id else {
            return Ok(staff_actor(
                evidence.user_id,
                evidence.email,
                holding_id.to_owned(),
                String::new(),
                String::new(),
                String::new(),
            ));
        };
        let row = sqlx::query(
            "SELECT a.id,a.role FROM assignments a \
             WHERE a.user_id=$1 AND a.company_id=$2 \
             AND iam_assignment_active(a.id,$3) \
             AND iam_principal_active(a.user_id,a.company_id,$3) \
             ORDER BY a.id LIMIT 1",
        )
        .bind(&evidence.user_id)
        .bind(&company_id)
        .bind(now)
        .fetch_optional(&mut *holding)
        .await
        .map_err(|_| unavailable())?;
        let Some(row) = row else {
            return Err(staff_forbidden());
        };
        Ok(staff_actor(
            evidence.user_id,
            evidence.email,
            holding_id.to_owned(),
            company_id,
            row.try_get("id").map_err(|_| unavailable())?,
            row.try_get("role").map_err(|_| unavailable())?,
        ))
    }
}

impl PortalBindingActorPort for PgPortalBindingActors {
    fn resolve<'a>(
        &'a self,
        request: &'a PortalBindingRequest<'a>,
    ) -> PortalBindingHttpFuture<'a, PortalBindingActor> {
        Box::pin(async move {
            let now = self.clock.now().get();
            let token = session_cookie(request.headers)?;
            let holding = self
                .holdings
                .get(request.holding_slug)
                .ok_or_else(unavailable)?;
            let audience = self.audiences.get(request.host).map(String::as_str);
            let mut control = self
                .control
                .raw()
                .acquire()
                .await
                .map_err(|_| unavailable())?;
            let holding_id: Option<String> = sqlx::query_scalar(
                "SELECT holding_id FROM holding_bindings WHERE slug=$1 AND status='active'",
            )
            .bind(request.holding_slug)
            .fetch_optional(&mut *control)
            .await
            .map_err(|_| unavailable())?;
            let holding_id = holding_id
                .filter(|value| !value.is_empty() && value.chars().count() <= 200)
                .ok_or_else(unavailable)?;
            let mut holding_conn = holding
                .raw()
                .acquire()
                .await
                .map_err(|_| unavailable())?;
            let customer = PortalCustomerRequest {
                token: &token,
                audience,
                environment: &self.environment,
                holding_id: &holding_id,
                holding_slug: request.holding_slug,
            };
            match &request.command {
                PortalBindingCommand::BindingFacts {
                    binding_id,
                    external: false,
                } => {
                    self.staff_actor(
                        &mut control,
                        &mut holding_conn,
                        &customer,
                        &holding_id,
                        binding_id,
                        now,
                    )
                    .await
                }
                command => {
                    let proof = {
                        let mut verifier = BindingSessionVerifier {
                            connection: &mut control,
                        };
                        let mut enrollment = PgPortalEnrollment::new(&mut holding_conn);
                        resolve_portal_customer(&mut verifier, &mut enrollment, &customer, now)
                            .await
                            .map_err(binding_error)?
                    };
                    match command {
                        PortalBindingCommand::BindingScope { binding_id } => {
                            let company =
                                external_company(&mut holding_conn, &proof, binding_id).await?;
                            Ok(external_actor(&proof, company, Some(binding_id.as_str())))
                        }
                        PortalBindingCommand::BindingFacts {
                            binding_id,
                            external: true,
                        } => {
                            let company =
                                external_company(&mut holding_conn, &proof, binding_id).await?;
                            Ok(external_actor(&proof, company, Some(binding_id.as_str())))
                        }
                        PortalBindingCommand::WithdrawProof { link_id } => {
                            let (company, binding_id) =
                                withdraw_scope(&mut holding_conn, link_id).await?;
                            Ok(external_actor(
                                &proof,
                                Some(company),
                                Some(binding_id.as_str()),
                            ))
                        }
                        PortalBindingCommand::BindingFacts {
                            external: false, ..
                        } => Err(unavailable()),
                    }
                }
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::{HeaderMap, HeaderValue};
    use erpx_platform_runtime_server::public::postgres::{
        DatabaseConfig, PoolLimits, connect_pool_lazy,
    };
    use erpx_platform_shared_server::public::{FailureKind, TimestampMillis};
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct FixtureClock(i64);

    impl Clock for FixtureClock {
        fn now(&self) -> TimestampMillis {
            TimestampMillis::new(self.0)
        }
    }

    #[derive(Clone)]
    struct FixtureResolver {
        actor: PortalBindingActor,
        deny_code: Option<&'static str>,
    }

    impl PortalBindingActorPort for FixtureResolver {
        fn resolve<'a>(
            &'a self,
            _request: &'a PortalBindingRequest<'a>,
        ) -> PortalBindingHttpFuture<'a, PortalBindingActor> {
            let actor = self.actor.clone();
            let deny_code = self.deny_code;
            Box::pin(async move {
                match deny_code {
                    Some(code) => Err(BusinessError::new(
                        FailureKind::Unauthenticated,
                        code,
                        "Denied.",
                    )),
                    None => Ok(actor),
                }
            })
        }
    }

    #[derive(Clone)]
    struct FixtureSource {
        scope_user: String,
        scope_email: String,
        scope: Option<PortalBindingScope>,
        facts_company: String,
        facts: Option<PortalBindingFacts>,
        link: Option<WithdrawLink>,
        identity: bool,
        purchase: bool,
        release: bool,
    }

    impl PortalBindingSource for FixtureSource {
        fn binding_scope<'a>(
            &'a mut self,
            query: &'a BindingScopeQuery,
        ) -> PortalBindingFuture<'a, Option<PortalBindingScope>> {
            let row = if query.user_id == self.scope_user && query.email == self.scope_email {
                self.scope.clone()
            } else {
                None
            };
            Box::pin(async move { Ok(row) })
        }

        fn binding_facts<'a>(
            &'a mut self,
            query: &'a BindingFactsQuery,
        ) -> PortalBindingFuture<'a, Option<PortalBindingFacts>> {
            let row = match query {
                BindingFactsQuery::Staff { company_id, .. } => {
                    if *company_id == self.facts_company {
                        self.facts.clone()
                    } else {
                        None
                    }
                }
                BindingFactsQuery::External {
                    user_id,
                    email,
                    company_id,
                    ..
                } => {
                    if *company_id == self.facts_company
                        && *user_id == self.scope_user
                        && *email == self.scope_email
                    {
                        self.facts.clone()
                    } else {
                        None
                    }
                }
            };
            Box::pin(async move { Ok(row) })
        }

        fn withdraw_link<'a>(
            &'a mut self,
            company_id: &'a str,
            _link_id: &'a str,
        ) -> PortalBindingFuture<'a, Option<WithdrawLink>> {
            let row = self
                .link
                .clone()
                .filter(|link| link.company_id == company_id);
            Box::pin(async move { Ok(row) })
        }

        fn identity_current<'a>(
            &'a mut self,
            _binding_id: &'a str,
            _company_id: &'a str,
            _user_id: &'a str,
            _email: &'a str,
        ) -> PortalBindingFuture<'a, bool> {
            let value = self.identity;
            Box::pin(async move { Ok(value) })
        }

        fn purchase_allowed_read<'a>(
            &'a mut self,
            _kind: &'a str,
            _company_id: &'a str,
        ) -> PortalBindingFuture<'a, bool> {
            let value = self.purchase;
            Box::pin(async move { Ok(value) })
        }

        fn release_allowed<'a>(
            &'a mut self,
            _company_id: &'a str,
        ) -> PortalBindingFuture<'a, bool> {
            let value = self.release;
            Box::pin(async move { Ok(value) })
        }

        fn binding_version_current<'a>(
            &'a mut self,
            _binding_id: &'a str,
            _company_id: &'a str,
            _version: i64,
        ) -> PortalBindingFuture<'a, bool> {
            Box::pin(async move { Ok(false) })
        }
    }

    #[derive(Clone)]
    struct FixtureFactory {
        source: FixtureSource,
        begins: Arc<AtomicUsize>,
    }

    impl PortalBindingSourceFactory for FixtureFactory {
        fn begin<'a>(
            &'a self,
            _holding_slug: &'a str,
        ) -> PortalBindingHttpFuture<'a, PortalBindingSourceBox> {
            self.begins.fetch_add(1, Ordering::SeqCst);
            let source = self.source.clone();
            Box::pin(async move { Ok(Box::new(source) as PortalBindingSourceBox) })
        }
    }

    fn actor() -> PortalBindingActor {
        PortalBindingActor {
            user_id: "customer-1".into(),
            email: "Customer@Example.Invalid".into(),
            holding_id: "holding-1".into(),
            company_id: "company-1".into(),
            assignment_id: "customer-portal:binding-1".into(),
            role: "external_customer".into(),
        }
    }

    fn source() -> FixtureSource {
        FixtureSource {
            scope_user: "customer-1".into(),
            scope_email: "customer@example.invalid".into(),
            scope: Some(PortalBindingScope {
                id: "binding-1".into(),
                company_id: "company-1".into(),
                branch_id: None,
                department_id: None,
                version: 3,
            }),
            facts_company: "company-1".into(),
            facts: Some(PortalBindingFacts {
                company_id: "company-1".into(),
                branch_id: Some("branch-1".into()),
                department_id: None,
                version: 3,
            }),
            link: Some(WithdrawLink {
                set_id: "set-1".into(),
                company_id: "company-1".into(),
                binding_id: "binding-1".into(),
            }),
            identity: true,
            purchase: true,
            release: true,
        }
    }

    fn new_backend(
        resolver: FixtureResolver,
        source: FixtureSource,
        mode: PortalPurchaseMode,
    ) -> (
        PortalBindingHttpBackend<FixtureResolver, FixtureFactory>,
        Arc<AtomicUsize>,
    ) {
        let begins = Arc::new(AtomicUsize::new(0));
        let backend = PortalBindingHttpBackend::new(
            resolver,
            FixtureFactory {
                source,
                begins: begins.clone(),
            },
            Arc::new(FixtureClock(1000)),
            mode,
        );
        (backend, begins)
    }

    fn ok_resolver() -> FixtureResolver {
        FixtureResolver {
            actor: actor(),
            deny_code: None,
        }
    }

    async fn run(
        backend: &PortalBindingHttpBackend<FixtureResolver, FixtureFactory>,
        headers: &HeaderMap,
        command: PortalBindingCommand,
    ) -> Result<PortalBindingReply, BusinessError> {
        backend
            .execute(PortalBindingRequest {
                host: "acme.example.test",
                holding_slug: "acme",
                headers,
                command,
            })
            .await
    }

    #[tokio::test]
    async fn scope_allows_only_the_verified_identity_under_every_gate() {
        let headers = HeaderMap::new();
        let (backend, _) = new_backend(ok_resolver(), source(), PortalPurchaseMode::Enforced);
        let reply = run(
            &backend,
            &headers,
            PortalBindingCommand::BindingScope {
                binding_id: "binding-1".into(),
            },
        )
        .await
        .unwrap();
        match reply {
            PortalBindingReply::Scope(Some(row)) => assert_eq!(row.company_id, "company-1"),
            other => panic!("expected scope row, got {other:?}"),
        }

        let mut denied_fixture = source();
        denied_fixture.purchase = false;
        let (backend, _) = new_backend(ok_resolver(), denied_fixture, PortalPurchaseMode::Enforced);
        let reply = run(
            &backend,
            &headers,
            PortalBindingCommand::BindingScope {
                binding_id: "binding-1".into(),
            },
        )
        .await
        .unwrap();
        assert!(matches!(reply, PortalBindingReply::Scope(None)));

        let mut foreign = ok_resolver();
        foreign.actor.user_id = "foreign-1".into();
        let (backend, _) = new_backend(foreign, source(), PortalPurchaseMode::Disabled);
        let reply = run(
            &backend,
            &headers,
            PortalBindingCommand::BindingScope {
                binding_id: "binding-1".into(),
            },
        )
        .await
        .unwrap();
        assert!(matches!(reply, PortalBindingReply::Scope(None)));
    }

    #[tokio::test]
    async fn facts_bind_the_resolved_company_for_staff_and_external() {
        let headers = HeaderMap::new();
        let (backend, _) = new_backend(ok_resolver(), source(), PortalPurchaseMode::Disabled);
        let reply = run(
            &backend,
            &headers,
            PortalBindingCommand::BindingFacts {
                binding_id: "binding-1".into(),
                external: false,
            },
        )
        .await
        .unwrap();
        match reply {
            PortalBindingReply::Facts(Some(row)) => assert_eq!(row.company_id, "company-1"),
            other => panic!("expected staff facts, got {other:?}"),
        }

        let mut foreign_staff = ok_resolver();
        foreign_staff.actor.company_id = "company-2".into();
        let (backend, _) = new_backend(foreign_staff, source(), PortalPurchaseMode::Disabled);
        let reply = run(
            &backend,
            &headers,
            PortalBindingCommand::BindingFacts {
                binding_id: "binding-1".into(),
                external: false,
            },
        )
        .await
        .unwrap();
        assert!(matches!(reply, PortalBindingReply::Facts(None)));

        let (backend, _) = new_backend(ok_resolver(), source(), PortalPurchaseMode::Disabled);
        let reply = run(
            &backend,
            &headers,
            PortalBindingCommand::BindingFacts {
                binding_id: "binding-1".into(),
                external: true,
            },
        )
        .await
        .unwrap();
        match reply {
            PortalBindingReply::Facts(Some(row)) => assert_eq!(row.version, 3),
            other => panic!("expected external facts, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn withdraw_proof_pins_owner_tenant_and_stale_identity() {
        let headers = HeaderMap::new();
        let proof_command = || PortalBindingCommand::WithdrawProof {
            link_id: "link-1".into(),
        };
        let (backend, _) = new_backend(ok_resolver(), source(), PortalPurchaseMode::Enforced);
        let reply = run(&backend, &headers, proof_command()).await.unwrap();
        match reply {
            PortalBindingReply::WithdrawProof(proof) => {
                assert_eq!(proof.binding_id, "binding-1");
                assert_eq!(proof.target_id, "binding-1");
                assert_eq!(proof.company_id, "company-1");
                assert_eq!(proof.assignment_id, "customer-portal:binding-1");
            }
            other => panic!("expected withdraw proof, got {other:?}"),
        }

        let mut foreign = ok_resolver();
        foreign.actor.company_id = "company-2".into();
        let (backend, _) = new_backend(foreign, source(), PortalPurchaseMode::Enforced);
        assert_eq!(
            run(&backend, &headers, proof_command())
                .await
                .unwrap_err()
                .code,
            "ATTACHMENT_LINK_NOT_FOUND"
        );

        let mut stale_source = source();
        stale_source.identity = false;
        let (backend, _) = new_backend(ok_resolver(), stale_source, PortalPurchaseMode::Enforced);
        assert_eq!(
            run(&backend, &headers, proof_command())
                .await
                .unwrap_err()
                .code,
            "CUSTOMER_PORTAL_ATTACHMENT_CHANGED"
        );

        let mut wrong_assignment = ok_resolver();
        wrong_assignment.actor.assignment_id = "customer-portal:binding-2".into();
        let (backend, _) = new_backend(wrong_assignment, source(), PortalPurchaseMode::Enforced);
        assert_eq!(
            run(&backend, &headers, proof_command())
                .await
                .unwrap_err()
                .code,
            "CUSTOMER_PORTAL_ATTACHMENT_FORBIDDEN"
        );
    }

    #[tokio::test]
    async fn resolver_denial_fails_closed_before_beginning_a_source() {
        let headers = HeaderMap::new();
        let denied = FixtureResolver {
            actor: actor(),
            deny_code: Some("CUSTOMER_PORTAL_SESSION_REQUIRED"),
        };
        let (backend, begins) = new_backend(denied, source(), PortalPurchaseMode::Enforced);
        assert_eq!(
            run(
                &backend,
                &headers,
                PortalBindingCommand::BindingScope {
                    binding_id: "binding-1".into(),
                },
            )
            .await
            .unwrap_err()
            .code,
            "CUSTOMER_PORTAL_SESSION_REQUIRED"
        );
        assert_eq!(begins.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn pg_factory_refuses_an_unregistered_holding() {
        let factory = PgPortalBindingSources::new(BTreeMap::new());
        let err = match factory.begin("acme").await {
            Ok(_) => panic!("unregistered holding must fail"),
            Err(e) => e,
        };
        assert_eq!(err.code, "CUSTOMER_PORTAL_BINDING_UNAVAILABLE");
    }

    fn lazy_pool() -> DatabasePool {
        connect_pool_lazy(
            &DatabaseConfig::from_url("postgres://127.0.0.1:1/erpx_test").unwrap(),
            PoolLimits::default(),
        )
        .unwrap()
    }

    fn pg_actors() -> PgPortalBindingActors {
        PgPortalBindingActors::new(
            lazy_pool(),
            BTreeMap::new(),
            BTreeMap::new(),
            "development".into(),
            Arc::new(FixtureClock(1000)),
        )
    }

    fn binding_request<'a>(
        headers: &'a HeaderMap,
        command: PortalBindingCommand,
    ) -> PortalBindingRequest<'a> {
        PortalBindingRequest {
            host: "acme.example.test",
            holding_slug: "acme",
            headers,
            command,
        }
    }

    #[test]
    fn external_actor_pins_company_and_assignment() {
        let proof = PortalCustomerProof {
            user_id: "customer-1".into(),
            email: "customer@example.invalid".into(),
            holding_id: Some("holding-1".into()),
        };
        let actor = external_actor(&proof, Some("company-1".into()), Some("binding-1"));
        assert_eq!(actor.user_id, "customer-1");
        assert_eq!(actor.holding_id, "holding-1");
        assert_eq!(actor.company_id, "company-1");
        assert_eq!(actor.assignment_id, "customer-portal:binding-1");
        assert_eq!(actor.role, "external_customer");
        let unscoped = external_actor(&proof, None, None);
        assert_eq!(unscoped.company_id, "");
        assert_eq!(unscoped.assignment_id, "");
    }

    #[test]
    fn staff_actor_carries_the_resolved_assignment() {
        let actor = staff_actor(
            "staff-1".into(),
            "staff@example.invalid".into(),
            "holding-1".into(),
            "company-1".into(),
            "assignment-1".into(),
            "sales_manager".into(),
        );
        assert_eq!(actor.company_id, "company-1");
        assert_eq!(actor.assignment_id, "assignment-1");
        assert_eq!(actor.role, "sales_manager");
    }

    #[tokio::test]
    async fn pg_actors_require_a_session_cookie_before_any_pool() {
        let headers = HeaderMap::new();
        let error = pg_actors()
            .resolve(&binding_request(
                &headers,
                PortalBindingCommand::BindingScope {
                    binding_id: "binding-1".into(),
                },
            ))
            .await
            .unwrap_err();
        assert_eq!(error.code, "CUSTOMER_PORTAL_SESSION_REQUIRED");
        assert_eq!(error.kind, FailureKind::Unauthenticated);
    }

    #[tokio::test]
    async fn pg_actors_refuse_an_unregistered_holding() {
        let mut headers = HeaderMap::new();
        headers.insert(
            "cookie",
            HeaderValue::from_static("erpx-account.session_token=token-1"),
        );
        let error = pg_actors()
            .resolve(&binding_request(
                &headers,
                PortalBindingCommand::WithdrawProof {
                    link_id: "link-1".into(),
                },
            ))
            .await
            .unwrap_err();
        assert_eq!(error.code, "CUSTOMER_PORTAL_BINDING_UNAVAILABLE");
    }
}
