//! Owner-side Quality work port and detail-core repository method over real
//! leased PostgreSQL units. No composition mount or legacy consumer is used.
#[path = "../../support/quality/quality-facts.rs"]
mod facts;
#[path = "../../support/rust-postgres.rs"]
mod fixture;
use erpx_platform_shared_server::public::{
    BusinessError, CompanyId, FailureKind, RecordId, UserId,
};
use erpx_quality_server::public::quality_http::{PgQualityRead, lock_quality_read_sources};
use erpx_quality_server::public::quality_read::{
    QualityActor, QualityReadRepository, quality_detail_core_from_source,
};
use erpx_quality_server::public::quality_work::{
    FnSourceAccess, MappedSourceAccess, PgQualityWork, QualitySourceAccess, SourceAccess,
    quality_work, read_quality_hold_rows,
};

fn company() -> CompanyId {
    CompanyId::new("company").unwrap()
}

fn branch() -> RecordId {
    RecordId::new("branch").unwrap()
}

fn actor() -> QualityActor {
    QualityActor {
        user_id: UserId::new("inspector").unwrap(),
        company_id: company(),
        branch_id: Some(branch()),
        department_id: None,
        permissions: vec!["quality.read".into(), "quality.inspect".into()],
    }
}

#[tokio::test]
async fn quality_work_and_detail_core_read_the_same_scoped_hold_unit() {
    fixture::with_database(2, |pool| async move {
        facts::setup(&pool).await;
        facts::hold(&pool, "work-hold").await;
        facts::specification(&pool, "spec").await;
        facts::inspection(&pool, "work-hold", "inspection", "pass").await;

        let mut tx = pool.raw().begin().await.unwrap();
        sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
            .execute(&mut *tx)
            .await
            .unwrap();
        lock_quality_read_sources(&mut tx).await.unwrap();
        sqlx::query("UPDATE inventory_quality_holds SET spec_id='spec', spec_version=2 WHERE id='work-hold'")
            .execute(&mut *tx)
            .await
            .unwrap();
        let mut read = PgQualityRead {
            connection: &mut tx,
        };
        let actor = actor();

        let core = read
            .detail_core(&actor.company_id, actor.branch_id.as_ref(), "work-hold")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(core.hold.id, "work-hold");
        assert_eq!(core.inspections.len(), 1);
        assert_eq!(core.spec_metrics.len(), 2);
        assert!(core.alerts.is_empty());
        // Cancellation history is deliberately absent from the core port.
        let detail = quality_detail_core_from_source(&actor, core).unwrap();
        assert_eq!(detail.hold.hold.id, "work-hold");
        assert_eq!(detail.hold.next_action, "Record an independent inspection");

        let open = FnSourceAccess::new(|_| None);
        let allowed = quality_work(&actor, &mut read, &open).await.unwrap();
        assert_eq!(allowed.items.len(), 1);
        let item = &allowed.items[0];
        assert_eq!(item.id, "work-hold");
        assert_eq!(item.status, "held");
        assert!(item.can_act);
        assert_eq!(item.queue, "todo");
        assert_eq!(item.source.href, "/quality/work-hold");
        assert_eq!(item.due_at, Some(1_794_268_800_000));
        assert!(item.blocker.is_some());

        let gated = MappedSourceAccess::new().with(
            "work-hold",
            Some(QualitySourceAccess {
                new_work: true,
                settle_existing: false,
                history: true,
                revision: "rev-1".into(),
            }),
        );
        let downgraded = quality_work(&actor, &mut read, &gated).await.unwrap();
        assert_eq!(downgraded.items.len(), 1);
        let item = &downgraded.items[0];
        assert!(!item.can_act);
        assert_eq!(item.action_kind, "work");
        assert_eq!(item.queue, "waiting");
        assert!(item.relationships.is_empty());

        // History denied hides the item from the projection entirely,
        // unlike the settle-existing downgrade above.
        let historyless = MappedSourceAccess::new().with(
            "work-hold",
            Some(QualitySourceAccess {
                new_work: true,
                settle_existing: true,
                history: false,
                revision: "rev-1".into(),
            }),
        );
        let hidden = quality_work(&actor, &mut read, &historyless).await.unwrap();
        assert!(hidden.items.is_empty());

        let foreign = QualityActor {
            company_id: CompanyId::new("foreign").unwrap(),
            ..actor.clone()
        };
        let none = quality_work(&foreign, &mut read, &open).await.unwrap();
        assert!(none.items.is_empty());

        tx.rollback().await.unwrap();
    })
    .await;
}

fn ids(rows: &[erpx_quality_server::public::quality_read::QualityHold]) -> Vec<String> {
    rows.iter().map(|row| row.id.clone()).collect()
}

