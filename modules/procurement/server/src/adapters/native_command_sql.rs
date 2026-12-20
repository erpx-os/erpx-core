//! Native write statements owned by this crate. Generated from the retired
//! TypeScript write literals with full-parity positional payloads. The axum
//! executor runs these in the caller-owned serializable unit.

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NativeStatement {
    pub kind: &'static str,
    pub sql: &'static str,
    pub bind_count: usize,
    pub scope: &'static str,
    pub int_nulls: &'static [usize],
}

const STATEMENTS: &[NativeStatement] = &[
    // supplier-bills.ts
    NativeStatement {
        kind: "procurement_stmt_1",
        sql: r#"INSERT INTO procurement_bill_match_events VALUES($1,$2,$3,$4,$5,$6,$7)"#,
        bind_count: 7,
        scope: "holding",
        int_nulls: &[],
    },
    NativeStatement {
        kind: "procurement_stmt_2",
        sql: r#"UPDATE procurement_bill_matches SET status='invoiced',invoice_id=$1,version=version+1,updated_at=$2 WHERE id=$3"#,
        bind_count: 3,
        scope: "holding",
        int_nulls: &[],
    },
    NativeStatement {
        kind: "procurement_stmt_3",
        sql: r#"UPDATE procurement_bill_matches SET status='posted',version=version+1,updated_at=$1 WHERE id=$2"#,
        bind_count: 2,
        scope: "holding",
        int_nulls: &[],
    },
    NativeStatement {
        kind: "procurement_stmt_4",
        sql: r#"INSERT INTO procurement_bill_matches(id,company_id,branch_id,department_id,order_id,fulfillment_id,supplier_id,currency,chart_id,clearing_account_id,payable_account_id,tax_account_id,reference,invoice_date,due_date,evidence,expected_subtotal_minor,subtotal_minor,tax_minor,quantity_matches,status,created_by,created_at,updated_at)
    VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19,$20,'review',$21,$22,$23)"#,
        bind_count: 23,
        scope: "holding",
        int_nulls: &[],
    },
    NativeStatement {
        kind: "procurement_stmt_5",
        sql: r#"INSERT INTO procurement_bill_match_receipts(id,match_id,fulfillment_id,captured_version) VALUES($1,$2,$3,$4)"#,
        bind_count: 4,
        scope: "holding",
        int_nulls: &[],
    },
    NativeStatement {
        kind: "procurement_stmt_6",
        sql: r#"INSERT INTO procurement_bill_match_lines VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10)"#,
        bind_count: 10,
        scope: "holding",
        int_nulls: &[],
    },
    NativeStatement {
        kind: "procurement_stmt_7",
        sql: r#"INSERT INTO procurement_invoice_policies(company_id,matching_mode,version,updated_by,updated_at) VALUES($1,$2,$3,$4,$5) ON CONFLICT(company_id) DO UPDATE SET matching_mode=excluded.matching_mode,version=excluded.version,updated_by=excluded.updated_by,updated_at=excluded.updated_at"#,
        bind_count: 5,
        scope: "holding",
        int_nulls: &[],
    },
    NativeStatement {
        kind: "procurement_stmt_8",
        sql: r#"INSERT INTO procurement_invoice_policy_events(id,company_id,version,previous_mode,matching_mode,actor_id,reason,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8)"#,
        bind_count: 8,
        scope: "holding",
        int_nulls: &[],
    },
    NativeStatement {
        kind: "procurement_stmt_9",
        sql: r#"UPDATE procurement_bill_match_receipts SET active=FALSE WHERE match_id=$1 AND active=TRUE"#,
        bind_count: 1,
        scope: "holding",
        int_nulls: &[],
    },
    NativeStatement {
        kind: "procurement_stmt_10",
        sql: r#"UPDATE procurement_bill_matches SET status=$1,reviewed_by=$2,review_reason=$3,variance_account_id=$4,version=version+1,updated_at=$5 WHERE id=$6"#,
        bind_count: 6,
        scope: "holding",
        int_nulls: &[],
    },
    // rfqs.ts
    NativeStatement {
        kind: "procurement_stmt_11",
        sql: r#"INSERT INTO procurement_rfq_events(id,rfq_id,version,action,actor_id,evidence,selected_offer_id,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8)"#,
        bind_count: 8,
        scope: "holding",
        int_nulls: &[],
    },
    NativeStatement {
        kind: "procurement_stmt_12",
        sql: r#"UPDATE procurement_rfqs SET status='ordered',order_id=$1,version=version+1,updated_at=$2 WHERE id=$3"#,
        bind_count: 3,
        scope: "holding",
        int_nulls: &[],
    },
    NativeStatement {
        kind: "procurement_stmt_13",
        sql: r#"INSERT INTO procurement_rfqs(id,company_id,branch_id,department_id,warehouse_id,currency,title,demand_evidence,needed_date,status,created_by,created_at,updated_at,request_id,request_version,request_evidence_version,request_items_json) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,'collecting',$10,$11,$12,$13,$14,$15,$16)"#,
        bind_count: 16,
        scope: "holding",
        int_nulls: &[13, 14],
    },
    NativeStatement {
        kind: "procurement_stmt_14",
        sql: r#"INSERT INTO procurement_rfq_lines(id,rfq_id,product_id,description,unit,quantity_milli,ordinal,request_item_ordinal,request_quantity_milli,request_unit,request_units_per_product_unit_milli) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11)"#,
        bind_count: 11,
        scope: "holding",
        int_nulls: &[7, 8, 10],
    },
    NativeStatement {
        kind: "procurement_stmt_15",
        sql: r#"INSERT INTO procurement_rfq_offers VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13)"#,
        bind_count: 13,
        scope: "holding",
        int_nulls: &[],
    },
    NativeStatement {
        kind: "procurement_stmt_16",
        sql: r#"INSERT INTO procurement_rfq_offer_lines VALUES($1,$2,$3,$4,$5,$6,$7)"#,
        bind_count: 7,
        scope: "holding",
        int_nulls: &[],
    },
    NativeStatement {
        kind: "procurement_stmt_17",
        sql: r#"UPDATE procurement_rfqs SET selected_offer_id=$1,selection_reason=$2,submitted_by=$3,approved_by=NULL WHERE id=$4"#,
        bind_count: 4,
        scope: "holding",
        int_nulls: &[],
    },
    NativeStatement {
        kind: "procurement_stmt_18",
        sql: r#"UPDATE procurement_rfqs SET approved_by=$1 WHERE id=$2"#,
        bind_count: 2,
        scope: "holding",
        int_nulls: &[],
    },
    NativeStatement {
        kind: "procurement_stmt_19",
        sql: r#"UPDATE procurement_rfqs SET selected_offer_id=NULL,selection_reason=NULL,submitted_by=NULL,approved_by=NULL WHERE id=$1"#,
        bind_count: 1,
        scope: "holding",
        int_nulls: &[],
    },
    NativeStatement {
        kind: "procurement_stmt_20",
        sql: r#"UPDATE procurement_rfqs SET status=$1,version=version+1,updated_at=$2 WHERE id=$3"#,
        bind_count: 3,
        scope: "holding",
        int_nulls: &[],
    },
    // records-employee-requests-owned-facts.ts
    NativeStatement {
        kind: "procurement_stmt_21",
        sql: r#"INSERT INTO procurement_request_orders(request_id,order_id,rfq_id,request_version,request_evidence_version,linked_by,created_at) VALUES($1,$2,$3,$4,$5,$6,$7)"#,
        bind_count: 7,
        scope: "holding",
        int_nulls: &[],
    },
];

