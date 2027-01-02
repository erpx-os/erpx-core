//! Native payroll other-remittance PostgreSQL key legs (issue #368).
//! Mirror of the TS legs in `payroll-core.test.ts`
//! (`admits same-format non-colliding Payroll other-remittance keys
//! exactly once and rejects malformed keys without writes`):
//! L1 malformed key -> 422 `COMMAND_KEY_REQUIRED`, zero writes;
//! L2 same-format key admitted exactly once (snapshot + receipt = 1);
//! L2b uppercase variant is a distinct key, also admitted once;
//! L4 replay returns the equal result with no second write.
//! L3 runs under Lead decision (a) plain-insert `MoneyPort`: there is
//! no finance transport key to collide with, so a pre-seeded foreign
//! receipt under the caller key must be rejected at the postgres
//! replay gate with 409 `IDEMPOTENCY_CONFLICT` (TS guard: 422
//! `COMMAND_KEY_REQUIRED`); the format gate itself admits the key.
//! Accrual lines are seeded with both description spellings: the Rust
//! slice balances on `OTHER_DESCRIPTIONS` ("...contributions
//! payable") while the TS/DB guards use `payrollOtherDescriptions`
//! ("Payroll benefit"); see the lane receipt.
#![allow(dead_code)]
#[path = "../../support/rust-postgres.rs"]
mod fixture;

