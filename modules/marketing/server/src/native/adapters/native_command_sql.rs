//! Native write statements owned by this crate. Generated from the
//! retired TypeScript write literals with full-parity positional payloads.
//! The axum executor runs these in the caller-owned serializable unit.

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NativeStatement {
    pub kind: &'static str,
    pub sql: &'static str,
    pub bind_count: usize,
    pub scope: &'static str,
    pub int_binds: &'static [usize],
    pub company_bind: Option<usize>,
}

const STATEMENTS: &[NativeStatement] = &[
    NativeStatement {
        kind: "marketing_stmt_1",
        sql: r#"INSERT INTO marketing_public_limits(key,bucket,count) VALUES($1,$2,1) ON CONFLICT(key) DO UPDATE SET count=CASE WHEN marketing_public_limits.bucket=excluded.bucket THEN marketing_public_limits.count+1 ELSE 1 END,bucket=excluded.bucket RETURNING count"#,
        bind_count: 2,
        scope: "holding",
        int_binds: &[],
        company_bind: None,
    }, // public-submission.ts
    NativeStatement {
        kind: "marketing_stmt_2",
        sql: r#"INSERT INTO marketing_lead_candidates(id,company_id,branch_id,department_id,form_id,form_version,contact_name,contact_detail,consent_evidence,attribution_json,brief,status,crm_lead_id,created_by,reviewed_by,version,created_at,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,'pending',NULL,'public-form',NULL,1,$12,$13)"#,
        bind_count: 13,
        scope: "holding",
        int_binds: &[5, 11, 12],
        company_bind: Some(1),
    }, // public-submission.ts
    NativeStatement {
        kind: "marketing_stmt_3",
        sql: r#"INSERT INTO marketing_engagement_events(id,candidate_id,version,event_type,channel,evidence,actor_id,created_at) VALUES($1,$2,1,'form_submit','web',$3,'public-form',$4)"#,
        bind_count: 4,
        scope: "holding",
        int_binds: &[3],
        company_bind: None,
    }, // public-submission.ts
    NativeStatement {
        kind: "marketing_stmt_4",
        sql: r#"INSERT INTO marketing_public_receipts(key,request_hash,candidate_id,created_at) VALUES($1,$2,$3,$4)"#,
        bind_count: 4,
        scope: "holding",
        int_binds: &[3],
        company_bind: None,
    }, // public-submission.ts
    NativeStatement {
        kind: "marketing_stmt_6",
        sql: r#"INSERT INTO marketing_campaign_costs(id,company_id,campaign_id,journal_line_id,evidence,reviewed_by,created_at) VALUES($1,$2,$3,$4,$5,$6,$7)"#,
        bind_count: 7,
        scope: "holding",
        int_binds: &[6],
        company_bind: Some(1),
    }, // campaigns.ts cost link
    NativeStatement {
        kind: "marketing_campaigns_read",
        sql: r#"SELECT id,code,name,version FROM marketing_campaigns WHERE company_id=$1 ORDER BY code"#,
        bind_count: 1,
        scope: "holding",
        int_binds: &[],
        company_bind: Some(0),
    }, // campaigns.ts workspace campaign list
    NativeStatement {
        kind: COMMAND_RECEIPT_KIND,
        sql: r#"SELECT 1 WHERE $1||$2||$3||$4||$5||$6||$7||$8<>''"#,
        bind_count: 8,
        scope: "holding",
        int_binds: &[],
        company_bind: None,
    }, // ledger-only command receipt
];

/// Ledger-only command: business writes already executed as their own native
/// kinds; the commit backend writes the caller receipt under this kind.
pub const COMMAND_RECEIPT_KIND: &str = "marketing_command_receipt";

pub fn statement(kind: &str) -> Option<&'static NativeStatement> {
    STATEMENTS.iter().find(|s| s.kind == kind)
}
pub fn supported(kind: &str) -> bool {
    statement(kind).is_some()
}

pub fn int_binds(kind: &str) -> &'static [usize] {
    statement(kind).map_or(&[], |entry| entry.int_binds)
}

pub fn int_binds_for_sql(sql: &str) -> &'static [usize] {
    STATEMENTS
        .iter()
        .find(|entry| entry.sql == sql)
        .map_or(&[], |entry| entry.int_binds)
}

pub fn company_bind(kind: &str) -> Option<usize> {
    statement(kind).and_then(|entry| entry.company_bind)
}

pub fn candidate_bind_for_sql(sql: &str) -> Option<usize> {
    STATEMENTS.iter().find(|entry| entry.sql == sql).and_then(|entry| {
        match entry.kind {
            "marketing_stmt_3" => Some(1),
            "marketing_stmt_4" => Some(2),
            _ => None,
        }
    })
}