pub fn statement(kind: &str) -> Option<&'static NativeStatement> {
    STATEMENTS.iter().find(|s| s.kind == kind)
}

pub fn statement_by_sql(sql: &str) -> Option<&'static NativeStatement> {
    STATEMENTS.iter().find(|s| s.sql == sql)
}

pub fn supported(kind: &str) -> bool {
    statement(kind).is_some()
}

/// Caller-unit planned writes, planned through the command-plan route's
/// write branch and executed by the caller on its own already-open unit at
/// batch time (the Files command batch ignores row counts, preserving the
/// retired semantics exactly). Separate from the ledger `STATEMENTS` above:
/// these kinds carry no receipt/audit/outbox envelope and use `?` positional
/// binds like the caller-unit read/lock plans. The statement is
/// holding-scoped via the route target; the binds carry no company
/// predicate, byte-identical to the retired literals.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NativePlannedWrite {
    pub kind: &'static str,
    pub sql: &'static str,
    pub bind_count: usize,
    pub scope: &'static str,
    pub int_nulls: &'static [usize],
}

/// Native successor of the TypeScript `ownerVersionStep` attachment version
/// step retired from `attachments-service-facts.ts`; binds are
/// `[now, targetId, expectedVersion]`.
pub const WRITE_ATTACHMENT_VERSION_RFQ: &str = "procurement_write_attachment_version_rfq";
const SQL_WRITE_ATTACHMENT_VERSION_RFQ: &str =
    "UPDATE procurement_rfqs SET version=version+1,updated_at=? WHERE id=? AND version=?";
