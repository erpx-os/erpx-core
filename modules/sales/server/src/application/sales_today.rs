use crate::domain::customer_followup_work::CustomerFollowupWorkPurchases;
use crate::domain::sales_today::{
    CRM_LABEL, DOCUMENT_LABEL, FOLLOWUP_LABEL, SalesTodayAccess, SalesTodayQuery, SalesTodaySource,
    SalesTodayView, SalesTodayWorkItem, aggregate_today, validate_kind_access,
};
use erpx_platform_shared_server::public::BusinessError;
use std::collections::BTreeSet;
use std::future::Future;
use std::pin::Pin;

pub type SalesTodaySourcesFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub fn can_create_followup(
    can_sell: bool,
    purchases: Option<&CustomerFollowupWorkPurchases>,
) -> bool {
    can_sell
        && purchases.is_none_or(|purchases| {
            purchases.quotes.new_work || purchases.orders.new_work
        })
}

pub trait SalesTodaySources: Send {
    fn crm_work<'a>(&'a mut self) -> SalesTodaySourcesFuture<'a, Vec<SalesTodayWorkItem>>;

    fn followup_work<'a>(&'a mut self) -> SalesTodaySourcesFuture<'a, Vec<SalesTodayWorkItem>>;

    fn order_work<'a>(&'a mut self) -> SalesTodaySourcesFuture<'a, Vec<SalesTodayWorkItem>>;

    fn followup_ids<'a>(
        &'a mut self,
        order_id: &'a str,
    ) -> SalesTodaySourcesFuture<'a, Vec<String>>;
}

