use crate::domain::journal::JournalLineInput;
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::{PgConnection, Row};
use std::collections::{BTreeMap, BTreeSet};

type Error = PgTransactionError<BusinessError>;

pub(super) struct Revision {
    pub lines: Vec<JournalLineInput>,
    pub accounts: BTreeSet<(String, bool)>,
}

pub(super) fn changed() -> Error {
    BusinessError::new(
        FailureKind::Conflict,
        "INVOICE_LINES_CHANGED",
        "Review the invoice line revision before posting.",
    )
    .into()
}

fn captured(snapshot: &Value, key: &str, id: &str, version: i64) -> bool {
    snapshot[key]["id"].as_str() == Some(id) && snapshot[key]["version"].as_i64() == Some(version)
}

fn balanced(count: usize, actual: (i128, i128), expected: (i64, i64, i64)) -> bool {
    let (net, tax, total) = expected;
    count > 0
        && net > 0
        && tax >= 0
        && total <= 9_007_199_254_740_991
        && net.checked_add(tax) == Some(total)
        && actual == (i128::from(net), i128::from(tax))
}

pub(super) async fn locked_revision(
    c: &mut PgConnection,
    company: &str,
    id: &str,
    revision: i64,
    payable: bool,
) -> Result<Revision, Error> {
    let rows = sqlx::query(
        "SELECT l.ordinal,l.description,l.account_id,l.tax_account_id,l.subtotal_minor,l.tax_minor,l.total_minor,\
         l.origin_kind,l.source_snapshot_json,i.invoice_number,i.party_id,i.subtotal_minor expected_net,\
         i.tax_minor expected_tax,i.total_minor expected_total,i.line_mode,p.version party_version,\
         n.version net_version,t.id captured_tax_id,t.version tax_version,a.id control_id,a.version control_version,\
         l.currency=i.currency currency_matches FROM finance_invoices i \
         JOIN finance_invoice_line_versions l ON l.company_id=i.company_id AND l.invoice_id=i.id AND l.source_version=i.line_revision \
         JOIN finance_parties p ON p.id=i.party_id AND p.company_id=i.company_id AND p.status='active' \
         JOIN finance_accounts a ON a.company_id=i.company_id AND a.id=CASE WHEN $4 THEN i.credit_account_id ELSE i.debit_account_id END \
         LEFT JOIN finance_accounts n ON n.company_id=i.company_id AND n.id=l.account_id \
         LEFT JOIN finance_accounts t ON t.company_id=i.company_id AND t.id=COALESCE(l.tax_account_id,i.tax_account_id) AND t.status='active' \
         WHERE i.company_id=$1 AND i.id=$2 AND i.line_revision=$3 AND i.source_type='standalone' \
         AND i.kind=CASE WHEN $4 THEN 'payable' ELSE 'receivable' END AND i.status='draft' ORDER BY l.ordinal FOR SHARE OF i,l,p,a"
    )
    .bind(company)
    .bind(id)
    .bind(revision)
    .bind(payable)
    .fetch_all(&mut *c)
    .await?;
    let header = rows.first().ok_or_else(changed)?;
    let control: String = header.try_get("control_id")?;
    let number: String = header.try_get("invoice_number")?;
    let party: String = header.try_get("party_id")?;
    let expected = (
        header.try_get("expected_net")?,
        header.try_get("expected_tax")?,
        header.try_get("expected_total")?,
    );
    let content: Vec<String> = sqlx::query_scalar(
        "SELECT COALESCE(b.contract_content_json,k.content_json)::text FROM finance_business_billing_runs b \
         JOIN finance_business_contracts k ON k.id=b.contract_id AND k.company_id=b.company_id \
         WHERE b.invoice_id=$1 AND b.company_id=$2 LIMIT 2 FOR SHARE OF b,k"
    )
    .bind(id)
    .bind(company)
    .fetch_all(c)
    .await?;
    let dimensions: Option<BTreeMap<String, String>> = match content.as_slice() {
        [] => None,
        [raw] => serde_json::from_str::<Value>(raw)
            .map_err(|_| changed())?
            .get("dimensions")
            .cloned()
            .map(serde_json::from_value)
            .transpose()
            .map_err(|_| changed())?,
        _ => return Err(changed()),
    };
    let line = |account_id: String, description: String, minor: i64, debit: bool| {
        let amount = format!("{}.{:02}", minor / 100, minor % 100);
        JournalLineInput {
            account_id,
            description: Some(description),
            debit: if debit { amount.clone() } else { "0".into() },
            credit: if debit { "0".into() } else { amount },
            dimensions: dimensions.clone(),
        }
    };
    let mut lines = Vec::new();
    let mut accounts = BTreeSet::new();
    let mut sums = (0i128, 0i128);
    for (ordinal, row) in rows.iter().enumerate() {
        let net: i64 = row.try_get("subtotal_minor")?;
        let tax: i64 = row.try_get("tax_minor")?;
        let account: String = row.try_get("account_id")?;
        let tax_account: Option<String> = row.try_get("tax_account_id")?;
        let description: String = row.try_get("description")?;
        let origin: &str = row.try_get("origin_kind")?;
        let mode: &str = row.try_get("line_mode")?;
        if !row.try_get::<bool, _>("currency_matches")?
            || account == control
            || net < 0
            || tax < 0
            || net.checked_add(tax) != Some(row.try_get("total_minor")?)
            || usize::try_from(row.try_get::<i32, _>("ordinal")?).ok() != Some(ordinal)
            || !matches!(
                (mode, origin),
                ("native_lines", "native_line")
                    | ("whole_document", "whole_document")
                    | ("historical_header", "historical_header")
            )
            || (mode != "native_lines" && rows.len() != 1)
        {
            return Err(changed());
        }
        let net_version = row
            .try_get::<Option<i64>, _>("net_version")?
            .ok_or_else(changed)?;
        if origin != "historical_header" {
            let snapshot: Value = serde_json::from_str(row.try_get("source_snapshot_json")?)
                .map_err(|_| changed())?;
            if snapshot["companyId"].as_str() != Some(company)
                || !captured(&snapshot, "party", &party, row.try_get("party_version")?)
                || !captured(&snapshot, "netAccount", &account, net_version)
                || !captured(
                    &snapshot,
                    "controlAccount",
                    &control,
                    row.try_get("control_version")?,
                )
            {
                return Err(changed());
            }
            if tax > 0 || !snapshot["taxAccount"].is_null() {
                let tax_id = row
                    .try_get::<Option<&str>, _>("captured_tax_id")?
                    .ok_or_else(changed)?;
                if !captured(
                    &snapshot,
                    "taxAccount",
                    tax_id,
                    row.try_get::<Option<i64>, _>("tax_version")?
                        .ok_or_else(changed)?,
                ) {
                    return Err(changed());
                }
            }
        }
        sums.0 += i128::from(net);
        sums.1 += i128::from(tax);
        accounts.insert((account.clone(), false));
        if net > 0 {
            lines.push(line(account.clone(), description.clone(), net, payable));
        }
        if tax > 0 {
            let tax_id = tax_account.ok_or_else(changed)?;
            if tax_id == account || tax_id == control {
                return Err(changed());
            }
            accounts.insert((tax_id.clone(), true));
            lines.push(line(tax_id, format!("VAT: {description}"), tax, payable));
        }
    }
    if !balanced(rows.len(), sums, expected) {
        return Err(changed());
    }
    lines.push(line(
        control,
        format!("Control: {number}"),
        expected.2,
        !payable,
    ));
    Ok(Revision { lines, accounts })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn invoice_revision_rejects_missing_shifted_and_overflowing_lines() {
        assert!(balanced(2, (100, 7), (100, 7, 107)));
        assert!(!balanced(0, (100, 7), (100, 7, 107)));
        assert!(!balanced(2, (99, 8), (100, 7, 107)));
        assert!(!balanced(2, (100, 7), (100, 7, 106)));
        assert!(!balanced(
            2,
            (i128::from(i64::MAX), 1),
            (i64::MAX, 1, i64::MIN)
        ));
        assert!(!balanced(
            1,
            (9_007_199_254_740_992, 0),
            (9_007_199_254_740_992, 0, 9_007_199_254_740_992)
        ));
    }
    #[test]
    fn invoice_revision_checks_captured_identity_and_version() {
        let value = serde_json::json!({"party":{"id":"p","version":3}});
        assert!(captured(&value, "party", "p", 3));
        assert!(!captured(&value, "party", "other", 3));
        assert!(!captured(&value, "party", "p", 4));
        assert!(!captured(&value, "netAccount", "p", 3));
    }
}
