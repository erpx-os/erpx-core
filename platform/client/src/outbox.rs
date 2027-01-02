use std::cell::RefCell;

use sha2::{Digest, Sha256};

pub const MAX_TRIES: u32 = 6;

const TAG: &str = "erpx-client-outbox/v5";
const TAG4: &str = "erpx-client-outbox/v4";
const TAG3: &str = "erpx-client-outbox/v3";
const TAG2: &str = "erpx-client-outbox/v2";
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
    pub user: Option<String>,
    pub role: Option<String>,
    pub branch: Option<String>,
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
            user: None,
            role: None,
            branch: None,
        };
        draft.valid().then_some(draft)
    }

    pub fn with_identity(
        mut self,
        user: Option<String>,
        role: Option<String>,
        branch: Option<String>,
    ) -> Option<Self> {
        self.user = user;
        self.role = role;
        self.branch = branch;
        self.valid().then_some(self)
    }

    fn valid(&self) -> bool {
        ok_text(&self.company)
            && ok_text(&self.key)
            && ok_text(&self.op)
            && ok_text(&self.target)
            && self.base >= 0
            && !self.body.is_empty()
            && self.body.len() <= MAX_BODY
            && self.user.as_deref().map_or(true, ok_text)
            && self.role.as_deref().map_or(true, ok_text)
            && self.branch.as_deref().map_or(true, ok_text)
            && serde_json::from_str::<serde_json::Value>(&self.body).is_ok()
    }

    fn hash(&self) -> String {
        let base = self.base.to_string();
        bind(&[
            &self.company,
            &self.key,
            &self.op,
            &self.target,
            &base,
            &self.body,
            self.user.as_deref().unwrap_or_default(),
            self.role.as_deref().unwrap_or_default(),
            self.branch.as_deref().unwrap_or_default(),
        ])
    }

    fn legacy_hash(&self) -> String {
        let base = self.base.to_string();
        bind(&[
            &self.company,
            &self.key,
            &self.op,
            &self.target,
            &base,
            &self.body,
        ])
    }
}

fn bind(parts: &[&str]) -> String {
    let mut text = String::new();
    for part in parts {
        text.push_str(&part.len().to_string());
        text.push(':');
        text.push_str(part);
        text.push(';');
    }
    digest(&text)
}

fn seal_of(seq: u64, draft: &Draft, state: State, tries: u32, next: i64) -> String {
    let seq = seq.to_string();
    let base = draft.base.to_string();
    let tries = tries.to_string();
    let next = next.to_string();
    bind(&[
        &draft.company,
        &draft.key,
        &draft.op,
        &draft.target,
        &base,
        &draft.body,
        &seq,
        &state.name(),
        &tries,
        &next,
        draft.user.as_deref().unwrap_or_default(),
        draft.role.as_deref().unwrap_or_default(),
        draft.branch.as_deref().unwrap_or_default(),
    ])
}

fn seal_legacy(seq: u64, draft: &Draft, state: State, tries: u32, next: i64) -> String {
    let seq = seq.to_string();
    let base = draft.base.to_string();
    let tries = tries.to_string();
    let next = next.to_string();
    bind(&[
        &draft.company,
        &draft.key,
        &draft.op,
        &draft.target,
        &base,
        &draft.body,
        &seq,
        &state.name(),
        &tries,
        &next,
    ])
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
    pub user: Option<String>,
    pub role: Option<String>,
    pub branch: Option<String>,
    pub hash: String,
    pub state: State,
    pub tries: u32,
    pub next: i64,
}

impl Entry {
    fn draft(&self) -> Draft {
        Draft {
            company: self.company.clone(),
            key: self.key.clone(),
            op: self.op.clone(),
            target: self.target.clone(),
            base: self.base,
            body: self.body.clone(),
            user: self.user.clone(),
            role: self.role.clone(),
            branch: self.branch.clone(),
        }
    }

