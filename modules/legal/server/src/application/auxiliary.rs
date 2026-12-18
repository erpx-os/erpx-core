//! Native auxiliary Legal reads. The owner transaction remains in the adapter.
//!
//! Authorization and input bounds are decided here so a Postgres adapter can
//! only bind the already-validated scope. Composition supplies the current
//! Account session, selected Company/branch/department and the serializable
//! Holding transaction; this module never opens its own.
use crate::domain::auxiliary::{
    AiHistoryAuthority, LegalAuxiliaryActor, LegalAuxiliaryRead, LegalFeatureQuery,
    LegalPeopleQuery, authorize_ai_history, authorize_read, bangkok_date, parse_as_of,
    parse_feature_query, parse_identifier, parse_people_query, register_table,
};
use crate::domain::legal_records::{LegalRegister, LegalRegisterQuery};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::FailureKind;
use erpx_platform_shared_server::public::{BusinessError, Clock};
use serde_json::Value;
use std::{future::Future, pin::Pin};

pub type LegalAuxiliaryError = PgTransactionError<BusinessError>;
pub type LegalAuxiliaryFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, LegalAuxiliaryError>> + Send + 'a>>;

/// Every method receives the already-authorized actor and re-applies the same
/// Company/branch/department/membership predicate in its own SQL. A broad role
/// never substitutes for confidential membership.
pub trait LegalAuxiliaryReadPorts {
    fn workspace<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
    ) -> LegalAuxiliaryFuture<'a, Value>;
    fn reports<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        now: i64,
    ) -> LegalAuxiliaryFuture<'a, Value>;
    fn retention<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        id: Option<&'a str>,
    ) -> LegalAuxiliaryFuture<'a, Value>;
    fn governance<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        id: Option<&'a str>,
    ) -> LegalAuxiliaryFuture<'a, Value>;
    fn law_corpus<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        rule_id: Option<&'a str>,
    ) -> LegalAuxiliaryFuture<'a, Value>;
    fn knowledge<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        query: &'a str,
        as_of: &'a str,
        item_id: Option<&'a str>,
    ) -> LegalAuxiliaryFuture<'a, Value>;
    fn law_citation<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        chunk_id: &'a str,
        as_of: &'a str,
        now: i64,
    ) -> LegalAuxiliaryFuture<'a, Value>;
    fn document_citation<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        source_id: &'a str,
        now: i64,
    ) -> LegalAuxiliaryFuture<'a, Value>;
    fn references<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        item_id: &'a str,
    ) -> LegalAuxiliaryFuture<'a, Value>;
    fn inspection_source<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        document_id: &'a str,
    ) -> LegalAuxiliaryFuture<'a, Value>;
    fn trust<'a>(&'a mut self, actor: &'a LegalAuxiliaryActor) -> LegalAuxiliaryFuture<'a, Value>;
    fn runtime_health<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        now: i64,
    ) -> LegalAuxiliaryFuture<'a, Value>;
    fn release_acceptance<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        now: i64,
    ) -> LegalAuxiliaryFuture<'a, Value>;
    fn people<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        query: &'a LegalPeopleQuery,
    ) -> LegalAuxiliaryFuture<'a, Value>;
    fn saved_views<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
    ) -> LegalAuxiliaryFuture<'a, Value>;
    fn ai_history<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        item_id: &'a str,
        // `Some` is the validated composition witness; `None` asks the owner
        // adapter to derive purchase/enabled facts in its own transaction.
        authority: Option<&'a AiHistoryAuthority>,
    ) -> LegalAuxiliaryFuture<'a, Value>;
    fn approval<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        item_id: &'a str,
    ) -> LegalAuxiliaryFuture<'a, Value>;
    fn feature_detail<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        query: &'a LegalFeatureQuery,
    ) -> LegalAuxiliaryFuture<'a, Value>;
    fn register_export<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        kind: &'a str,
        now: i64,
    ) -> LegalAuxiliaryFuture<'a, Value>;
    fn evidence_bundle<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        item_id: &'a str,
        now: i64,
    ) -> LegalAuxiliaryFuture<'a, Value>;
    fn hold_preview<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        item_id: &'a str,
    ) -> LegalAuxiliaryFuture<'a, Value>;
    fn executed_copies<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        item_id: &'a str,
    ) -> LegalAuxiliaryFuture<'a, Value>;
    /// Public register shell over the records register. The default fails
    /// closed; `PgLegalAuxiliaryReads` overrides it.
    fn register<'a>(
        &'a mut self,
        _: &'a LegalAuxiliaryActor,
        _: &'a LegalRegisterQuery,
    ) -> LegalAuxiliaryFuture<'a, Value> {
        Box::pin(async move { Err(public_read_unavailable().into()) })
    }
    /// Public detail merge over the records detail. The default fails
    /// closed; `PgLegalAuxiliaryReads` overrides it.
    fn detail<'a>(
        &'a mut self,
        _: &'a LegalAuxiliaryActor,
        _: &'a str,
    ) -> LegalAuxiliaryFuture<'a, Value> {
        Box::pin(async move { Err(public_read_unavailable().into()) })
    }
}

fn public_read_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "LEGAL_UNAVAILABLE",
        "Public Legal register reads are unavailable in this runtime.",
    )
}

/// Commercial purchase-controls derivation for the public register/detail
/// merge, supplied by composition over the same Holding connection (the
/// commercial capability reader; legal never re-derives grants itself).
/// Returns the TS `LegalPurchaseControls` object for the five Legal
/// capabilities. Absent port in a non-disabled enforcement mode fails
/// closed in the owner adapter; disabled mode never calls this port.
pub trait LegalPurchaseControlsPort: Send + Sync {
    fn controls<'a>(
        &'a self,
        connection: &'a mut sqlx::PgConnection,
        actor: &'a LegalAuxiliaryActor,
    ) -> LegalAuxiliaryFuture<'a, Value>;
}

/// The retained `legalRecordData` shell merged with the private register:
/// `{...shell, items, total, page, counts, enabled, purchases?}`. `people`
/// is the auxiliary people-picker array (self already renamed owner-side).
pub fn public_register_value(
    actor: &LegalAuxiliaryActor,
    register: &LegalRegister,
    people: Value,
    purchases: Option<Value>,
) -> Value {
    let data = serde_json::json!({
        "enabled": register.enabled,
        "permissions": actor
            .permissions
            .iter()
            .filter(|permission| permission.starts_with("legal."))
            .cloned()
            .collect::<Vec<_>>(),
        "userId": actor.user_id.as_str(),
        "workContext": {
            "companyId": actor.company_id.as_str(),
            "branchId": actor.branch_id.as_ref().map(|value| value.as_str()),
            "departmentId": actor.department_id.as_ref().map(|value| value.as_str()),
            "assignmentId": actor.assignment_id.as_str(),
            "userId": actor.user_id.as_str(),
        },
        "people": people,
        "items": serde_json::to_value(&register.records).unwrap_or(Value::Null),
        "total": register.total,
        "page": register.page,
        "counts": serde_json::to_value(&register.counts).unwrap_or(Value::Null),
    });
    with_purchases(data, purchases)
}

