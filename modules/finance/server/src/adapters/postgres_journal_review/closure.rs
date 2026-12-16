//! Query only facts used by this exact source/ancestry and its candidate books.
//! Broad utility locks remain in image.rs, including all absence predicates.
use super::image::{ImageBudget, rows, text};
use super::*;
use std::collections::BTreeSet;

pub(super) struct Sources<'a> {
    pub ids: &'a [String],
    pub command: &'a JournalReviewCommand,
    pub chain: &'a [Value],
    pub journals: &'a [Value],
    pub lines: &'a [Value],
    pub money: &'a [Value],
    pub books: &'a [Value],
}
const FILTERS: &str = "WITH filters AS(SELECT split_part(value,':',1) kind,substr(value,strpos(value,':')+1) value FROM unnest($3::text[]) input(value))";
fn add(filters: &mut BTreeSet<String>, kind: &str, value: &str) {
    filters.insert(format!("{kind}:{value}"));
}
async fn query(
    c: &mut PgConnection,
    company: &CompanyId,
    source: &Sources<'_>,
    filters: &BTreeSet<String>,
    sql: &str,
    budget: &mut ImageBudget,
) -> Result<Vec<Value>, Error> {
    rows(
        c,
        &format!("{FILTERS} {sql}"),
        company,
        source.ids,
        &filters.iter().cloned().collect::<Vec<_>>(),
        budget,
    )
    .await
}
fn initial_filters(source: &Sources<'_>) -> Result<BTreeSet<String>, Error> {
    let ancestors: BTreeSet<_> = source
        .chain
        .iter()
        .map(|r| text(r, "id"))
        .collect::<Result<_, _>>()?;
    let mut filters = BTreeSet::new();
    for header in source
        .journals
        .iter()
        .filter(|h| h["id"].as_str().is_some_and(|id| ancestors.contains(id)))
    {
        let chart = text(header, "chart_id")?;
        add(&mut filters, "primary-chart", chart);
        add(&mut filters, "chart", chart);
        add(&mut filters, "period", text(header, "period_id")?);
        add(&mut filters, "date", text(header, "entry_date")?);
        add(&mut filters, "currency", text(header, "currency")?);
    }
    if let JournalReviewInput::Reverse {
        period_id,
        entry_date,
        ..
    } = &source.command.input
    {
        add(&mut filters, "period", period_id);
        add(&mut filters, "date", entry_date);
    }
    for line in source.lines.iter().filter(|l| {
        l["journal_id"]
            .as_str()
            .is_some_and(|id| ancestors.contains(id))
    }) {
        let account = text(line, "account_id")?;
        add(&mut filters, "source-account", account);
        add(&mut filters, "account", account);
    }
    for row in source.money.iter().filter(|m| {
        m["source_id"]
            .as_str()
            .is_some_and(|id| ancestors.contains(id))
    }) {
        if let Some(id) = row["fx_rate_id"].as_str() {
            add(&mut filters, "rate", id);
        }
    }
    for row in source.books.iter().filter(|b| {
        b["primary_journal_id"]
            .as_str()
            .is_some_and(|id| ancestors.contains(id))
    }) {
        add(&mut filters, "retained-rule", text(row, "rule_id")?);
    }
    Ok(filters)
}
fn add_rule_filters(filters: &mut BTreeSet<String>, rules: &[Value]) -> Result<(), Error> {
    for rule in rules {
        add(filters, "rule", text(rule, "id")?);
        add(filters, "chart", text(rule, "primary_chart_id")?);
        add(filters, "chart", text(rule, "secondary_chart_id")?);
    }
    Ok(())
}
fn add_mapping_filters(filters: &mut BTreeSet<String>, mappings: &[Value]) -> Result<(), Error> {
    for mapping in mappings {
        add(filters, "account", text(mapping, "primary_account_id")?);
        add(filters, "account", text(mapping, "secondary_account_id")?);
    }
    Ok(())
}
fn add_dimension_filters(
    filters: &mut BTreeSet<String>,
    dimensions: &[Value],
) -> Result<(), Error> {
    for dimension in dimensions {
        add(filters, "dimension", text(dimension, "id")?);
    }
    Ok(())
}
pub(super) async fn configurations(
    c: &mut PgConnection,
    company: &CompanyId,
    source: Sources<'_>,
    budget: &mut ImageBudget,
) -> Result<Vec<(String, Vec<Value>)>, Error> {
    let mut filters = initial_filters(&source)?;
    let mut output = Vec::new();
    output.push(("periods".into(),query(c,company,&source,&filters,"SELECT to_jsonb(p)::text FROM finance_periods p WHERE p.company_id=$1 AND (p.id IN(SELECT value FROM filters WHERE kind='period') OR EXISTS(SELECT 1 FROM filters d WHERE d.kind='date' AND d.value BETWEEN p.start_date AND p.end_date)) ORDER BY p.id LIMIT 20001",budget).await?));
    // Earliest starts and secondary ownership are predicate facts, not reasons
    // to load arbitrary historical rule bodies. Effective/actually retained
    // rules below keep their complete immutable row images.
    output.push(("bookStarts".into(),query(c,company,&source,&filters,"SELECT jsonb_build_object('primary_chart_id',r.primary_chart_id,'secondary_chart_id',r.secondary_chart_id,'first_date',min(r.effective_date))::text FROM finance_book_rules r WHERE r.company_id=$1 AND r.status='approved' AND r.primary_chart_id IN(SELECT value FROM filters WHERE kind='primary-chart') GROUP BY r.primary_chart_id,r.secondary_chart_id ORDER BY r.primary_chart_id,r.secondary_chart_id LIMIT 20001",budget).await?));
    output.push(("secondaryOwners".into(),query(c,company,&source,&filters,"SELECT jsonb_build_object('secondary_chart_id',r.secondary_chart_id)::text FROM finance_book_rules r WHERE r.company_id=$1 AND r.status='approved' AND r.secondary_chart_id IN(SELECT value FROM filters WHERE kind='primary-chart') GROUP BY r.secondary_chart_id ORDER BY r.secondary_chart_id LIMIT 20001",budget).await?));
    let rules=query(c,company,&source,&filters,"SELECT to_jsonb(r)::text FROM finance_book_rules r WHERE r.company_id=$1 AND (r.id IN(SELECT value FROM filters WHERE kind='retained-rule') OR (r.status='approved' AND r.primary_chart_id IN(SELECT value FROM filters WHERE kind='primary-chart') AND EXISTS(SELECT 1 FROM filters d WHERE d.kind='date' AND r.effective_date=(SELECT max(candidate.effective_date) FROM finance_book_rules candidate WHERE candidate.company_id=$1 AND candidate.status='approved' AND candidate.primary_chart_id=r.primary_chart_id AND candidate.secondary_chart_id=r.secondary_chart_id AND candidate.effective_date<=d.value)))) ORDER BY r.id LIMIT 20001",budget).await?;
    add_rule_filters(&mut filters, &rules)?;
    output.push(("rules".into(), rules));
    let mappings=query(c,company,&source,&filters,"SELECT to_jsonb(m)::text FROM finance_book_account_mappings m JOIN finance_book_rules r ON r.id=m.rule_id WHERE r.company_id=$1 AND m.rule_id IN(SELECT value FROM filters WHERE kind='rule') AND m.primary_account_id IN(SELECT value FROM filters WHERE kind='source-account') ORDER BY m.rule_id,m.primary_account_id LIMIT 20001",budget).await?;
    add_mapping_filters(&mut filters, &mappings)?;
    output.push(("mappings".into(), mappings));
    output.push(("charts".into(),query(c,company,&source,&filters,"SELECT to_jsonb(p)::text FROM finance_charts p WHERE p.company_id=$1 AND p.id IN(SELECT value FROM filters WHERE kind='chart') ORDER BY p.id LIMIT 20001",budget).await?));
    output.push(("accounts".into(),query(c,company,&source,&filters,"SELECT to_jsonb(p)::text FROM finance_accounts p WHERE p.company_id=$1 AND p.id IN(SELECT value FROM filters WHERE kind='account') ORDER BY p.id LIMIT 20001",budget).await?));
    let dimensions=query(c,company,&source,&filters,"SELECT to_jsonb(d)::text FROM finance_dimension_definitions d WHERE d.company_id=$1 AND ((d.status='active' AND d.required=1) OR EXISTS(SELECT 1 FROM finance_journal_lines l WHERE l.journal_id=ANY($2) AND jsonb_typeof(l.dimension_json::jsonb)='object' AND l.dimension_json::jsonb ? d.code)) ORDER BY d.id LIMIT 20001",budget).await?;
    add_dimension_filters(&mut filters, &dimensions)?;
    output.push(("dimensions".into(), dimensions));
    output.push(("dimensionValues".into(),query(c,company,&source,&filters,"SELECT to_jsonb(v)::text FROM finance_dimension_values v JOIN finance_dimension_definitions d ON d.id=v.dimension_id AND d.company_id=v.company_id WHERE v.company_id=$1 AND d.id IN(SELECT value FROM filters WHERE kind='dimension') AND EXISTS(SELECT 1 FROM finance_journal_lines l WHERE l.journal_id=ANY($2) AND jsonb_typeof(l.dimension_json::jsonb)='object' AND l.dimension_json::jsonb->>d.code=v.code) ORDER BY v.id LIMIT 20001",budget).await?));
    // Keep every ID tie in the selected date/confirmation group so the proven
    // native en-US collator, rather than PostgreSQL collation, breaks that tie.
    output.push(("rates".into(),query(c,company,&source,&filters,"SELECT (to_jsonb(r)||jsonb_build_object('currency_per_usd',r.currency_per_usd::text))::text FROM company_fx_rates r WHERE r.company_id=$1 AND (r.id IN(SELECT value FROM filters WHERE kind='rate') OR EXISTS(SELECT 1 FROM filters currency CROSS JOIN filters day WHERE currency.kind='currency' AND day.kind='date' AND r.currency=currency.value AND ((r.effective_date::text=(SELECT max(p.effective_date)::text FROM company_fx_rates p WHERE p.company_id=$1 AND p.currency=r.currency AND p.effective_date::text<=day.value) AND r.confirmed_at=(SELECT max(p.confirmed_at) FROM company_fx_rates p WHERE p.company_id=$1 AND p.currency=r.currency AND p.effective_date=r.effective_date)) OR (NOT EXISTS(SELECT 1 FROM company_fx_rates p WHERE p.company_id=$1 AND p.currency=r.currency AND p.effective_date::text<=day.value) AND r.confirmed_at=(SELECT max(p.confirmed_at) FROM company_fx_rates p WHERE p.company_id=$1 AND p.currency=r.currency))))) ORDER BY r.id LIMIT 20001",budget).await?));
    output.push(("scales".into(),query(c,company,&source,&filters,"SELECT to_jsonb(p)::text FROM company_currency_scales p WHERE p.company_id=$1 AND p.currency IN(SELECT value FROM filters WHERE kind='currency') ORDER BY p.currency LIMIT 20001",budget).await?));
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_shared_server::public::{CommandKey, RecordId};
    use serde_json::json;

    fn assert_changed(error: Error) {
        let PgTransactionError::Business(error) = error else {
            panic!("expected business error");
        };
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(error.code, "JOURNAL_REVIEW_SOURCE_CHANGED");
        assert_eq!(
            error.message,
            "The protected journal, period, accounts or retained ledger changed."
        );
    }
    fn post_command() -> JournalReviewCommand {
        JournalReviewCommand {
            key: CommandKey::new("closure-key-1").unwrap(),
            journal_id: RecordId::new("journal-1").unwrap(),
            input: JournalReviewInput::Post {
                expected_version: 1,
            },
        }
    }
    fn reverse_command(memo: Option<&str>) -> JournalReviewCommand {
        JournalReviewCommand {
            key: CommandKey::new("closure-key-1").unwrap(),
            journal_id: RecordId::new("journal-1").unwrap(),
            input: JournalReviewInput::Reverse {
                period_id: "period-2".into(),
                entry_date: "2026-02-01".into(),
                memo: memo.map(str::to_owned),
            },
        }
    }
    fn sources<'a>(
        command: &'a JournalReviewCommand,
        chain: &'a [Value],
        journals: &'a [Value],
        lines: &'a [Value],
        money: &'a [Value],
        books: &'a [Value],
    ) -> Sources<'a> {
        Sources {
            ids: &[],
            command,
            chain,
            journals,
            lines,
            money,
            books,
        }
    }
    fn expected(values: &[&str]) -> BTreeSet<String> {
        values.iter().map(|value| (*value).to_owned()).collect()
    }
    fn journal(id: &str) -> Value {
        json!({
            "id": id, "chart_id": "chart-1", "period_id": "period-1",
            "entry_date": "2026-01-01", "currency": "THB"
        })
    }

    #[test]
    fn closure_initial_filters_post_exact_ancestor_closure() {
        let command = post_command();
        let chain = vec![json!({"id": "journal-1"}), json!({"id": "ancestor-1"})];
        let journals = vec![
            journal("journal-1"),
            json!({
                "id": "ancestor-1", "chart_id": "chart-1", "period_id": "period-1",
                "entry_date": "2025-12-01", "currency": "THB"
            }),
            json!({
                "id": "other-1", "chart_id": "chart-9", "period_id": "period-9",
                "entry_date": "2024-01-01", "currency": "USD"
            }),
        ];
        let lines = vec![
            json!({"journal_id": "journal-1", "account_id": "acc-1"}),
            json!({"journal_id": "ancestor-1", "account_id": "acc-2"}),
            json!({"journal_id": "ancestor-1", "account_id": "acc-1"}),
            json!({"journal_id": "other-1", "account_id": "acc-9"}),
            json!({"account_id": "acc-8"}),
        ];
        let money = vec![
            json!({"source_id": "journal-1", "fx_rate_id": "rate-1"}),
            json!({"source_id": "ancestor-1", "fx_rate_id": null}),
            json!({"source_id": "other-1", "fx_rate_id": "rate-9"}),
        ];
        let books = vec![
            json!({"primary_journal_id": "journal-1", "rule_id": "rule-1"}),
            json!({"primary_journal_id": "other-1", "rule_id": "rule-9"}),
        ];
        let source = sources(&command, &chain, &journals, &lines, &money, &books);
        assert_eq!(
            initial_filters(&source).unwrap(),
            expected(&[
                "primary-chart:chart-1",
                "chart:chart-1",
                "period:period-1",
                "date:2026-01-01",
                "date:2025-12-01",
                "currency:THB",
                "source-account:acc-1",
                "account:acc-1",
                "source-account:acc-2",
                "account:acc-2",
                "rate:rate-1",
                "retained-rule:rule-1",
            ])
        );
    }

    #[test]
    fn closure_initial_filters_reverse_adds_command_period_and_date() {
        let plain = reverse_command(None);
        let memod = reverse_command(Some("Reversal memo"));
        let chain = vec![json!({"id": "journal-1"})];
        let journals = vec![journal("journal-1")];
        let want = expected(&[
            "primary-chart:chart-1",
            "chart:chart-1",
            "period:period-1",
            "date:2026-01-01",
            "currency:THB",
            "period:period-2",
            "date:2026-02-01",
        ]);
        for command in [&plain, &memod] {
            let source = sources(command, &chain, &journals, &[], &[], &[]);
            assert_eq!(initial_filters(&source).unwrap(), want);
        }
    }
    #[test]
    fn closure_initial_filters_skip_unmatched_and_malformed_match_keys() {
        // Captured rows are to_jsonb TEXT columns, so fx_rate_id is string or
        // null in production. Non-string JSON here pins only the predicate
        // short-circuit: unmatched rows contribute nothing and unmatched
        // fields are never read. Downstream optional_text stays fail-closed.
        let command = post_command();
        let chain = vec![json!({"id": "journal-1"})];
        let journals = vec![
            journal("journal-1"),
            json!({"id": 7}),
            json!({"chart_id": "chart-9"}),
            json!({"id": "other-1", "chart_id": 9}),
        ];
        let lines = vec![
            json!({"journal_id": "journal-1", "account_id": "acc-1"}),
            json!({"journal_id": null, "account_id": 9}),
            json!({"account_id": "acc-9"}),
            json!({"journal_id": "other-1", "account_id": 9}),
        ];
        let money = vec![
            json!({"source_id": "journal-1", "fx_rate_id": "rate-1"}),
            json!({"source_id": "journal-1", "fx_rate_id": null}),
            json!({"source_id": "journal-1", "fx_rate_id": 9}),
            json!({"source_id": "other-1", "fx_rate_id": "rate-9"}),
        ];
        let books = vec![
            json!({"primary_journal_id": "journal-1", "rule_id": "rule-1"}),
            json!({"primary_journal_id": true}),
            json!({"primary_journal_id": "other-1", "rule_id": 9}),
        ];
        let source = sources(&command, &chain, &journals, &lines, &money, &books);
        assert_eq!(
            initial_filters(&source).unwrap(),
            expected(&[
                "primary-chart:chart-1",
                "chart:chart-1",
                "period:period-1",
                "date:2026-01-01",
                "currency:THB",
                "source-account:acc-1",
                "account:acc-1",
                "rate:rate-1",
                "retained-rule:rule-1",
            ])
        );
    }

    #[test]
    fn closure_initial_filters_reject_malformed_ancestor_rows() {
        let command = post_command();
        for chain in [vec![json!({"id": 7})], vec![json!({})]] {
            let source = sources(&command, &chain, &[], &[], &[], &[]);
            assert_changed(initial_filters(&source).unwrap_err());
        }
        let chain = vec![json!({"id": "journal-1"})];
        for header in [
            json!({"id": "journal-1", "period_id": "period-1", "entry_date": "2026-01-01", "currency": "THB"}),
            json!({"id": "journal-1", "chart_id": "chart-1", "entry_date": "2026-01-01", "currency": "THB"}),
            json!({"id": "journal-1", "chart_id": "chart-1", "period_id": "period-1", "entry_date": 20260101, "currency": "THB"}),
            json!({"id": "journal-1", "chart_id": "chart-1", "period_id": "period-1", "entry_date": "2026-01-01", "currency": null}),
        ] {
            let journals = vec![header];
            let source = sources(&command, &chain, &journals, &[], &[], &[]);
            assert_changed(initial_filters(&source).unwrap_err());
        }
        let journals = vec![journal("journal-1")];
        let lines = vec![json!({"journal_id": "journal-1"})];
        let source = sources(&command, &chain, &journals, &lines, &[], &[]);
        assert_changed(initial_filters(&source).unwrap_err());
        let books = vec![json!({"primary_journal_id": "journal-1"})];
        let source = sources(&command, &chain, &journals, &[], &[], &books);
        assert_changed(initial_filters(&source).unwrap_err());
        // No chain rows means no ancestors: every captured row is unmatched.
        let source = sources(&command, &[], &journals, &[], &[], &[]);
        assert_eq!(initial_filters(&source).unwrap(), BTreeSet::new());
    }

    #[test]
    fn closure_add_rule_filters_exact_and_reject_malformed() {
        let mut filters = expected(&["kind:keep"]);
        let rules = vec![
            json!({"id": "rule-1", "primary_chart_id": "chart-1", "secondary_chart_id": "chart-2"}),
            json!({"id": "rule-2", "primary_chart_id": "chart-1", "secondary_chart_id": "chart-3"}),
        ];
        add_rule_filters(&mut filters, &rules).unwrap();
        assert_eq!(
            filters,
            expected(&[
                "kind:keep",
                "rule:rule-1",
                "chart:chart-1",
                "chart:chart-2",
                "rule:rule-2",
                "chart:chart-3",
            ])
        );
        let mut untouched = expected(&["kind:keep"]);
        add_rule_filters(&mut untouched, &[]).unwrap();
        assert_eq!(untouched, expected(&["kind:keep"]));
        for rule in [
            json!({"primary_chart_id": "chart-1", "secondary_chart_id": "chart-2"}),
            json!({"id": "rule-3", "secondary_chart_id": "chart-2"}),
            json!({"id": "rule-3", "primary_chart_id": "chart-1"}),
        ] {
            let mut filters = BTreeSet::new();
            assert_changed(add_rule_filters(&mut filters, &[rule]).unwrap_err());
        }
    }

    #[test]
    fn closure_add_mapping_filters_exact_and_reject_malformed() {
        let mut filters = expected(&["kind:keep"]);
        let mappings = vec![
            json!({"primary_account_id": "acc-1", "secondary_account_id": "acc-2"}),
            json!({"primary_account_id": "acc-1", "secondary_account_id": "acc-3"}),
        ];
        add_mapping_filters(&mut filters, &mappings).unwrap();
        assert_eq!(
            filters,
            expected(&[
                "kind:keep",
                "account:acc-1",
                "account:acc-2",
                "account:acc-3"
            ])
        );
        let mut untouched = expected(&["kind:keep"]);
        add_mapping_filters(&mut untouched, &[]).unwrap();
        assert_eq!(untouched, expected(&["kind:keep"]));
        for mapping in [
            json!({"secondary_account_id": "acc-2"}),
            json!({"primary_account_id": 1, "secondary_account_id": "acc-2"}),
            json!({"primary_account_id": "acc-1"}),
        ] {
            let mut filters = BTreeSet::new();
            assert_changed(add_mapping_filters(&mut filters, &[mapping]).unwrap_err());
        }
    }
    #[test]
    fn closure_add_dimension_filters_exact_and_reject_malformed() {
        let mut filters = expected(&["kind:keep"]);
        let dimensions = vec![json!({"id": "dim-1"}), json!({"id": "dim-2"})];
        add_dimension_filters(&mut filters, &dimensions).unwrap();
        assert_eq!(
            filters,
            expected(&["kind:keep", "dimension:dim-1", "dimension:dim-2"])
        );
        let mut untouched = expected(&["kind:keep"]);
        add_dimension_filters(&mut untouched, &[]).unwrap();
        assert_eq!(untouched, expected(&["kind:keep"]));
        for dimension in [json!({}), json!({"id": 3}), json!({"id": null})] {
            let mut filters = BTreeSet::new();
            assert_changed(add_dimension_filters(&mut filters, &[dimension]).unwrap_err());
        }
    }

    #[test]
    fn closure_filter_values_keep_colons_after_kind_prefix() {
        // The FILTERS CTE splits on the first colon only, so a value keeps
        // any later colons verbatim after its kind prefix.
        let command = post_command();
        let chain = vec![json!({"id": "journal-1"})];
        let journals = vec![json!({
            "id": "journal-1", "chart_id": "chart:1", "period_id": "period-1",
            "entry_date": "2026-01-01", "currency": "THB"
        })];
        let lines = vec![json!({"journal_id": "journal-1", "account_id": "acc:1"})];
        let source = sources(&command, &chain, &journals, &lines, &[], &[]);
        assert_eq!(
            initial_filters(&source).unwrap(),
            expected(&[
                "primary-chart:chart:1",
                "chart:chart:1",
                "period:period-1",
                "date:2026-01-01",
                "currency:THB",
                "source-account:acc:1",
                "account:acc:1",
            ])
        );
    }
}