use erpx_people_payroll_server::public::native_r3_payroll_other_remittances::{
    BankImportInput, BankImportPlan, BankImportPublic, BankPort, BankRow, Bind, JournalLine,
    JournalPlan, JournalPort, JournalReq, ModulePort, MoneyPlan, MoneyPort, MoneyReq,
    PgOtherRemittances, PreparedLine, RemitActor, RemitFuture, RemitOtherInput, RemitPorts,
    RemitReads, RemitUnit, StatutoryPort, Stmt, context_key, decimal_to_minor,
    import_bank_evidence, key_invalid, minor_to_decimal, remit_other, valid_commit_key,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::FailureKind;
use std::sync::Arc;

const NOW: i64 = 1_800_000_000_000;
const RUN: &str = "run-1";
const COMPANY: &str = "company";

fn actor() -> RemitActor {
    RemitActor {
        company_id: COMPANY.into(),
        user_id: "owner".into(),
        assignment_id: "assignment".into(),
        role: "payroll".into(),
        permissions: vec!["finance.pay".into(), "finance.write".into()],
        branch_id: None,
        department_id: None,
    }
}

async fn setup(pool: &DatabasePool) {
    let root =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
    let files = load_migrations(root, MigrationTrack::HoldingWrite)
        .await
        .unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &files)
        .await
        .unwrap();
    sqlx::raw_sql(
        "INSERT INTO finance_charts(id,company_id,name,base_currency,created_by,created_at,updated_at) \
         VALUES('chart','company','Fixture chart','THB','owner',0,0);\
         INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,created_by,created_at,updated_at) \
         VALUES('person','owner','company','Fixture person','TH','owner',0,0);\
         INSERT INTO hr_pay_groups(id,company_id,name,country_code,currency,frequency,timezone,created_by,created_at,updated_at) \
         VALUES('group','company','Monthly','TH','THB','monthly','Asia/Bangkok','owner',0,0);\
         INSERT INTO hr_engagements(id,person_id,company_id,worker_type,employment_type,status,start_date,job_title,currency,pay_group_id,created_by,created_at,updated_at) \
         VALUES('engagement','person','company','employee','salaried','active','2026-01-01','Engineer','THB','group','owner',0,0);\
         INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,currency,is_control,control_kind,status,created_at,updated_at) VALUES\
         ('bank-1','chart','company','BANK','Actual Payroll bank','asset','THB',1,'bank','active',0,0),\
         ('acc-benefit','chart','company','BEN','Benefit obligation','liability','THB',0,'none','active',0,0),\
         ('acc-deduction','chart','company','DED','Other deduction obligation','liability','THB',0,'none','active',0,0),\
         ('acc-expense','chart','company','EXP','Payroll expense','expense','THB',0,'none','active',0,0);\
         INSERT INTO finance_periods(id,company_id,name,start_date,end_date,state,created_at) \
         VALUES('period-oct','company','October 2026','2026-10-01','2026-10-31','open',0);\
         INSERT INTO company_fx_rates(id,company_id,currency,effective_date,currency_per_usd,confirmed_by,confirmed_at) \
         VALUES('rate-1','company','THB','2026-10-01',35,'owner',0);\
         INSERT INTO hr_payroll_runs(id,company_id,pay_group_id,country_pack_id,scope_engagement_id,\
         period_start,period_end,pay_date,currency,mode,status,revision,totals_json,input_digest,\
         error_message,version,created_by,submitted_by,submitted_digest,submitted_at,approved_by,\
         posted_by,adjustment_of_run_id,created_at,updated_at) VALUES \
         ('run-1','company','group',NULL,NULL,'2026-09-01','2026-09-30','2026-10-01','THB',\
         'preview','posted',2,'{}','digest-source',NULL,2,\
         'owner','owner','submit-digest',0,'owner',\
         'owner',NULL,0,0);\
         INSERT INTO finance_journals(id,company_id,chart_id,period_id,journal_number,entry_date,currency,fx_rate_micros,source_type,source_id,memo,status,is_opening,version,created_by,posted_by,posted_at,created_at,updated_at) \
         VALUES('accrual-journal','company','chart','period-oct','J-ACCRUAL','2026-09-30','THB',1000000,'payroll','run-1','Payroll accrual','posted',0,1,'owner','owner',0,0,0);\
         INSERT INTO hr_payroll_postings(id,run_id,journal_id,created_at) VALUES('posting-1','run-1','accrual-journal',0);\
         INSERT INTO finance_journal_lines(id,journal_id,account_id,description,debit_minor,credit_minor,base_debit_minor,base_credit_minor,dimension_json,ordinal) VALUES\
         ('acc-line-0','accrual-journal','acc-expense','Payroll expense',3800,0,3800,0,'{}',0),\
         ('acc-line-1','accrual-journal','acc-benefit','Payroll benefit contributions payable',0,1200,0,1200,'{}',1),\
         ('acc-line-2','accrual-journal','acc-benefit','Payroll benefit',0,1200,0,1200,'{}',2),\
         ('acc-line-3','accrual-journal','acc-deduction','Other payroll deductions payable',0,700,0,700,'{}',3),\
         ('acc-line-4','accrual-journal','acc-deduction','Payroll deduction other',0,700,0,700,'{}',4);\
         INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) VALUES\
         ('post-key-1','people.payroll.post','owner',repeat('0',64),'run-1','{\"id\":\"run-1\",\"status\":\"posted\",\"journalId\":\"accrual-journal\"}',0,'{\"companyId\":\"company\",\"userId\":\"owner\",\"assignmentId\":\"assignment\"}');",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

fn repeat_str() -> String {
    "0".repeat(64)
}

struct PlannerJournal;

impl JournalPort for PlannerJournal {
    fn prepare<'a>(&'a self, request: &'a JournalReq<'a>) -> RemitFuture<'a, JournalPlan> {
        let journal_id = format!("journal-{}", request.source_id);
        let prepared_lines: Vec<PreparedLine> = request
            .lines
            .iter()
            .map(|line: &JournalLine| PreparedLine {
                account_id: line.account_id.clone(),
                debit_minor: decimal_to_minor(&line.debit).unwrap_or(0),
                credit_minor: decimal_to_minor(&line.credit).unwrap_or(0),
                base_debit_minor: decimal_to_minor(&line.debit).unwrap_or(0),
                base_credit_minor: decimal_to_minor(&line.credit).unwrap_or(0),
                description: line.description.clone(),
                dimensions_json: "{}".into(),
            })
            .collect();
        let mut steps = vec![Stmt {
            sql: "INSERT INTO finance_journals(id,company_id,chart_id,period_id,journal_number,entry_date,currency,fx_rate_micros,source_type,source_id,memo,status,is_opening,version,created_by,posted_by,posted_at,created_at,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,'posted',0,1,$12,$12,$13,$13,$13)".into(),
            binds: vec![
                Bind::Text(journal_id.clone()),
                Bind::Text(request.actor.company_id.clone()),
                Bind::Text(request.chart_id.to_owned()),
                Bind::Text(request.period_id.to_owned()),
                Bind::Text(format!("JN-{}", request.key)),
                Bind::Text(request.entry_date.to_owned()),
                Bind::Text(request.currency.to_owned()),
                Bind::I64(1_000_000),
                Bind::Text(request.source_type.to_owned()),
                Bind::Text(request.source_id.to_owned()),
                Bind::Text(request.memo.to_owned()),
                Bind::Text(request.actor.user_id.clone()),
                Bind::I64(NOW),
            ],
        }];
        for (ordinal, line) in prepared_lines.iter().enumerate() {
            steps.push(Stmt {
                sql: "INSERT INTO finance_journal_lines(id,journal_id,account_id,description,debit_minor,credit_minor,base_debit_minor,base_credit_minor,dimension_json,ordinal) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10)".into(),
                binds: vec![
                    Bind::Text(format!("{journal_id}-line-{ordinal}")),
                    Bind::Text(journal_id.clone()),
                    Bind::Text(line.account_id.clone()),
                    Bind::Text(line.description.clone()),
                    Bind::I64(line.debit_minor),
                    Bind::I64(line.credit_minor),
                    Bind::I64(line.base_debit_minor),
                    Bind::I64(line.base_credit_minor),
                    Bind::Text(line.dimensions_json.clone()),
                    Bind::I64(ordinal as i64),
                ],
            });
        }
        let plan = JournalPlan {
            journal_id,
            steps,
            fx_rate_micros: 1_000_000,
            prepared_lines,
            chart_id: request.chart_id.to_owned(),
            period_id: request.period_id.to_owned(),
            entry_date: request.entry_date.to_owned(),
            currency: request.currency.to_owned(),
            memo: request.memo.to_owned(),
            source_type: request.source_type.to_owned(),
            source_id: request.source_id.to_owned(),
        };
        Box::pin(async move { Ok(plan) })
    }
}

