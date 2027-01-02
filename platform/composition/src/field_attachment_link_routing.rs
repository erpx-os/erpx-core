//! Ordered Field file-link routing source, not target authority or purchase.
//! All owner fences must be acquired before the first transaction snapshot.
use crate::field_attachment_global_marker::owned;
use erpx_files_server::public::field_attachment_routing::{
    CurrentUnscopedAttachmentLink, CurrentUnscopedGlobalAttachmentAncestry,
    lock_field_attachment_routing_sources, observe_unscoped_attachment_link,
    observe_unscoped_global_attachment_ancestry,
};
use erpx_finance_server::public::field_attachment_routing::{
    CurrentGlobalFieldJournalFinanceSource, CurrentGlobalFieldPaymentFinanceSources,
    inspect_global_field_journal_finance_source, inspect_global_field_payment_finance_sources,
    lock_field_attachment_finance_routing,
};
use erpx_inventory_server::public::field_history_consumption::{
    CurrentFieldHistoryConsumptionJoin, inspect_field_history_consumption_join,
    lock_field_history_consumption_join_sources,
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind};
use erpx_workflow_server::public::record_origin::{
    CurrentFieldHistoryReceiptJoin, inspect_field_history_receipt_join,
    lock_field_history_receipt_join_sources,
};
use sqlx::{AssertSqlSafe, PgConnection, Row};
type Error = PgTransactionError<BusinessError>;
/// Validate the request selector after normal authentication but before any
/// owner lock or PostgreSQL bind, matching the legacy routing precondition.
pub fn validate_field_link_selector(id: &str) -> Result<(), BusinessError> {
    if id.is_empty() || id.contains('\0') {
        return Err(BusinessError::new(
            FailureKind::NotFound,
            "ATTACHMENT_NOT_FOUND",
            "File evidence not found.",
        ));
    }
    Ok(())
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FieldLinkRoute {
    Field,
    Other,
}
pub struct FieldLinkRoutingSources<'a> {
    pub files: &'a CurrentUnscopedGlobalAttachmentAncestry<'a>,
    pub workflow: &'a CurrentFieldHistoryReceiptJoin,
    pub payments: &'a CurrentGlobalFieldPaymentFinanceSources,
    pub journals: &'a CurrentGlobalFieldJournalFinanceSource,
    pub inventory: &'a CurrentFieldHistoryConsumptionJoin,
}
fn payment(id: &str) -> String {
    format!(
        "(EXISTS(SELECT 1 FROM field_history_receipts w JOIN finance_field_service_invoices i ON i.id=w.result_json::jsonb->>'settlementInvoiceId' WHERE w.operation='finance.payment.create' AND (w.record_id={id} OR w.result_json::jsonb->>'id'={id})) OR EXISTS(SELECT 1 FROM finance_field_payment_allocations p WHERE p.payment_id={id}))"
    )
}
fn journal(id: &str) -> String {
    format!(
        "(EXISTS(SELECT 1 FROM finance_field_service_journals j WHERE j.id={id}) OR EXISTS(SELECT 1 FROM field_global_journal_consumptions q WHERE q.journal_id={id}))"
    )
}
fn direct(typ: &str, kind: &str, id: &str) -> String {
    let f = if typ == "finance_payment" {
        payment(id)
    } else {
        journal(id)
    };
    format!("({kind}='{typ}' AND {f})")
}
impl FieldLinkRoutingSources<'_> {
    async fn require_owners(&self, c: &mut PgConnection) -> Result<(), Error> {
        self.files.require_current(&mut *c).await?;
        self.workflow.require_current(&mut *c).await?;
        self.payments.require_current(&mut *c).await?;
        self.journals.require_current(&mut *c).await?;
        self.inventory.require_current(c).await
    }
    fn ctes(&self) -> String {
        format!(
            "WITH {}, {}, {}, {}, {}, {}",
            self.files.source_cte_sql(),
            self.files.cte_sql(),
            self.workflow.cte_sql(),
            self.payments.cte_sql(),
            self.journals.cte_sql(),
            self.inventory.global_journal_marker_cte_sql()
        )
    }
    async fn query(&self, c: &mut PgConnection, expr: &str) -> Result<(bool, bool), Error> {
        let sql = format!(
            "{} SELECT EXISTS(SELECT 1 FROM file_unscoped_link l WHERE {expr}) AS marker,(SELECT scoped FROM file_link_scope) AS scoped",
            self.ctes()
        );
        let row = sqlx::query(AssertSqlSafe(sql))
            .bind(self.files.selected_link_id())
            .bind(self.files.company_id())
            .fetch_one(c)
            .await?;
        Ok((row.try_get("marker")?, row.try_get("scoped")?))
    }
    async fn evaluate(
        &self,
        c: &mut PgConnection,
        finance_probes: [(&str, WithdrawLinkRoute); 2],
    ) -> Result<WithdrawLinkRoute, Error> {
        self.require_owners(&mut *c).await?;
        validate_field_link_selector(self.files.selected_link_id())?;
        for (typ, route) in finance_probes {
            let expr = [
                direct(typ, "l.set_type", "l.set_target"),
                direct(typ, "l.upload_type", "l.upload_target"),
                direct(typ, "l.upload_set_type", "l.upload_set_target"),
                direct(typ, "l.attachment_type", "l.attachment_target"),
            ]
            .join(" OR ");
            let (marker, scoped) = self.query(&mut *c, &expr).await?;
            if marker {
                self.require_owners(&mut *c).await?;
                if !scoped {
                    return Err(BusinessError::new(
                        FailureKind::NotFound,
                        "ATTACHMENT_NOT_FOUND",
                        "File evidence not found.",
                    )
                    .into());
                }
                return Ok(route);
            }
        }
        let attachment = format!(
            "(EXISTS(SELECT 1 FROM file_global_attachment_source a WHERE {} OR {} OR {}) OR EXISTS(SELECT 1 FROM file_global_related_links r WHERE {} OR {} OR {}))",
            owned("a.attachment_owner_type", "a.attachment_owner_id"),
            owned("a.upload_owner_type", "a.upload_owner_id"),
            owned("a.upload_set_type", "a.upload_set_id"),
            owned("r.set_type", "r.set_id"),
            owned("r.upload_owner_type", "r.upload_owner_id"),
            owned("r.upload_set_type", "r.upload_set_id")
        );
        let expr = format!(
            "l.set_type='field_service_visit' OR l.upload_type='field_service_visit' OR l.upload_set_type='field_service_visit' OR {attachment}"
        );
        let (marker, scoped) = self.query(&mut *c, &expr).await?;
        self.require_owners(c).await?;
        if marker && !scoped {
            return Err(BusinessError::new(
                FailureKind::NotFound,
                "ATTACHMENT_NOT_FOUND",
                "File evidence not found.",
            )
            .into());
        }
        Ok(if marker {
            WithdrawLinkRoute::Field
        } else {
            WithdrawLinkRoute::Generic
        })
    }
    pub async fn inspect<'a>(
        &'a self,
        c: &mut PgConnection,
    ) -> Result<CurrentFieldLinkRoute<'a, 'a>, Error> {
        Ok(CurrentFieldLinkRoute {
            route: self.evaluate(c, FIELD_PROBES).await?.field_route(),
            sources: self,
        })
    }
}
pub struct CurrentFieldLinkRoute<'a, 's> {
    sources: &'a FieldLinkRoutingSources<'s>,
    route: FieldLinkRoute,
}
impl CurrentFieldLinkRoute<'_, '_> {
    pub fn route(&self) -> FieldLinkRoute {
        self.route
    }
    pub async fn require_current(&self, c: &mut PgConnection) -> Result<(), Error> {
        require_same_route(
            self.sources
                .evaluate(c, FIELD_PROBES)
                .await
                .map(WithdrawLinkRoute::field_route),
            self.route,
        )
    }
}