fn source_access(new_work: bool, settle_existing: bool, history: bool) -> QualitySourceAccess {
    QualitySourceAccess {
        new_work,
        settle_existing,
        history,
        revision: "rev-1".into(),
    }
}

#[tokio::test]
async fn quality_hold_rows_port_scopes_purchase_and_same_person() {
    fixture::with_database(2, |pool| async move {
        facts::setup(&pool).await;
        facts::hold(&pool, "work-hold").await;
        facts::hold_in_branch(&pool, "other-hold", "branch-other").await;

        let mut tx = pool.raw().begin().await.unwrap();
        sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
            .execute(&mut *tx)
            .await
            .unwrap();
        lock_quality_read_sources(&mut tx).await.unwrap();

        let actor = actor();
        let open = FnSourceAccess::new(|_| None);

        // Branch scope admits only the branch hold, with raw person facts.
        let rows = read_quality_hold_rows(&mut tx, &actor, &open)
            .await
            .unwrap();
        assert_eq!(ids(&rows), vec!["work-hold"]);
        assert_eq!(rows[0].created_by, "maker");
        assert_eq!(rows[0].branch_id, "branch");
        assert_eq!(rows[0].status.as_str(), "held");

        // The Pg adapter struct binds the same caller connection and read.
        {
            let mut port = PgQualityWork::new(&mut tx);
            assert_eq!(port.hold_rows(&actor, &open).await.unwrap(), rows);
        }

        // Company scope sees both branches; the other branch sees only its own.
        let company = QualityActor {
            branch_id: None,
            ..actor.clone()
        };
        let mut both = ids(&read_quality_hold_rows(&mut tx, &company, &open)
            .await
            .unwrap());
        both.sort();
        assert_eq!(both, vec!["other-hold", "work-hold"]);
        let other_branch = QualityActor {
            branch_id: Some(RecordId::new("branch-other").unwrap()),
            ..actor.clone()
        };
        assert_eq!(
            ids(&read_quality_hold_rows(&mut tx, &other_branch, &open)
                .await
                .unwrap()),
            vec!["other-hold"]
        );

        // Foreign company, missing permission and department scope deny to
        // empty rows, never an error.
        let foreign = QualityActor {
            company_id: CompanyId::new("foreign").unwrap(),
            ..actor.clone()
        };
        assert!(
            read_quality_hold_rows(&mut tx, &foreign, &open)
                .await
                .unwrap()
                .is_empty()
        );
        let unreadable = QualityActor {
            permissions: Vec::new(),
            ..actor.clone()
        };
        assert!(
            read_quality_hold_rows(&mut tx, &unreadable, &open)
                .await
                .unwrap()
                .is_empty()
        );
        let department = QualityActor {
            department_id: Some(RecordId::new("department").unwrap()),
            ..actor.clone()
        };
        assert!(
            read_quality_hold_rows(&mut tx, &department, &open)
                .await
                .unwrap()
                .is_empty()
        );

        // Purchase axes: history=false hides only that hold; a missing entry
        // admits; settle/new-work never filter rows at this boundary.
        let historyless =
            MappedSourceAccess::new().with("work-hold", Some(source_access(true, true, false)));
        assert!(
            read_quality_hold_rows(&mut tx, &actor, &historyless)
                .await
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            ids(&read_quality_hold_rows(&mut tx, &company, &historyless)
                .await
                .unwrap()),
            vec!["other-hold"]
        );
        let settling =
            MappedSourceAccess::new().with("work-hold", Some(source_access(false, false, true)));
        assert_eq!(
            ids(&read_quality_hold_rows(&mut tx, &actor, &settling)
                .await
                .unwrap()),
            vec!["work-hold"]
        );

        // Same-person independence: the creator-actor receives the identical
        // raw rows as the inspector; identity is applied by the caller.
        let creator = QualityActor {
            user_id: UserId::new("maker").unwrap(),
            ..actor.clone()
        };
        assert_eq!(
            read_quality_hold_rows(&mut tx, &creator, &open)
                .await
                .unwrap(),
            rows
        );

        // A failing source gate fails the read closed with its own error.
        struct Failing;
        impl SourceAccess for Failing {
            fn source_access(
                &self,
                _hold_id: &str,
            ) -> Result<Option<QualitySourceAccess>, BusinessError> {
                Err(BusinessError::new(
                    FailureKind::Unavailable,
                    "QUALITY_SOURCE_UNAVAILABLE",
                    "Source facts unavailable.",
                ))
            }
        }
        let error = read_quality_hold_rows(&mut tx, &actor, &Failing)
            .await
            .unwrap_err();
        assert_eq!(error.code, "QUALITY_SOURCE_UNAVAILABLE");

        tx.rollback().await.unwrap();
    })
    .await;
}