const PLANNED_WRITE_ATTACHMENT_VERSION_RFQ: NativePlannedWrite = NativePlannedWrite {
    kind: WRITE_ATTACHMENT_VERSION_RFQ,
    sql: SQL_WRITE_ATTACHMENT_VERSION_RFQ,
    bind_count: 3,
    scope: "holding",
    int_nulls: &[2],
};

/// Native successor of the TypeScript `remainingOperationalAttachmentRecordVersionStep`
/// retired from `attachments-operational-facts.ts`; same bind order.
pub const WRITE_ATTACHMENT_VERSION_BILL: &str = "procurement_write_attachment_version_bill";
const SQL_WRITE_ATTACHMENT_VERSION_BILL: &str =
    "UPDATE procurement_bill_matches SET version=version+1,updated_at=? WHERE id=? AND version=?";
const PLANNED_WRITE_ATTACHMENT_VERSION_BILL: NativePlannedWrite = NativePlannedWrite {
    kind: WRITE_ATTACHMENT_VERSION_BILL,
    sql: SQL_WRITE_ATTACHMENT_VERSION_BILL,
    bind_count: 3,
    scope: "holding",
    int_nulls: &[2],
};

const PLANNED_WRITES: &[NativePlannedWrite] = &[
    PLANNED_WRITE_ATTACHMENT_VERSION_RFQ,
    PLANNED_WRITE_ATTACHMENT_VERSION_BILL,
];

/// Whether a kind is an allow-listed caller-unit planned write (never a read).
#[cfg(test)]
pub fn is_planned_write(kind: &str) -> bool {
    planned_write_statement(kind).is_some()
}

/// Resolve an allow-listed planned write kind. Any unregistered kind —
/// including every read/guard/lock and ledger statement kind — fails closed.
pub fn planned_write_statement(kind: &str) -> Option<&'static NativePlannedWrite> {
    PLANNED_WRITES.iter().find(|statement| statement.kind == kind)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_statement_is_well_formed() {
        for s in STATEMENTS {
            assert!(
                s.sql.trim_start().starts_with("INSERT")
                    || s.sql.trim_start().starts_with("UPDATE")
                    || s.sql.trim_start().starts_with("DELETE")
            );
            let max = s
                .sql
                .split('$')
                .skip(1)
                .filter_map(|x| {
                    x.chars()
                        .take_while(|c| c.is_ascii_digit())
                        .collect::<String>()
                        .parse::<usize>()
                        .ok()
                })
                .max()
                .unwrap_or(0);
            assert_eq!(max, s.bind_count, "{}", s.kind);
            for index in s.int_nulls {
                assert!(*index < s.bind_count, "{}", s.kind);
            }
        }
    }

    #[test]
    fn rfq_inserts_declare_bigint_null_binds() {
        assert_eq!(statement("procurement_stmt_13").unwrap().int_nulls, &[13, 14]);
        assert_eq!(statement("procurement_stmt_14").unwrap().int_nulls, &[7, 8, 10]);
        for kind in ["procurement_stmt_11", "procurement_stmt_15", "procurement_stmt_21"] {
            assert!(statement(kind).unwrap().int_nulls.is_empty(), "{kind}");
        }
        let sql = statement("procurement_stmt_13").unwrap().sql;
        assert_eq!(statement_by_sql(sql).unwrap().kind, "procurement_stmt_13");
    }

    #[test]
    fn covers_every_distinct_retired_statement() {
        assert_eq!(STATEMENTS.len(), 21);
    }

    #[test]
    fn planned_writes_match_retired_version_step_literals() {
        for (kind, sql) in [
            (
                WRITE_ATTACHMENT_VERSION_RFQ,
                "UPDATE procurement_rfqs SET version=version+1,updated_at=? WHERE id=? AND version=?",
            ),
            (
                WRITE_ATTACHMENT_VERSION_BILL,
                "UPDATE procurement_bill_matches SET version=version+1,updated_at=? WHERE id=? AND version=?",
            ),
        ] {
            let write = planned_write_statement(kind).expect("planned write kind");
            assert_eq!(write.sql, sql, "kind {kind}");
            assert_eq!(write.bind_count, 3, "kind {kind}");
            assert_eq!(write.int_nulls, &[2], "kind {kind}");
            assert_eq!(write.sql.matches('?').count(), write.bind_count, "kind {kind}");
            assert_eq!(write.scope, "holding");
            assert!(is_planned_write(kind));
            assert!(statement(kind).is_none(), "planned write must not enter the ledger registry: {kind}");
        }
        assert_eq!(PLANNED_WRITES.len(), 2);
        for forged in [
            "procurement_rd_invoice_match_finance",
            "procurement_stmt_1",
            "procurement_write_attachment_version",
            "",
        ] {
            assert!(planned_write_statement(forged).is_none(), "forged write kind must fail closed: {forged}");
        }
    }
}