/// The browser withdrawal dispatch order matches the persisted owner probes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WithdrawLinkRoute {
    FinanceJournal,
    FinancePayment,
    Field,
    Generic,
}

const JOURNAL_PROBE: (&str, WithdrawLinkRoute) =
    ("finance_journal", WithdrawLinkRoute::FinanceJournal);
const PAYMENT_PROBE: (&str, WithdrawLinkRoute) =
    ("finance_payment", WithdrawLinkRoute::FinancePayment);
const FIELD_PROBES: [(&str, WithdrawLinkRoute); 2] = [PAYMENT_PROBE, JOURNAL_PROBE];
const WITHDRAW_PROBES: [(&str, WithdrawLinkRoute); 2] = [JOURNAL_PROBE, PAYMENT_PROBE];

impl WithdrawLinkRoute {
    fn field_route(self) -> FieldLinkRoute {
        match self {
            Self::Generic => FieldLinkRoute::Other,
            _ => FieldLinkRoute::Field,
        }
    }
}

/// Acquire the owner's ordered fences in the work source preparation, before
/// the first Holding snapshot. Retry the complete unit on an acquisition conflict.
pub async fn lock_withdraw_link_routing_sources(c: &mut PgConnection) -> Result<(), Error> {
    lock_withdraw_link_owner_routing_sources(c).await?;
    lock_field_attachment_routing_sources(c).await
}

