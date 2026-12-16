pub mod http;

pub use http::{HttpError, HttpInbox, Transport, TransportResponse};

#[cfg(target_arch = "wasm32")]
pub use http::Browser;

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub id: u64,
    pub title: String,
    pub context: String,
    pub done: bool,
    pub href: Option<String>,
    pub source_id: Option<String>,
    pub created_at: Option<i64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Counts {
    pub loaded: usize,
    pub open: usize,
    pub done: usize,
    pub total_known: Option<usize>,
}

impl Counts {
    pub fn complete(&self) -> bool {
        self.total_known.is_some()
    }
}

pub trait InboxPort {
    fn items(&self) -> &[Item];
    fn complete(&mut self, id: u64) -> Result<(), String>;

    fn refresh(&mut self) -> Result<(), String> {
        Ok(())
    }

    fn flush_pending(&mut self) -> Result<(), String> {
        Ok(())
    }

    fn retry_pending(&mut self, id: u64) -> Result<(), String> {
        Err(format!("inbox item {id} is not pending"))
    }

    fn pending_completions(&self) -> Vec<u64> {
        Vec::new()
    }

    fn last_checked(&self) -> Option<i64> {
        None
    }

    fn session_expired(&self) -> bool {
        false
    }

    fn has_more(&self) -> bool {
        false
    }

    fn load_more(&mut self) -> Result<usize, String> {
        Ok(0)
    }

    fn counts(&self) -> Counts {
        let items = self.items();
        let done = items.iter().filter(|item| item.done).count();
        Counts {
            loaded: items.len(),
            open: items.len() - done,
            done,
            total_known: Some(items.len()),
        }
    }
}

pub struct MemoryInbox {
    items: Vec<Item>,
}

impl MemoryInbox {
    pub fn new(items: Vec<Item>) -> Self {
        Self { items }
    }

    fn sample() -> Self {
        Self::new(vec![
            Item {
                id: 1,
                title: "Approve the March payroll run for the Bangkok office".to_string(),
                context: "People & Payroll · 148 employees · net pay THB 4,280,500".to_string(),
                done: false,
                href: None,
                source_id: None,
                created_at: None,
            },
            Item {
                id: 2,
                title: "Release purchase order PO-10482 to the paper supplier".to_string(),
                context: "Procurement · Acme Stationery Co. · delivery due Friday".to_string(),
                done: false,
                href: None,
                source_id: None,
                created_at: None,
            },
            Item {
                id: 3,
                title: "Issue invoice INV-2026-0317 to Northstar Retail Group".to_string(),
                context: "Finance · THB 186,400 · payment terms Net 30".to_string(),
                done: false,
                href: None,
                source_id: None,
                created_at: None,
            },
            Item {
                id: 4,
                title: "Confirm the warehouse transfer for SKU-4410 to Chiang Mai".to_string(),
                context: "Inventory · 240 units · goods arrive Monday morning".to_string(),
                done: false,
                href: None,
                source_id: None,
                created_at: None,
            },
            Item {
                id: 5,
                title: "Schedule maintenance for compressor COMP-07 before the holiday shutdown"
                    .to_string(),
                context: "Maintenance · Plant 2 · technician Hex available Thursday".to_string(),
                done: false,
                href: None,
                source_id: None,
                created_at: None,
            },
        ])
    }
}

impl InboxPort for MemoryInbox {
    fn items(&self) -> &[Item] {
        &self.items
    }

    fn complete(&mut self, id: u64) -> Result<(), String> {
        let item = self
            .items
            .iter_mut()
            .find(|item| item.id == id)
            .ok_or_else(|| format!("inbox item {id} was not found"))?;
        if item.done {
            return Err(format!("inbox item {id} is already completed"));
        }
        item.done = true;
        Ok(())
    }
}

pub struct Inbox<P = MemoryInbox> {
    inner: P,
}

impl Inbox {
    pub fn sample() -> Self {
        Self::new(MemoryInbox::sample())
    }
}