struct PlannerMoney;

impl MoneyPort for PlannerMoney {
    fn snapshot<'a>(&'a self, request: &'a MoneyReq<'a>) -> RemitFuture<'a, MoneyPlan> {
        let plan = MoneyPlan {
            stmt: Stmt {
                sql: "INSERT INTO money_transaction_snapshots(company_id,source_type,source_id,amount_kind,transaction_date,currency,currency_scale,amount_units,usd_units,fx_rate_id,used_latest_fallback,captured_at) VALUES($1,$2,$3,$4,$5::date,$6,$7,$8::numeric,$9::numeric,$10,$11,$12)".into(),
                binds: vec![
                    Bind::Text(request.actor.company_id.clone()),
                    Bind::Text(request.source_type.to_owned()),
                    Bind::Text(request.source_id.to_owned()),
                    Bind::Text(request.amount_kind.to_owned()),
                    Bind::Text(request.transaction_date.to_owned()),
                    Bind::Text(request.currency.to_owned()),
                    Bind::I64(request.currency_scale),
                    Bind::Text(request.amount_units.to_owned()),
                    Bind::Text(request.amount_units.to_owned()),
                    Bind::Text("rate-1".into()),
                    Bind::Bool(false),
                    Bind::I64(NOW),
                ],
            },
            usd_units: request.amount_units.to_owned(),
            rate_id: "rate-1".into(),
            used_latest_fallback: false,
        };
        Box::pin(async move { Ok(plan) })
    }
}

struct PlannerBank;

