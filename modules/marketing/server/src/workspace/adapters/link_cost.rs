//! Native statement-commit command for the retained campaign `link-cost`
//! command.
//!
//! Builds the exact `marketing_stmt_6` envelope the native commit port
//! executes: record `campaign-cost-{key}`, operation
//! `marketing.campaign.link-cost`, result `{id, version: 1}`. The request
//! hash is the SHA-256 of the retained TypeScript replay input
//! (`{action, campaignId, journalLineId, evidence}` in schema order), so a
//! native replay of the same key collides exactly like the TS
//! `replayCommand` digest. Session, finance authority and purchase
//! admission stay composition duties; `authority` is the caller's session
//! authority object, stored verbatim in the receipt ledger.
use crate::native::adapters::native_commit_http::NativeCommitCommand;
use crate::lead_candidates::domain::lead_candidate::{MarketingLeadActor, invalid, js_trim, source_invalid};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError, FailureKind, TimestampMillis};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::PgConnection;

/// Owner statement kind for the campaign-cost insert (7 binds).
pub const LINK_COST_KIND: &str = "marketing_stmt_6";
/// Workflow operation recorded on the command receipt.
pub const LINK_COST_OPERATION: &str = "marketing.campaign.link-cost";

/// Normalized link-cost facts (`parse_link_cost` output) plus the resolved
/// Company and reviewer. Evidence is trimmed here as in the TS schema.
pub struct CampaignCostLink<'a> {
    pub company_id: &'a str,
    pub reviewer_id: &'a str,
    pub campaign_id: &'a str,
    pub journal_line_id: &'a str,
    pub evidence: &'a str,
    pub command_key: &'a str,
}

fn request_hash(campaign_id: &str, journal_line_id: &str, evidence: &str) -> String {
    let quoted = |value: &str| serde_json::to_string(value).unwrap_or_default();
    let input = format!(
        "{{\"action\":\"link-cost\",\"campaignId\":{},\"journalLineId\":{},\"evidence\":{}}}",
        quoted(campaign_id),
        quoted(journal_line_id),
        quoted(evidence),
    );
    let mut hasher = Sha256::new();
    hasher.update(input.as_bytes());
    hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Build the admitted commit command for one link-cost. `authority` must be
/// the caller's session authority JSON object.
pub fn campaign_cost_link_command(
    link: &CampaignCostLink<'_>,
    now: i64,
    authority: Value,
) -> NativeCommitCommand {
    let evidence = js_trim(link.evidence);
    let id = format!("campaign-cost-{}", link.command_key);
    NativeCommitCommand {
        kind: LINK_COST_KIND.to_owned(),
        values: vec![
            json!(id),
            json!(link.company_id),
            json!(link.campaign_id),
            json!(link.journal_line_id),
            json!(evidence),
            json!(link.reviewer_id),
            json!(now),
        ],
        now,
        operation: LINK_COST_OPERATION.to_owned(),
        record_id: id.clone(),
        request_hash: request_hash(link.campaign_id, link.journal_line_id, evidence),
        result: json!({"id": id, "version": 1}),
        authority,
        statements: Vec::new(),
    }
}

fn finance_guard_unbound() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "MARKETING_FINANCE_LINK_GUARD_UNBOUND",
        "The Finance campaign-cost guard is not mounted for this workspace.",
    )
}

fn cost_link_commit_unbound() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "MARKETING_COST_LINK_COMMIT_UNBOUND",
        "The Marketing campaign-cost commit port is not mounted for this workspace.",
    )
}

fn campaign_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "MARKETING_CAMPAIGN_NOT_FOUND",
        "The Marketing campaign is not in this workspace.",
    )
}

fn finance_guard_failed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "MARKETING_FINANCE_LINK_GUARD_FAILED",
        "The Finance journal line is not a posted expense in this workspace.",
    )
}