/// Merge `purchases` into a public detail object when present (disabled
/// enforcement omits the key, exactly like the TS `undefined` spread).
pub fn with_purchases(mut value: Value, purchases: Option<Value>) -> Value {
    if let (Some(purchases), Some(object)) = (purchases, value.as_object_mut()) {
        object.insert("purchases".to_owned(), purchases);
    }
    value
}

/// The single read entry point used by the HTTP adapter and composition.
pub async fn read_auxiliary<P: LegalAuxiliaryReadPorts>(
    ports: &mut P,
    actor: &LegalAuxiliaryActor,
    read: LegalAuxiliaryRead,
    clock: &impl Clock,
) -> Result<Value, LegalAuxiliaryError> {
    authorize_read(actor, &read)?;
    match read {
        LegalAuxiliaryRead::Workspace => ports.workspace(actor).await,
        LegalAuxiliaryRead::Reports => ports.reports(actor, clock.now().get()).await,
        LegalAuxiliaryRead::Retention { id } => {
            let id = id.as_deref().map(parse_identifier).transpose()?;
            ports.retention(actor, id.as_deref()).await
        }
        LegalAuxiliaryRead::Governance { id } => {
            let id = id.as_deref().map(parse_identifier).transpose()?;
            ports.governance(actor, id.as_deref()).await
        }
        LegalAuxiliaryRead::LawCorpus { rule_id } => {
            let rule_id = rule_id.as_deref().map(parse_identifier).transpose()?;
            ports.law_corpus(actor, rule_id.as_deref()).await
        }
        LegalAuxiliaryRead::Knowledge {
            query,
            as_of,
            item_id,
        } => {
            let query = crate::domain::auxiliary::parse_search(&query)?;
            let as_of =
                parse_as_of(as_of.as_deref())?.unwrap_or_else(|| bangkok_date(clock.now().get()));
            let item_id = item_id.as_deref().map(parse_identifier).transpose()?;
            ports
                .knowledge(actor, &query, &as_of, item_id.as_deref())
                .await
        }
        LegalAuxiliaryRead::LawCitation { id, as_of } => {
            let id = parse_identifier(id.strip_prefix("law:").unwrap_or(&id))?;
            let as_of =
                parse_as_of(as_of.as_deref())?.unwrap_or_else(|| bangkok_date(clock.now().get()));
            ports
                .law_citation(actor, &id, &as_of, clock.now().get())
                .await
        }
        LegalAuxiliaryRead::Citation { id, as_of } => {
            if id.starts_with("law:") {
                let Some((law, as_of)) =
                    validate_citation_ingress(actor, &id, as_of.as_deref(), clock.now().get())?
                else {
                    unreachable!()
                };
                ports
                    .law_citation(actor, &law, &as_of, clock.now().get())
                    .await
            } else {
                ports.document_citation(actor, &id, clock.now().get()).await
            }
        }
        LegalAuxiliaryRead::References { item_id } => {
            let item_id = parse_identifier(&item_id)?;
            ports.references(actor, &item_id).await
        }
        LegalAuxiliaryRead::InspectionSource { document_id } => {
            let document_id = parse_identifier(&document_id)?;
            ports.inspection_source(actor, &document_id).await
        }
        LegalAuxiliaryRead::Trust => ports.trust(actor).await,
        LegalAuxiliaryRead::RuntimeHealth => ports.runtime_health(actor, clock.now().get()).await,
        LegalAuxiliaryRead::ReleaseAcceptance => {
            ports.release_acceptance(actor, clock.now().get()).await
        }
        LegalAuxiliaryRead::People {
            purpose,
            item_id,
            search,
            role,
            branch_id,
            department_id,
        } => {
            let query = parse_people_query(
                purpose.as_deref(),
                item_id.as_deref(),
                &search,
                role.as_deref(),
                branch_id.as_deref(),
                department_id.as_deref(),
            )?;
            ports.people(actor, &query).await
        }
        LegalAuxiliaryRead::SavedViews => ports.saved_views(actor).await,
        LegalAuxiliaryRead::AiHistory { item_id, authority } => {
            let item_id = parse_identifier(&item_id)?;
            let authority = authority
                .map(|authority| authorize_ai_history(Some(authority)))
                .transpose()?;
            ports.ai_history(actor, &item_id, authority.as_ref()).await
        }
        LegalAuxiliaryRead::Approval { item_id } => {
            let item_id = parse_identifier(&item_id)?;
            ports.approval(actor, &item_id).await
        }
        LegalAuxiliaryRead::FeatureDetail {
            item_id,
            category,
            page,
            search,
        } => {
            let query =
                parse_feature_query(&item_id, category.as_deref(), page.as_deref(), &search)?;
            ports.feature_detail(actor, &query).await
        }
        LegalAuxiliaryRead::RegisterExport { kind } => {
            if register_table(&kind).is_none() {
                return Err(BusinessError::new(
                    FailureKind::InvalidInput,
                    "LEGAL_REQUEST_INVALID",
                    "Choose a current Legal register.",
                )
                .into());
            }
            ports.register_export(actor, &kind, clock.now().get()).await
        }
        LegalAuxiliaryRead::EvidenceBundle { item_id } => {
            let item_id = parse_identifier(&item_id)?;
            ports
                .evidence_bundle(actor, &item_id, clock.now().get())
                .await
        }
        LegalAuxiliaryRead::HoldPreview { item_id } => {
            let item_id = parse_identifier(&item_id)?;
            ports.hold_preview(actor, &item_id).await
        }
        LegalAuxiliaryRead::ExecutedCopies { item_id } => {
            let item_id = parse_identifier(&item_id)?;
            ports.executed_copies(actor, &item_id).await
        }
        LegalAuxiliaryRead::Register {
            kind,
            search,
            state,
            page,
            mine,
        } => {
            let page = match page.as_deref() {
                None => 1,
                Some(raw) => raw.parse().map_err(|_| {
                    BusinessError::new(
                        FailureKind::InvalidInput,
                        "LEGAL_REQUEST_INVALID",
                        "Choose a current Legal page.",
                    )
                })?,
            };
            let mine = match mine.as_deref() {
                None | Some("false") => false,
                Some("true") => true,
                Some(_) => {
                    return Err(BusinessError::new(
                        FailureKind::InvalidInput,
                        "LEGAL_REQUEST_INVALID",
                        "Choose a current Legal scope.",
                    )
                    .into());
                }
            };
            let query = LegalRegisterQuery::parse(kind.as_deref(), &search, &state, page, mine)?;
            ports.register(actor, &query).await
        }
        LegalAuxiliaryRead::Detail { item_id } => {
            let item_id = parse_identifier(&item_id)?;
            ports.detail(actor, &item_id).await
        }
    }
}