impl BankPort for PlannerBank {
    fn prepare_import<'a>(
        &'a self,
        actor: &'a RemitActor,
        input: &'a BankImportInput,
        key: &'a str,
        now_ms: i64,
    ) -> RemitFuture<'a, BankImportPlan> {
        let statement_id = format!("statement-{key}");
        let opening_minor = decimal_to_minor(&input.opening).unwrap_or(0);
        let closing_minor = decimal_to_minor(&input.closing).unwrap_or(0);
        let closing_fx_rate_micros: i64 = 1_000_000;
        let base_closing_minor = closing_minor;
        let amount = decimal_to_minor(&input.row.amount).unwrap_or(0);
        let movement_id = format!("bankrow-{key}-0");
        let steps = vec![
            Stmt {
                sql: "INSERT INTO finance_bank_statements(id,company_id,bank_account,statement_number,statement_date,opening_minor,closing_minor,closing_fx_rate_micros,base_closing_minor,source_hash,imported_by,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12)".into(),
                binds: vec![
                    Bind::Text(statement_id.clone()),
                    Bind::Text(actor.company_id.clone()),
                    Bind::Text(input.bank_account.clone()),
                    Bind::Text(input.statement_number.clone()),
                    Bind::Text(input.statement_date.clone()),
                    Bind::I64(opening_minor),
                    Bind::I64(closing_minor),
                    Bind::I64(closing_fx_rate_micros),
                    Bind::I64(base_closing_minor),
                    Bind::Text(input.source_hash.clone()),
                    Bind::Text(actor.user_id.clone()),
                    Bind::I64(now_ms),
                ],
            },
            Stmt {
                sql: "INSERT INTO finance_bank_transactions(id,statement_id,company_id,transaction_date,external_id,description,amount_minor,currency) VALUES($1,$2,$3,$4,$5,$6,$7,$8)".into(),
                binds: vec![
                    Bind::Text(movement_id),
                    Bind::Text(statement_id.clone()),
                    Bind::Text(actor.company_id.clone()),
                    Bind::Text(input.row.transaction_date.clone()),
                    Bind::Text(input.row.external_id.clone()),
                    Bind::Text(input.row.description.clone().unwrap_or_default()),
                    Bind::I64(amount),
                    Bind::Text(input.row.currency.to_uppercase()),
                ],
            },
        ];
        let plan = BankImportPlan {
            steps,
            statement_id,
            opening_minor,
            closing_minor,
            closing_fx_rate_micros: Some(closing_fx_rate_micros),
            base_closing_minor: Some(base_closing_minor),
            digest: input.source_hash.clone(),
            amounts: vec![amount],
        };
        Box::pin(async move { Ok(plan) })
    }
}

struct ProbeOk;

impl StatutoryPort for ProbeOk {
    fn assert_ready<'a>(&'a self, actor: &'a RemitActor, _run_id: &'a str) -> RemitFuture<'a, ()> {
        Box::pin(async move { Ok(()) })
    }
}

impl ModulePort for ProbeOk {
    fn assert_enabled<'a>(
        &'a self,
        actor: &'a RemitActor,
        _module: &'a str,
    ) -> RemitFuture<'a, ()> {
        Box::pin(async move { Ok(()) })
    }
}

fn ports(pool: &DatabasePool) -> (Arc<PgOtherRemittances>, Arc<RemitPorts>) {
    let store = Arc::new(PgOtherRemittances::new(pool.clone()));
    let ports = Arc::new(RemitPorts {
        reads: store.clone() as Arc<dyn RemitReads>,
        journal: Arc::new(PlannerJournal),
        money: Arc::new(PlannerMoney),
        bank: Arc::new(PlannerBank),
        statutory: Arc::new(ProbeOk),
        module: Arc::new(ProbeOk),
        unit: store.clone() as Arc<dyn RemitUnit>,
    });
    (store, ports)
}

async fn context_and_version(store: &PgOtherRemittances, actor: &RemitActor) -> (String, i64) {
    let source = store
        .other_source(&actor.company_id, RUN)
        .await
        .unwrap()
        .expect("posted source image");
    let version = source.run_version();
    let state = store
        .finance_state(&actor.company_id, &source)
        .await
        .unwrap()
        .expect("finance state");
    (context_key(actor, &source, &state), version)
}

