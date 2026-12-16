use crate::{
    files_object_store::HoldingOriginalStore,
    talent_attachment_leases::{
        lock_talent_company_grants, lock_talent_purchase_first, lock_talent_queued_authority,
        lock_talent_scheduled, lock_talent_settlement, lock_talent_sources_batch,
    },
};
use erpx_commercial_server::public::{
    capability_decision::PgCapabilityDecisionReader,
    purchases::{
        CapabilityPurpose, CommercialCatalogue, PackageEnforcementMode, bind_purchase_read_sources,
    },
};
use erpx_files_server::public::{
    attachment_content::{
        AttachmentContentAuthority, AttachmentContentRead, ContentFacts, ContentVariant,
        PgContentPorts, ReadContent, read_attachment_content,
    },
    attachment_http::{AttachmentContentHttpReply, content_http_reply},
    canonical_original::OriginalByteStore,
    sensitive_policy::{
        SensitiveActor, SensitiveOperation, TalentCandidateFacts, TalentOfferFacts,
        talent_candidate_scope, talent_offer_scope,
    },
};
use erpx_identity_access_server::public::{
    effective_authority::AuthorizedWorkContext,
    private_file_denial::{PrivateFileDenialActor, SQL_PRIVATE_FILE_DENIAL_IMAGE, witness_hash},
    selected_command_authority::require_selected_actor_current,
};
use erpx_platform_runtime_server::public::postgres::{
    PersistenceError, PgTransactionError, PgWorkFuture,
};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CompanyId, FailureKind, RecordId, TimestampMillis,
};
use erpx_talent_server::public::attachment_lease::{
    ATTACHMENT_CHANGED_CODE, ActorIdentity, ActorRef, AttachmentLeasePort, DeniedAudit, Image,
    LeaseError, LeaseOutcome, PortFuture, ReadDenial, ReadFault, Route, Source, TalentTarget,
    run_attachment_lease,
};
use erpx_talent_server::public::native_talent_read_sql::read_statement;
use sqlx::{AssertSqlSafe, Connection, PgConnection, Row};
use std::sync::{Arc, Mutex};

type Error = PgTransactionError<BusinessError>;

const CANDIDATE_PURPOSES: &[&str] = &["cv", "portfolio", "work_sample", "background_document"];

#[derive(Clone)]
pub struct TalentAttachmentContentConfiguration {
    pub store: Option<Arc<HoldingOriginalStore>>,
    pub catalogue: Arc<CommercialCatalogue>,
    pub mode: Result<PackageEnforcementMode, BusinessError>,
    pub scheduled_release: bool,
}

fn file_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "FILE_UNAVAILABLE",
        "The private file is temporarily unavailable.",
    )
}

fn business(error: Error) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(error) => BusinessError::new(
            FailureKind::Unavailable,
            error.code,
            "The private Recruitment file read is unavailable.",
        ),
    }
}

fn plan_unavailable() -> Error {
    PersistenceError::new("TALENT_ATTACHMENT_PLAN_UNAVAILABLE").into()
}

fn plan_business() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "TALENT_ATTACHMENT_PLAN_UNAVAILABLE",
        "The private Recruitment file read is unavailable.",
    )
}

fn renumber(sql: &str) -> String {
    let mut next = 0usize;
    let mut out = String::with_capacity(sql.len());
    for c in sql.chars() {
        if c == '?' {
            next += 1;
            out.push_str(&format!("${next}"));
        } else {
            out.push(c);
        }
    }
    out
}

fn identity_snapshot(current: &AuthorizedWorkContext) -> String {
    let selection = current.selection();
    let workspace = selection.workspace();
    let assignment = selection.assignment();
    serde_json::json!({
        "assignmentId": assignment.id.as_str(),
        "assignmentVersion": assignment.version,
        "branchId": workspace.branch_id.as_ref().map(|value| value.as_str()),
        "companyId": workspace.company_id.as_str(),
        "departmentId": workspace.department_id.as_ref().map(|value| value.as_str()),
        "emergencyUntil": current.emergency_until(),
        "expiresAt": current.expires_at(),
        "hrAppointmentVersion": current.hr_appointment_version(),
        "identityVersion": current.identity_version(),
        "revision": selection.revision(),
        "role": assignment.role,
        "roleRevision": selection.role_revision(),
        "sessionId": current.session_id().as_str(),
        "userId": current.user_id().as_str(),
    })
    .to_string()
}