/// Validate the actual citation before composition inspects owner sources.
/// Returns the exact law lookup ID and date, or None for document citations.
pub fn validate_citation_ingress(
    actor: &LegalAuxiliaryActor,
    id: &str,
    as_of: Option<&str>,
    now: i64,
) -> Result<Option<(String, String)>, BusinessError> {
    authorize_read(
        actor,
        &LegalAuxiliaryRead::Citation {
            id: id.to_owned(),
            as_of: as_of.map(str::to_owned),
        },
    )?;
    if !id.starts_with("law:") {
        return Ok(None);
    }
    let date = citation_date(as_of, now)?;
    Ok(Some((citation_law_id(id)?, date)))
}

fn citation_date(raw: Option<&str>, now: i64) -> Result<String, BusinessError> {
    match raw {
        None => Ok(bangkok_date(now)),
        Some(value) if !value.is_empty() && value.trim() == value => parse_as_of(Some(value))
            .map_err(|_| citation_invalid_date())?
            .ok_or_else(citation_invalid_date),
        Some(_) => Err(citation_invalid_date()),
    }
}

fn citation_invalid() -> BusinessError {
    BusinessError::new(
        erpx_platform_shared_server::public::FailureKind::InvalidInput,
        "LEGAL_CITATION_VALIDATION",
        "Use a valid Legal citation request.",
    )
}
fn citation_invalid_date() -> BusinessError {
    BusinessError::new(
        erpx_platform_shared_server::public::FailureKind::InvalidInput,
        "LEGAL_CITATION_VALIDATION",
        "Use a Gregorian date in YYYY-MM-DD form.",
    )
}

fn citation_law_id(id: &str) -> Result<String, BusinessError> {
    let length = id.encode_utf16().count();
    if length == 0 || length > 200 {
        return Err(citation_invalid());
    }
    Ok(id.strip_prefix("law:").unwrap_or(id).to_owned())
}