/// Acquire the non-Files fences first. Mutation callers then acquire their
/// write-capable Files fence before the Files routing fence, before snapshot.
pub async fn lock_withdraw_link_owner_routing_sources(c: &mut PgConnection) -> Result<(), Error> {
    lock_field_history_receipt_join_sources(c).await?;
    lock_field_attachment_finance_routing(c).await?;
    lock_field_history_consumption_join_sources(c).await
}

/// Keep each source witness and the exact selected owner in the same unit.
/// This observation cannot grant access to the file or authorize a write.
pub struct CurrentWithdrawLinkRoute {
    files: CurrentUnscopedAttachmentLink,
    workflow: CurrentFieldHistoryReceiptJoin,
    payments: CurrentGlobalFieldPaymentFinanceSources,
    journals: CurrentGlobalFieldJournalFinanceSource,
    inventory: CurrentFieldHistoryConsumptionJoin,
    route: WithdrawLinkRoute,
}

pub async fn inspect_withdraw_link_routing(
    c: &mut PgConnection,
    company: &CompanyId,
    link_id: &str,
) -> Result<CurrentWithdrawLinkRoute, Error> {
    validate_field_link_selector(link_id)?;
    let workflow = inspect_field_history_receipt_join(c).await?;
    let payments = inspect_global_field_payment_finance_sources(c).await?;
    let journals = inspect_global_field_journal_finance_source(c).await?;
    let inventory = inspect_field_history_consumption_join(c).await?;
    let files = observe_unscoped_attachment_link(c, company, link_id).await?;
    let route = FieldLinkRoutingSources {
        files: &observe_unscoped_global_attachment_ancestry(c, &files).await?,
        workflow: &workflow,
        payments: &payments,
        journals: &journals,
        inventory: &inventory,
    }
    .evaluate(c, WITHDRAW_PROBES)
    .await?;
    Ok(CurrentWithdrawLinkRoute {
        files,
        workflow,
        payments,
        journals,
        inventory,
        route,
    })
}

impl CurrentWithdrawLinkRoute {
    pub fn route(&self) -> WithdrawLinkRoute {
        self.route
    }

    pub async fn require_current(&self, c: &mut PgConnection) -> Result<(), Error> {
        let sources = FieldLinkRoutingSources {
            files: &observe_unscoped_global_attachment_ancestry(c, &self.files).await?,
            workflow: &self.workflow,
            payments: &self.payments,
            journals: &self.journals,
            inventory: &self.inventory,
        };
        require_same_route(sources.evaluate(c, WITHDRAW_PROBES).await, self.route)
    }
}

fn require_same_route<R: Eq>(result: Result<R, Error>, expected: R) -> Result<(), Error> {
    let changed = || {
        BusinessError::new(
            FailureKind::Conflict,
            "FIELD_LINK_ROUTE_CHANGED",
            "The file routing source changed.",
        )
    };
    match result {
        Ok(route) if route == expected => Ok(()),
        Ok(_) => Err(changed().into()),
        Err(PgTransactionError::Business(error)) if error.code == "ATTACHMENT_NOT_FOUND" => {
            Err(changed().into())
        }
        Err(error) => Err(error),
    }
}

