use std::cell::RefCell;

use sha2::{Digest, Sha256};

pub const MAX_TRIES: u32 = 6;

const TAG: &str = "erpx-client-outbox/v2";
const MAX_TEXT: usize = 256;
const MAX_BODY: usize = 65_536;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    Bad,
    Clash,
    Missing,
    State,
}

impl Error {
    pub fn code(self) -> &'static str {
        match self {
            Self::Bad => "OUTBOX_INVALID",
            Self::Clash => "OUTBOX_KEY_CLASH",
            Self::Missing => "OUTBOX_ENTRY_MISSING",
            Self::State => "OUTBOX_BAD_STATE",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum State {
    Pending,
    Claimed,
    Acked,
    Dead,
    ServerWins,
    Manual,
}

impl State {
    fn name(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Claimed => "claimed",
            Self::Acked => "acked",
            Self::Dead => "dead",
            Self::ServerWins => "server-wins",
            Self::Manual => "manual",
        }
    }

    fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "pending" => Self::Pending,
            "claimed" => Self::Claimed,
            "acked" => Self::Acked,
            "dead" => Self::Dead,
            "server-wins" => Self::ServerWins,
            "manual" => Self::Manual,
            _ => return None,
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Draft {
    pub company: String,
    pub key: String,
    pub op: String,
    pub target: String,
    pub base: i64,
    pub body: String,
}

impl Draft {
    pub fn new(
        company: impl Into<String>,
        key: impl Into<String>,
        op: impl Into<String>,
        target: impl Into<String>,
        base: i64,
        body: impl Into<String>,
    ) -> Option<Self> {
        let draft = Self {
            company: company.into(),
            key: key.into(),
            op: op.into(),
            target: target.into(),
            base,
            body: body.into(),
        };
        draft.valid().then_some(draft)
    }

    fn valid(&self) -> bool {
        ok_text(&self.company)
            && ok_text(&self.key)
            && ok_text(&self.op)
            && ok_text(&self.target)
            && self.base >= 0
            && !self.body.is_empty()
            && self.body.len() <= MAX_BODY
            && serde_json::from_str::<serde_json::Value>(&self.body).is_ok()
    }

    fn hash(&self) -> String {
        digest(&self.body)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub seq: u64,
    pub company: String,
    pub key: String,
    pub op: String,
    pub target: String,
    pub base: i64,
    pub body: String,
    pub hash: String,
    pub state: State,
    pub tries: u32,
    pub next: i64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Queued {
    Added(u64),
    Again(u64),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Fact {
    pub ver: i64,
    pub sealed: bool,
    pub money: bool,
    pub live: bool,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Lease {
    pub exp: Option<i64>,
    pub now: Option<i64>,
    pub checked: Option<i64>,
    pub company: Option<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Plan {
    Replay,
    Server,
    Manual,
}

pub fn classify(entry: &Entry, fact: &Fact) -> Result<Plan, Error> {
    classify_leased(entry, fact, &Lease::default())
}

pub fn classify_leased(entry: &Entry, fact: &Fact, lease: &Lease) -> Result<Plan, Error> {
    if fact.ver < 0 {
        return Err(Error::Bad);
    }
    match entry.state {
        State::Pending | State::Claimed => {}
        _ => return Err(Error::State),
    }
    if !fact.live
        || crate::lease_expired_at(lease.exp, lease.now, lease.checked)
        || lease
            .company
            .as_deref()
            .is_some_and(|company| company != entry.company)
    {
        return Ok(Plan::Manual);
    }
    if fact.ver <= entry.base {
        return Ok(Plan::Replay);
    }
    if fact.sealed {
        return Ok(Plan::Server);
    }
    Ok(Plan::Manual)
}

pub trait Store {
    fn read(&self) -> Option<String>;
    fn write(&self, text: &str) -> Result<(), Error>;
}

pub struct MemStore {
    text: RefCell<Option<String>>,
}

impl MemStore {
    pub fn new() -> Self {
        Self {
            text: RefCell::new(None),
        }
    }
}

impl Default for MemStore {
    fn default() -> Self {
        Self::new()
    }
}

impl Store for MemStore {
    fn read(&self) -> Option<String> {
        self.text.borrow().clone()
    }

    fn write(&self, text: &str) -> Result<(), Error> {
        *self.text.borrow_mut() = Some(text.to_owned());
        Ok(())
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Outbox {
    items: Vec<Entry>,
    next: u64,
    mark: Option<i64>,
}

impl Outbox {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn entries(&self) -> &[Entry] {
        &self.items
    }

    pub fn get(&self, seq: u64) -> Option<&Entry> {
        self.items.iter().find(|entry| entry.seq == seq)
    }

    pub fn add(&mut self, draft: Draft, now: i64) -> Result<Queued, Error> {
        if !draft.valid() || now < 0 {
            return Err(Error::Bad);
        }
        let hash = draft.hash();
        if let Some(found) = self.items.iter().find(|entry| entry.key == draft.key) {
            return if found.hash == hash {
                Ok(Queued::Again(found.seq))
            } else {
                Err(Error::Clash)
            };
        }
        let seq = self.next.max(1);
        self.next = seq + 1;
        self.items.push(Entry {
            seq,
            company: draft.company,
            key: draft.key,
            op: draft.op,
            target: draft.target,
            base: draft.base,
            body: draft.body,
            hash,
            state: State::Pending,
            tries: 0,
            next: now,
        });
        Ok(Queued::Added(seq))
    }

    pub fn due(&self, now: i64, limit: usize) -> Vec<u64> {
        self.items
            .iter()
            .filter(|entry| entry.state == State::Pending && entry.next <= now)
            .take(limit)
            .map(|entry| entry.seq)
            .collect()
    }

    pub fn claim(&mut self, seq: u64) -> Result<(), Error> {
        let entry = self.find(seq)?;
        if entry.state != State::Pending {
            return Err(Error::State);
        }
        entry.state = State::Claimed;
        Ok(())
    }

    pub fn ack(&mut self, seq: u64) -> Result<(), Error> {
        let entry = self.find(seq)?;
        match entry.state {
            State::Claimed => entry.state = State::Acked,
            State::Acked => {}
            _ => return Err(Error::State),
        }
        Ok(())
    }

    pub fn fail(&mut self, seq: u64, now: i64) -> Result<(), Error> {
        if now < 0 {
            return Err(Error::Bad);
        }
        let entry = self.find(seq)?;
        if entry.state != State::Claimed {
            return Err(Error::State);
        }
        entry.tries += 1;
        if entry.tries >= MAX_TRIES {
            entry.state = State::Dead;
        } else {
            entry.state = State::Pending;
            entry.next = now.max(entry.next).saturating_add(delay(entry.tries));
        }
        Ok(())
    }

    pub fn apply(&mut self, seq: u64, plan: Plan) -> Result<(), Error> {
        let entry = self.find(seq)?;
        match entry.state {
            State::Pending | State::Claimed => {}
            _ => return Err(Error::State),
        }
        entry.state = match plan {
            Plan::Replay => State::Pending,
            Plan::Server => State::ServerWins,
            Plan::Manual => State::Manual,
        };
        Ok(())
    }

    pub fn settle(&mut self, seq: u64, fact: &Fact, lease: &Lease) -> Result<Plan, Error> {
        self.mark = crate::trusted_max(self.mark, lease.checked);
        let effective = Lease {
            exp: lease.exp,
            now: lease.now,
            checked: self.mark,
            company: lease.company.clone(),
        };
        let plan = {
            let entry = self.get(seq).ok_or(Error::Missing)?;
            classify_leased(entry, fact, &effective)?
        };
        self.apply(seq, plan)?;
        Ok(plan)
    }

    pub fn purge(&mut self) -> usize {
        let before = self.items.len();
        self.items.retain(|entry| entry.state != State::Acked);
        before - self.items.len()
    }

    pub fn save(&self, store: &dyn Store) -> Result<(), Error> {
        store.write(&self.text())
    }

    pub fn load(store: &dyn Store) -> Result<Self, Error> {
        match store.read() {
            None => Ok(Self::default()),
            Some(text) => Self::parse(&text),
        }
    }

    fn find(&mut self, seq: u64) -> Result<&mut Entry, Error> {
        self.items
            .iter_mut()
            .find(|entry| entry.seq == seq)
            .ok_or(Error::Missing)
    }

    pub fn text(&self) -> String {
        let items: Vec<serde_json::Value> = self
            .items
            .iter()
            .map(|entry| {
                serde_json::json!({
                    "seq": entry.seq,
                    "company": entry.company,
                    "key": entry.key,
                    "op": entry.op,
                    "target": entry.target,
                    "base": entry.base,
                    "body": entry.body,
                    "hash": entry.hash,
                    "state": entry.state.name(),
                    "tries": entry.tries,
                    "next": entry.next,
                })
            })
            .collect();
        serde_json::json!({"tag": TAG, "next": self.next, "mark": self.mark, "items": items})
            .to_string()
    }

    pub fn parse(text: &str) -> Result<Self, Error> {
        let root: serde_json::Value = serde_json::from_str(text).map_err(|_| Error::Bad)?;
        if root.get("tag").and_then(serde_json::Value::as_str) != Some(TAG) {
            return Err(Error::Bad);
        }
        let next = root
            .get("next")
            .and_then(serde_json::Value::as_u64)
            .ok_or(Error::Bad)?;
        let mark = match root.get("mark") {
            None | Some(serde_json::Value::Null) => None,
            Some(value) => Some(
                value
                    .as_i64()
                    .filter(|mark| *mark >= 0)
                    .ok_or(Error::Bad)?,
            ),
        };
        let rows = root
            .get("items")
            .and_then(serde_json::Value::as_array)
            .ok_or(Error::Bad)?;
        let mut items = Vec::with_capacity(rows.len());
        for row in rows {
            items.push(parse_entry(row)?);
        }
        for (index, entry) in items.iter().enumerate() {
            if entry.seq == 0
                || items[..index].iter().any(|seen| seen.seq == entry.seq)
                || items[..index].iter().any(|seen| seen.key == entry.key)
                || (index > 0 && entry.seq <= items[index - 1].seq)
                || entry.seq >= next.max(1)
            {
                return Err(Error::Bad);
            }
        }
        for entry in &mut items {
            if entry.state == State::Claimed {
                entry.state = State::Pending;
            }
        }
        Ok(Self { items, next, mark })
    }
}

fn parse_entry(row: &serde_json::Value) -> Result<Entry, Error> {
    let field = |name: &str| row.get(name).ok_or(Error::Bad);
    let text = |name: &str| -> Result<String, Error> {
        field(name)?
            .as_str()
            .map(str::to_owned)
            .ok_or(Error::Bad)
    };
    let body = text("body")?;
    let draft = Draft {
        company: text("company")?,
        key: text("key")?,
        op: text("op")?,
        target: text("target")?,
        base: field("base")?.as_i64().ok_or(Error::Bad)?,
        body: body.clone(),
    };
    if !draft.valid() || text("hash")? != draft.hash() {
        return Err(Error::Bad);
    }
    let tries = field("tries")?.as_u64().ok_or(Error::Bad)?;
    if tries > u64::from(MAX_TRIES) {
        return Err(Error::Bad);
    }
    let next = field("next")?.as_i64().ok_or(Error::Bad)?;
    if next < 0 {
        return Err(Error::Bad);
    }
    let hash = draft.hash();
    Ok(Entry {
        seq: field("seq")?.as_u64().ok_or(Error::Bad)?,
        company: draft.company,
        key: draft.key,
        op: draft.op,
        target: draft.target,
        base: draft.base,
        body,
        hash,
        state: State::from_name(&text("state")?).ok_or(Error::Bad)?,
        tries: tries as u32,
        next,
    })
}

fn digest(body: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(body.as_bytes());
    hex::encode(hasher.finalize())
}

fn delay(tries: u32) -> i64 {
    (1_000_i64 * (1_i64 << tries.min(MAX_TRIES))).min(60_000)
}

fn ok_text(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= MAX_TEXT
        && !value.chars().any(char::is_control)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft(key: &str, base: i64, body: &str) -> Draft {
        Draft::new("co-acme", key, "sale.upsert", "sale-1", base, body).unwrap()
    }

    fn fact(ver: i64, sealed: bool, money: bool, live: bool) -> Fact {
        Fact {
            ver,
            sealed,
            money,
            live,
        }
    }

    fn lease(exp: Option<i64>, now: Option<i64>, checked: Option<i64>) -> Lease {
        Lease {
            exp,
            now,
            checked,
            company: None,
        }
    }

    fn seeded() -> Outbox {
        let mut outbox = Outbox::new();
        outbox
            .add(draft("k1", 3, r#"{"a":1}"#), 100)
            .unwrap();
        outbox
            .add(draft("k2", 3, r#"{"b":2}"#), 100)
            .unwrap();
        outbox
    }

    #[test]
    fn add_assigns_fifo_seqs_and_due_respects_time_and_limit() {
        let mut outbox = Outbox::new();
        assert_eq!(outbox.add(draft("k1", 0, "{}"), 50), Ok(Queued::Added(1)));
        assert_eq!(outbox.add(draft("k2", 0, "{}"), 60), Ok(Queued::Added(2)));
        assert!(outbox.due(49, 10).is_empty());
        assert_eq!(outbox.due(50, 10), vec![1]);
        assert_eq!(outbox.due(60, 10), vec![1, 2]);
        assert_eq!(outbox.due(60, 1), vec![1]);
        assert_eq!(outbox.due(60, 0), Vec::<u64>::new());
        assert_eq!(outbox.get(1).unwrap().state, State::Pending);
        assert_eq!(outbox.get(1).unwrap().next, 50);
    }

    #[test]
    fn same_key_same_body_is_again_without_growth() {
        let mut outbox = seeded();
        assert_eq!(
            outbox.add(draft("k1", 3, r#"{"a":1}"#), 200),
            Ok(Queued::Again(1))
        );
        assert_eq!(outbox.len(), 2);
        assert_eq!(outbox.get(1).unwrap().next, 100);
    }

    #[test]
    fn same_key_different_body_clashes_and_keeps_original() {
        let mut outbox = seeded();
        assert_eq!(
            outbox.add(draft("k1", 3, r#"{"a":9}"#), 200),
            Err(Error::Clash)
        );
        assert_eq!(Error::Clash.code(), "OUTBOX_KEY_CLASH");
        assert_eq!(outbox.len(), 2);
        assert_eq!(outbox.get(1).unwrap().body, r#"{"a":1}"#);
    }

    #[test]
    fn invalid_drafts_are_rejected_at_construction() {
        assert!(Draft::new("", "k", "op", "t", 0, "{}").is_none());
        assert!(Draft::new("co-acme", "", "op", "t", 0, "{}").is_none());
        assert!(Draft::new("co-acme", "k", "", "t", 0, "{}").is_none());
        assert!(Draft::new("co-acme", "k", "op", "", 0, "{}").is_none());
        assert!(Draft::new("co-acme", "k", "op", "t", -1, "{}").is_none());
        assert!(Draft::new("co-acme", "k", "op", "t", 0, "").is_none());
        assert!(Draft::new("co-acme", "k", "op", "t", 0, "not json").is_none());
        assert!(Draft::new("co-acme", "k\n", "op", "t", 0, "{}").is_none());
        assert!(Draft::new("co-acme", "é".repeat(257), "op", "t", 0, "{}").is_none());
        assert!(Draft::new("co-acme", "é".repeat(256), "op", "t", 0, "{}").is_some());
        let mut outbox = Outbox::new();
        let raw = Draft {
            company: "co-acme".to_owned(),
            key: "k".to_owned(),
            op: "op".to_owned(),
            target: "t".to_owned(),
            base: 0,
            body: "nope".to_owned(),
        };
        assert_eq!(outbox.add(raw, 0), Err(Error::Bad));
        assert!(outbox.is_empty());
    }

    #[test]
    fn claim_ack_lifecycle_is_idempotent_on_ack() {
        let mut outbox = seeded();
        assert_eq!(outbox.claim(99), Err(Error::Missing));
        assert_eq!(outbox.ack(1), Err(Error::State));
        assert_eq!(outbox.claim(1), Ok(()));
        assert_eq!(outbox.claim(1), Err(Error::State));
        assert!(outbox.due(10_000, 10).contains(&2));
        assert!(!outbox.due(10_000, 10).contains(&1));
        assert_eq!(outbox.ack(1), Ok(()));
        assert_eq!(outbox.ack(1), Ok(()));
        assert_eq!(outbox.get(1).unwrap().state, State::Acked);
        assert_eq!(outbox.claim(1), Err(Error::State));
        assert_eq!(outbox.fail(1, 0), Err(Error::State));
        assert_eq!(outbox.purge(), 1);
        assert_eq!(outbox.len(), 1);
        assert!(outbox.get(1).is_none());
        assert_eq!(outbox.claim(2), Ok(()));
    }

    #[test]
    fn fail_backs_off_deterministically_then_dead_letters() {
        let mut outbox = seeded();
        let mut now = 1_000;
        for (tries, wait) in [(1, 2_000_i64), (2, 4_000), (3, 8_000), (4, 16_000), (5, 32_000)] {
            assert_eq!(outbox.claim(1), Ok(()));
            assert_eq!(outbox.fail(1, now), Ok(()));
            let entry = outbox.get(1).unwrap();
            assert_eq!(entry.tries, tries);
            assert_eq!(entry.state, State::Pending);
            assert_eq!(entry.next, now + wait);
            assert_eq!(outbox.due(now + wait - 1, 10), vec![2]);
            assert_eq!(outbox.due(now + wait, 10), vec![1, 2]);
            now += wait;
        }
        assert_eq!(outbox.claim(1), Ok(()));
        assert_eq!(outbox.fail(1, now), Ok(()));
        let entry = outbox.get(1).unwrap();
        assert_eq!(entry.tries, MAX_TRIES);
        assert_eq!(entry.state, State::Dead);
        assert_eq!(outbox.due(i64::MAX, 10), vec![2]);
        assert_eq!(outbox.claim(1), Err(Error::State));
    }

    #[test]
    fn fail_clock_rollback_preserves_pending_without_early_resend() {
        let mut outbox = seeded();
        assert_eq!(outbox.claim(1), Ok(()));
        assert_eq!(outbox.fail(1, 50), Ok(()));
        let entry = outbox.get(1).unwrap();
        assert_eq!(entry.state, State::Pending);
        assert_eq!(entry.tries, 1);
        assert_eq!(entry.next, 2_100);
        assert_eq!(entry.body, r#"{"a":1}"#);
        assert!(outbox.due(50, 10).is_empty());
        assert_eq!(outbox.due(2_099, 10), vec![2]);
        assert_eq!(outbox.due(2_100, 10), vec![1, 2]);
    }

    #[test]
    fn classify_covers_replay_sealed_and_financial_rules() {
        let outbox = seeded();
        let entry = outbox.get(1).unwrap();
        assert_eq!(classify(entry, &fact(3, false, false, true)), Ok(Plan::Replay));
        assert_eq!(classify(entry, &fact(2, true, true, true)), Ok(Plan::Replay));
        assert_eq!(classify(entry, &fact(4, true, false, true)), Ok(Plan::Server));
        assert_eq!(classify(entry, &fact(4, true, true, true)), Ok(Plan::Server));
        assert_eq!(classify(entry, &fact(4, false, true, true)), Ok(Plan::Manual));
        assert_eq!(classify(entry, &fact(4, false, false, true)), Ok(Plan::Manual));
        assert_eq!(classify(entry, &fact(3, false, false, false)), Ok(Plan::Manual));
        assert_eq!(classify(entry, &fact(9, true, true, false)), Ok(Plan::Manual));
        assert_eq!(classify(entry, &fact(-1, false, false, true)), Err(Error::Bad));
    }

    #[test]
    fn replay_requires_unexpired_lease() {
        let outbox = seeded();
        let entry = outbox.get(1).unwrap();
        assert_eq!(
            classify_leased(entry, &fact(3, false, false, true), &lease(Some(100), Some(99), None)),
            Ok(Plan::Replay)
        );
        assert_eq!(
            classify_leased(entry, &fact(3, false, false, true), &lease(Some(100), Some(100), None)),
            Ok(Plan::Manual)
        );
        assert_eq!(
            classify_leased(entry, &fact(3, false, false, true), &Lease::default()),
            Ok(Plan::Replay)
        );
        assert_eq!(
            classify_leased(entry, &fact(4, true, false, true), &lease(Some(100), Some(100), None)),
            Ok(Plan::Manual)
        );
    }

    #[test]
    fn expired_lease_stays_expired_after_clock_rollback() {
        let outbox = seeded();
        let entry = outbox.get(1).unwrap();
        assert_eq!(
            classify_leased(entry, &fact(3, false, false, true), &lease(Some(100), Some(50), Some(150))),
            Ok(Plan::Manual)
        );
        assert_eq!(
            classify_leased(entry, &fact(3, false, false, true), &lease(Some(100), Some(50), Some(99))),
            Ok(Plan::Replay)
        );
    }

    #[test]
    fn lease_expiry_without_current_time_fails_closed() {
        let outbox = seeded();
        let entry = outbox.get(1).unwrap();
        assert_eq!(
            classify_leased(entry, &fact(3, false, false, true), &lease(Some(100), None, None)),
            Ok(Plan::Manual)
        );
        assert_eq!(
            classify_leased(entry, &fact(3, false, false, true), &lease(Some(100), None, Some(99))),
            Ok(Plan::Replay)
        );
        assert_eq!(
            classify_leased(entry, &fact(3, false, false, true), &lease(Some(100), None, Some(100))),
            Ok(Plan::Manual)
        );
    }

    #[test]
    fn expired_lease_sends_no_queued_writes() {
        let mut outbox = seeded();
        let entry = outbox.get(1).unwrap().clone();
        let plan = classify_leased(&entry, &fact(3, false, false, true), &lease(Some(100), Some(200), None)).unwrap();
        assert_eq!(plan, Plan::Manual);
        assert_eq!(outbox.apply(1, plan), Ok(()));
        assert_eq!(outbox.get(1).unwrap().state, State::Manual);
        assert_eq!(outbox.due(i64::MAX, 10), vec![2]);
        assert_eq!(outbox.claim(1), Err(Error::State));
    }

    #[test]
    fn legacy_fact_literal_still_compiles_and_classifies() {
        let outbox = seeded();
        let entry = outbox.get(1).unwrap();
        let legacy = Fact {
            ver: 3,
            sealed: false,
            money: false,
            live: true,
        };
        assert_eq!(classify(entry, &legacy), Ok(Plan::Replay));
        assert_eq!(
            classify_leased(entry, &legacy, &lease(Some(100), Some(100), None)),
            Ok(Plan::Manual)
        );
    }

    #[test]
    fn settle_applies_lease_aware_plan_without_weakening_live_gate() {
        let mut outbox = seeded();
        let legacy = Fact {
            ver: 3,
            sealed: false,
            money: false,
            live: true,
        };
        assert_eq!(outbox.settle(99, &legacy, &Lease::default()), Err(Error::Missing));
        assert_eq!(outbox.settle(1, &legacy, &Lease::default()), Ok(Plan::Replay));
        assert_eq!(outbox.get(1).unwrap().state, State::Pending);
        assert_eq!(outbox.due(i64::MAX, 10), vec![1, 2]);
        assert_eq!(
            outbox.settle(1, &legacy, &lease(Some(100), Some(200), None)),
            Ok(Plan::Manual)
        );
        assert_eq!(outbox.get(1).unwrap().state, State::Manual);
        assert_eq!(outbox.due(i64::MAX, 10), vec![2]);
        let dead_live = Fact {
            ver: 3,
            sealed: false,
            money: false,
            live: false,
        };
        assert_eq!(
            outbox.settle(2, &dead_live, &lease(Some(100), Some(99), None)),
            Ok(Plan::Manual)
        );
        assert_eq!(outbox.get(2).unwrap().state, State::Manual);
    }

    #[test]
    fn replay_rejects_other_company_and_stale_lease_after_watermark_across_windows() {
        let store = MemStore::new();
        let mut win_a = Outbox::new();
        for key in ["k1", "k2", "k3"] {
            win_a.add(draft(key, 3, "{}"), 100).unwrap();
        }
        win_a.save(&store).unwrap();
        let live_fact = fact(3, false, false, true);
        let mut win_b = Outbox::load(&store).unwrap();
        let other = Lease {
            exp: Some(1_000),
            now: Some(10),
            checked: Some(10),
            company: Some("co-other".to_owned()),
        };
        assert_eq!(win_b.settle(1, &live_fact, &other), Ok(Plan::Manual));
        assert_eq!(win_b.get(1).unwrap().state, State::Manual);
        let mut win_a2 = Outbox::load(&store).unwrap();
        let advanced = Lease {
            exp: Some(100),
            now: Some(50),
            checked: Some(150),
            company: Some("co-acme".to_owned()),
        };
        assert_eq!(win_a2.settle(2, &live_fact, &advanced), Ok(Plan::Manual));
        win_a2.save(&store).unwrap();
        let mut win_b2 = Outbox::load(&store).unwrap();
        let stale = Lease {
            exp: Some(100),
            now: Some(50),
            checked: None,
            company: Some("co-acme".to_owned()),
        };
        assert_eq!(win_b2.settle(3, &live_fact, &stale), Ok(Plan::Manual));
        assert_eq!(win_b2.get(3).unwrap().state, State::Manual);
        let mut win_b3 = Outbox::load(&store).unwrap();
        let valid = Lease {
            exp: Some(1_000),
            now: Some(10),
            checked: Some(10),
            company: Some("co-acme".to_owned()),
        };
        assert_eq!(win_b3.settle(3, &live_fact, &valid), Ok(Plan::Replay));
        assert_eq!(win_b3.get(3).unwrap().state, State::Pending);
    }

    #[test]
    fn apply_moves_entries_to_terminal_states() {
        let mut outbox = seeded();
        assert_eq!(outbox.apply(99, Plan::Replay), Err(Error::Missing));
        let entry = outbox.get(1).unwrap().clone();
        assert_eq!(outbox.apply(1, classify(&entry, &fact(8, true, false, true)).unwrap()), Ok(()));
        assert_eq!(outbox.get(1).unwrap().state, State::ServerWins);
        assert_eq!(outbox.apply(1, Plan::Replay), Err(Error::State));
        let entry = outbox.get(2).unwrap().clone();
        assert_eq!(outbox.apply(2, classify(&entry, &fact(8, false, true, true)).unwrap()), Ok(()));
        assert_eq!(outbox.get(2).unwrap().state, State::Manual);
        assert!(outbox.due(i64::MAX, 10).is_empty());
        assert_eq!(classify(outbox.get(2).unwrap(), &fact(3, false, false, true)), Err(Error::State));
    }

    #[test]
    fn snapshot_round_trip_restores_claimed_as_pending() {
        let mut outbox = seeded();
        assert_eq!(outbox.claim(2), Ok(()));
        assert_eq!(outbox.fail(2, 500), Ok(()));
        assert_eq!(outbox.claim(2), Ok(()));
        let text = outbox.text();
        let restored = Outbox::parse(&text).unwrap();
        assert_eq!(restored.len(), 2);
        assert_eq!(restored.get(1), outbox.get(1));
        let want = outbox.get(2).unwrap().clone();
        let got = restored.get(2).unwrap();
        assert_eq!(got.state, State::Pending);
        assert_eq!(got.tries, want.tries);
        assert_eq!(got.next, want.next);
        assert_eq!(got.hash, want.hash);
        assert_eq!(restored.text(), text.replace("\"claimed\"", "\"pending\""));
        let mut again = restored;
        assert_eq!(again.add(draft("k3", 0, "{}"), 0), Ok(Queued::Added(3)));
    }

    #[test]
    fn parse_rejects_tampered_and_malformed_snapshots() {
        let text = seeded().text();
        assert_eq!(Outbox::parse(""), Err(Error::Bad));
        assert_eq!(Outbox::parse("{}"), Err(Error::Bad));
        assert_eq!(Outbox::parse(&text.replace(TAG, "other/v9")), Err(Error::Bad));
        let tampered = text.replace(r#"{\"a\":1}"#, r#"{\"a\":2}"#);
        assert_ne!(tampered, text);
        assert_eq!(Outbox::parse(&tampered), Err(Error::Bad));
        let dup = text.replace("\"k2\"", "\"k1\"");
        assert_eq!(Outbox::parse(&dup), Err(Error::Bad));
        let shrunk = text.replace("\"next\":3", "\"next\":2");
        assert_eq!(Outbox::parse(&shrunk), Err(Error::Bad));
        let unknown = text.replace("\"pending\"", "\"?w\"");
        assert_eq!(Outbox::parse(&unknown), Err(Error::Bad));
        let negative = text.replace("\"next\":100", "\"next\":-1");
        assert_ne!(negative, text);
        assert_eq!(Outbox::parse(&negative), Err(Error::Bad));
    }

    #[test]
    fn store_round_trip_and_empty_store_loads_empty() {
        let store = MemStore::new();
        assert_eq!(Outbox::load(&store), Ok(Outbox::new()));
        let mut outbox = seeded();
        assert_eq!(outbox.claim(1), Ok(()));
        assert_eq!(outbox.ack(1), Ok(()));
        outbox.save(&store).unwrap();
        let mut loaded = Outbox::load(&store).unwrap();
        assert_eq!(loaded, outbox);
        assert_eq!(loaded.get(1).unwrap().state, State::Acked);
        assert_eq!(
            loaded.add(draft("k1", 3, r#"{"a":1}"#), 300),
            Ok(Queued::Again(1))
        );
    }

    #[test]
    fn error_codes_are_stable() {
        assert_eq!(Error::Bad.code(), "OUTBOX_INVALID");
        assert_eq!(Error::Clash.code(), "OUTBOX_KEY_CLASH");
        assert_eq!(Error::Missing.code(), "OUTBOX_ENTRY_MISSING");
        assert_eq!(Error::State.code(), "OUTBOX_BAD_STATE");
    }
}