/// Parse the retained GET path into one bounded auxiliary read. Returns `None`
/// for paths that another native owner route or the retained route serves.
pub fn parse_auxiliary_path(
    path: &[String],
    query: &[(String, String)],
) -> Option<LegalAuxiliaryRead> {
    let get = |name: &str| {
        query
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.clone())
    };
    Some(match path {
        [] => LegalAuxiliaryRead::Register {
            kind: get("kind"),
            search: get("search").unwrap_or_default(),
            state: get("state").unwrap_or_default(),
            page: get("page"),
            mine: get("mine"),
        },
        [one] if one == "workspace" => LegalAuxiliaryRead::Workspace,
        [one] if one == "reports" => LegalAuxiliaryRead::Reports,
        [one] if one == "trust" => LegalAuxiliaryRead::Trust,
        [one] if one == "runtime-health" => LegalAuxiliaryRead::RuntimeHealth,
        [one] if one == "release-acceptance" => LegalAuxiliaryRead::ReleaseAcceptance,
        [one] if one == "people" => LegalAuxiliaryRead::People {
            purpose: get("purpose"),
            item_id: get("itemId"),
            search: get("search").unwrap_or_default(),
            role: get("role"),
            branch_id: get("branchId"),
            department_id: get("departmentId"),
        },
        [one] if one == "views" => LegalAuxiliaryRead::SavedViews,
        [one] if one == "laws" => LegalAuxiliaryRead::LawCorpus {
            rule_id: get("ruleId"),
        },
        [one] if one == "knowledge" => LegalAuxiliaryRead::Knowledge {
            query: get("q").unwrap_or_default(),
            as_of: get("asOf"),
            item_id: get("itemId"),
        },
        [one] if one == "citations" => LegalAuxiliaryRead::Citation {
            id: get("sourceId")?,
            as_of: get("asOf"),
        },
        [one] if one == "retention" => LegalAuxiliaryRead::Retention { id: None },
        [one] if one == "governance" => LegalAuxiliaryRead::Governance { id: None },
        [one, id] if one == "retention" => LegalAuxiliaryRead::Retention {
            id: Some(id.clone()),
        },
        [one, id] if one == "governance" => LegalAuxiliaryRead::Governance {
            id: Some(id.clone()),
        },
        [one, id] if one == "law-citations" => LegalAuxiliaryRead::LawCitation {
            id: id.clone(),
            as_of: get("asOf"),
        },
        [one, id] if one == "citations" => LegalAuxiliaryRead::Citation {
            id: id.clone(),
            as_of: get("asOf"),
        },
        [one, id] if one == "references" => LegalAuxiliaryRead::References {
            item_id: id.clone(),
        },
        [one, id] if one == "inspection-source" => LegalAuxiliaryRead::InspectionSource {
            document_id: id.clone(),
        },
        [one, id] if one == "ai" => LegalAuxiliaryRead::AiHistory {
            item_id: id.clone(),
            // A request path never carries purchase or readiness authority.
            // The owner adapter derives the witness in its own transaction.
            authority: None,
        },
        [one, id] if one == "approval" => LegalAuxiliaryRead::Approval {
            item_id: id.clone(),
        },
        [one, id] if one == "features" => LegalAuxiliaryRead::FeatureDetail {
            item_id: id.clone(),
            category: get("category"),
            page: get("page"),
            search: get("search").unwrap_or_default(),
        },
        [one, kind] if one == "export" => LegalAuxiliaryRead::RegisterExport { kind: kind.clone() },
        [one, id] if one == "evidence" => LegalAuxiliaryRead::EvidenceBundle {
            item_id: id.clone(),
        },
        [one, id] if one == "hold-preview" => LegalAuxiliaryRead::HoldPreview {
            item_id: id.clone(),
        },
        [one, id, two] if one == "items" && two == "executed-copies" => {
            LegalAuxiliaryRead::ExecutedCopies {
                item_id: id.clone(),
            }
        }
        // Single-segment detail fallback, after every named read above:
        // the retained route served any other one-segment path as the
        // public detail read. Two-segment binary paths stay unclaimed here.
        [one] => LegalAuxiliaryRead::Detail {
            item_id: one.clone(),
        },
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::auxiliary::*;
    use erpx_platform_shared_server::public::{
        AssignmentId, CompanyId, FailureKind, HoldingId, RecordId, TimestampMillis, UserId,
    };

    struct Fake {
        calls: Vec<&'static str>,
        seen: Vec<String>,
    }

    impl LegalAuxiliaryReadPorts for Fake {
        fn workspace<'a>(
            &'a mut self,
            _: &'a LegalAuxiliaryActor,
        ) -> LegalAuxiliaryFuture<'a, Value> {
            self.calls.push("workspace");
            Box::pin(async { Ok(serde_json::json!({"deadlines": [], "assigned": []})) })
        }
        fn reports<'a>(
            &'a mut self,
            _: &'a LegalAuxiliaryActor,
            now: i64,
        ) -> LegalAuxiliaryFuture<'a, Value> {
            self.calls.push("reports");
            self.seen.push(now.to_string());
            Box::pin(async { Ok(serde_json::json!({"asOf": 0})) })
        }
        fn retention<'a>(
            &'a mut self,
            _: &'a LegalAuxiliaryActor,
            id: Option<&'a str>,
        ) -> LegalAuxiliaryFuture<'a, Value> {
            self.calls.push("retention");
            self.seen.push(id.unwrap_or("").to_owned());
            Box::pin(async { Ok(serde_json::json!({"policies": []})) })
        }
        fn governance<'a>(
            &'a mut self,
            _: &'a LegalAuxiliaryActor,
            id: Option<&'a str>,
        ) -> LegalAuxiliaryFuture<'a, Value> {
            self.calls.push("governance");
            self.seen.push(id.unwrap_or("").to_owned());
            Box::pin(async { Ok(serde_json::json!({"forms": []})) })
        }
        fn law_corpus<'a>(
            &'a mut self,
            _: &'a LegalAuxiliaryActor,
            rule_id: Option<&'a str>,
        ) -> LegalAuxiliaryFuture<'a, Value> {
            self.calls.push("law_corpus");
            self.seen.push(rule_id.unwrap_or("").to_owned());
            Box::pin(async { Ok(serde_json::json!({"sources": []})) })
        }
        fn knowledge<'a>(
            &'a mut self,
            _: &'a LegalAuxiliaryActor,
            query: &'a str,
            as_of: &'a str,
            item_id: Option<&'a str>,
        ) -> LegalAuxiliaryFuture<'a, Value> {
            self.calls.push("knowledge");
            self.seen
                .push(format!("{query}|{as_of}|{}", item_id.unwrap_or("")));
            Box::pin(async move { Ok(serde_json::json!({"query": query})) })
        }
        fn law_citation<'a>(
            &'a mut self,
            _: &'a LegalAuxiliaryActor,
            chunk_id: &'a str,
            as_of: &'a str,
            _: i64,
        ) -> LegalAuxiliaryFuture<'a, Value> {
            self.calls.push("law_citation");
            self.seen.push(format!("{chunk_id}|{as_of}"));
            Box::pin(async move { Ok(serde_json::json!({"id": chunk_id})) })
        }
        fn document_citation<'a>(
            &'a mut self,
            _: &'a LegalAuxiliaryActor,
            id: &'a str,
            _: i64,
        ) -> LegalAuxiliaryFuture<'a, Value> {
            self.calls.push("document_citation");
            self.seen.push(id.to_owned());
            Box::pin(async move { Ok(serde_json::json!({"id": id})) })
        }
        fn references<'a>(
            &'a mut self,
            _: &'a LegalAuxiliaryActor,
            item_id: &'a str,
        ) -> LegalAuxiliaryFuture<'a, Value> {
            self.calls.push("references");
            self.seen.push(item_id.to_owned());
            Box::pin(async { Ok(serde_json::json!([])) })
        }
        fn inspection_source<'a>(
            &'a mut self,
            _: &'a LegalAuxiliaryActor,
            document_id: &'a str,
        ) -> LegalAuxiliaryFuture<'a, Value> {
            self.calls.push("inspection_source");
            self.seen.push(document_id.to_owned());
            Box::pin(async move { Ok(serde_json::json!({"id": document_id, "version": 1})) })
        }
        fn trust<'a>(&'a mut self, _: &'a LegalAuxiliaryActor) -> LegalAuxiliaryFuture<'a, Value> {
            self.calls.push("trust");
            Box::pin(async { Ok(serde_json::json!([])) })
        }
        fn runtime_health<'a>(
            &'a mut self,
            _: &'a LegalAuxiliaryActor,
            now: i64,
        ) -> LegalAuxiliaryFuture<'a, Value> {
            self.calls.push("runtime_health");
            self.seen.push(now.to_string());
            Box::pin(async { Ok(serde_json::json!({"companyReady": true})) })
        }
        fn release_acceptance<'a>(
            &'a mut self,
            _: &'a LegalAuxiliaryActor,
            now: i64,
        ) -> LegalAuxiliaryFuture<'a, Value> {
            self.calls.push("release_acceptance");
            self.seen.push(now.to_string());
            Box::pin(async { Ok(serde_json::json!({"state": "pending"})) })
        }
        fn people<'a>(
            &'a mut self,
            _: &'a LegalAuxiliaryActor,
            query: &'a LegalPeopleQuery,
        ) -> LegalAuxiliaryFuture<'a, Value> {
            self.calls.push("people");
            self.seen.push(format!(
                "{}|{}|{}|{}|{}|{}",
                query.purpose.as_str(),
                query.item_id.as_deref().unwrap_or(""),
                query.search,
                query.role.as_deref().unwrap_or(""),
                query.branch_id.as_deref().unwrap_or(""),
                query.department_id.as_deref().unwrap_or(""),
            ));
            Box::pin(async { Ok(serde_json::json!([])) })
        }
        fn saved_views<'a>(
            &'a mut self,
            _: &'a LegalAuxiliaryActor,
        ) -> LegalAuxiliaryFuture<'a, Value> {
            self.calls.push("saved_views");
            Box::pin(async { Ok(serde_json::json!([])) })
        }
        fn ai_history<'a>(
            &'a mut self,
            _: &'a LegalAuxiliaryActor,
            item_id: &'a str,
            authority: Option<&'a AiHistoryAuthority>,
        ) -> LegalAuxiliaryFuture<'a, Value> {
            if let Some(authority) = authority {
                assert!(authority.company_enabled && authority.item_purchased_history);
            }
            self.calls.push("ai_history");
            self.seen.push(item_id.to_owned());
            Box::pin(async { Ok(serde_json::json!([])) })
        }
        fn approval<'a>(
            &'a mut self,
            _: &'a LegalAuxiliaryActor,
            item_id: &'a str,
        ) -> LegalAuxiliaryFuture<'a, Value> {
            self.calls.push("approval");
            self.seen.push(item_id.to_owned());
            Box::pin(async {
                Ok(serde_json::json!({"instance": null, "steps": [], "history": []}))
            })
        }
        fn feature_detail<'a>(
            &'a mut self,
            _: &'a LegalAuxiliaryActor,
            query: &'a LegalFeatureQuery,
        ) -> LegalAuxiliaryFuture<'a, Value> {
            self.calls.push("feature_detail");
            self.seen.push(format!(
                "{}|{}|{}|{}",
                query.item_id,
                query.category.as_deref().unwrap_or(""),
                query.page,
                query.search
            ));
            Box::pin(async { Ok(serde_json::json!([])) })
        }
        fn register_export<'a>(
            &'a mut self,
            _: &'a LegalAuxiliaryActor,
            kind: &'a str,
            now: i64,
        ) -> LegalAuxiliaryFuture<'a, Value> {
            self.calls.push("register_export");
            self.seen.push(format!("{kind}|{now}"));
            Box::pin(async { Ok(serde_json::json!([])) })
        }
        fn evidence_bundle<'a>(
            &'a mut self,
            _: &'a LegalAuxiliaryActor,
            item_id: &'a str,
            now: i64,
        ) -> LegalAuxiliaryFuture<'a, Value> {
            self.calls.push("evidence_bundle");
            self.seen.push(format!("{item_id}|{now}"));
            Box::pin(async { Ok(serde_json::json!({})) })
        }
        fn hold_preview<'a>(
            &'a mut self,
            _: &'a LegalAuxiliaryActor,
            item_id: &'a str,
        ) -> LegalAuxiliaryFuture<'a, Value> {
            self.calls.push("hold_preview");
            self.seen.push(item_id.to_owned());
            Box::pin(async { Ok(serde_json::json!([])) })
        }
        fn executed_copies<'a>(
            &'a mut self,
            _: &'a LegalAuxiliaryActor,
            item_id: &'a str,
        ) -> LegalAuxiliaryFuture<'a, Value> {
            self.calls.push("executed_copies");
            self.seen.push(item_id.to_owned());
            Box::pin(async { Ok(serde_json::json!([])) })
        }
        fn register<'a>(
            &'a mut self,
            _: &'a LegalAuxiliaryActor,
            query: &'a LegalRegisterQuery,
        ) -> LegalAuxiliaryFuture<'a, Value> {
            self.calls.push("register");
            self.seen.push(format!(
                "{}|{}",
                query.kind.as_deref().unwrap_or(""),
                query.page
            ));
            Box::pin(async move { Ok(serde_json::json!({"items": []})) })
        }
        fn detail<'a>(
            &'a mut self,
            _: &'a LegalAuxiliaryActor,
            item_id: &'a str,
        ) -> LegalAuxiliaryFuture<'a, Value> {
            self.calls.push("detail");
            self.seen.push(item_id.to_owned());
            Box::pin(async move { Ok(serde_json::json!({"item": {"id": item_id}})) })
        }
    }

    struct Fixed(i64);
    impl Clock for Fixed {
        fn now(&self) -> TimestampMillis {
            TimestampMillis::new(self.0)
        }
    }

    fn actor(permissions: &[&str]) -> LegalAuxiliaryActor {
        LegalAuxiliaryActor {
            user_id: UserId::new("user-one").unwrap(),
            assignment_id: AssignmentId::new("assignment-one").unwrap(),
            holding_id: HoldingId::new("holding-one").unwrap(),
            company_id: CompanyId::new("company-one").unwrap(),
            branch_id: None,
            department_id: None,
            role: "legal_manager".into(),
            permissions: permissions
                .iter()
                .map(|value| (*value).to_owned())
                .collect(),
        }
    }

    fn ports() -> Fake {
        Fake {
            calls: vec![],
            seen: vec![],
        }
    }

    fn business_kind(error: &LegalAuxiliaryError) -> Option<FailureKind> {
        match error {
            PgTransactionError::Business(error) => Some(error.kind),
            PgTransactionError::Persistence(_) => None,
        }
    }

    #[tokio::test]
    async fn dispatch_defaults_as_of_to_the_bangkok_date() {
        let mut ports = ports();
        let actor = actor(&["legal.read"]);
        read_auxiliary(
            &mut ports,
            &actor,
            LegalAuxiliaryRead::Knowledge {
                query: "  contract  ".into(),
                as_of: None,
                item_id: None,
            },
            &Fixed(1_794_330_000_000),
        )
        .await
        .unwrap();
        assert_eq!(ports.seen, vec!["contract|2026-11-11|".to_owned()]);
    }

    #[tokio::test]
    async fn knowledge_item_id_is_bounded_and_reaches_the_owner_port() {
        let mut ports = ports();
        let actor = actor(&["legal.read"]);
        let path = parse_auxiliary_path(
            &["knowledge".into()],
            &[
                ("q".to_owned(), "contract".to_owned()),
                ("itemId".to_owned(), "matter-one".to_owned()),
            ],
        )
        .unwrap();
        assert_eq!(
            path,
            LegalAuxiliaryRead::Knowledge {
                query: "contract".into(),
                as_of: None,
                item_id: Some("matter-one".into()),
            }
        );
        read_auxiliary(&mut ports, &actor, path, &Fixed(1_794_330_000_000))
            .await
            .unwrap();
        assert_eq!(
            ports.seen,
            vec!["contract|2026-11-11|matter-one".to_owned()]
        );
        assert!(matches!(
            parse_auxiliary_path(
                &["knowledge".into()],
                &[
                    ("q".to_owned(), "contract".to_owned()),
                    ("itemId".to_owned(), " ".to_owned()),
                ],
            ),
            Some(LegalAuxiliaryRead::Knowledge { .. })
        ));
        let invalid = LegalAuxiliaryRead::Knowledge {
            query: "contract".into(),
            as_of: None,
            item_id: Some(" ".to_owned()),
        };
        assert!(
            read_auxiliary(&mut ports, &actor, invalid, &Fixed(1_794_330_000_000))
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn explicit_as_of_is_validated_and_stripped_from_citation_ids() {
        let mut ports = ports();
        let actor = actor(&["legal.read"]);
        read_auxiliary(
            &mut ports,
            &actor,
            LegalAuxiliaryRead::LawCitation {
                id: "law:chunk-one".into(),
                as_of: Some("2024-02-29".into()),
            },
            &Fixed(0),
        )
        .await
        .unwrap();
        assert_eq!(ports.seen, vec!["chunk-one|2024-02-29".to_owned()]);
        let failure = read_auxiliary(
            &mut ports,
            &actor,
            LegalAuxiliaryRead::LawCitation {
                id: "chunk-one".into(),
                as_of: Some("2024-02-30".into()),
            },
            &Fixed(0),
        )
        .await
        .unwrap_err();
        assert_eq!(business_kind(&failure), Some(FailureKind::InvalidInput));
    }

    #[tokio::test]
    async fn citation_preserves_law_ids_and_requires_exact_date() {
        let mut ports = ports();
        let actor = actor(&["legal.read"]);
        for id in [
            "law: x ",
            "law:",
            "law:law:x",
            &format!("law:{}", "ก".repeat(60)),
        ] {
            read_auxiliary(
                &mut ports,
                &actor,
                LegalAuxiliaryRead::Citation {
                    id: id.into(),
                    as_of: Some("2024-02-29".into()),
                },
                &Fixed(0),
            )
            .await
            .unwrap();
            assert_eq!(
                ports.seen.last().unwrap(),
                &format!("{}|2024-02-29", id.strip_prefix("law:").unwrap())
            );
        }
        for date in ["", " ", " 2024-02-29 ", "2024-02-30"] {
            assert!(
                read_auxiliary(
                    &mut ports,
                    &actor,
                    LegalAuxiliaryRead::Citation {
                        id: "law:x".into(),
                        as_of: Some(date.into())
                    },
                    &Fixed(0)
                )
                .await
                .is_err()
            );
        }
        assert!(
            read_auxiliary(
                &mut ports,
                &actor,
                LegalAuxiliaryRead::Citation {
                    id: format!("law:{}", "x".repeat(197)),
                    as_of: None
                },
                &Fixed(0)
            )
            .await
            .is_err()
        );
        let too_long = format!("law:{}", "x".repeat(197));
        let bad_date = validate_citation_ingress(&actor, &too_long, Some(""), 0).unwrap_err();
        let bad_id =
            validate_citation_ingress(&actor, &too_long, Some("2024-02-29"), 0).unwrap_err();
        assert_ne!(bad_date.message, bad_id.message);
        assert_eq!(bad_date.code, "LEGAL_CITATION_VALIDATION");
        assert_eq!(bad_id.code, "LEGAL_CITATION_VALIDATION");
        let mut denied_actor = actor.clone();
        denied_actor.permissions.clear();
        let denied = validate_citation_ingress(&denied_actor, &too_long, Some(""), 0).unwrap_err();
        assert_eq!(denied.code, "PERMISSION_REQUIRED");
    }

    #[tokio::test]
    async fn unauthorized_reads_never_reach_the_port() {
        let mut ports = ports();
        let failure = read_auxiliary(
            &mut ports,
            &actor(&[]),
            LegalAuxiliaryRead::Reports,
            &Fixed(0),
        )
        .await
        .unwrap_err();
        assert_eq!(business_kind(&failure), Some(FailureKind::Forbidden));
        assert!(ports.calls.is_empty());
    }

    #[test]
    fn paths_map_to_bounded_reads_only() {
        let query = vec![("ruleId".to_owned(), "rule-one".to_owned())];
        assert_eq!(
            parse_auxiliary_path(&["laws".into()], &query),
            Some(LegalAuxiliaryRead::LawCorpus {
                rule_id: Some("rule-one".into())
            })
        );
        assert_eq!(
            parse_auxiliary_path(&["retention".into(), "item-one".into()], &[]),
            Some(LegalAuxiliaryRead::Retention {
                id: Some("item-one".into())
            })
        );
        assert_eq!(
            parse_auxiliary_path(&["documents".into(), "one".into()], &[]),
            None
        );
        assert_eq!(
            parse_auxiliary_path(&["laws".into(), "extra".into()], &query),
            None
        );
        // Empty path is the public register; an unnamed single segment is
        // the public detail fallback (named reads above still win).
        assert!(matches!(
            parse_auxiliary_path(&[], &query),
            Some(LegalAuxiliaryRead::Register { .. })
        ));
        assert_eq!(
            parse_auxiliary_path(&["item-one".into()], &[]),
            Some(LegalAuxiliaryRead::Detail {
                item_id: "item-one".to_owned()
            })
        );
        assert_eq!(parse_auxiliary_path(&["citations".into()], &[]), None);
    }

    #[tokio::test]
    async fn public_register_and_detail_dispatch_through_validated_ports() {
        let mut ports = ports();
        let granted = actor(&["legal.read"]);
        let register = LegalAuxiliaryRead::Register {
            kind: Some("contract".into()),
            search: String::new(),
            state: String::new(),
            page: Some("2".into()),
            mine: Some("true".into()),
        };
        assert!(
            read_auxiliary(&mut ports, &granted, register, &Fixed(0))
                .await
                .is_ok()
        );
        assert_eq!(ports.calls, vec!["register"]);
        assert_eq!(ports.seen, vec!["contract|2"]);

        let detail = LegalAuxiliaryRead::Detail {
            item_id: "item-one".into(),
        };
        assert!(
            read_auxiliary(&mut ports, &granted, detail, &Fixed(0))
                .await
                .is_ok()
        );
        assert_eq!(ports.calls, vec!["register", "detail"]);

        // Bad register bounds stop before the port.
        let bad_page = LegalAuxiliaryRead::Register {
            kind: None,
            search: String::new(),
            state: String::new(),
            page: Some("zero".into()),
            mine: None,
        };
        assert!(
            read_auxiliary(&mut ports, &granted, bad_page, &Fixed(0))
                .await
                .is_err()
        );
        assert_eq!(ports.calls, vec!["register", "detail"]);
    }

    #[test]
    fn public_register_value_merges_the_retained_shell() {
        let granted = actor(&["legal.read", "organization.manage", "legal.export"]);
        let register = LegalRegister {
            records: Vec::new(),
            total: 3,
            page: 2,
            counts: Vec::new(),
            enabled: true,
            can_edit: true,
            can_hold: false,
            can_release_hold: false,
            can_share: false,
        };
        let people = serde_json::json!([{"id": "user-one", "name": "Self"}]);
        let value = public_register_value(&granted, &register, people, None);
        assert_eq!(value["enabled"], serde_json::json!(true));
        assert_eq!(
            value["permissions"],
            serde_json::json!(["legal.read", "legal.export"])
        );
        assert_eq!(value["userId"], serde_json::json!("user-one"));
        assert_eq!(
            value["workContext"]["companyId"],
            serde_json::json!("company-one")
        );
        assert_eq!(value["total"], serde_json::json!(3));
        assert_eq!(value["page"], serde_json::json!(2));
        assert!(value.get("purchases").is_none());
        let with = with_purchases(
            value,
            Some(serde_json::json!({"legal.matters": {"history": true}})),
        );
        assert_eq!(
            with["purchases"]["legal.matters"]["history"],
            serde_json::json!(true)
        );
    }

    fn business_code(error: &LegalAuxiliaryError) -> Option<&str> {
        match error {
            PgTransactionError::Business(error) => Some(error.code),
            PgTransactionError::Persistence(_) => None,
        }
    }

    fn ai_authority() -> AiHistoryAuthority {
        AiHistoryAuthority {
            company_enabled: true,
            item_purchased_history: true,
        }
    }

    #[tokio::test]
    async fn ai_history_requires_legal_ai_permission_not_general_read() {
        let mut ports = ports();
        let actor = actor(&["legal.read"]);
        let failure = read_auxiliary(
            &mut ports,
            &actor,
            LegalAuxiliaryRead::ai_history("matter-one", ai_authority()),
            &Fixed(0),
        )
        .await
        .unwrap_err();
        assert_eq!(business_code(&failure), Some("PERMISSION_REQUIRED"));
        assert!(ports.calls.is_empty());
    }

    #[tokio::test]
    async fn ai_history_denies_with_a_false_witness() {
        for authority in [
            Some(AiHistoryAuthority {
                company_enabled: false,
                item_purchased_history: true,
            }),
            Some(AiHistoryAuthority {
                company_enabled: true,
                item_purchased_history: false,
            }),
        ] {
            let mut ports = ports();
            let actor = actor(&["legal.read", "legal.ai"]);
            let read = LegalAuxiliaryRead::AiHistory {
                item_id: "matter-one".into(),
                authority,
            };
            let failure = read_auxiliary(&mut ports, &actor, read, &Fixed(0))
                .await
                .unwrap_err();
            assert_eq!(business_kind(&failure), Some(FailureKind::Forbidden));
            assert!(ports.calls.is_empty());
        }
    }

    #[tokio::test]
    async fn ai_history_reaches_the_port_only_with_full_authority_and_legal_ai() {
        let mut ports = ports();
        let actor = actor(&["legal.read", "legal.ai"]);
        read_auxiliary(
            &mut ports,
            &actor,
            LegalAuxiliaryRead::ai_history("matter-one", ai_authority()),
            &Fixed(0),
        )
        .await
        .unwrap();
        assert_eq!(ports.calls, vec!["ai_history"]);
        assert_eq!(ports.seen, vec!["matter-one".to_owned()]);
    }

    #[test]
    fn ai_request_path_never_supplies_authority() {
        let read = parse_auxiliary_path(&["ai".into(), "matter-one".into()], &[]).unwrap();
        assert_eq!(
            read,
            LegalAuxiliaryRead::AiHistory {
                item_id: "matter-one".into(),
                authority: None,
            }
        );
    }

    #[tokio::test]
    async fn ai_request_path_reaches_the_port_for_owner_derivation() {
        // The path form carries no witness; the owner adapter derives it in
        // its own transaction, so the read still requires legal.ai here.
        let mut ports = ports();
        let actor = actor(&["legal.read", "legal.ai"]);
        let path = parse_auxiliary_path(&["ai".into(), "matter-one".into()], &[]).unwrap();
        read_auxiliary(&mut ports, &actor, path, &Fixed(0))
            .await
            .unwrap();
        assert_eq!(ports.calls, vec!["ai_history"]);
        assert_eq!(ports.seen, vec!["matter-one".to_owned()]);
    }

    #[test]
    fn people_path_carries_the_picker_query() {
        let query = vec![
            ("purpose".into(), "reviewer".into()),
            ("itemId".into(), "matter-one".into()),
            ("search".into(), "ann".into()),
            ("role".into(), "legal_manager".into()),
            ("branchId".into(), "branch-one".into()),
            ("departmentId".into(), "dept-one".into()),
        ];
        assert_eq!(
            parse_auxiliary_path(&["people".into()], &query),
            Some(LegalAuxiliaryRead::People {
                purpose: Some("reviewer".into()),
                item_id: Some("matter-one".into()),
                search: "ann".into(),
                role: Some("legal_manager".into()),
                branch_id: Some("branch-one".into()),
                department_id: Some("dept-one".into()),
            })
        );
        assert_eq!(
            parse_auxiliary_path(&["people".into()], &[]),
            Some(LegalAuxiliaryRead::People {
                purpose: None,
                item_id: None,
                search: String::new(),
                role: None,
                branch_id: None,
                department_id: None,
            })
        );
    }

    #[tokio::test]
    async fn people_dispatch_validates_then_reaches_the_port() {
        let mut first = ports();
        let reader = actor(&["legal.read"]);
        let path = parse_auxiliary_path(&["people".into()], &[]).unwrap();
        read_auxiliary(&mut first, &reader, path, &Fixed(0))
            .await
            .unwrap();
        assert_eq!(first.calls, vec!["people"]);
        assert_eq!(first.seen, vec!["owner|||||".to_owned()]);
        let manager = actor(&["legal.manage"]);
        let mut denied = ports();
        let failure = read_auxiliary(
            &mut denied,
            &manager,
            LegalAuxiliaryRead::People {
                purpose: Some("boss".into()),
                item_id: None,
                search: String::new(),
                role: None,
                branch_id: None,
                department_id: None,
            },
            &Fixed(0),
        )
        .await
        .unwrap_err();
        assert_eq!(business_code(&failure), Some("PERMISSION_REQUIRED"));
        assert!(denied.calls.is_empty());
        let mut invalid = ports();
        let failure = read_auxiliary(
            &mut invalid,
            &reader,
            LegalAuxiliaryRead::People {
                purpose: Some("boss".into()),
                item_id: None,
                search: String::new(),
                role: None,
                branch_id: None,
                department_id: None,
            },
            &Fixed(0),
        )
        .await
        .unwrap_err();
        assert_eq!(business_code(&failure), Some("LEGAL_REQUEST_INVALID"));
        assert!(invalid.calls.is_empty());
    }

    #[test]
    fn runtime_health_path_is_the_bounded_read() {
        assert_eq!(
            parse_auxiliary_path(&["runtime-health".into()], &[]),
            Some(LegalAuxiliaryRead::RuntimeHealth)
        );
        assert_eq!(
            parse_auxiliary_path(&["runtime-health".into(), "x".into()], &[]),
            None
        );
    }

    #[tokio::test]
    async fn runtime_health_dispatch_gates_on_legal_manage_then_reaches_the_port() {
        let mut first = ports();
        let manager = actor(&["legal.manage"]);
        let path = parse_auxiliary_path(&["runtime-health".into()], &[]).unwrap();
        read_auxiliary(&mut first, &manager, path, &Fixed(1_700_000_000_000))
            .await
            .unwrap();
        assert_eq!(first.calls, vec!["runtime_health"]);
        assert_eq!(first.seen, vec!["1700000000000".to_owned()]);
        let mut denied = ports();
        let reader = actor(&["legal.read"]);
        let failure = read_auxiliary(
            &mut denied,
            &reader,
            LegalAuxiliaryRead::RuntimeHealth,
            &Fixed(0),
        )
        .await
        .unwrap_err();
        assert_eq!(business_code(&failure), Some("PERMISSION_REQUIRED"));
        assert!(denied.calls.is_empty());
    }

    #[test]
    fn release_acceptance_path_is_the_bounded_read() {
        assert_eq!(
            parse_auxiliary_path(&["release-acceptance".into()], &[]),
            Some(LegalAuxiliaryRead::ReleaseAcceptance)
        );
        assert_eq!(
            parse_auxiliary_path(&["release-acceptance".into(), "x".into()], &[]),
            None
        );
    }

    #[tokio::test]
    async fn release_acceptance_dispatch_gates_then_reaches_the_port() {
        let mut first = ports();
        let manager = actor(&["legal.manage"]);
        let path = parse_auxiliary_path(&["release-acceptance".into()], &[]).unwrap();
        read_auxiliary(&mut first, &manager, path, &Fixed(1_700_000_000_000))
            .await
            .unwrap();
        assert_eq!(first.calls, vec!["release_acceptance"]);
        assert_eq!(first.seen, vec!["1700000000000".to_owned()]);
        // organization.manage alone also admits, exactly as retained.
        let mut org = ports();
        read_auxiliary(
            &mut org,
            &actor(&["organization.manage"]),
            LegalAuxiliaryRead::ReleaseAcceptance,
            &Fixed(0),
        )
        .await
        .unwrap();
        assert_eq!(org.calls, vec!["release_acceptance"]);
        // The general Legal read permission alone never admitted this read.
        let mut denied = ports();
        let failure = read_auxiliary(
            &mut denied,
            &actor(&["legal.read"]),
            LegalAuxiliaryRead::ReleaseAcceptance,
            &Fixed(0),
        )
        .await
        .unwrap_err();
        assert_eq!(
            business_code(&failure),
            Some("RELEASE_REVIEW_AUTHORITY_REQUIRED")
        );
        assert!(denied.calls.is_empty());
        // A branch-scoped Company actor is outside the Company workspace.
        let mut scoped_actor = actor(&["legal.manage"]);
        scoped_actor.branch_id = Some(RecordId::new("branch-one").unwrap());
        let mut scoped = ports();
        let failure = read_auxiliary(
            &mut scoped,
            &scoped_actor,
            LegalAuxiliaryRead::ReleaseAcceptance,
            &Fixed(0),
        )
        .await
        .unwrap_err();
        assert_eq!(
            business_code(&failure),
            Some("RELEASE_REVIEW_AUTHORITY_REQUIRED")
        );
        assert!(scoped.calls.is_empty());
    }

    #[test]
    fn catchall_paths_parse_to_the_ported_reads() {
        let get = |path: &[&str], query: &[(&str, &str)]| {
            parse_auxiliary_path(
                &path
                    .iter()
                    .map(|value| (*value).to_owned())
                    .collect::<Vec<_>>(),
                &query
                    .iter()
                    .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
                    .collect::<Vec<_>>(),
            )
        };
        assert_eq!(
            get(&["approval", "item-one"], &[]),
            Some(LegalAuxiliaryRead::Approval {
                item_id: "item-one".into()
            })
        );
        assert_eq!(
            get(
                &["features", "item-one"],
                &[("category", "custody"), ("page", "2"), ("search", "deed")]
            ),
            Some(LegalAuxiliaryRead::FeatureDetail {
                item_id: "item-one".into(),
                category: Some("custody".into()),
                page: Some("2".into()),
                search: "deed".into(),
            })
        );
        assert_eq!(
            get(&["export", "contract"], &[]),
            Some(LegalAuxiliaryRead::RegisterExport {
                kind: "contract".into()
            })
        );
        assert_eq!(
            get(&["evidence", "item-one"], &[]),
            Some(LegalAuxiliaryRead::EvidenceBundle {
                item_id: "item-one".into()
            })
        );
        assert_eq!(
            get(&["hold-preview", "item-one"], &[]),
            Some(LegalAuxiliaryRead::HoldPreview {
                item_id: "item-one".into()
            })
        );
        assert_eq!(
            get(&["items", "item-one", "executed-copies"], &[]),
            Some(LegalAuxiliaryRead::ExecutedCopies {
                item_id: "item-one".into()
            })
        );
        assert_eq!(get(&["items", "item-one", "copies"], &[]), None);
        assert_eq!(
            get(&["features"], &[]),
            Some(LegalAuxiliaryRead::Detail {
                item_id: "features".into()
            })
        );
        assert_eq!(
            get(&["export"], &[]),
            Some(LegalAuxiliaryRead::Detail {
                item_id: "export".into()
            })
        );
    }

    #[tokio::test]
    async fn catchall_dispatch_applies_permissions_before_the_port() {
        // Register export requires legal.export, not the general read.
        let mut denied = ports();
        let failure = read_auxiliary(
            &mut denied,
            &actor(&["legal.read"]),
            LegalAuxiliaryRead::RegisterExport {
                kind: "contract".into(),
            },
            &Fixed(7),
        )
        .await
        .unwrap_err();
        assert_eq!(business_code(&failure), Some("PERMISSION_REQUIRED"));
        assert!(denied.calls.is_empty());
        // An unknown register kind never reaches the port.
        let mut invalid = ports();
        let failure = read_auxiliary(
            &mut invalid,
            &actor(&["legal.export"]),
            LegalAuxiliaryRead::RegisterExport {
                kind: "nope".into(),
            },
            &Fixed(7),
        )
        .await
        .unwrap_err();
        assert_eq!(business_code(&failure), Some("LEGAL_REQUEST_INVALID"));
        assert!(invalid.calls.is_empty());
        // Feature bounds are validated before the port.
        let mut bad_page = ports();
        let failure = read_auxiliary(
            &mut bad_page,
            &actor(&["legal.read"]),
            LegalAuxiliaryRead::FeatureDetail {
                item_id: "item-one".into(),
                category: None,
                page: Some("0".into()),
                search: String::new(),
            },
            &Fixed(7),
        )
        .await
        .unwrap_err();
        assert_eq!(business_code(&failure), Some("LEGAL_REQUEST_INVALID"));
        assert!(bad_page.calls.is_empty());
        // Valid feature, evidence, hold, approval and executed reads dispatch.
        let mut ok = ports();
        let manager = actor(&["legal.read", "legal.export", "legal.hold"]);
        for read in [
            LegalAuxiliaryRead::FeatureDetail {
                item_id: "item-one".into(),
                category: Some("custody".into()),
                page: Some("2".into()),
                search: "deed".into(),
            },
            LegalAuxiliaryRead::RegisterExport {
                kind: "contract".into(),
            },
            LegalAuxiliaryRead::EvidenceBundle {
                item_id: "item-one".into(),
            },
            LegalAuxiliaryRead::HoldPreview {
                item_id: "item-one".into(),
            },
            LegalAuxiliaryRead::Approval {
                item_id: "item-one".into(),
            },
            LegalAuxiliaryRead::ExecutedCopies {
                item_id: "item-one".into(),
            },
        ] {
            read_auxiliary(&mut ok, &manager, read, &Fixed(7))
                .await
                .unwrap();
        }
        assert_eq!(
            ok.calls,
            vec![
                "feature_detail",
                "register_export",
                "evidence_bundle",
                "hold_preview",
                "approval",
                "executed_copies"
            ]
        );
        assert_eq!(ok.seen[0], "item-one|custody|2|deed");
        assert_eq!(ok.seen[1], "contract|7");
    }
}