fn denial_business(denial: &ReadDenial) -> BusinessError {
    match (denial.status, denial.code.as_str()) {
        (_, "ATTACHMENT_TARGET_NOT_FOUND") => BusinessError::new(
            FailureKind::NotFound,
            "ATTACHMENT_TARGET_NOT_FOUND",
            "The file owner was not found in this workspace.",
        ),
        (_, "ATTACHMENT_PREVIEW_NOT_FOUND") => BusinessError::new(
            FailureKind::NotFound,
            "ATTACHMENT_PREVIEW_NOT_FOUND",
            "A safe preview is not available.",
        ),
        (_, "ATTACHMENT_NOT_AVAILABLE") => BusinessError::new(
            FailureKind::Conflict,
            "ATTACHMENT_NOT_AVAILABLE",
            "The file is still quarantined or was rejected.",
        ),
        (_, "FILE_UNAVAILABLE") => file_unavailable(),
        (403, _) => BusinessError::new(
            FailureKind::Forbidden,
            "ATTACHMENT_FORBIDDEN",
            "Your current assignment cannot access files for this record.",
        ),
        (404, _) => BusinessError::new(
            FailureKind::NotFound,
            "ATTACHMENT_LINK_NOT_FOUND",
            "File link not found.",
        ),
        _ => file_unavailable(),
    }
}

async fn read_candidate_facts(
    connection: &mut PgConnection,
    user_id: &str,
    target_id: &str,
    company: &CompanyId,
) -> Result<Option<TalentCandidateFacts>, Error> {
    let statement =
        read_statement("talent_rd_sensitive_applications").ok_or_else(plan_unavailable)?;
    let sql = renumber(statement.sql);
    let row = sqlx::query(AssertSqlSafe(sql.as_str()))
        .bind(user_id)
        .bind(user_id)
        .bind(user_id)
        .bind(target_id)
        .bind(company.as_str())
        .fetch_optional(&mut *connection)
        .await?;
    row.map(|row| {
        Ok(TalentCandidateFacts {
            company_id: row.try_get("company_id")?,
            owner_branch_id: row.try_get("owner_branch_id")?,
            owner_department_id: row.try_get("owner_department_id")?,
            version: row.try_get("version")?,
            is_owner: i64::from(row.try_get::<i32, _>("is_owner")?),
        })
    })
    .transpose()
}

async fn read_offer_facts(
    connection: &mut PgConnection,
    target_id: &str,
    company: &CompanyId,
) -> Result<Option<TalentOfferFacts>, Error> {
    let statement = read_statement("talent_rd_sensitive_offer").ok_or_else(plan_unavailable)?;
    let sql = renumber(statement.sql);
    let row = sqlx::query(AssertSqlSafe(sql.as_str()))
        .bind(target_id)
        .bind(company.as_str())
        .fetch_optional(&mut *connection)
        .await?;
    row.map(|row| {
        Ok(TalentOfferFacts {
            company_id: row.try_get("company_id")?,
            branch_id: row.try_get("branch_id")?,
            department_id: row.try_get("department_id")?,
            version: row.try_get("version")?,
            owner_id: row.try_get("owner_id")?,
            pending_hire_delivery: i64::from(row.try_get::<i32, _>("pending_hire_delivery")?),
        })
    })
    .transpose()
}