/// A specialized owner resolves only when exactly one marker matches the
/// company-scoped target. Project is selected only from the scoped set; a
/// missing ordinary set stays Generic so the generic binder retains its own
/// not-found contract.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BindSetRoute {
    FinanceJournal,
    FinancePayment,
    Field,
    Project,
    Generic,
}

/// The currently available native handlers for generic bind targets.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeGenericBindOwner {
    BrandPublication,
    PmsRecord,
    /// Ordinary generic record bind through the Files executor.
    /// Mounted only for record targets whose dispatcher facts are
    /// bound in `StaffAttachmentDispatcherPorts` today
    /// (`ecommerce_listing`, `marketing_asset`, `quality_hold`,
    /// `inventory_quality_hold`, `learning_course`, `learning_assignment`);
    /// widen this gate
    /// only as the missing family facts ports land (portal social,
    /// sensitive people-payroll/talent/benefits/evaluation,
    /// remaining transfer/module-scoped/commerce/bill-match/
    /// quality-spec/manufacturing), never ahead of them.
    GenericRecord,
}

#[derive(Debug, Eq, PartialEq)]
struct BindSetFacts {
    journal: bool,
    payment: bool,
    field: bool,
    scoped_target_type: Option<String>,
    scoped_target_id: Option<String>,
    scoped_component_kind: Option<String>,
    compatibility_adapter: bool,
}

impl BindSetFacts {
    fn route(&self) -> Result<BindSetRoute, BusinessError> {
        let specialized = if self.journal {
            Some((BindSetRoute::FinanceJournal, "finance_journal"))
        } else if self.payment {
            Some((BindSetRoute::FinancePayment, "finance_payment"))
        } else if self.field {
            Some((BindSetRoute::Field, "field_service_visit"))
        } else {
            None
        };
        if let Some((route, kind)) = specialized {
            if self.scoped_target_type.is_none() {
                return Err(BusinessError::new(
                    FailureKind::NotFound,
                    "ATTACHMENT_NOT_FOUND",
                    "File evidence not found.",
                ));
            }
            let ambiguous = self.journal && self.payment
                || self.scoped_target_type.as_deref() != Some(kind)
                || self.scoped_target_id.is_none();
            if ambiguous {
                return Err(BusinessError::new(
                    FailureKind::Conflict,
                    "ATTACHMENT_ROUTE_AMBIGUOUS",
                    "The attachment routing is ambiguous.",
                ));
            }
            return Ok(route);
        }
        Ok(if self.scoped_target_type.as_deref() == Some("project") {
            BindSetRoute::Project
        } else {
            BindSetRoute::Generic
        })
    }
}

/// A scoped set selector and its pre-snapshot owner witnesses. This proof
/// selects a handler. That handler must authorize the actor and target itself.
pub struct CurrentBindSetRoute {
    company: CompanyId,
    set_id: String,
    sources: BindSetSources,
    facts: BindSetFacts,
    route: BindSetRoute,
}

struct BindSetSources {
    workflow: CurrentFieldHistoryReceiptJoin,
    payments: CurrentGlobalFieldPaymentFinanceSources,
    journals: CurrentGlobalFieldJournalFinanceSource,
    inventory: CurrentFieldHistoryConsumptionJoin,
}

impl BindSetSources {
    async fn observe(c: &mut PgConnection) -> Result<Self, Error> {
        Ok(Self {
            workflow: inspect_field_history_receipt_join(c).await?,
            payments: inspect_global_field_payment_finance_sources(c).await?,
            journals: inspect_global_field_journal_finance_source(c).await?,
            inventory: inspect_field_history_consumption_join(c).await?,
        })
    }
}

/// Acquire the bind witness fences before the first Holding snapshot.
/// The event lock is write-capable because the owning bind adds a set event.
pub async fn lock_bind_set_routing_sources(c: &mut PgConnection) -> Result<(), Error> {
    use erpx_platform_runtime_server::public::postgres::PersistenceError;
    lock_withdraw_link_owner_routing_sources(c).await?;
    erpx_files_server::public::field_visit_link::lock_field_visit_link_sources_nowait(c).await?;
    sqlx::query("LOCK TABLE public.attachment_events IN SHARE ROW EXCLUSIVE MODE NOWAIT")
        .execute(&mut *c)
        .await
        .map_err(PersistenceError::pre_snapshot_lock_conflict)?;
    lock_field_attachment_routing_sources(c).await
}