    fn reseal(&mut self) {
        let hash = seal_of(self.seq, &self.draft(), self.state, self.tries, self.next);
        self.hash = hash;
    }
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
    pub user: Option<String>,
    pub role: Option<String>,
    pub branch: Option<String>,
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
        || lease.user.as_deref() != entry.user.as_deref()
        || lease.role.as_deref() != entry.role.as_deref()
        || lease.branch.as_deref() != entry.branch.as_deref()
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
        let existing = self
            .items
            .iter()
            .position(|entry| entry.key == draft.key && entry.company == draft.company);
        if let Some(index) = existing {
            let found = &self.items[index];
            if !matches!(
                found.state,
                State::Dead | State::ServerWins | State::Manual
            ) {
                return if found.draft().hash() == hash
                    && found.op == draft.op
                    && found.target == draft.target
                    && found.base == draft.base
                {
                    Ok(Queued::Again(found.seq))
                } else {
                    Err(Error::Clash)
                };
            }
        }
        let seq = self.next.max(1);
        self.next = seq.checked_add(1).ok_or(Error::Bad)?;
        if let Some(index) = existing {
            self.items.remove(index);
        }
        let mut entry = Entry {
            seq,
            company: draft.company,
            key: draft.key,
            op: draft.op,
            target: draft.target,
            base: draft.base,
            body: draft.body,
            user: draft.user,
            role: draft.role,
            branch: draft.branch,
            hash: String::new(),
            state: State::Pending,
            tries: 0,
            next: now,
        };
        entry.reseal();
        self.items.push(entry);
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
        if entry.state != State::Pending || entry.tries > 0 {
            return Err(Error::State);
        }
        entry.state = State::Claimed;
        entry.reseal();
        Ok(())
    }

    pub fn reclaim(&mut self, seq: u64, fact: &Fact, lease: &Lease) -> Result<Plan, Error> {
        let mark = crate::trusted_max(self.mark, lease.checked);
        let effective = Lease {
            exp: lease.exp,
            now: lease.now,
            checked: mark,
            company: lease.company.clone(),
            user: lease.user.clone(),
            role: lease.role.clone(),
            branch: lease.branch.clone(),
        };
        let plan = {
            let entry = self.get(seq).ok_or(Error::Missing)?;
            if entry.state != State::Pending {
                return Err(Error::State);
            }
            classify_leased(entry, fact, &effective)?
        };
        let entry = self.find(seq)?;
        entry.state = match plan {
            Plan::Replay => State::Claimed,
            Plan::Server => State::ServerWins,
            Plan::Manual => State::Manual,
        };
        entry.reseal();
        self.mark = mark;
        Ok(plan)
    }

    pub fn ack(&mut self, seq: u64) -> Result<(), Error> {
        let entry = self.find(seq)?;
        match entry.state {
            State::Claimed => entry.state = State::Acked,
            State::Acked => {}
            _ => return Err(Error::State),
        }
        entry.reseal();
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
        entry.reseal();
        Ok(())
    }

    pub fn apply(&mut self, seq: u64, plan: Plan) -> Result<(), Error> {
        if plan == Plan::Replay {
            self.get(seq).ok_or(Error::Missing)?;
            return Err(Error::State);
        }
        self.apply_plan(seq, plan)
    }

    fn apply_plan(&mut self, seq: u64, plan: Plan) -> Result<(), Error> {
        let entry = self.find(seq)?;
        match entry.state {
            State::Pending | State::Claimed => {}
            _ => return Err(Error::State),
        }
        let claimed = entry.tries > 0 || entry.state == State::Claimed;
        entry.state = match plan {
            Plan::Replay if claimed => State::Claimed,
            Plan::Replay => State::Pending,
            Plan::Server => State::ServerWins,
            Plan::Manual => State::Manual,
        };
        entry.reseal();
        Ok(())
    }

    pub fn settle(&mut self, seq: u64, fact: &Fact, lease: &Lease) -> Result<Plan, Error> {
        let mark = crate::trusted_max(self.mark, lease.checked);
        let effective = Lease {
            exp: lease.exp,
            now: lease.now,
            checked: mark,
            company: lease.company.clone(),
            user: lease.user.clone(),
            role: lease.role.clone(),
            branch: lease.branch.clone(),
        };
        let plan = {
            let entry = self.get(seq).ok_or(Error::Missing)?;
            classify_leased(entry, fact, &effective)?
        };
        self.apply_plan(seq, plan)?;
        self.mark = mark;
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
                    "user": entry.user,
                    "role": entry.role,
                    "branch": entry.branch,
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
        let version = match root.get("tag").and_then(serde_json::Value::as_str) {
            Some(TAG) => 5,
            Some(TAG4) => 4,
            Some(TAG3) => 3,
            Some(TAG2) => 2,
            _ => return Err(Error::Bad),
        };
        let next = root
            .get("next")
            .and_then(serde_json::Value::as_u64)
            .ok_or(Error::Bad)?;
        if next == u64::MAX {
            return Err(Error::Bad);
        }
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
            items.push(parse_entry(row, version)?);
        }
        for (index, entry) in items.iter().enumerate() {
            let dup = if version == 2 {
                items[..index].iter().any(|seen| seen.key == entry.key)
            } else {
                items[..index].iter().any(|seen| seen.key == entry.key && seen.company == entry.company)
            };
            if entry.seq == 0
                || items[..index].iter().any(|seen| seen.seq == entry.seq)
                || dup
                || (index > 0 && entry.seq <= items[index - 1].seq)
                || entry.seq >= next.max(1)
            {
                return Err(Error::Bad);
            }
        }
        for entry in &mut items {
            if version < 5 {
                if matches!(entry.state, State::Pending | State::Claimed) {
                    entry.state = State::Manual;
                }
            } else if entry.state == State::Claimed {
                entry.state = State::Pending;
            }
            entry.reseal();
        }
        Ok(Self { items, next, mark })
    }
}

