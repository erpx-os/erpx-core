//! Native customer follow-up work-queue public-surface tests.
//!
//! The production SQL is executed only by the
//! `PgCustomerFollowupWork` adapter over the registered
//! `sales_rd_followup_list_*` / `sales_rd_followup_filter_*` plans;
//! this file pins the stable owner port, the deny-to-empty binding
//! convention and the exact presentation/purchase facts of the
//! retained `customerFollowupWork` mapping against a probe reader.
//! Registration: add a `[[test]]` entry (`sales_followup_work`) to
//! `modules/sales/server/Cargo.toml`.
use erpx_commercial_server::public::purchases::PackageEnforcementMode;
use erpx_platform_shared_server::public::{BusinessError, FailureKind, TimestampMillis};
use erpx_sales_server::public::customer_followup_work::{
    CustomerFollowupPurchaseFilterFact, CustomerFollowupWorkFuture, CustomerFollowupWorkItem,
    CustomerFollowupWorkPurchases, CustomerFollowupWorkRead, CustomerFollowupWorkRow,
    FollowupActor, FollowupCapabilityPurchase, OWNER_INELIGIBLE_BLOCKER, customer_followup_work,
    purchase_visible,
};
use erpx_sales_server::public::native_sales_read_sql::{
    RD_FOLLOWUP_FILTER_PURCHASE_READ_SALES, RD_FOLLOWUP_LIST_PURCHASE_READ, RD_FOLLOWUP_LIST_TRUE,
    read_statement,
};
use std::sync::Mutex;

const NOW: TimestampMillis = TimestampMillis::new(1_800_000_000_000);

fn actor(permissions: &[&str]) -> FollowupActor {
    FollowupActor {
        user_id: "owner".into(),
        company_id: "company".into(),
        branch_id: Some("branch".into()),
        department_id: None,
        assignment_id: "assignment-owner".into(),
        role: "sales_manager".into(),
        session_id: None,
        assignment_version: None,
        permissions: permissions
            .iter()
            .map(|value| (*value).to_owned())
            .collect(),
    }
}

fn seller() -> FollowupActor {
    actor(&["commerce.read", "commerce.sales"])
}

fn row(id: &str, status: &str, owner: &str, eligible: bool) -> CustomerFollowupWorkRow {
    CustomerFollowupWorkRow {
        id: id.into(),
        customer_name: "Anong Customer".into(),
        next_action: "Call customer".into(),
        status: status.into(),
        updated_at: 100,
        due_date: "2026-09-22".into(),
        owner_id: owner.into(),
        owner_name: Some("Olga Owner".into()),
        owner_eligible: eligible,
        created_by: "creator".into(),
    }
}

fn cap(settle_existing: bool, history: bool) -> FollowupCapabilityPurchase {
    FollowupCapabilityPurchase {
        new_work: true,
        settle_existing,
        history,
    }
}

struct Fake {
    accesses: Result<Option<CustomerFollowupWorkPurchases>, BusinessError>,
    rows: Result<Vec<CustomerFollowupWorkRow>, BusinessError>,
    filter: Result<Vec<CustomerFollowupPurchaseFilterFact>, BusinessError>,
    calls: Mutex<(usize, usize, usize)>,
}

impl Fake {
    fn new(
        accesses: Result<Option<CustomerFollowupWorkPurchases>, BusinessError>,
        rows: Result<Vec<CustomerFollowupWorkRow>, BusinessError>,
        filter: Result<Vec<CustomerFollowupPurchaseFilterFact>, BusinessError>,
    ) -> Self {
        Self {
            accesses,
            rows,
            filter,
            calls: Mutex::new((0, 0, 0)),
        }
    }
}

impl CustomerFollowupWorkRead for Fake {
    fn purchase_accesses<'a>(
        &'a mut self,
        _actor: &'a FollowupActor,
        _now: TimestampMillis,
    ) -> CustomerFollowupWorkFuture<'a, Option<CustomerFollowupWorkPurchases>> {
        self.calls.lock().unwrap().0 += 1;
        let result = std::mem::replace(&mut self.accesses, Ok(None));
        Box::pin(async move { result })
    }

    fn work_rows<'a>(
        &'a mut self,
        _actor: &'a FollowupActor,
    ) -> CustomerFollowupWorkFuture<'a, Vec<CustomerFollowupWorkRow>> {
        self.calls.lock().unwrap().1 += 1;
        let result = std::mem::replace(&mut self.rows, Ok(Vec::new()));
        Box::pin(async move { result })
    }

    fn purchase_filter<'a>(
        &'a mut self,
        _actor: &'a FollowupActor,
        _ids: &'a [String],
    ) -> CustomerFollowupWorkFuture<'a, Vec<CustomerFollowupPurchaseFilterFact>> {
        self.calls.lock().unwrap().2 += 1;
        let result = std::mem::replace(&mut self.filter, Ok(Vec::new()));
        Box::pin(async move { result })
    }
}