#[allow(clippy::too_many_arguments)]
async fn authorize_talent_source(
    connection: &mut PgConnection,
    current: &AuthorizedWorkContext,
    company: &CompanyId,
    config: &TalentAttachmentContentConfiguration,
    target: TalentTarget,
    target_id: &str,
    purpose_key: &str,
    component_kind: &str,
    now: TimestampMillis,
    require_current: bool,
) -> Result<(), Error> {
    let policy_ok = component_kind == "record"
        && match target {
            TalentTarget::Candidate => CANDIDATE_PURPOSES.contains(&purpose_key),
            TalentTarget::Offer => purpose_key == "offer_document",
        };
    if !policy_ok {
        return Err(BusinessError::invalid(
            "ATTACHMENT_POLICY_UNKNOWN",
            "This file purpose is not registered for the selected record and context.",
        )
        .into());
    }
    if require_current {
        require_selected_actor_current(connection, current, now.get())
            .await
            .map_err(|error| match error {
                PgTransactionError::Business(_) => BusinessError::new(
                    FailureKind::NotFound,
                    "ATTACHMENT_TARGET_NOT_FOUND",
                    "The file owner was not found in this workspace.",
                )
                .into(),
                error => error,
            })?;
    }
    let workspace = current.selection().workspace();
    let actor = SensitiveActor {
        user_id: current.user_id().as_str().to_owned(),
        company_id: company.as_str().to_owned(),
        branch_id: workspace
            .branch_id
            .as_ref()
            .map(|value| value.as_str().to_owned()),
        department_id: workspace
            .department_id
            .as_ref()
            .map(|value| value.as_str().to_owned()),
        permissions: current.command_iam_metadata().permissions.clone(),
    };
    match target {
        TalentTarget::Candidate => {
            let row = read_candidate_facts(connection, &actor.user_id, target_id, company).await?;
            talent_candidate_scope(&actor, SensitiveOperation::Read, row.as_ref())?;
        }
        TalentTarget::Offer => {
            let row = read_offer_facts(connection, target_id, company).await?;
            talent_offer_scope(&actor, SensitiveOperation::Read, row.as_ref())?;
        }
    }
    let mode = config.mode.clone()?;
    if mode != PackageEnforcementMode::Disabled {
        bind_purchase_read_sources(connection).await?;
        let capability = match target {
            TalentTarget::Candidate => "recruit.candidates",
            TalentTarget::Offer => "recruit.offers",
        };
        PgCapabilityDecisionReader::new(company.clone(), connection, &config.catalogue)
            .require(capability, CapabilityPurpose::History, mode, now)
            .await?;
    }
    Ok(())
}

struct UnavailableStore;

impl OriginalByteStore for UnavailableStore {
    async fn read_verified(
        &self,
        _key: &str,
        _size: usize,
        _checksum: &str,
        _limit: usize,
    ) -> Result<Vec<u8>, BusinessError> {
        Err(file_unavailable())
    }
}

struct TalentAttachmentAuthority<'a, C> {
    current: &'a AuthorizedWorkContext,
    company: CompanyId,
    config: TalentAttachmentContentConfiguration,
    clock: &'a C,
    store_available: bool,
}

impl<C: Clock + Send + Sync> AttachmentContentAuthority for TalentAttachmentAuthority<'_, C> {
    fn authorize<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        facts: &'a ContentFacts,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            if !self.store_available {
                return Err(file_unavailable().into());
            }
            let target = TalentTarget::from_type(&facts.target_type).ok_or_else(|| {
                PgTransactionError::Business(BusinessError::new(
                    FailureKind::NotFound,
                    "ATTACHMENT_LINK_NOT_FOUND",
                    "File link not found.",
                ))
            })?;
            authorize_talent_source(
                connection,
                self.current,
                &self.company,
                &self.config,
                target,
                &facts.target_id,
                facts.purpose_key.as_deref().unwrap_or_default(),
                facts.component_kind.as_deref().unwrap_or_default(),
                self.clock.now(),
                true,
            )
            .await
        })
    }
}

pub struct PgTalentAttachmentLease<'a, C> {
    connection: tokio::sync::Mutex<&'a mut PgConnection>,
    transactional: bool,
    current: &'a AuthorizedWorkContext,
    company: CompanyId,
    config: TalentAttachmentContentConfiguration,
    clock: &'a C,
    link_id: RecordId,
    variant: ContentVariant,
    reply: Mutex<Option<AttachmentContentRead>>,
}