pub async fn inspect_bind_set_routing(
    c: &mut PgConnection,
    company: &CompanyId,
    set_id: &str,
) -> Result<CurrentBindSetRoute, Error> {
    validate_field_link_selector(set_id)?;
    let sources = BindSetSources::observe(c).await?;
    let facts = sources.evaluate(c, company, set_id).await?;
    let route = facts.route()?;
    Ok(CurrentBindSetRoute {
        company: company.clone(),
        set_id: set_id.to_owned(),
        sources,
        facts,
        route,
    })
}

impl CurrentBindSetRoute {
    pub fn route(&self) -> BindSetRoute {
        self.route
    }

    pub fn scoped_target(&self) -> Option<(&str, &str)> {
        self.facts.scoped_target_type.as_deref().zip(self.facts.scoped_target_id.as_deref())
    }

    /// Select a native generic handler from the same scoped witness. A
    /// missing handler leaves the owner outside the native cutover; it never
    /// converts a native validation or authorization failure into fallback.
    pub fn native_generic_owner(&self) -> Option<NativeGenericBindOwner> {
        if self.route != BindSetRoute::Generic || self.facts.compatibility_adapter {
            return None;
        }
        match (
            self.facts.scoped_target_type.as_deref()?,
            self.facts.scoped_component_kind.as_deref()?,
        ) {
            ("holding_brand" | "branch_brand" | "company_storefront_brand", "publication") => {
                Some(NativeGenericBindOwner::BrandPublication)
            }
            ("pms_guest" | "pms_reservation" | "pms_stay" | "pms_lost_property", "record") => {
                Some(NativeGenericBindOwner::PmsRecord)
            }
            ("ecommerce_listing" | "marketing_asset", "record") => {
                Some(NativeGenericBindOwner::GenericRecord)
            }
            ("quality_hold" | "inventory_quality_hold", "record") => {
                Some(NativeGenericBindOwner::GenericRecord)
            }
            ("learning_course" | "learning_assignment", "record") => {
                Some(NativeGenericBindOwner::GenericRecord)
            }
            _ => None,
        }
    }

    /// Only the generic legacy bind uses compatibility admission.
    pub fn uses_compatibility_adapter(&self) -> bool {
        self.route == BindSetRoute::Generic && self.facts.compatibility_adapter
    }

    pub async fn require_current(&self, c: &mut PgConnection) -> Result<(), Error> {
        if self
            .sources
            .evaluate(c, &self.company, &self.set_id)
            .await?
            != self.facts
        {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "FILES_BIND_SET_ROUTE_CHANGED",
                "The attachment set routing source changed.",
            )
            .into());
        }
        Ok(())
    }
}

impl BindSetSources {
    async fn evaluate(
        &self,
        c: &mut PgConnection,
        company: &CompanyId,
        set_id: &str,
    ) -> Result<BindSetFacts, Error> {
        self.workflow.require_current(&mut *c).await?;
        self.payments.require_current(&mut *c).await?;
        self.journals.require_current(&mut *c).await?;
        self.inventory.require_current(&mut *c).await?;
        // A globally visible marker deliberately includes foreign or
        // inconsistent lineage. Validate the Files fences and fail closed if
        // row-level security or an unsupported table can hide those sources.
        let files_fenced: bool = sqlx::query_scalar(
            "SELECT count(*)=5 AND bool_and(r.relkind IN ('r','p') AND r.relpersistence='p' AND NOT row_security_active(r.oid)
                AND EXISTS(SELECT 1 FROM pg_locks l WHERE l.pid=pg_backend_pid() AND l.locktype='relation'
                    AND l.relation=r.oid AND l.granted AND l.mode IN ('ShareLock','ShareRowExclusiveLock','ExclusiveLock','AccessExclusiveLock')))
             FROM pg_class r WHERE r.oid IN ('public.attachment_sets'::regclass,'public.attachment_links'::regclass,
                 'public.upload_intents'::regclass,'public.attachments'::regclass,'public.attachment_events'::regclass)",
        )
        .fetch_one(&mut *c)
        .await?;
        if !files_fenced {
            return Err(
                erpx_platform_runtime_server::public::postgres::PersistenceError::new(
                    "FILES_ROUTING_LOCKS_OR_RLS_REQUIRED",
                )
                .into(),
            );
        }
        let sql = bind_set_sql(
            self.workflow.cte_sql(),
            self.payments.cte_sql(),
            self.journals.cte_sql(),
            self.inventory.global_journal_marker_cte_sql(),
        );
        let row = sqlx::query(AssertSqlSafe(sql))
            .bind(set_id)
            .bind(company.as_str())
            .fetch_one(c)
            .await?;
        Ok(BindSetFacts {
            journal: row.try_get("journal")?,
            payment: row.try_get("payment")?,
            field: row.try_get("field")?,
            scoped_target_type: row.try_get("scoped_target_type")?,
            scoped_target_id: row.try_get("scoped_target_id")?,
            scoped_component_kind: row.try_get("scoped_component_kind")?,
            compatibility_adapter: row.try_get("compatibility_adapter")?,
        })
    }
}