impl<P: InboxPort> Inbox<P> {
    pub fn new(inner: P) -> Self {
        Self { inner }
    }

    pub fn items(&self) -> &[Item] {
        self.inner.items()
    }

    pub fn complete(&mut self, id: u64) -> Result<(), String> {
        self.inner.complete(id)
    }

    pub fn refresh(&mut self) -> Result<(), String> {
        self.inner.refresh()
    }

    pub fn flush_pending(&mut self) -> Result<(), String> {
        self.inner.flush_pending()
    }

    pub fn retry_pending(&mut self, id: u64) -> Result<(), String> {
        self.inner.retry_pending(id)
    }

    pub fn pending_completions(&self) -> Vec<u64> {
        self.inner.pending_completions()
    }

    pub fn last_checked(&self) -> Option<i64> {
        self.inner.last_checked()
    }

    pub fn session_expired(&self) -> bool {
        self.inner.session_expired()
    }

    pub fn has_more(&self) -> bool {
        self.inner.has_more()
    }

    pub fn load_more(&mut self) -> Result<usize, String> {
        self.inner.load_more()
    }

    pub fn counts(&self) -> Counts {
        self.inner.counts()
    }
}

#[cfg(test)]
mod tests {
    use super::{Inbox, InboxPort, MemoryInbox};

    #[test]
    fn sample_has_five_pending_items() {
        let inbox = Inbox::sample();

        assert_eq!(inbox.items().len(), 5);
        assert_eq!(
            inbox.items().iter().map(|item| item.id).collect::<Vec<_>>(),
            vec![1, 2, 3, 4, 5]
        );
        assert!(inbox.items().iter().all(|item| !item.done));
        assert!(inbox.items().iter().all(|item| !item.title.is_empty()));
        assert!(inbox.items().iter().all(|item| !item.context.is_empty()));
    }

    #[test]
    fn sample_items_carry_no_link_source_or_created_at() {
        let inbox = Inbox::sample();

        assert!(inbox
            .items()
            .iter()
            .all(|item| item.href.is_none()
                && item.source_id.is_none()
                && item.created_at.is_none()));
    }

    #[test]
    fn complete_marks_only_the_named_item_done() {
        let mut inbox = Inbox::sample();

        assert_eq!(inbox.complete(3), Ok(()));

        assert!(inbox.items()[2].done);
        assert_eq!(inbox.items().iter().filter(|item| item.done).count(), 1);
    }

    #[test]
    fn complete_unknown_id_errors_without_mutating() {
        let mut inbox = Inbox::sample();

        assert_eq!(
            inbox.complete(99),
            Err("inbox item 99 was not found".to_string())
        );
        assert!(inbox.items().iter().all(|item| !item.done));
    }

    #[test]
    fn completing_twice_errors_and_stays_done() {
        let mut inbox = Inbox::sample();

        assert_eq!(inbox.complete(1), Ok(()));
        assert_eq!(
            inbox.complete(1),
            Err("inbox item 1 is already completed".to_string())
        );
        assert!(inbox.items()[0].done);
    }

    #[test]
    fn sample_wrapper_has_no_pending_expiry_or_last_checked() {
        let mut inbox = Inbox::sample();

        assert_eq!(inbox.refresh(), Ok(()));
        assert_eq!(inbox.flush_pending(), Ok(()));
        assert_eq!(
            inbox.retry_pending(1),
            Err("inbox item 1 is not pending".to_string())
        );
        assert!(inbox.pending_completions().is_empty());
        assert_eq!(inbox.last_checked(), None);
        assert!(!inbox.session_expired());
    }

    #[test]
    fn memory_adapter_satisfies_the_port() {
        let mut port: Box<dyn InboxPort> = Box::new(MemoryInbox::sample());

        assert_eq!(port.items().len(), 5);
        assert_eq!(port.complete(5), Ok(()));
        assert!(port.items()[4].done);
    }
}