impl<'a, C> PgTalentAttachmentLease<'a, C> {
    pub fn new(
        connection: &'a mut PgConnection,
        current: &'a AuthorizedWorkContext,
        company: CompanyId,
        config: TalentAttachmentContentConfiguration,
        clock: &'a C,
        link_id: &RecordId,
        variant: ContentVariant,
    ) -> Self {
        let transactional = connection.is_in_transaction();
        Self {
            connection: tokio::sync::Mutex::new(connection),
            transactional,
            current,
            company,
            config,
            clock,
            link_id: link_id.clone(),
            variant,
            reply: Mutex::new(None),
        }
    }
}

impl<C: Clock + Send + Sync> AttachmentLeasePort for PgTalentAttachmentLease<'_, C> {
    fn is_transactional(&self) -> bool {
        self.transactional
    }

    fn lock_purchase_first<'a>(&'a self, _actor: &'a ActorRef) -> PortFuture<'a, ()> {
        Box::pin(async move {
            let mut connection = self.connection.lock().await;
            lock_talent_purchase_first(&mut connection)
                .await
                .map_err(business)
        })
    }

    fn lock_settlement<'a>(&'a self) -> PortFuture<'a, ()> {
        Box::pin(async move {
            let mut connection = self.connection.lock().await;
            lock_talent_settlement(&mut connection)
                .await
                .map_err(business)
        })
    }

    fn lock_sources_batch<'a>(&'a self) -> PortFuture<'a, ()> {
        Box::pin(async move {
            let mut connection = self.connection.lock().await;
            lock_talent_sources_batch(&mut connection)
                .await
                .map_err(business)
        })
    }

    fn lock_queued_authority<'a>(&'a self) -> PortFuture<'a, ()> {
        Box::pin(async move {
            let mut connection = self.connection.lock().await;
            lock_talent_queued_authority(&mut connection)
                .await
                .map_err(business)
        })
    }

    fn lock_scheduled<'a>(&'a self) -> PortFuture<'a, ()> {
        Box::pin(async move {
            if !self.config.scheduled_release {
                return Ok(());
            }
            let mut connection = self.connection.lock().await;
            lock_talent_scheduled(&mut connection)
                .await
                .map_err(business)
        })
    }

    fn lock_purchase_rest<'a>(&'a self) -> PortFuture<'a, ()> {
        Box::pin(async move {
            let mut connection = self.connection.lock().await;
            lock_talent_company_grants(&mut connection, &self.company)
                .await
                .map_err(business)
        })
    }

    fn read_source<'a>(
        &'a self,
        _actor: &'a ActorRef,
        link_id: &'a str,
    ) -> PortFuture<'a, Option<Source>> {
        Box::pin(async move {
            let mut connection = self.connection.lock().await;
            let row = sqlx::query(
                "SELECT s.id set_id,s.target_type,s.target_id,s.purpose_key,s.component_kind,s.component_ref,
                jsonb_build_object('link',to_jsonb(l),'set',to_jsonb(s),'source',to_jsonb(a),
                   'intent',to_jsonb(u),'scans',(SELECT jsonb_agg(to_jsonb(scan) ORDER BY scan.id)
                       FROM attachment_scan_attempts scan WHERE scan.attachment_id=a.id))::text witness
         FROM attachment_links l JOIN attachment_sets s ON s.id=l.set_id
         LEFT JOIN attachments a ON a.id=l.attachment_id AND a.company_id=s.company_id
         LEFT JOIN upload_intents u ON u.id=coalesce(l.upload_intent_id,a.upload_id)
              AND u.company_id=s.company_id
         WHERE l.id=$1 AND s.company_id=$2",
            )
            .bind(link_id)
            .bind(self.company.as_str())
            .fetch_optional(&mut **connection)
            .await
            .map_err(|error| business(error.into()))?;
            let Some(row) = row else {
                return Ok(None);
            };
            let target = TalentTarget::from_type(
                &row.try_get::<String, _>("target_type")
                    .map_err(|error| business(error.into()))?,
            );
            let Some(target) = target else {
                return Ok(None);
            };
            let route = Route::new(
                row.try_get("set_id")
                    .map_err(|error| business(error.into()))?,
                target,
                row.try_get("target_id")
                    .map_err(|error| business(error.into()))?,
                row.try_get("purpose_key")
                    .map_err(|error| business(error.into()))?,
                row.try_get("component_kind")
                    .map_err(|error| business(error.into()))?,
                row.try_get("component_ref")
                    .map_err(|error| business(error.into()))?,
            )
            .ok();
            let witness: String = row
                .try_get("witness")
                .map_err(|error| business(error.into()))?;
            Ok(match route {
                Some(route) => Source::new(route, witness).ok(),
                None => None,
            })
        })
    }

    fn read_image<'a>(
        &'a self,
        _actor: &'a ActorRef,
        target: TalentTarget,
        target_id: &'a str,
    ) -> PortFuture<'a, Option<Image>> {
        Box::pin(async move {
            let statement = read_statement(target.image_kind()).ok_or_else(plan_business)?;
            let sql = renumber(statement.sql);
            let mut connection = self.connection.lock().await;
            let image: Option<String> = sqlx::query_scalar(AssertSqlSafe(sql.as_str()))
                .bind(target_id)
                .bind(self.company.as_str())
                .fetch_optional(&mut **connection)
                .await
                .map_err(|error| business(error.into()))?;
            Ok(image.and_then(|value| Image::new(value).ok()))
        })
    }

    fn actor_scope_exists<'a>(&'a self, _actor: &'a ActorRef) -> PortFuture<'a, bool> {
        Box::pin(async move {
            let current = self.current;
            let selection = current.selection();
            let workspace = selection.workspace();
            let assignment = selection.assignment();
            let branch_id = workspace.branch_id.as_ref().map(|value| value.as_str());
            let department_id = workspace.department_id.as_ref().map(|value| value.as_str());
            let assignment_version = assignment.version;
            let role_revision = selection.role_revision();
            let identity_version = current.identity_version();
            let session_id = current.session_id().as_str();
            let hr = current.hr_appointment_version();
            let kind = match hr {
                Some(_) => "talent_rd_workforce_actor_scope_authority_hr",
                None => "talent_rd_workforce_actor_scope_authority",
            };
            let statement = read_statement(kind).ok_or_else(plan_business)?;
            let sql = renumber(statement.sql);
            let mut connection = self.connection.lock().await;
            let mut query = sqlx::query_scalar::<_, i32>(AssertSqlSafe(sql.as_str()))
                .bind(self.company.as_str())
                .bind(branch_id)
                .bind(department_id)
                .bind(assignment.id.as_str())
                .bind(current.user_id().as_str())
                .bind(assignment.role.as_str())
                .bind(assignment_version)
                .bind(assignment_version)
                .bind(role_revision)
                .bind(role_revision)
                .bind(session_id)
                .bind(self.company.as_str())
                .bind(current.user_id().as_str())
                .bind(identity_version)
                .bind(self.company.as_str())
                .bind(current.user_id().as_str())
                .bind(identity_version)
                .bind(current.emergency_until())
                .bind(current.emergency_until())
                .bind(session_id)
                .bind(self.company.as_str())
                .bind(current.user_id().as_str())
                .bind(assignment.id.as_str())
                .bind(selection.revision())
                .bind(assignment_version);
            if let Some(hr_version) = hr {
                query = query
                    .bind(self.company.as_str())
                    .bind(self.company.as_str())
                    .bind(hr_version)
                    .bind(current.user_id().as_str());
            }
            let row: Option<i32> = query
                .fetch_optional(&mut **connection)
                .await
                .map_err(|error| business(error.into()))?;
            Ok(row.is_some())
        })
    }

    fn denial_authority_witness<'a>(
        &'a self,
        _actor: &'a ActorRef,
    ) -> PortFuture<'a, Option<String>> {
        Box::pin(async move {
            let current = self.current;
            let assignment = current.selection().assignment();
            let actor = PrivateFileDenialActor {
                company_id: self.company.as_str().to_owned(),
                user_id: current.user_id().as_str().to_owned(),
                assignment_id: assignment.id.as_str().to_owned(),
                role: assignment.role.clone(),
                session_id: Some(current.session_id().as_str().to_owned()),
            };
            let mut connection = self.connection.lock().await;
            let image: String = sqlx::query_scalar(SQL_PRIVATE_FILE_DENIAL_IMAGE)
                .bind(&actor.company_id)
                .bind(&actor.user_id)
                .bind(&actor.assignment_id)
                .bind(&actor.role)
                .bind(actor.session_id.as_deref())
                .fetch_one(&mut **connection)
                .await
                .map_err(|error| business(error.into()))?;
            Ok(if image.is_empty() {
                None
            } else {
                Some(witness_hash(&actor, &image))
            })
        })
    }

    fn denied_audits<'a>(
        &'a self,
        actor: &'a ActorRef,
        link_id: &'a str,
    ) -> PortFuture<'a, Vec<DeniedAudit>> {
        Box::pin(async move {
            let mut connection = self.connection.lock().await;
            let rows = sqlx::query(
                "SELECT event.id,event.reason,to_jsonb(event)::text witness
         FROM attachment_access_events event
         JOIN attachment_links link ON link.id=event.link_id AND link.attachment_id=event.attachment_id
         JOIN attachment_sets native_set ON native_set.id=link.set_id AND native_set.company_id=event.company_id
         WHERE event.company_id=$1 AND event.actor_id=$2 AND event.link_id=$3
           AND event.outcome='denied' AND event.variant IN ('original','preview')
         ORDER BY event.id",
            )
            .bind(self.company.as_str())
            .bind(actor.user_id.as_str())
            .bind(link_id)
            .fetch_all(&mut **connection)
            .await
            .map_err(|error| business(error.into()))?;
            let mut audits = Vec::new();
            for row in rows {
                let reason: Option<String> = row
                    .try_get("reason")
                    .map_err(|error| business(error.into()))?;
                let Some(reason) = reason else {
                    continue;
                };
                if let Ok(audit) = DeniedAudit::new(
                    row.try_get("id").map_err(|error| business(error.into()))?,
                    reason,
                    row.try_get("witness")
                        .map_err(|error| business(error.into()))?,
                ) {
                    audits.push(audit);
                }
            }
            Ok(audits)
        })
    }

    fn flush_effects<'a>(&'a self) -> PortFuture<'a, ()> {
        Box::pin(async move {
            let mut connection = self.connection.lock().await;
            for statement in [
                "SET CONSTRAINTS finance_book_projection IMMEDIATE",
                "SET CONSTRAINTS finance_book_projection DEFERRED",
                "SET CONSTRAINTS ALL IMMEDIATE",
            ] {
                sqlx::query(AssertSqlSafe(statement))
                    .execute(&mut **connection)
                    .await
                    .map_err(|error| business(error.into()))?;
            }
            Ok(())
        })
    }

    fn require_reader_current<'a>(&'a self, _actor: &'a ActorRef) -> PortFuture<'a, ()> {
        Box::pin(async move {
            let mut connection = self.connection.lock().await;
            require_selected_actor_current(&mut connection, self.current, self.clock.now().get())
                .await
                .map_err(|error| match error {
                    PgTransactionError::Business(_) => BusinessError::new(
                        FailureKind::Conflict,
                        ATTACHMENT_CHANGED_CODE,
                        "The private file routing, evidence or current authority changed while it was being read.",
                    ),
                    error => business(error),
                })
        })
    }

    fn authorize_source<'a>(&'a self, source: &'a Source) -> PortFuture<'a, ()> {
        Box::pin(async move {
            let mut connection = self.connection.lock().await;
            authorize_talent_source(
                &mut connection,
                self.current,
                &self.company,
                &self.config,
                source.route.target,
                &source.route.target_id,
                &source.route.purpose_key,
                &source.route.component_kind,
                self.clock.now(),
                false,
            )
            .await
            .map_err(business)
        })
    }

    fn actor_identity_now<'a>(&'a self) -> PortFuture<'a, ActorIdentity> {
        Box::pin(async move {
            ActorIdentity::new(identity_snapshot(self.current))
                .map_err(|_| LeaseError::changed_error())
        })
    }

    fn read_bytes<'a>(
        &'a self,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<Vec<u8>, ReadFault>> + Send + 'a>>
    {
        Box::pin(async move {
            let mut connection = self.connection.lock().await;
            let authority = TalentAttachmentAuthority {
                current: self.current,
                company: self.company.clone(),
                config: self.config.clone(),
                clock: self.clock,
                store_available: self.config.store.is_some(),
            };
            let ports = PgContentPorts::new(authority);
            let call = ReadContent {
                company_id: self.company.as_str(),
                user_id: self.current.user_id().as_str(),
                link_id: self.link_id.as_str(),
                variant: self.variant,
                now: self.clock.now().get(),
            };
            let result = match self.config.store.as_deref() {
                Some(store) => {
                    read_attachment_content(&mut **connection, &ports, store, call).await
                }
                None => {
                    read_attachment_content(&mut **connection, &ports, &UnavailableStore, call)
                        .await
                }
            };
            match result {
                Ok(read) => {
                    let body = read.body.clone();
                    *self.reply.lock().unwrap() = Some(read);
                    Ok(body)
                }
                Err(PgTransactionError::Business(error)) => {
                    let status = match (error.kind, error.code) {
                        (FailureKind::Forbidden, _) => Some(403),
                        (FailureKind::NotFound, _) => Some(404),
                        (FailureKind::Conflict, "ATTACHMENT_NOT_AVAILABLE") => Some(423),
                        (FailureKind::Unavailable, "FILE_UNAVAILABLE") => Some(503),
                        _ => None,
                    };
                    match status
                        .and_then(|status| ReadDenial::new(status, error.code.to_owned()).ok())
                    {
                        Some(denial) => Err(ReadFault::Denial(denial)),
                        None => Err(ReadFault::Failure(error)),
                    }
                }
                Err(error) => Err(ReadFault::Failure(business(error))),
            }
        })
    }
}