fn bind_set_sql(workflow: &str, payments: &str, journals: &str, inventory: &str) -> String {
    let journal_marker = direct("finance_journal", "f.kind", "f.target");
    let payment_marker = direct("finance_payment", "f.kind", "f.target");
    let field_source_marker = "f.kind='field_service_visit'";
    format!(
        r#"WITH {workflow}, {payments}, {journals}, {inventory},
        root AS (
            SELECT id, company_id, target_type, target_id, component_kind FROM public.attachment_sets WHERE id=$1
        ), direct_links AS (
            SELECT l.attachment_id, u.owner_type, u.owner_id, us.target_type, us.target_id
            FROM root s JOIN public.attachment_links l ON l.set_id=s.id
            LEFT JOIN public.upload_intents u ON u.id=l.upload_intent_id
            LEFT JOIN public.attachment_sets us ON us.id=u.attachment_set_id
        ), direct_uploads AS (
            SELECT u.id, u.owner_type, u.owner_id
            FROM root s JOIN public.upload_intents u ON u.attachment_set_id=s.id
        ), source_ids AS (
            SELECT attachment_id FROM direct_links WHERE attachment_id IS NOT NULL
            UNION
            SELECT a.id FROM direct_uploads u JOIN public.attachments a ON a.upload_id=u.id
        ), direct_facts(kind,target) AS (
            SELECT target_type,target_id FROM root
            UNION ALL SELECT owner_type,owner_id FROM direct_links
            UNION ALL SELECT target_type,target_id FROM direct_links
            UNION ALL SELECT a.owner_type,a.owner_id FROM direct_links l
                JOIN public.attachments a ON a.id=l.attachment_id
            UNION ALL SELECT owner_type,owner_id FROM direct_uploads
        ), field_source_facts(kind,target) AS (
            SELECT f.kind,f.target FROM source_ids i
            JOIN public.attachments a ON a.id=i.attachment_id
            LEFT JOIN public.upload_intents u ON u.id=a.upload_id
            LEFT JOIN public.attachment_sets us ON us.id=u.attachment_set_id
            CROSS JOIN LATERAL (VALUES (a.owner_type,a.owner_id),(u.owner_type,u.owner_id),
                (us.target_type,us.target_id)) f(kind,target)
            UNION ALL
            SELECT f.kind,f.target FROM source_ids i
            JOIN public.attachment_links l ON l.attachment_id=i.attachment_id
            LEFT JOIN public.attachment_sets s ON s.id=l.set_id
            LEFT JOIN public.upload_intents u ON u.id=l.upload_intent_id
            LEFT JOIN public.attachment_sets us ON us.id=u.attachment_set_id
            CROSS JOIN LATERAL (VALUES (s.target_type,s.target_id),(u.owner_type,u.owner_id),
                (us.target_type,us.target_id)) f(kind,target)
        ), markers AS (
        SELECT EXISTS(SELECT 1 FROM direct_facts f WHERE {journal_marker}) AS journal,
               EXISTS(SELECT 1 FROM direct_facts f WHERE {payment_marker}) AS payment,
               (EXISTS(SELECT 1 FROM direct_facts f WHERE f.kind='field_service_visit')
                OR EXISTS(SELECT 1 FROM field_source_facts f WHERE {field_source_marker})) AS field,
               (SELECT target_type FROM root WHERE company_id=$2) AS scoped_target_type,
               (SELECT target_id FROM root WHERE company_id=$2) AS scoped_target_id,
               (SELECT component_kind FROM root WHERE company_id=$2) AS scoped_component_kind
        )
        SELECT markers.*,
               CASE WHEN journal OR payment OR field OR scoped_target_type='project' THEN false
                    ELSE EXISTS (
                        SELECT 1 FROM root s
                        JOIN public.attachment_events event ON event.set_id=s.id AND event.company_id=s.company_id
                        WHERE s.company_id=$2 AND event.action='set.created'
                          AND COALESCE((event.details_json::jsonb->>'compatibilityAdapter')::boolean,false)
                    )
               END AS compatibility_adapter
        FROM markers"#
    )
}