async fn import_evidence(
    ports: &RemitPorts,
    store: &PgOtherRemittances,
    actor: &RemitActor,
    kind: &str,
    liability_account_id: &str,
    amount_minor: i64,
    import_key: &str,
) -> BankImportPublic {
    let (context_key_value, version) = context_and_version(store, actor).await;
    let amount = minor_to_decimal(-amount_minor);
    import_bank_evidence(
        ports,
        actor,
        RUN,
        &BankImportInput {
            kind: kind.into(),
            liability_account_id: liability_account_id.into(),
            expected_run_version: version,
            context_key: context_key_value,
            reason:
                "Reviewed actual source-bound bank observation for this accrued Payroll account"
                    .into(),
            bank_account: "bank-1".into(),
            statement_number: format!("ST-{import_key}"),
            statement_date: "2026-10-01".into(),
            opening: "0".into(),
            closing: amount.clone(),
            closing_fx_rate: None,
            source_hash: format!("hash-{import_key}-fixture"),
            row: BankRow {
                external_id: format!("EXT-{import_key}"),
                transaction_date: "2026-10-01".into(),
                description: Some("Fixture bank observation".into()),
                amount,
                currency: "THB".into(),
            },
        },
        import_key,
        NOW,
    )
    .await
    .unwrap()
}

async fn remit_input(
    store: &PgOtherRemittances,
    actor: &RemitActor,
    kind: &str,
    liability_account_id: &str,
    amount_minor: i64,
    imported: &BankImportPublic,
) -> RemitOtherInput {
    let (context_key_value, version) = context_and_version(store, actor).await;
    RemitOtherInput {
        kind: kind.into(),
        liability_account_id: liability_account_id.into(),
        expected_run_version: version,
        context_key: context_key_value,
        reason: "Treasury settles the exact independently approved Payroll accrued account".into(),
        amount_minor,
        bank_account_id: "bank-1".into(),
        bank_transaction_id: imported.bank_transaction_id.clone(),
        bank_version: 1,
        bank_reference: format!(
            "EXT-{}",
            imported
                .bank_transaction_id
                .strip_prefix("bankrow-")
                .unwrap_or(&imported.bank_transaction_id)
                .strip_suffix("-0")
                .unwrap_or(
                    imported
                        .bank_transaction_id
                        .strip_prefix("bankrow-")
                        .unwrap_or(&imported.bank_transaction_id)
                )
        ),
    }
}

async fn count(pool: &DatabasePool, sql: &str) -> i64 {
    sqlx::query_scalar::<_, i64>(sqlx::AssertSqlSafe(sql.to_owned()))
        .fetch_one(pool.raw())
        .await
        .unwrap()
}

async fn image_counts(pool: &DatabasePool) -> (i64, i64, i64, i64, i64) {
    (
        count(
            pool,
            "SELECT count(*) FROM money_transaction_snapshots WHERE company_id='company'",
        )
        .await,
        count(
            pool,
            "SELECT count(*) FROM command_receipts WHERE operation='payroll.liability.remit'",
        )
        .await,
        count(
            pool,
            "SELECT count(*) FROM hr_payroll_statutory_remittances WHERE company_id='company' AND kind IN ('benefit','deduction_other','employer_other')",
        )
        .await,
        count(pool, "SELECT count(*) FROM finance_journals WHERE company_id='company'").await,
        count(
            pool,
            "SELECT count(*) FROM finance_bank_transactions WHERE company_id='company' AND match_status='matched'",
        )
        .await,
    )
}

#[test]
fn commit_key_truth_table() {
    assert!(!valid_commit_key("short"));
    assert!(valid_commit_key("fow-money_snapshot_insert-0badc0de"));
    assert!(valid_commit_key("fow-money_snapshot_insert-0BADC0DE"));
    assert!(valid_commit_key(&"a".repeat(180)));
    assert!(!valid_commit_key(&"a".repeat(181)));
    assert!(!valid_commit_key("bad key-1234"));
    let invalid = key_invalid();
    assert_eq!(invalid.kind, FailureKind::InvalidInput);
    assert_eq!(invalid.code, "COMMAND_KEY_REQUIRED");
}