/// ROI-valid posted-expense condition, matching the engagement ROI
/// readback (`feature_engagement.rs`) and the finance marketing
/// obligations reader (`native_finance_read_sql.rs`): the journal's
/// chart must exist for the journal's Company, the journal must be
/// posted, balanced with at least two lines, not a `book_projection`
/// or a book-projection secondary, every line's account must belong
/// to the journal's Company and chart, any primary book posting must
/// be fully valid, the currency must be ROI-valid, and the linked
/// line must be a debit excess on an expense account of the
/// journal's Company and chart. Binds: `$1` journal line id,
/// `$2` Company id.
pub const FINANCE_LINK_GUARD_SQL: &str = "SELECT EXISTS(SELECT 1 FROM finance_journal_lines l JOIN finance_journals j ON j.id=l.journal_id JOIN finance_charts chart ON chart.id=j.chart_id AND chart.company_id=j.company_id JOIN finance_accounts acc ON acc.id=l.account_id AND acc.company_id=j.company_id AND acc.chart_id=j.chart_id WHERE l.id=$1 AND j.company_id=$2 AND j.status='posted' AND j.source_type<>'book_projection' AND j.currency ~ '^[A-Za-z]{1,8}$' AND acc.category='expense' AND l.debit_minor>l.credit_minor AND (SELECT count(*) FROM finance_journal_lines line WHERE line.journal_id=j.id)>=2 AND (SELECT sum(line.debit_minor-line.credit_minor) FROM finance_journal_lines line WHERE line.journal_id=j.id)=0 AND NOT EXISTS(SELECT 1 FROM finance_journal_lines line LEFT JOIN finance_accounts account ON account.id=line.account_id AND account.company_id=j.company_id AND account.chart_id=j.chart_id WHERE line.journal_id=j.id AND account.id IS NULL) AND NOT EXISTS(SELECT 1 FROM finance_book_postings secondary WHERE secondary.secondary_journal_id=j.id) AND NOT EXISTS(SELECT 1 FROM finance_book_postings book LEFT JOIN finance_journals secondary ON secondary.id=book.secondary_journal_id LEFT JOIN finance_book_rules rule ON rule.id=book.rule_id WHERE book.primary_journal_id=j.id AND (book.company_id<>j.company_id OR secondary.company_id IS DISTINCT FROM j.company_id OR secondary.status IS DISTINCT FROM 'posted' OR rule.company_id IS DISTINCT FROM j.company_id OR rule.status IS DISTINCT FROM 'approved' OR rule.reviewed_by IS NULL OR rule.reviewed_by=rule.prepared_by OR rule.primary_chart_id<>j.chart_id OR rule.secondary_chart_id<>secondary.chart_id OR secondary.currency<>j.currency OR secondary.source_type<>'book_projection' OR secondary.source_id<>j.id OR (SELECT count(*) FROM finance_journal_lines line WHERE line.journal_id=secondary.id)<>(SELECT count(*) FROM finance_journal_lines line WHERE line.journal_id=j.id) OR EXISTS(SELECT 1 FROM finance_journal_lines original LEFT JOIN finance_book_account_mappings mapping ON mapping.rule_id=rule.id AND mapping.primary_account_id=original.account_id LEFT JOIN finance_journal_lines projected ON projected.journal_id=secondary.id AND projected.ordinal=original.ordinal LEFT JOIN finance_accounts account ON account.id=projected.account_id AND account.company_id=j.company_id AND account.chart_id=secondary.chart_id WHERE original.journal_id=j.id AND (mapping.secondary_account_id IS NULL OR projected.id IS NULL OR projected.account_id<>mapping.secondary_account_id OR account.id IS NULL OR (projected.debit_minor,projected.credit_minor,projected.base_debit_minor,projected.base_credit_minor) IS DISTINCT FROM (original.debit_minor,original.credit_minor,original.base_debit_minor,original.base_credit_minor))))))";

/// Exact-replay receipt condition for one link-cost command: same
/// key, operation, record, request hash, actor and Company. Binds:
/// `$1` command key, `$2` operation, `$3` record id, `$4` request
/// hash, `$5` actor id, `$6` Company id.
pub const LINK_COST_REPLAY_SQL: &str = "SELECT EXISTS(SELECT 1 FROM command_receipts receipt WHERE receipt.command_id=$1 AND receipt.operation=$2 AND receipt.record_id=$3 AND receipt.request_hash=$4 AND receipt.actor_id=$5 AND receipt.authority_json::jsonb->>'companyId'=$6)";

/// Finance expense guard for one cost link (the retained
/// `prepareMarketingExpenseGuard`): the journal line must exist as a
/// posted finance expense in this Company. The owner-local
/// [`PgMarketingFinanceLinkGuard`] runs the condition on the caller's
/// connection; the default fails closed.
pub trait MarketingFinanceLinkGuard: Send + Sync {
    fn guard_link_cost<'a>(
        &'a self,
        c: &'a mut PgConnection,
        company_id: &'a str,
        campaign_id: &'a str,
        journal_line_id: &'a str,
        key: &'a str,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        let _ = (c, company_id, campaign_id, journal_line_id, key);
        Box::pin(async { Err(finance_guard_unbound().into()) })
    }
}