pub async fn sales_today<R: SalesTodaySources>(
    sources: &mut R,
    access: SalesTodayAccess,
    can_sell: bool,
    query: &SalesTodayQuery,
    now_ms: i64,
) -> Result<SalesTodayView, BusinessError> {
    validate_kind_access(query, access)?;
    let mut collected: Vec<SalesTodaySource> = Vec::new();
    if access.pipeline && matches!(query.kind.as_str(), "all" | "crm") {
        collected.push((CRM_LABEL.to_owned(), sources.crm_work().await));
    }
    if access.pipeline && matches!(query.kind.as_str(), "all" | "followups") {
        collected.push((FOLLOWUP_LABEL.to_owned(), sources.followup_work().await));
    }
    if access.documents && matches!(query.kind.as_str(), "all" | "documents") {
        collected.push((DOCUMENT_LABEL.to_owned(), sources.order_work().await));
    }
    let allowed = match query.order_id.as_deref().filter(|value| !value.is_empty()) {
        Some(order_id) => Some(
            sources
                .followup_ids(order_id)
                .await?
                .into_iter()
                .collect::<BTreeSet<_>>(),
        ),
        None => None,
    };
    Ok(aggregate_today(
        access,
        can_sell,
        query,
        collected,
        allowed.as_ref(),
        now_ms,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::customer_followup_work::{
        CustomerFollowupWorkPurchases, FollowupCapabilityPurchase,
    };
    use crate::domain::sales_today::{
        CrmItem, OrderFlow, OrderRow, access_denied, crm_item, order_item,
    };
    use std::sync::Mutex;

    fn item(id: &str, work_type: &str) -> SalesTodayWorkItem {
        SalesTodayWorkItem {
            id: id.to_owned(),
            work_type: work_type.to_owned(),
            title: format!("Title {id}"),
            detail: "Detail".to_owned(),
            href: format!("/{id}"),
            status: "open".to_owned(),
            queue: "todo".to_owned(),
            responsible_queue: Some("Sales team".to_owned()),
            next_action: Some("Call customer".to_owned()),
            due_at: None,
            blocker: None,
            updated_at: 100,
            relationships: vec!["team".to_owned()],
        }
    }

    fn block_on<F: std::future::Future>(future: F) -> F::Output {
        use std::task::{Context, Poll, Waker};
        let mut future = Box::pin(future);
        let mut cx = Context::from_waker(Waker::noop());
        loop {
            match future.as_mut().poll(&mut cx) {
                Poll::Ready(value) => return value,
                Poll::Pending => std::thread::yield_now(),
            }
        }
    }

    struct Fake {
        crm: Result<Vec<SalesTodayWorkItem>, BusinessError>,
        followups: Result<Vec<SalesTodayWorkItem>, BusinessError>,
        orders: Result<Vec<SalesTodayWorkItem>, BusinessError>,
        ids: Result<Vec<String>, BusinessError>,
        calls: Mutex<Vec<String>>,
    }

    impl Fake {
        fn full() -> Self {
            Self {
                crm: Ok(vec![item("l1", "crm_lead")]),
                followups: Ok(vec![item("f1", "customer_followup")]),
                orders: Ok(vec![item("o1", "order")]),
                ids: Ok(vec!["f1".to_owned()]),
                calls: Mutex::new(Vec::new()),
            }
        }
    }

    impl SalesTodaySources for Fake {
        fn crm_work<'a>(&'a mut self) -> SalesTodaySourcesFuture<'a, Vec<SalesTodayWorkItem>> {
            self.calls.lock().unwrap().push("crm".to_owned());
            let result = std::mem::replace(&mut self.crm, Ok(Vec::new()));
            Box::pin(async move { result })
        }

        fn followup_work<'a>(&'a mut self) -> SalesTodaySourcesFuture<'a, Vec<SalesTodayWorkItem>> {
            self.calls.lock().unwrap().push("followups".to_owned());
            let result = std::mem::replace(&mut self.followups, Ok(Vec::new()));
            Box::pin(async move { result })
        }

        fn order_work<'a>(&'a mut self) -> SalesTodaySourcesFuture<'a, Vec<SalesTodayWorkItem>> {
            self.calls.lock().unwrap().push("orders".to_owned());
            let result = std::mem::replace(&mut self.orders, Ok(Vec::new()));
            Box::pin(async move { result })
        }

        fn followup_ids<'a>(
            &'a mut self,
            order_id: &'a str,
        ) -> SalesTodaySourcesFuture<'a, Vec<String>> {
            self.calls.lock().unwrap().push(format!("ids:{order_id}"));
            let result = std::mem::replace(&mut self.ids, Ok(Vec::new()));
            Box::pin(async move { result })
        }
    }

    fn access() -> SalesTodayAccess {
        SalesTodayAccess {
            pipeline: true,
            documents: true,
        }
    }

    #[test]
    fn all_kind_reads_each_granted_source_once() {
        let mut fake = Fake::full();
        let view = block_on(sales_today(
            &mut fake,
            access(),
            true,
            &SalesTodayQuery {
                owner: "team".to_owned(),
                status: "open".to_owned(),
                ..SalesTodayQuery::default()
            },
            42,
        ))
        .unwrap();
        assert_eq!(view.items.len(), 3);
        assert!(view.unavailable.is_empty());
        assert_eq!(view.observed_at, 42);
        assert_eq!(
            fake.calls.lock().unwrap().as_slice(),
            ["crm", "followups", "orders"]
        );
    }

    #[test]
    fn kind_selects_only_its_source_and_denied_kind_never_reads() {
        let mut fake = Fake::full();
        let view = block_on(sales_today(
            &mut fake,
            access(),
            false,
            &SalesTodayQuery {
                kind: "documents".to_owned(),
                owner: "team".to_owned(),
                status: "open".to_owned(),
                ..SalesTodayQuery::default()
            },
            1,
        ))
        .unwrap();
        assert_eq!(
            view.items
                .iter()
                .map(|row| row.id.as_str())
                .collect::<Vec<_>>(),
            ["o1"]
        );
        assert_eq!(fake.calls.lock().unwrap().as_slice(), ["orders"]);
        let mut denied = Fake::full();
        let error = block_on(sales_today(
            &mut denied,
            SalesTodayAccess {
                pipeline: false,
                documents: true,
            },
            true,
            &SalesTodayQuery {
                kind: "followups".to_owned(),
                ..SalesTodayQuery::default()
            },
            1,
        ))
        .unwrap_err();
        assert_eq!(error, access_denied());
        assert!(denied.calls.lock().unwrap().is_empty());
    }

    #[test]
    fn failed_source_is_unavailable_while_siblings_still_serve() {
        let mut fake = Fake::full();
        fake.crm = Err(access_denied());
        let view = block_on(sales_today(
            &mut fake,
            access(),
            true,
            &SalesTodayQuery {
                owner: "team".to_owned(),
                status: "open".to_owned(),
                ..SalesTodayQuery::default()
            },
            1,
        ))
        .unwrap();
        assert_eq!(view.unavailable, vec![CRM_LABEL.to_owned()]);
        assert_eq!(view.items.len(), 2);
    }

    #[test]
    fn linked_order_restricts_followups_and_id_failure_propagates() {
        let mut fake = Fake::full();
        fake.ids = Ok(vec!["f9".to_owned()]);
        let view = block_on(sales_today(
            &mut fake,
            access(),
            true,
            &SalesTodayQuery {
                owner: "team".to_owned(),
                status: "open".to_owned(),
                order_id: Some("o1".to_owned()),
                ..SalesTodayQuery::default()
            },
            1,
        ))
        .unwrap();
        assert_eq!(view.items.len(), 2);
        assert!(
            fake.calls
                .lock()
                .unwrap()
                .iter()
                .any(|call| call == "ids:o1")
        );
        let mut failing = Fake::full();
        failing.ids = Err(access_denied());
        let error = block_on(sales_today(
            &mut failing,
            access(),
            true,
            &SalesTodayQuery {
                order_id: Some("o1".to_owned()),
                ..SalesTodayQuery::default()
            },
            1,
        ))
        .unwrap_err();
        assert_eq!(error, access_denied());
    }

    #[test]
    fn order_and_followup_failures_are_unavailable_while_siblings_serve() {
        let query = SalesTodayQuery {
            owner: "team".to_owned(),
            status: "open".to_owned(),
            ..SalesTodayQuery::default()
        };
        let mut fake = Fake::full();
        fake.orders = Err(access_denied());
        let view = block_on(sales_today(&mut fake, access(), true, &query, 1)).unwrap();
        assert_eq!(view.unavailable, vec![DOCUMENT_LABEL.to_owned()]);
        assert_eq!(view.items.len(), 2);
        let mut fake = Fake::full();
        fake.followups = Err(access_denied());
        let view = block_on(sales_today(&mut fake, access(), true, &query, 1)).unwrap();
        assert_eq!(view.unavailable, vec![FOLLOWUP_LABEL.to_owned()]);
        assert_eq!(view.items.len(), 2);
    }

    #[test]
    fn mapped_crm_and_order_items_reach_the_today_view() {
        let mut fake = Fake::full();
        fake.crm = Ok(vec![crm_item(&CrmItem {
            id: "l1".to_owned(),
            kind: "crm_lead".to_owned(),
            title: "Lead · Deal".to_owned(),
            detail: "Brief".to_owned(),
            href: "/crm/l1".to_owned(),
            status: "open".to_owned(),
            queue: "todo".to_owned(),
            responsible_queue: "Assigned salesperson".to_owned(),
            next_action: "Qualify customer needs or record disqualification".to_owned(),
            due_at: 1_790_035_200_000,
            blocker: None,
            updated_at: 100,
            relationships: vec!["assigned".to_owned()],
        })]);
        fake.orders = Ok(vec![order_item(
            &OrderRow {
                id: "o1".to_owned(),
                number: "Q-1".to_owned(),
                customer_name: "Acme".to_owned(),
                kind: "quote".to_owned(),
                state: "confirmed".to_owned(),
                due_date: Some("2026-09-22".to_owned()),
                updated_at: 300,
                created_by: Some("owner".to_owned()),
            },
            &OrderFlow {
                can_act: true,
                current_action: Some("Approve quote".to_owned()),
                current_team_name: Some("Sales team".to_owned()),
                blocker: None,
            },
            "owner",
        )]);
        let view = block_on(sales_today(
            &mut fake,
            access(),
            true,
            &SalesTodayQuery {
                owner: "team".to_owned(),
                status: "open".to_owned(),
                ..SalesTodayQuery::default()
            },
            1,
        ))
        .unwrap();
        assert_eq!(view.items.len(), 3);
        assert!(view.unavailable.is_empty());
        let crm = view.items.iter().find(|row| row.id == "l1").unwrap();
        assert_eq!(crm.work_type, "crm_lead");
        assert_eq!(crm.due_at, Some(1_790_035_200_000));
        let order = view.items.iter().find(|row| row.id == "o1").unwrap();
        assert_eq!(order.title, "Q-1 · Acme");
        assert_eq!(order.href, "/commerce/orders/o1?view=quote");
        assert_eq!(order.queue, "todo");
    }

    #[test]
    fn followup_gate_matches_retained_any_of_new_work() {
        fn purchase(new_work: bool) -> FollowupCapabilityPurchase {
            FollowupCapabilityPurchase {
                new_work,
                settle_existing: false,
                history: true,
            }
        }
        assert!(!can_create_followup(false, None));
        assert!(can_create_followup(true, None));
        let quotes = CustomerFollowupWorkPurchases {
            quotes: purchase(true),
            orders: purchase(false),
        };
        assert!(can_create_followup(true, Some(&quotes)));
        assert!(!can_create_followup(false, Some(&quotes)));
        let orders = CustomerFollowupWorkPurchases {
            quotes: purchase(false),
            orders: purchase(true),
        };
        assert!(can_create_followup(true, Some(&orders)));
        let drained = CustomerFollowupWorkPurchases {
            quotes: purchase(false),
            orders: purchase(false),
        };
        assert!(!can_create_followup(true, Some(&drained)));
    }
}