#[cfg(test)]
mod bind_set_route_tests {
    use super::{BindSetFacts, BindSetRoute};

    #[test]
    fn routes_by_exact_owner_and_rejects_ambiguous_or_unscoped() {
        let mut facts = BindSetFacts {
            journal: true,
            payment: false,
            field: false,
            scoped_target_type: Some("finance_journal".into()),
            scoped_target_id: Some("journal-id".into()),
            scoped_component_kind: Some("record".into()),
            compatibility_adapter: false,
        };
        assert_eq!(facts.route().unwrap(), BindSetRoute::FinanceJournal);
        facts.journal = false;
        facts.payment = true;
        facts.scoped_target_type = Some("finance_payment".into());
        facts.scoped_target_id = Some("payment-id".into());
        assert_eq!(facts.route().unwrap(), BindSetRoute::FinancePayment);
        facts.payment = false;
        facts.field = true;
        facts.scoped_target_type = Some("field_service_visit".into());
        facts.scoped_target_id = Some("visit-id".into());
        assert_eq!(facts.route().unwrap(), BindSetRoute::Field);
        facts.journal = true;
        facts.scoped_target_type = Some("finance_journal".into());
        facts.scoped_target_id = Some("journal-id".into());
        assert_eq!(facts.route().unwrap(), BindSetRoute::FinanceJournal);
        facts.payment = true;
        let error = facts.route().unwrap_err();
        assert_eq!(error.code, "ATTACHMENT_ROUTE_AMBIGUOUS");
        assert_eq!(
            error.kind,
            erpx_platform_shared_server::public::FailureKind::Conflict
        );
        facts.journal = false;
        facts.scoped_target_type = Some("finance_payment".into());
        facts.scoped_target_id = Some("payment-id".into());
        assert_eq!(facts.route().unwrap(), BindSetRoute::FinancePayment);
        facts.payment = false;
        facts.journal = true;
        facts.scoped_target_type = Some("field_service_visit".into());
        facts.scoped_target_id = Some("visit-id".into());
        let error = facts.route().unwrap_err();
        assert_eq!(error.code, "ATTACHMENT_ROUTE_AMBIGUOUS");
        facts.journal = false;
        facts.scoped_target_type = Some("expense_claim".into());
        let error = facts.route().unwrap_err();
        assert_eq!(error.code, "ATTACHMENT_ROUTE_AMBIGUOUS");
        facts.scoped_target_type = None;
        facts.scoped_target_id = None;
        let error = facts.route().unwrap_err();
        assert_eq!(error.code, "ATTACHMENT_NOT_FOUND");
        assert_eq!(
            error.kind,
            erpx_platform_shared_server::public::FailureKind::NotFound
        );
        facts.field = false;
        facts.scoped_target_type = Some("project".into());
        facts.scoped_target_id = Some("project-id".into());
        assert_eq!(facts.route().unwrap(), BindSetRoute::Project);
        facts.scoped_target_type = None;
        facts.scoped_target_id = None;
        assert_eq!(facts.route().unwrap(), BindSetRoute::Generic);
    }
}