/// Fail-closed default finance guard.
#[derive(Clone, Copy, Debug, Default)]
pub struct UnboundMarketingFinanceLinkGuard;

impl MarketingFinanceLinkGuard for UnboundMarketingFinanceLinkGuard {}

/// Owner-local finance guard: runs [`FINANCE_LINK_GUARD_SQL`] on the
/// caller's connection and fails the link unless the journal line is
/// an ROI-valid posted expense in this Company. `campaign_id`/`key`
/// are port parity only — the guard binds `[lineId, companyId]`
/// (campaign-exists is asserted separately by
/// [`link_campaign_cost_on_connection`]).
#[derive(Clone, Copy, Debug, Default)]
pub struct PgMarketingFinanceLinkGuard;

impl MarketingFinanceLinkGuard for PgMarketingFinanceLinkGuard {
    fn guard_link_cost<'a>(
        &'a self,
        c: &'a mut PgConnection,
        company_id: &'a str,
        _campaign_id: &'a str,
        journal_line_id: &'a str,
        _key: &'a str,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            let ok: bool = sqlx::query_scalar(FINANCE_LINK_GUARD_SQL)
                .bind(journal_line_id)
                .bind(company_id)
                .fetch_one(&mut *c)
                .await?;
            if ok {
                Ok(())
            } else {
                Err(finance_guard_failed().into())
            }
        })
    }
}

/// On-connection executor for the admitted `marketing_stmt_6` commit
/// (statement family plus receipt/audit/outbox ledger on the
/// caller's connection, mirroring the removed
/// `execute_commit_on_connection` shape). Composition binds the
/// native-commit backend internals; the default fails closed.
pub trait MarketingCostLinkCommitPort: Send + Sync {
    #[allow(clippy::too_many_arguments)]
    fn commit_cost_link<'a>(
        &'a self,
        c: &'a mut PgConnection,
        command: &'a NativeCommitCommand,
        key: &'a str,
        user_id: &'a str,
        assignment_id: &'a str,
        company_id: &'a str,
        now: i64,
    ) -> PgWorkFuture<'a, Value, BusinessError> {
        let _ = (c, command, key, user_id, assignment_id, company_id, now);
        Box::pin(async { Err(cost_link_commit_unbound().into()) })
    }
}

/// Fail-closed default cost-link commit port.
#[derive(Clone, Copy, Debug, Default)]
pub struct UnboundMarketingCostLinkCommitPort;

impl MarketingCostLinkCommitPort for UnboundMarketingCostLinkCommitPort {}

/// Validate the actor and link facts, then build the admitted
/// commit envelope. Mirrors the retained route: `records.write` plus
/// `finance.read` authority, a Company-scoped campaign, and the
/// bounded identifiers/evidence the router already parsed.
pub fn link_campaign_cost_command(
    actor: &MarketingLeadActor,
    link: &CampaignCostLink<'_>,
    now: TimestampMillis,
    authority: Value,
) -> Result<NativeCommitCommand, BusinessError> {
    actor.require_write(now)?;
    if !actor
        .permissions
        .iter()
        .any(|value| value == "finance.read")
    {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "MARKETING_FINANCE_PERMISSION_REQUIRED",
            "Your selected role does not grant Marketing finance access.",
        ));
    }
    let evidence = js_trim(link.evidence);
    if link.company_id != actor.company_id {
        return Err(source_invalid());
    }
    if link.campaign_id.is_empty()
        || link.journal_line_id.is_empty()
        || link.command_key.is_empty()
        || !(3..=2000).contains(&evidence.chars().count())
        || evidence.contains('\0')
    {
        return Err(invalid(
            "MARKETING_COMMAND_REQUEST_INVALID",
            "Use one bounded Marketing command.",
        ));
    }
    Ok(campaign_cost_link_command(link, now.get(), authority))
}

/// Link one campaign cost on the caller's connection: owner
/// campaign-exists assertion, the Finance guard port, then the
/// statement-commit port. Returns the receipt `{id, version}`.
/// An exact replay (same key, operation, record, request hash,
/// actor and Company, after the command's permission checks) skips
/// the campaign and Finance guards — journal or book drift after
/// the original link must not break idempotent replay — and still
/// goes through the commit port, which re-validates the stored
/// receipt under its advisory lock before returning it.
#[allow(clippy::too_many_arguments)]
pub async fn link_campaign_cost_on_connection<
    G: MarketingFinanceLinkGuard + ?Sized,
    C: MarketingCostLinkCommitPort + ?Sized,