pub struct TalentLinkRead<'a, C> {
    pub connection: &'a mut PgConnection,
    pub current: &'a AuthorizedWorkContext,
    pub company: &'a CompanyId,
    pub config: &'a TalentAttachmentContentConfiguration,
    pub clock: &'a C,
    pub link_id: &'a str,
    pub variant: ContentVariant,
    pub selected: &'a Route,
}

pub async fn read_talent_link_content<C: Clock + Send + Sync>(
    read: TalentLinkRead<'_, C>,
) -> Result<Result<Option<AttachmentContentHttpReply>, BusinessError>, Error> {
    let TalentLinkRead {
        connection,
        current,
        company,
        config,
        clock,
        link_id,
        variant,
        selected,
    } = read;
    let id = RecordId::new(link_id)?;
    let actor = ActorRef::new(
        company.as_str().to_owned(),
        current.user_id().as_str().to_owned(),
    )
    .map_err(|_| Error::Business(LeaseError::changed_error()))?;
    let identity = ActorIdentity::new(identity_snapshot(current))
        .map_err(|_| Error::Business(LeaseError::changed_error()))?;
    let port = PgTalentAttachmentLease::new(
        connection,
        current,
        company.clone(),
        config.clone(),
        clock,
        &id,
        variant,
    );
    match run_attachment_lease(&port, &actor, &identity, id.as_str(), selected).await {
        Ok(LeaseOutcome::Released(_bytes)) => {
            let reply = port
                .reply
                .lock()
                .unwrap()
                .take()
                .ok_or_else(|| Error::from(LeaseError::changed_error()))?;
            Ok(Ok(Some(content_http_reply(reply))))
        }
        Ok(LeaseOutcome::Denied(denial)) => Ok(Err(denial_business(&denial))),
        Err(LeaseError::Rethrow(denial)) => Err(denial_business(&denial).into()),
        Err(LeaseError::Changed) => Err(LeaseError::changed_error().into()),
        Err(LeaseError::TransactionRequired) => {
            Err(LeaseError::transaction_required_error().into())
        }
        Err(LeaseError::Failure(error)) => Err(error.into()),
    }
}