/// Only admitted write statements may carry the workflow commit envelope.
pub fn is_write(kind: &str) -> bool {
    statement(kind).is_some_and(|entry| {
        let sql = entry.sql.trim_start().to_ascii_uppercase();
        sql.starts_with("INSERT") || sql.starts_with("UPDATE") || sql.starts_with("DELETE")
    })
}

pub struct NativeStatementCatalog;

impl crate::native::application::native_command::StatementCatalog for NativeStatementCatalog {
    fn admitted(
        &self,
        kind: &str,
    ) -> Option<crate::native::domain::native_command::AdmittedStatement> {
        statement(kind).map(|entry| crate::native::domain::native_command::AdmittedStatement {
            kind: entry.kind,
            sql: entry.sql,
            bind_count: entry.bind_count,
            scope: entry.scope,
            int_binds: entry.int_binds,
            company_bind: entry.company_bind,
        })
    }
}

pub fn admit(
    command: &crate::native::domain::native_command::NativeCommand,
) -> Result<crate::native::domain::native_command::AdmittedStatement, erpx_platform_shared_server::public::BusinessError> {
    crate::native::application::native_command::admit_with(&NativeStatementCatalog, command)
}

pub fn plan<'a>(
    command: &'a crate::native::domain::native_command::NativeCommand,
) -> Result<crate::native::domain::native_command::CommandPlan<'a>, erpx_platform_shared_server::public::BusinessError> {
    crate::native::application::native_command::plan_with(&NativeStatementCatalog, command)
}

pub fn execute_native_command<'a, R: crate::native::application::native_command::NativeCommandRepository>(
    command: &'a crate::native::domain::native_command::NativeCommand,
    key: &'a str,
    repository: &'a mut R,
) -> crate::native::application::native_command::NativeCommandFuture<
    'a,
    crate::native::application::native_command::NativeCommandOutcome,
> {
    static CATALOG: NativeStatementCatalog = NativeStatementCatalog;
    crate::native::application::native_command::execute_native_command_with(
        &CATALOG,
        command,
        key,
        repository,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn admits_campaign_cost_link_with_full_payload() {
        let cost_link = statement("marketing_stmt_6").expect("cost-link statement");
        assert_eq!(cost_link.bind_count, 7);
        assert_eq!(cost_link.scope, "holding");
        assert!(cost_link.sql.starts_with("INSERT INTO marketing_campaign_costs"));
    }

    #[test]
    fn crm_touch_writer_is_retired() {
        assert!(statement("marketing_stmt_5").is_none(), "marketing_stmt_5 must be retired with the crm-touches shim");
        assert!(!supported("marketing_stmt_5"));
    }

    #[test]
    fn campaigns_read_is_owner_authored_and_single_bound() {
        let read = statement("marketing_campaigns_read").expect("campaign list read");
        assert_eq!(
            read.sql,
            "SELECT id,code,name,version FROM marketing_campaigns WHERE company_id=$1 ORDER BY code"
        );
        assert_eq!(read.bind_count, 1);
        assert_eq!(read.scope, "holding");
        assert!(statement("marketing_stmt_5").is_none());
    }

    #[test]
    fn declared_integer_and_company_binds_are_in_range() {
        for entry in STATEMENTS {
            for index in entry.int_binds {
                assert!(*index < entry.bind_count, "{}", entry.kind);
            }
            if let Some(index) = entry.company_bind {
                assert!(index < entry.bind_count, "{}", entry.kind);
            }
            assert_eq!(int_binds_for_sql(entry.sql), entry.int_binds, "{}", entry.kind);
        }
        assert_eq!(int_binds("marketing_stmt_2"), &[5, 11, 12]);
        assert_eq!(company_bind("marketing_stmt_6"), Some(1));
        assert_eq!(company_bind("marketing_campaigns_read"), Some(0));
        assert_eq!(company_bind("marketing_stmt_1"), None);
    }

    #[test]
    fn candidate_binds_cover_only_engagement_and_receipt_writes() {
        assert_eq!(
            candidate_bind_for_sql(statement("marketing_stmt_3").unwrap().sql),
            Some(1)
        );
        assert_eq!(
            candidate_bind_for_sql(statement("marketing_stmt_4").unwrap().sql),
            Some(2)
        );
        assert_eq!(
            candidate_bind_for_sql(statement("marketing_stmt_6").unwrap().sql),
            None
        );
        assert_eq!(
            candidate_bind_for_sql(statement("marketing_stmt_2").unwrap().sql),
            None
        );
        assert_eq!(candidate_bind_for_sql("SELECT 1"), None);
    }

    #[test]
    fn every_statement_is_well_formed() {
        for s in STATEMENTS {
            assert!(
                s.sql.trim_start().starts_with("INSERT")
                    || s.sql.trim_start().starts_with("UPDATE")
                    || s.sql.trim_start().starts_with("DELETE")
                    || s.sql.trim_start().starts_with("SELECT")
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
        }
    }
}