>(
    actor: &MarketingLeadActor,
    link: &CampaignCostLink<'_>,
    guard: &G,
    commit: &C,
    c: &mut PgConnection,
    now: TimestampMillis,
    authority: Value,
) -> Result<Value, PgTransactionError<BusinessError>> {
    let command = link_campaign_cost_command(actor, link, now, authority)?;
    let replayed: bool = sqlx::query_scalar(LINK_COST_REPLAY_SQL)
        .bind(link.command_key)
        .bind(LINK_COST_OPERATION)
        .bind(&command.record_id)
        .bind(&command.request_hash)
        .bind(&actor.user_id)
        .bind(&actor.company_id)
        .fetch_one(&mut *c)
        .await?;
    if !replayed {
        let exists: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM marketing_campaigns WHERE id=$1 AND company_id=$2)",
        )
        .bind(link.campaign_id)
        .bind(&actor.company_id)
        .fetch_one(&mut *c)
        .await?;
        if !exists {
            return Err(campaign_not_found().into());
        }
        guard
            .guard_link_cost(
                c,
                &actor.company_id,
                link.campaign_id,
                link.journal_line_id,
                link.command_key,
            )
            .await?;
    }
    commit
        .commit_cost_link(
            c,
            &command,
            link.command_key,
            &actor.user_id,
            &actor.assignment_id,
            &actor.company_id,
            now.get(),
        )
        .await?;
    Ok(command.result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native::adapters::native_commit_http::admit;

    fn link() -> CampaignCostLink<'static> {
        CampaignCostLink {
            company_id: "company",
            reviewer_id: "reviewer",
            campaign_id: "campaign-autumn",
            journal_line_id: "journal-1",
            evidence: "  Finance evidence  ",
            command_key: "link-key-1",
        }
    }

    #[test]
    fn builds_the_admitted_cost_link_envelope() {
        let command = campaign_cost_link_command(&link(), 42, json!({"companyId": "company"}));
        assert_eq!(command.kind, "marketing_stmt_6");
        assert_eq!(command.operation, "marketing.campaign.link-cost");
        assert_eq!(command.record_id, "campaign-cost-link-key-1");
        assert_eq!(command.now, 42);
        assert_eq!(
            command.values,
            vec![
                json!("campaign-cost-link-key-1"),
                json!("company"),
                json!("campaign-autumn"),
                json!("journal-1"),
                json!("Finance evidence"),
                json!("reviewer"),
                json!(42),
            ]
        );
        assert_eq!(
            command.result,
            json!({"id": "campaign-cost-link-key-1", "version": 1})
        );
        assert!(admit(&command).is_ok());
    }

    #[test]
    fn hash_is_sha256_of_the_ts_replay_input_and_stable_per_facts() {
        let first = campaign_cost_link_command(&link(), 42, json!({}));
        let replayed = campaign_cost_link_command(&link(), 99, json!({}));
        assert_eq!(first.request_hash, replayed.request_hash);
        assert_eq!(first.request_hash.len(), 64);
        let mut hasher = Sha256::new();
        hasher.update(
            br#"{"action":"link-cost","campaignId":"campaign-autumn","journalLineId":"journal-1","evidence":"Finance evidence"}"#,
        );
        let expected: String = hasher
            .finalize()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        assert_eq!(first.request_hash, expected);

        let mut other = link();
        other.evidence = "Different evidence";
        assert_ne!(
            campaign_cost_link_command(&other, 42, json!({})).request_hash,
            first.request_hash
        );
    }

    fn actor(permissions: &[&str], company_id: &str) -> MarketingLeadActor {
        MarketingLeadActor {
            user_id: "reviewer".into(),
            company_id: company_id.into(),
            branch_id: None,
            department_id: None,
            assignment_id: "assignment-1".into(),
            role: None,
            authority_revision: None,
            assignment_version: None,
            permissions: permissions.iter().map(|value| value.to_string()).collect(),
            modules: vec!["marketing".into()],
            expires_at: 10_000,
        }
    }

    #[test]
    fn command_requires_write_and_finance_read() {
        let now = TimestampMillis::new(42);
        let ok = actor(&["records.write", "finance.read"], "company");
        let command = link_campaign_cost_command(&ok, &link(), now, json!({})).unwrap();
        assert_eq!(command.record_id, "campaign-cost-link-key-1");
        assert!(admit(&command).is_ok());

        let no_finance = actor(&["records.write"], "company");
        let error = link_campaign_cost_command(&no_finance, &link(), now, json!({})).unwrap_err();
        assert_eq!(error.code, "MARKETING_FINANCE_PERMISSION_REQUIRED");
        assert!(matches!(error.kind, FailureKind::Forbidden));

        let no_write = actor(&["finance.read"], "company");
        let error = link_campaign_cost_command(&no_write, &link(), now, json!({})).unwrap_err();
        assert_eq!(error.code, "MARKETING_RECORD_WRITE_REQUIRED");
    }

    #[test]
    fn command_rejects_wrong_company_and_short_evidence() {
        let now = TimestampMillis::new(42);
        let owner = actor(&["records.write", "finance.read"], "other-company");
        let error = link_campaign_cost_command(&owner, &link(), now, json!({})).unwrap_err();
        assert_eq!(error.code, "MARKETING_SOURCE_INVALID");

        let owner = actor(&["records.write", "finance.read"], "company");
        let mut short = link();
        short.evidence = "no";
        let error = link_campaign_cost_command(&owner, &short, now, json!({})).unwrap_err();
        assert_eq!(error.code, "MARKETING_COMMAND_REQUEST_INVALID");
    }

    #[test]
    fn unbound_ports_fail_closed_with_distinct_codes() {
        assert_eq!(
            finance_guard_unbound().code,
            "MARKETING_FINANCE_LINK_GUARD_UNBOUND"
        );
        assert!(matches!(
            finance_guard_unbound().kind,
            FailureKind::Unavailable
        ));
        assert_eq!(
            cost_link_commit_unbound().code,
            "MARKETING_COST_LINK_COMMIT_UNBOUND"
        );
        assert_eq!(campaign_not_found().code, "MARKETING_CAMPAIGN_NOT_FOUND");
        let _ = UnboundMarketingFinanceLinkGuard;
        let _ = UnboundMarketingCostLinkCommitPort;
    }

    #[test]
    fn finance_guard_sql_is_the_roi_valid_posted_expense_condition() {
        for fragment in [
            "l.id=$1",
            "j.company_id=$2",
            "JOIN finance_charts chart ON chart.id=j.chart_id AND chart.company_id=j.company_id",
            "acc.company_id=j.company_id AND acc.chart_id=j.chart_id",
            "j.status='posted'",
            "j.source_type<>'book_projection'",
            "j.currency ~ '^[A-Za-z]{1,8}$'",
            "acc.category='expense'",
            "l.debit_minor>l.credit_minor",
            "(SELECT count(*) FROM finance_journal_lines line WHERE line.journal_id=j.id)>=2",
            "(SELECT sum(line.debit_minor-line.credit_minor) FROM finance_journal_lines line WHERE line.journal_id=j.id)=0",
            "account.company_id=j.company_id AND account.chart_id=j.chart_id WHERE line.journal_id=j.id AND account.id IS NULL",
            "finance_book_postings secondary WHERE secondary.secondary_journal_id=j.id",
            "secondary.source_type<>'book_projection'",
            "secondary.source_id<>j.id",
        ] {
            assert!(
                FINANCE_LINK_GUARD_SQL.contains(fragment),
                "missing {fragment} in {FINANCE_LINK_GUARD_SQL}"
            );
        }
        assert_eq!(
            finance_guard_failed().code,
            "MARKETING_FINANCE_LINK_GUARD_FAILED"
        );
        assert!(matches!(finance_guard_failed().kind, FailureKind::Conflict));
        let _ = PgMarketingFinanceLinkGuard;
    }

    #[test]
    fn replay_sql_requires_the_exact_stored_receipt() {
        for fragment in [
            "receipt.command_id=$1",
            "receipt.operation=$2",
            "receipt.record_id=$3",
            "receipt.request_hash=$4",
            "receipt.actor_id=$5",
            "receipt.authority_json::jsonb->>'companyId'=$6",
        ] {
            assert!(
                LINK_COST_REPLAY_SQL.contains(fragment),
                "missing {fragment} in {LINK_COST_REPLAY_SQL}"
            );
        }
    }
}