fn parse_entry(row: &serde_json::Value, version: u8) -> Result<Entry, Error> {
    let field = |name: &str| row.get(name).ok_or(Error::Bad);
    let text = |name: &str| -> Result<String, Error> {
        field(name)?
            .as_str()
            .map(str::to_owned)
            .ok_or(Error::Bad)
    };
    let opt = |name: &str| -> Result<Option<String>, Error> {
        match row.get(name) {
            None if version < 5 => Ok(None),
            None => Err(Error::Bad),
            Some(serde_json::Value::Null) => Ok(None),
            Some(value) => value
                .as_str()
                .map(|part| Some(part.to_owned()))
                .ok_or(Error::Bad),
        }
    };
    let body = text("body")?;
    let draft = Draft {
        company: text("company")?,
        key: text("key")?,
        op: text("op")?,
        target: text("target")?,
        base: field("base")?.as_i64().ok_or(Error::Bad)?,
        body: body.clone(),
        user: opt("user")?,
        role: opt("role")?,
        branch: opt("branch")?,
    };
    let tries = field("tries")?.as_u64().ok_or(Error::Bad)?;
    if tries > u64::from(MAX_TRIES) {
        return Err(Error::Bad);
    }
    let tries = tries as u32;
    let next = field("next")?.as_i64().ok_or(Error::Bad)?;
    if next < 0 {
        return Err(Error::Bad);
    }
    let seq = field("seq")?.as_u64().ok_or(Error::Bad)?;
    let state = State::from_name(&text("state")?).ok_or(Error::Bad)?;
    let want = match version {
        2 => digest(&body),
        3 => draft.legacy_hash(),
        4 => seal_legacy(seq, &draft, state, tries, next),
        _ => seal_of(seq, &draft, state, tries, next),
    };
    if !draft.valid() || text("hash")? != want {
        return Err(Error::Bad);
    }
    let hash = seal_of(seq, &draft, state, tries, next);
    Ok(Entry {
        seq,
        company: draft.company,
        key: draft.key,
        op: draft.op,
        target: draft.target,
        base: draft.base,
        body,
        user: draft.user,
        role: draft.role,
        branch: draft.branch,
        hash,
        state,
        tries,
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
            user: None,
            role: None,
            branch: None,
        }
    }

    fn grant() -> Lease {
        Lease {
            exp: Some(1_000_000),
            now: Some(10),
            checked: Some(10),
            company: Some("co-acme".to_owned()),
            user: None,
            role: None,
            branch: None,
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
            user: None,
            role: None,
            branch: None,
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
            assert_eq!(
                outbox.reclaim(1, &fact(3, false, false, true), &grant()),
                Ok(Plan::Replay)
            );
            assert_eq!(outbox.fail(1, now), Ok(()));
            let entry = outbox.get(1).unwrap();
            assert_eq!(entry.tries, tries);
            assert_eq!(entry.state, State::Pending);
            assert_eq!(entry.next, now + wait);
            assert_eq!(outbox.due(now + wait - 1, 10), vec![2]);
            assert_eq!(outbox.due(now + wait, 10), vec![1, 2]);
            now += wait;
        }
        assert_eq!(
            outbox.reclaim(1, &fact(3, false, false, true), &grant()),
            Ok(Plan::Replay)
        );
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
    fn retry_after_grant_loss_goes_to_manual_once_without_resend() {
        let mut outbox = seeded();
        outbox.add(draft("k3", 3, "{}"), 100).unwrap();
        assert_eq!(outbox.claim(1), Ok(()));
        assert_eq!(outbox.fail(1, 1_000), Ok(()));
        let before = outbox.get(1).unwrap().clone();
        assert_eq!(before.tries, 1);
        assert_eq!(before.state, State::Pending);
        assert_eq!(outbox.claim(1), Err(Error::State));
        let live = fact(3, false, false, true);
        assert_eq!(classify(&before, &live), Ok(Plan::Replay));
        let expired = Lease {
            exp: Some(100),
            now: Some(200),
            checked: Some(200),
            company: Some("co-acme".to_owned()),
            user: None,
            role: None,
            branch: None,
        };
        assert_eq!(outbox.reclaim(1, &live, &expired), Ok(Plan::Manual));
        let after = outbox.get(1).unwrap();
        assert_eq!(after.state, State::Manual);
        assert_eq!(after.seq, before.seq);
        assert_eq!(after.company, before.company);
        assert_eq!(after.key, before.key);
        assert_eq!(after.op, before.op);
        assert_eq!(after.target, before.target);
        assert_eq!(after.base, before.base);
        assert_eq!(after.body, before.body);
        assert_eq!(after.draft().hash(), before.draft().hash());
        assert_eq!(after.tries, before.tries);
        assert_eq!(outbox.reclaim(1, &live, &grant()), Err(Error::State));
        assert_eq!(outbox.claim(1), Err(Error::State));
        assert!(!outbox.due(i64::MAX, 10).contains(&1));
        assert_eq!(outbox.claim(2), Ok(()));
        assert_eq!(outbox.fail(2, 1_000), Ok(()));
        let other = Lease {
            exp: Some(1_000_000),
            now: Some(10),
            checked: Some(10),
            company: Some("co-other".to_owned()),
            user: None,
            role: None,
            branch: None,
        };
        assert_eq!(outbox.reclaim(2, &live, &other), Ok(Plan::Manual));
        assert_eq!(outbox.get(2).unwrap().state, State::Manual);
        assert_eq!(outbox.claim(3), Ok(()));
        assert_eq!(outbox.fail(3, 1_000), Ok(()));
        assert_eq!(outbox.reclaim(3, &live, &grant()), Ok(Plan::Replay));
        assert_eq!(outbox.get(3).unwrap().state, State::Claimed);
        assert_eq!(outbox.reclaim(3, &live, &grant()), Err(Error::State));
        assert_eq!(outbox.ack(3), Ok(()));
        assert_eq!(outbox.get(3).unwrap().state, State::Acked);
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
    fn settle_on_retry_replays_to_claimed_without_stranding_pending() {
        let mut outbox = seeded();
        assert_eq!(outbox.claim(1), Ok(()));
        assert_eq!(outbox.fail(1, 1_000), Ok(()));
        assert_eq!(outbox.get(1).unwrap().tries, 1);
        assert_eq!(
            outbox.settle(1, &fact(3, false, false, true), &grant()),
            Ok(Plan::Replay)
        );
        let entry = outbox.get(1).unwrap();
        assert_eq!(entry.state, State::Claimed);
        assert_eq!(entry.tries, 1);
        assert!(!outbox.due(i64::MAX, 10).contains(&1));
        assert_eq!(
            outbox.settle(1, &fact(3, false, false, true), &grant()),
            Ok(Plan::Replay)
        );
        assert_eq!(outbox.get(1).unwrap().state, State::Claimed);
        assert_eq!(outbox.ack(1), Ok(()));
        assert_eq!(
            outbox.settle(2, &fact(3, false, false, true), &grant()),
            Ok(Plan::Replay)
        );
        assert_eq!(outbox.get(2).unwrap().state, State::Pending);
        assert_eq!(outbox.claim(2), Ok(()));
    }

    #[test]
    fn public_apply_replay_needs_leased_settle_or_reclaim() {
        let mut outbox = seeded();
        assert_eq!(outbox.apply(1, Plan::Replay), Err(Error::State));
        assert_eq!(outbox.get(1).unwrap().state, State::Pending);
        assert_eq!(outbox.claim(1), Ok(()));
        assert_eq!(outbox.apply(1, Plan::Replay), Err(Error::State));
        assert_eq!(outbox.get(1).unwrap().state, State::Claimed);
        assert_eq!(outbox.fail(1, 1_000), Ok(()));
        assert_eq!(outbox.apply(1, Plan::Replay), Err(Error::State));
        assert_eq!(outbox.get(1).unwrap().state, State::Pending);
        assert_eq!(outbox.get(1).unwrap().tries, 1);
        assert_eq!(outbox.apply(99, Plan::Replay), Err(Error::Missing));
        assert_eq!(
            outbox.reclaim(1, &fact(3, false, false, true), &grant()),
            Ok(Plan::Replay)
        );
        assert_eq!(outbox.get(1).unwrap().state, State::Claimed);
        assert_eq!(outbox.apply(2, Plan::Manual), Ok(()));
        assert_eq!(outbox.get(2).unwrap().state, State::Manual);
    }

    #[test]
    fn failed_settle_and_reclaim_do_not_advance_watermark() {
        let mut outbox = seeded();
        let live = fact(3, false, false, true);
        let bogus = Lease {
            exp: Some(1_000),
            now: Some(10),
            checked: Some(500),
            company: Some("co-acme".to_owned()),
            user: None,
            role: None,
            branch: None,
        };
        assert_eq!(outbox.settle(99, &live, &bogus), Err(Error::Missing));
        assert_eq!(outbox.reclaim(99, &live, &bogus), Err(Error::Missing));
        assert_eq!(
            outbox.settle(1, &fact(-1, false, false, true), &bogus),
            Err(Error::Bad)
        );
        assert_eq!(outbox.mark, None);
        assert_eq!(outbox.claim(1), Ok(()));
        assert_eq!(outbox.reclaim(1, &live, &bogus), Err(Error::State));
        assert_eq!(outbox.mark, None);
        assert_eq!(outbox.fail(1, 1_000), Ok(()));
        let valid = Lease {
            exp: Some(100),
            now: Some(50),
            checked: None,
            company: Some("co-acme".to_owned()),
            user: None,
            role: None,
            branch: None,
        };
        assert_eq!(outbox.settle(1, &live, &valid), Ok(Plan::Replay));
        assert_eq!(outbox.get(1).unwrap().state, State::Claimed);
        assert_eq!(outbox.mark, None);
        let checked = Lease {
            exp: Some(100),
            now: Some(50),
            checked: Some(60),
            company: Some("co-acme".to_owned()),
            user: None,
            role: None,
            branch: None,
        };
        assert_eq!(outbox.settle(1, &live, &checked), Ok(Plan::Replay));
        assert_eq!(outbox.mark, Some(60));
        let stale = Lease {
            exp: Some(55),
            now: Some(10),
            checked: None,
            company: Some("co-acme".to_owned()),
            user: None,
            role: None,
            branch: None,
        };
        assert_eq!(outbox.settle(1, &live, &stale), Ok(Plan::Manual));
        assert_eq!(outbox.get(1).unwrap().state, State::Manual);
        assert_eq!(outbox.mark, Some(60));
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
            user: None,
            role: None,
            branch: None,
        };
        assert_eq!(win_b.settle(1, &live_fact, &other), Ok(Plan::Manual));
        assert_eq!(win_b.get(1).unwrap().state, State::Manual);
        let mut win_a2 = Outbox::load(&store).unwrap();
        let advanced = Lease {
            exp: Some(100),
            now: Some(50),
            checked: Some(150),
            company: Some("co-acme".to_owned()),
            user: None,
            role: None,
            branch: None,
        };
        assert_eq!(win_a2.settle(2, &live_fact, &advanced), Ok(Plan::Manual));
        win_a2.save(&store).unwrap();
        let mut win_b2 = Outbox::load(&store).unwrap();
        let stale = Lease {
            exp: Some(100),
            now: Some(50),
            checked: None,
            company: Some("co-acme".to_owned()),
            user: None,
            role: None,
            branch: None,
        };
        assert_eq!(win_b2.settle(3, &live_fact, &stale), Ok(Plan::Manual));
        assert_eq!(win_b2.get(3).unwrap().state, State::Manual);
        let mut win_b3 = Outbox::load(&store).unwrap();
        let valid = Lease {
            exp: Some(1_000),
            now: Some(10),
            checked: Some(10),
            company: Some("co-acme".to_owned()),
            user: None,
            role: None,
            branch: None,
        };
        assert_eq!(win_b3.settle(3, &live_fact, &valid), Ok(Plan::Replay));
        assert_eq!(win_b3.get(3).unwrap().state, State::Pending);
    }

    #[test]
    fn same_key_in_other_company_is_independent_after_window_switch() {
        let store = MemStore::new();
        let mut win_a = Outbox::new();
        win_a.add(draft("k1", 3, "{}"), 100).unwrap();
        win_a.save(&store).unwrap();
        let mut win_b = Outbox::load(&store).unwrap();
        let other = Draft::new("co-other", "k1", "sale.upsert", "sale-1", 3, "{}").unwrap();
        assert_eq!(win_b.add(other, 100), Ok(Queued::Added(2)));
        let other_again = Draft::new("co-other", "k1", "sale.upsert", "sale-1", 3, "{}").unwrap();
        assert_eq!(win_b.add(other_again, 100), Ok(Queued::Again(2)));
        let other_clash = Draft::new("co-other", "k1", "sale.upsert", "sale-1", 3, r#"{"x":9}"#).unwrap();
        assert_eq!(win_b.add(other_clash, 100), Err(Error::Clash));
        let wrong_target = Draft::new("co-acme", "k1", "sale.upsert", "sale-9", 3, "{}").unwrap();
        assert_eq!(win_b.add(wrong_target, 100), Err(Error::Clash));
        assert_eq!(win_b.len(), 2);
        win_b.save(&store).unwrap();
        let mut win_c = Outbox::load(&store).unwrap();
        assert_eq!(win_c.len(), 2);
        let live_fact = fact(3, false, false, true);
        let acme_lease = Lease {
            exp: Some(1_000),
            now: Some(10),
            checked: Some(10),
            company: Some("co-acme".to_owned()),
            user: None,
            role: None,
            branch: None,
        };
        let other_lease = Lease {
            exp: Some(1_000),
            now: Some(10),
            checked: Some(10),
            company: Some("co-other".to_owned()),
            user: None,
            role: None,
            branch: None,
        };
        assert_eq!(win_c.settle(2, &live_fact, &acme_lease), Ok(Plan::Manual));
        assert_eq!(win_c.settle(1, &live_fact, &other_lease), Ok(Plan::Manual));
        let mut win_d = Outbox::load(&store).unwrap();
        assert_eq!(win_d.settle(1, &live_fact, &acme_lease), Ok(Plan::Replay));
        assert_eq!(win_d.settle(2, &live_fact, &other_lease), Ok(Plan::Replay));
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
        assert_eq!(
            outbox.reclaim(2, &fact(3, false, false, true), &grant()),
            Ok(Plan::Replay)
        );
        let text = outbox.text();
        let restored = Outbox::parse(&text).unwrap();
        assert_eq!(restored.len(), 2);
        assert_eq!(restored.get(1), outbox.get(1));
        let want = outbox.get(2).unwrap().clone();
        let got = restored.get(2).unwrap();
        assert_eq!(got.state, State::Pending);
        assert_eq!(got.tries, want.tries);
        assert_eq!(got.next, want.next);
        assert_ne!(got.hash, want.hash);
        let mut resealed = got.clone();
        resealed.reseal();
        assert_eq!(resealed.hash, got.hash);
        assert_eq!(Outbox::parse(&restored.text()).unwrap(), restored);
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
        let company = text.replace("co-acme", "co-other");
        assert_ne!(company, text);
        assert_eq!(Outbox::parse(&company), Err(Error::Bad));
        let base = text.replace("\"base\":3", "\"base\":999");
        assert_ne!(base, text);
        assert_eq!(Outbox::parse(&base), Err(Error::Bad));
        let op = text.replace("sale.upsert", "sale.delete");
        assert_ne!(op, text);
        assert_eq!(Outbox::parse(&op), Err(Error::Bad));
        let target = text.replace("sale-1", "sale-9");
        assert_ne!(target, text);
        assert_eq!(Outbox::parse(&target), Err(Error::Bad));
        let state = text.replace("\"pending\"", "\"manual\"");
        assert_ne!(state, text);
        assert_eq!(Outbox::parse(&state), Err(Error::Bad));
        let tries = text.replace("\"tries\":0", "\"tries\":1");
        assert_ne!(tries, text);
        assert_eq!(Outbox::parse(&tries), Err(Error::Bad));
        let due_at = text.replace("\"next\":100", "\"next\":101");
        assert_ne!(due_at, text);
        assert_eq!(Outbox::parse(&due_at), Err(Error::Bad));
        let old_tag = text.replace(TAG, "erpx-client-outbox/v2");
        assert_eq!(Outbox::parse(&old_tag), Err(Error::Bad));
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

    fn v2_fixture() -> String {
        r##"{"tag":"erpx-client-outbox/v2","next":4,"mark":50,"items":[{"seq":1,"company":"co-acme","key":"k1","op":"sale.upsert","target":"sale-1","base":3,"body":"{\"a\":1}","hash":"015abd7f5cc57a2dd94b7590f04ad8084273905ee33ec5cebeae62276a97f862","state":"pending","tries":0,"next":100},{"seq":2,"company":"co-acme","key":"k2","op":"sale.upsert","target":"sale-1","base":3,"body":"{\"b\":2}","hash":"0ab1a6d394cd30195f0642b67ae1180c375ffadf5dd7f39c390668b5fdb6da93","state":"claimed","tries":1,"next":2100},{"seq":3,"company":"co-acme","key":"k3","op":"sale.upsert","target":"sale-1","base":3,"body":"{}","hash":"44136fa355b3678a1146ad16f7e8649e94fb4fc21fe77e8310c060f61caaff8a","state":"acked","tries":0,"next":100}]}"##.to_owned()
    }

    #[test]
    fn v2_entries_migrate_to_manual_without_replay_or_trusted_settle() {
        let mut migrated = Outbox::parse(&v2_fixture()).unwrap();
        assert_eq!(migrated.mark, Some(50));
        assert_eq!(migrated.len(), 3);
        assert_eq!(migrated.get(1).unwrap().state, State::Manual);
        assert_eq!(migrated.get(2).unwrap().state, State::Manual);
        assert_eq!(migrated.get(3).unwrap().state, State::Acked);
        let kept = migrated.get(2).unwrap().clone();
        assert_eq!(kept.company, "co-acme");
        assert_eq!(kept.key, "k2");
        assert_eq!(kept.op, "sale.upsert");
        assert_eq!(kept.target, "sale-1");
        assert_eq!(kept.base, 3);
        assert_eq!(kept.body, r#"{"b":2}"#);
        assert_eq!(kept.tries, 1);
        assert_eq!(kept.next, 2100);
        let entry = migrated.get(1).unwrap();
        assert_ne!(
            entry.hash,
            "015abd7f5cc57a2dd94b7590f04ad8084273905ee33ec5cebeae62276a97f862"
        );
        assert_ne!(entry.hash, draft("k1", 3, r#"{"a":1}"#).hash());
        assert_eq!(
            entry.hash,
            seal_of(entry.seq, &entry.draft(), entry.state, entry.tries, entry.next)
        );
        let text = migrated.text();
        assert!(text.contains(TAG));
        assert!(!text.contains(TAG2));
        assert_eq!(Outbox::parse(&text).unwrap(), migrated);
        assert!(migrated.due(i64::MAX, 10).is_empty());
        assert_eq!(migrated.claim(1), Err(Error::State));
        assert_eq!(migrated.claim(2), Err(Error::State));
        assert_eq!(
            classify(migrated.get(1).unwrap(), &fact(3, false, false, true)),
            Err(Error::State)
        );
        let lease = Lease {
            exp: Some(1_000),
            now: Some(10),
            checked: Some(10),
            company: Some("co-acme".to_owned()),
            user: None,
            role: None,
            branch: None,
        };
        assert_eq!(
            migrated.settle(1, &fact(3, false, false, true), &lease),
            Err(Error::State)
        );
        assert_eq!(migrated.get(1).unwrap().state, State::Manual);
        assert!(migrated.due(i64::MAX, 10).is_empty());
        assert_eq!(
            migrated.add(draft("k4", 3, "{}"), 100),
            Ok(Queued::Added(4))
        );
        assert_eq!(migrated.due(i64::MAX, 10), vec![4]);
    }

    #[test]
    fn v2_company_tamper_stays_quarantined_in_manual() {
        let fixture = v2_fixture().replace("co-acme", "co-other");
        let mut migrated = Outbox::parse(&fixture).unwrap();
        assert_eq!(migrated.get(1).unwrap().company, "co-other");
        assert_eq!(migrated.get(1).unwrap().state, State::Manual);
        assert_eq!(migrated.get(2).unwrap().state, State::Manual);
        assert!(migrated.due(i64::MAX, 10).is_empty());
        for company in ["co-other", "co-acme"] {
            let lease = Lease {
                exp: Some(1_000),
                now: Some(10),
                checked: Some(10),
                company: Some(company.to_owned()),
                user: None,
                role: None,
                branch: None,
            };
            assert_eq!(
                migrated.settle(1, &fact(3, false, false, true), &lease),
                Err(Error::State)
            );
        }
        assert_eq!(migrated.get(1).unwrap().state, State::Manual);
        assert!(migrated.due(i64::MAX, 10).is_empty());
    }

    #[test]
    fn v2_store_upgrade_preserves_pending_and_denied_after_resave() {
        let denied = r##"{"seq":4,"company":"co-acme","key":"k4","op":"sale.upsert","target":"sale-1","base":3,"body":"{\"d\":4}","hash":"6c85e6eeb8afd62135daab1df50380e6b116293be22d4fdd91f1bcf11912df8e","state":"dead","tries":6,"next":100},{"seq":5,"company":"co-acme","key":"k5","op":"sale.upsert","target":"sale-1","base":3,"body":"{\"e\":5}","hash":"a7a117c48df42890649712d49619c13afed4ec25f5748a10989e1ec140d09dc5","state":"server-wins","tries":0,"next":100},{"seq":6,"company":"co-other","key":"k6","op":"sale.upsert","target":"sale-1","base":3,"body":"{\"f\":6}","hash":"918be11a4e6289a4313c36b821737808ab938c64c722cf71572e8fd1aafb8e65","state":"manual","tries":2,"next":300},{"seq":7,"company":"co-other","key":"k7","op":"sale.upsert","target":"sale-1","base":3,"body":"{\"g\":7}","hash":"814e41b156cb71e51a3ea80bc7f8da78e34ecddd03a4d81aa4f3e45aaa461b3c","state":"pending","tries":3,"next":700}"##;
        let mut text = v2_fixture().replace("\"next\":4", "\"next\":8");
        text.pop();
        text.pop();
        text.push(',');
        text.push_str(denied);
        text.push_str("]}");
        let store = MemStore::new();
        store.write(&text).unwrap();
        let migrated = Outbox::load(&store).unwrap();
        assert_eq!(migrated.mark, Some(50));
        assert_eq!(migrated.len(), 7);
        assert_eq!(migrated.get(1).unwrap().state, State::Manual);
        assert_eq!(migrated.get(2).unwrap().state, State::Manual);
        assert_eq!(migrated.get(3).unwrap().state, State::Acked);
        assert_eq!(migrated.get(4).unwrap().state, State::Dead);
        assert_eq!(migrated.get(4).unwrap().tries, MAX_TRIES);
        assert_eq!(migrated.get(5).unwrap().state, State::ServerWins);
        let kept = migrated.get(6).unwrap();
        assert_eq!(kept.company, "co-other");
        assert_eq!(kept.body, r#"{"f":6}"#);
        assert_eq!(kept.tries, 2);
        assert_eq!(kept.next, 300);
        assert_eq!(migrated.get(7).unwrap().company, "co-other");
        assert_eq!(migrated.get(7).unwrap().state, State::Manual);
        assert_eq!(migrated.get(7).unwrap().tries, 3);
        assert_eq!(migrated.get(7).unwrap().next, 700);
        assert!(migrated.due(i64::MAX, 10).is_empty());
        migrated.save(&store).unwrap();
        let saved = store.read().unwrap();
        assert!(saved.contains(TAG));
        assert!(!saved.contains(TAG2));
        assert_eq!(Outbox::load(&store).unwrap(), migrated);
        let owner_lease = Lease {
            exp: Some(1_000),
            now: Some(10),
            checked: Some(10),
            company: Some("co-other".to_owned()),
            user: None,
            role: None,
            branch: None,
        };
        let mut migrated = migrated;
        assert_eq!(
            migrated.settle(7, &fact(3, false, false, true), &owner_lease),
            Err(Error::State)
        );
        assert_eq!(migrated.get(7).unwrap().state, State::Manual);
        assert!(migrated.due(i64::MAX, 10).is_empty());
        let tampered = saved.replace("co-other", "co-acme");
        assert_ne!(tampered, saved);
        let corrupt = MemStore::new();
        corrupt.write(&tampered).unwrap();
        assert_eq!(Outbox::load(&corrupt), Err(Error::Bad));
        assert_eq!(corrupt.read(), Some(tampered));
    }

    #[test]
    fn v2_migration_rejects_malformed_and_forged_tags() {
        let fixture = v2_fixture();
        let body = fixture.replace(r#"{\"a\":1}"#, r#"{\"a\":2}"#);
        assert_ne!(body, fixture);
        assert_eq!(Outbox::parse(&body), Err(Error::Bad));
        let hash = fixture.replace("015abd7f", "015abd7e");
        assert_ne!(hash, fixture);
        assert_eq!(Outbox::parse(&hash), Err(Error::Bad));
        assert_eq!(Outbox::parse(&fixture.replace(TAG2, TAG)), Err(Error::Bad));
        assert_eq!(
            Outbox::parse(&fixture.replace("\"k2\"", "\"k1\"")),
            Err(Error::Bad)
        );
        assert_eq!(
            Outbox::parse(&fixture.replace("\"company\":\"co-acme\",", "")),
            Err(Error::Bad)
        );
        assert_eq!(
            Outbox::parse(&fixture.replace("\"tries\":1", "\"tries\":7")),
            Err(Error::Bad)
        );
        assert_eq!(
            Outbox::parse(&fixture.replace("\"claimed\"", "\"?w\"")),
            Err(Error::Bad)
        );
        assert_eq!(
            Outbox::parse(&fixture.replace("\"mark\":50", "\"mark\":-1")),
            Err(Error::Bad)
        );
        let downgraded = seeded().text().replace(TAG, TAG2);
        assert_eq!(Outbox::parse(&downgraded), Err(Error::Bad));
        let store = MemStore::new();
        store.write(&downgraded).unwrap();
        assert_eq!(Outbox::load(&store), Err(Error::Bad));
        assert_eq!(store.read(), Some(downgraded));
    }

    #[test]
    fn v3_entries_quarantine_like_v2_and_v4_state_tamper_is_rejected() {
        let first = draft("k1", 3, r#"{"a":1}"#);
        let second = draft("k2", 3, r#"{"b":2}"#);
        let text = serde_json::json!({
            "tag": TAG3,
            "next": 3,
            "mark": 50,
            "items": [
                {
                    "seq": 1,
                    "company": "co-acme",
                    "key": "k1",
                    "op": "sale.upsert",
                    "target": "sale-1",
                    "base": 3,
                    "body": r#"{"a":1}"#,
                    "hash": first.legacy_hash(),
                    "state": "pending",
                    "tries": 0,
                    "next": 100,
                },
                {
                    "seq": 2,
                    "company": "co-acme",
                    "key": "k2",
                    "op": "sale.upsert",
                    "target": "sale-1",
                    "base": 3,
                    "body": r#"{"b":2}"#,
                    "hash": second.legacy_hash(),
                    "state": "claimed",
                    "tries": 1,
                    "next": 2100,
                },
            ],
        })
        .to_string();
        let mut migrated = Outbox::parse(&text).unwrap();
        assert_eq!(migrated.mark, Some(50));
        assert_eq!(migrated.get(1).unwrap().state, State::Manual);
        assert_eq!(migrated.get(2).unwrap().state, State::Manual);
        assert!(migrated.due(i64::MAX, 10).is_empty());
        assert_eq!(migrated.claim(1), Err(Error::State));
        let lease = Lease {
            exp: Some(1_000),
            now: Some(10),
            checked: Some(10),
            company: Some("co-acme".to_owned()),
            user: None,
            role: None,
            branch: None,
        };
        assert_eq!(
            migrated.settle(1, &fact(3, false, false, true), &lease),
            Err(Error::State)
        );
        assert_eq!(migrated.get(1).unwrap().state, State::Manual);
        let saved = migrated.text();
        assert!(saved.contains(TAG));
        assert!(!saved.contains(TAG3));
        assert_eq!(Outbox::parse(&saved).unwrap(), migrated);
        let flipped = saved.replace("\"manual\"", "\"pending\"");
        assert_ne!(flipped, saved);
        assert_eq!(Outbox::parse(&flipped), Err(Error::Bad));
        let tries = saved.replace("\"tries\":0", "\"tries\":1");
        assert_ne!(tries, saved);
        assert_eq!(Outbox::parse(&tries), Err(Error::Bad));
        let due_at = saved.replace("\"next\":100", "\"next\":101");
        assert_ne!(due_at, saved);
        assert_eq!(Outbox::parse(&due_at), Err(Error::Bad));
        assert_eq!(migrated.add(draft("k3", 0, "{}"), 0), Ok(Queued::Added(3)));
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
    fn terminal_entry_can_be_resubmitted_as_fresh_pending() {
        let mut outbox = seeded();
        assert_eq!(outbox.claim(1), Ok(()));
        assert_eq!(
            outbox.add(draft("k1", 3, r#"{"a":1}"#), 200),
            Ok(Queued::Again(1))
        );
        assert_eq!(
            outbox.add(draft("k1", 3, r#"{"a":9}"#), 200),
            Err(Error::Clash)
        );
        assert_eq!(outbox.apply(1, Plan::Manual), Ok(()));
        assert_eq!(
            outbox.add(draft("k1", 3, r#"{"a":1}"#), 200),
            Ok(Queued::Added(3))
        );
        assert_eq!(outbox.get(1), None);
        assert_eq!(outbox.get(3).unwrap().state, State::Pending);
        assert_eq!(outbox.get(3).unwrap().next, 200);
        assert_eq!(outbox.apply(3, Plan::Server), Ok(()));
        assert_eq!(
            outbox.add(draft("k1", 4, r#"{"a":2}"#), 300),
            Ok(Queued::Added(4))
        );
        assert_eq!(outbox.get(3), None);
        assert_eq!(outbox.get(4).unwrap().body, r#"{"a":2}"#);
        let mut now = 1_000;
        for _ in 0..MAX_TRIES {
            assert_eq!(
                outbox.reclaim(4, &fact(3, false, false, true), &grant()),
                Ok(Plan::Replay)
            );
            assert_eq!(outbox.fail(4, now), Ok(()));
            now += 100_000;
        }
        assert_eq!(outbox.get(4).unwrap().state, State::Dead);
        assert_eq!(
            outbox.add(draft("k1", 4, r#"{"a":2}"#), 500),
            Ok(Queued::Added(5))
        );
        assert_eq!(outbox.get(4), None);
        assert_eq!(outbox.get(5).unwrap().state, State::Pending);
        assert_eq!(outbox.len(), 2);
    }

    #[test]
    fn parse_and_add_reject_seq_overflow() {
        let empty = format!(
            r#"{{"tag":"{TAG}","next":{},"mark":null,"items":[]}}"#,
            u64::MAX
        );
        assert_eq!(Outbox::parse(&empty), Err(Error::Bad));
        let nearly = seeded()
            .text()
            .replace("\"next\":3", &format!("\"next\":{}", u64::MAX - 1));
        let mut outbox = Outbox::parse(&nearly).unwrap();
        assert_eq!(
            outbox.add(draft("k3", 0, "{}"), 0),
            Ok(Queued::Added(u64::MAX - 1))
        );
        assert_eq!(outbox.add(draft("k4", 0, "{}"), 0), Err(Error::Bad));
        assert_eq!(outbox.len(), 3);
        assert!(outbox.get(u64::MAX - 1).is_some());
    }

    #[test]
    fn identity_drift_blocks_replay_and_retains_entry() {
        fn who(user: &str, role: &str, branch: &str) -> Lease {
            Lease {
                exp: Some(1_000_000),
                now: Some(10),
                checked: Some(10),
                company: Some("co-acme".to_owned()),
                user: Some(user.to_owned()),
                role: Some(role.to_owned()),
                branch: Some(branch.to_owned()),
            }
        }
        let mut outbox = Outbox::new();
        let bound = Draft::new("co-acme", "k1", "sale.upsert", "sale-1", 3, r#"{"a":1}"#)
            .unwrap()
            .with_identity(
                Some("us-1".to_owned()),
                Some("cashier".to_owned()),
                Some("bangkok".to_owned()),
            )
            .unwrap();
        assert_eq!(outbox.add(bound, 100), Ok(Queued::Added(1)));
        let live = fact(3, false, false, true);
        assert_eq!(
            outbox.settle(1, &live, &who("us-1", "cashier", "bangkok")),
            Ok(Plan::Replay)
        );
        assert_eq!(outbox.claim(1), Ok(()));
        assert_eq!(outbox.fail(1, 1_000), Ok(()));
        let entry = outbox.get(1).unwrap().clone();
        assert_eq!(entry.tries, 1);
        assert_eq!(
            classify_leased(&entry, &live, &who("us-1", "cashier", "bangkok")),
            Ok(Plan::Replay)
        );
        assert_eq!(
            classify_leased(&entry, &live, &who("us-2", "cashier", "bangkok")),
            Ok(Plan::Manual)
        );
        assert_eq!(
            classify_leased(&entry, &live, &who("us-1", "manager", "bangkok")),
            Ok(Plan::Manual)
        );
        assert_eq!(
            classify_leased(&entry, &live, &who("us-1", "cashier", "north")),
            Ok(Plan::Manual)
        );
        assert_eq!(
            classify_leased(&entry, &live, &Lease::default()),
            Ok(Plan::Manual)
        );
        assert_eq!(
            outbox.reclaim(1, &live, &who("us-1", "manager", "bangkok")),
            Ok(Plan::Manual)
        );
        let kept = outbox.get(1).unwrap();
        assert_eq!(kept.state, State::Manual);
        assert_eq!(kept.company, "co-acme");
        assert_eq!(kept.key, "k1");
        assert_eq!(kept.body, r#"{"a":1}"#);
        assert_eq!(kept.user.as_deref(), Some("us-1"));
        assert_eq!(kept.role.as_deref(), Some("cashier"));
        assert_eq!(kept.branch.as_deref(), Some("bangkok"));
        assert_eq!(kept.tries, 1);
        assert!(outbox.due(i64::MAX, 10).is_empty());
        assert_eq!(outbox.claim(1), Err(Error::State));
        let text = outbox.text();
        assert!(text.contains("us-1"));
        assert_eq!(
            Outbox::parse(&text.replace("us-1", "us-9")),
            Err(Error::Bad)
        );
        let restored = Outbox::parse(&text).unwrap();
        assert_eq!(restored.get(1).unwrap().state, State::Manual);
        assert_eq!(restored.get(1).unwrap().user.as_deref(), Some("us-1"));
        assert_eq!(restored.get(1).unwrap().role.as_deref(), Some("cashier"));
        assert_eq!(restored.get(1).unwrap().branch.as_deref(), Some("bangkok"));
        assert!(Draft::new("co-acme", "k9", "sale.upsert", "sale-1", 0, "{}")
            .unwrap()
            .with_identity(Some(String::new()), None, None)
            .is_none());
    }

    #[test]
    fn v4_entries_quarantine_to_manual_on_upgrade() {
        let bound =
            Draft::new("co-acme", "k1", "sale.upsert", "sale-1", 3, r#"{"a":1}"#).unwrap();
        let text = serde_json::json!({
            "tag": TAG4,
            "next": 2,
            "mark": null,
            "items": [{
                "seq": 1,
                "company": "co-acme",
                "key": "k1",
                "op": "sale.upsert",
                "target": "sale-1",
                "base": 3,
                "body": r#"{"a":1}"#,
                "hash": seal_legacy(1, &bound, State::Pending, 0, 100),
                "state": "pending",
                "tries": 0,
                "next": 100,
            }],
        })
        .to_string();
        let mut migrated = Outbox::parse(&text).unwrap();
        assert_eq!(migrated.get(1).unwrap().state, State::Manual);
        assert_eq!(migrated.get(1).unwrap().body, r#"{"a":1}"#);
        assert_eq!(migrated.get(1).unwrap().user, None);
        assert!(migrated.due(i64::MAX, 10).is_empty());
        assert_eq!(migrated.claim(1), Err(Error::State));
        assert!(migrated.text().contains(TAG));
    }

    #[test]
    fn error_codes_are_stable() {
        assert_eq!(Error::Bad.code(), "OUTBOX_INVALID");
        assert_eq!(Error::Clash.code(), "OUTBOX_KEY_CLASH");
        assert_eq!(Error::Missing.code(), "OUTBOX_ENTRY_MISSING");
        assert_eq!(Error::State.code(), "OUTBOX_BAD_STATE");
    }
}