#[tokio::test]
async fn other_remittance_key_legs_l1_l2_l2b_l3_l4() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        let (store, ports) = ports(&pool);
        let actor = actor();

        let imported = import_evidence(
            &ports, &store, &actor, "benefit", "acc-benefit", 500, "import-key-benefit-1",
        )
        .await;
        assert_eq!(imported.bank_transaction_id, "bankrow-import-key-benefit-1-0");
        let body = remit_input(&store, &actor, "benefit", "acc-benefit", 500, &imported).await;

        let before_malformed = image_counts(&pool).await;
        let malformed = remit_other(&ports, &actor, RUN, &body, "short", NOW)
            .await
            .unwrap_err();
        assert_eq!(malformed.kind, FailureKind::InvalidInput);
        assert_eq!(malformed.code, "COMMAND_KEY_REQUIRED");
        assert_eq!(image_counts(&pool).await, before_malformed);

        let command = "fow-money_snapshot_insert-0badc0de";
        let result = remit_other(&ports, &actor, RUN, &body, command, NOW)
            .await
            .unwrap();
        assert_eq!(result.id, format!("payroll-remit-{command}"));
        assert_eq!(result.run_id, RUN);
        assert_eq!(result.kind, "benefit");
        assert_eq!(result.liability_account_id, "acc-benefit");
        assert_eq!(result.amount_minor, 500);
        assert_eq!(result.remaining_minor, 700);
        assert_eq!(
            count(
                &pool,
                &format!(
                    "SELECT count(*) FROM money_transaction_snapshots WHERE company_id='company' AND source_type='payroll_other_remittance' AND source_id='{}'",
                    result.id
                ),
            )
            .await,
            1
        );
        assert_eq!(
            count(
                &pool,
                &format!(
                    "SELECT count(*) FROM command_receipts WHERE command_id='{command}' AND operation='payroll.liability.remit'"
                ),
            )
            .await,
            1
        );

        let committed = image_counts(&pool).await;
        let replay = remit_other(&ports, &actor, RUN, &body, command, NOW)
            .await
            .unwrap();
        assert_eq!(replay, result);
        assert_eq!(image_counts(&pool).await, committed);

        let upper_imported = import_evidence(
            &ports, &store, &actor, "deduction_other", "acc-deduction", 700, "import-key-deduction-1",
        )
        .await;
        let upper_body = remit_input(
            &store, &actor, "deduction_other", "acc-deduction", 700, &upper_imported,
        )
        .await;
        let upper_command = "fow-money_snapshot_insert-0BADC0DE";
        let upper = remit_other(&ports, &actor, RUN, &upper_body, upper_command, NOW)
            .await
            .unwrap();
        assert_eq!(upper.id, format!("payroll-remit-{upper_command}"));
        assert_eq!(upper.kind, "deduction_other");
        assert_eq!(upper.amount_minor, 700);
        assert_eq!(upper.remaining_minor, 0);
        let upper_committed = image_counts(&pool).await;
        let upper_replay = remit_other(&ports, &actor, RUN, &upper_body, upper_command, NOW)
            .await
            .unwrap();
        assert_eq!(upper_replay, upper);
        assert_eq!(image_counts(&pool).await, upper_committed);

        let collision_key = "fow-money_snapshot_insert-deadbeef";
        assert!(valid_commit_key(collision_key));
        sqlx::query(
            "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) VALUES($1,'finance.money.snapshot','owner',$2,'foreign-snapshot','{}',0,'{\"companyId\":\"company\"}')",
        )
        .bind(collision_key)
        .bind(repeat_str())
        .execute(pool.raw())
        .await
        .unwrap();
        let l3_imported = import_evidence(
            &ports, &store, &actor, "benefit", "acc-benefit", 100, "import-key-benefit-2",
        )
        .await;
        let l3_body = remit_input(&store, &actor, "benefit", "acc-benefit", 100, &l3_imported).await;
        let before_collision = image_counts(&pool).await;
        let collision = remit_other(&ports, &actor, RUN, &l3_body, collision_key, NOW)
            .await
            .unwrap_err();
        assert_eq!(collision.kind, FailureKind::Conflict);
        assert_eq!(collision.code, "IDEMPOTENCY_CONFLICT");
        assert_eq!(image_counts(&pool).await, before_collision);
        assert_eq!(
            count(
                &pool,
                &format!(
                    "SELECT count(*) FROM money_transaction_snapshots WHERE company_id='company' AND source_id='payroll-remit-{collision_key}'"
                ),
            )
            .await,
            0
        );
    })
    .await;
}