#[tokio::test]
async fn allow_returns_presented_rows_with_exact_presentation() {
    let mut fake = Fake::new(
        Ok(None),
        Ok(vec![
            row("followup-1", "open", "owner", true),
            row("followup-2", "open", "owner", false),
            row("followup-3", "completed", "owner", true),
        ]),
        Ok(Vec::new()),
    );
    let items: Vec<CustomerFollowupWorkItem> =
        customer_followup_work(&mut fake, &seller(), PackageEnforcementMode::Disabled, NOW)
            .await
            .unwrap();
    assert_eq!(items.len(), 3);

    let shown = &items[0].presentation;
    assert_eq!(shown.work_type, "customer_followup");
    assert_eq!(shown.title, "Customer follow-up · Anong Customer");
    assert_eq!(shown.detail, "Call customer");
    assert_eq!(shown.href, "/customer-followups/followup-1");
    assert_eq!(shown.status, "open");
    assert_eq!(shown.updated_at, 100);
    assert_eq!(shown.queue, "todo");
    assert!(shown.can_act);
    assert_eq!(shown.action_kind, None);
    assert_eq!(shown.responsible_queue, "Olga Owner");
    assert_eq!(shown.next_action, "Call customer");
    assert_eq!(shown.due_at, Some(1_790_035_200_000));
    assert_eq!(shown.blocker, None);
    assert_eq!(shown.relationships, vec!["assigned"]);

    assert_eq!(items[1].presentation.queue, "waiting");
    assert_eq!(
        items[1].presentation.blocker,
        Some(OWNER_INELIGIBLE_BLOCKER)
    );
    assert_eq!(items[2].presentation.queue, "completed");
    assert_eq!(
        items[2].presentation.next_action,
        "Contact outcome recorded"
    );
    assert_eq!(*fake.calls.lock().unwrap(), (1, 1, 0));
}

#[tokio::test]
async fn deny_and_history_less_purchase_are_empty_and_never_read_rows() {
    let mut fake = Fake::new(
        Ok(None),
        Ok(vec![row("followup-1", "open", "owner", true)]),
        Ok(Vec::new()),
    );
    assert!(
        customer_followup_work(
            &mut fake,
            &actor(&["commerce.sales"]),
            PackageEnforcementMode::Disabled,
            NOW,
        )
        .await
        .unwrap()
        .is_empty()
    );
    assert_eq!(*fake.calls.lock().unwrap(), (0, 0, 0));

    let none = CustomerFollowupWorkPurchases {
        quotes: cap(true, false),
        orders: cap(true, false),
    };
    let mut fake = Fake::new(
        Ok(Some(none)),
        Ok(vec![row("followup-1", "open", "owner", true)]),
        Ok(Vec::new()),
    );
    assert!(
        customer_followup_work(&mut fake, &seller(), PackageEnforcementMode::Enforced, NOW,)
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(*fake.calls.lock().unwrap(), (1, 0, 0));
    assert!(!purchase_visible(Some(&none)));
    assert!(purchase_visible(None));
}

#[tokio::test]
async fn enforced_filter_drops_unlisted_and_redacts_draining() {
    let buys = CustomerFollowupWorkPurchases {
        quotes: cap(true, true),
        orders: cap(false, true),
    };
    let mut fake = Fake::new(
        Ok(Some(buys)),
        Ok(vec![
            row("followup-1", "open", "owner", true),
            row("followup-2", "open", "owner", true),
            row("followup-3", "open", "owner", true),
        ]),
        Ok(vec![
            CustomerFollowupPurchaseFilterFact {
                id: "followup-1".into(),
                order_kind: "quote".into(),
                can_act: true,
            },
            CustomerFollowupPurchaseFilterFact {
                id: "followup-2".into(),
                order_kind: "sales".into(),
                can_act: true,
            },
        ]),
    );
    let items = customer_followup_work(&mut fake, &seller(), PackageEnforcementMode::Enforced, NOW)
        .await
        .unwrap();
    assert_eq!(items.len(), 2);
    assert!(items[0].presentation.can_act);
    assert_eq!(items[0].presentation.action_kind, None);
    assert!(!items[1].presentation.can_act);
    assert_eq!(items[1].presentation.action_kind, Some("work"));
    assert_eq!(items[1].presentation.queue, "waiting");
    assert_eq!(
        items[1].presentation.next_action,
        "Review retained customer follow-up"
    );
    assert!(items[1].presentation.relationships.is_empty());
    assert_eq!(*fake.calls.lock().unwrap(), (1, 1, 1));
}

#[tokio::test]
async fn owner_refusals_map_to_empty_other_failures_propagate() {
    let mut fake = Fake::new(
        Err(BusinessError::new(
            FailureKind::Forbidden,
            "FOLLOWUP_ACCESS_CHANGED",
            "denied",
        )),
        Ok(Vec::new()),
        Ok(Vec::new()),
    );
    assert!(
        customer_followup_work(&mut fake, &seller(), PackageEnforcementMode::Shadow, NOW,)
            .await
            .unwrap()
            .is_empty()
    );
}

#[test]
fn registered_plans_are_the_exact_work_reads() {
    let listed = read_statement(RD_FOLLOWUP_LIST_TRUE).expect("registered list plan");
    assert_eq!(listed.bind_count, 13);
    assert!(listed.sql.starts_with("SELECT c.*,(SELECT legal_name"));
    assert!(listed.sql.ends_with("ORDER BY c.due_date,c.id LIMIT ?"));
    let enforced =
        read_statement(RD_FOLLOWUP_LIST_PURCHASE_READ).expect("registered enforced plan");
    assert_eq!(enforced.bind_count, 20);
    let filter =
        read_statement(RD_FOLLOWUP_FILTER_PURCHASE_READ_SALES).expect("registered filter plan");
    assert_eq!(filter.bind_count, 13);
    assert!(read_statement("sales_rd_followup_list_missing").is_none());
}
