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
    use crate::domain::sales_today::access_denied;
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
}
