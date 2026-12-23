//! Native Legal reference commands: `reference.add`.
//!
//! Faithful port of the retained application
//! (`modules/legal/server/src/application/references.ts`) over the native
//! auxiliary actor, mirroring the law-corpus executor shape. Rule order is
//! the retained one: parse, `legal.edit` access, replay, the person-target
//! `people.read` gate and target read, then the commit guards, the
//! reference-limit guard, the reference insert, and the shared
//! receipt/audit/outbox/version-advance/event commit in one serializable
//! transaction.
use crate::domain::{
    auxiliary::LegalAuxiliaryActor,
    legal_references::{
        LegalReferenceInput, LegalReferenceKind, REFERENCE_ADDED_ACTION, REFERENCE_OPERATION,
        REFERENCE_PEOPLE_PERMISSION, REFERENCE_PERMISSION, ReferenceTargetRow, parse_reference_input,
        reference_target,
    },
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{
    BusinessError, CommandKey, FailureKind, IdentifierSource,
};
use serde_json::{Value, json};
use std::future::Future;
use std::pin::Pin;

pub type ReferencesError = PgTransactionError<BusinessError>;
pub type ReferencesFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, ReferencesError>> + Send + 'a>>;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReferenceItemRow {
    pub version: i64,
}

/// One serializable Legal reference unit. Every method borrows the caller's
/// connection; none opens an independent transaction. The target reader is
/// cross-owner: composition supplies it through the PostgreSQL adapter and
/// it stays fail-closed until wired.
pub trait LegalReferencePorts {
    fn replay<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        key: &'a CommandKey,
        request_hash: &'a str,
        operation: &'a str,
        aggregate: &'a str,
        raw: &'a Value,
    ) -> ReferencesFuture<'a, Option<Value>>;
    /// Retained `access(id, "legal.edit")` visibility read; `None` when the
    /// item is unavailable in the actor's scope.
    fn item<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        id: &'a str,
    ) -> ReferencesFuture<'a, Option<ReferenceItemRow>>;
    /// Retained commit guards with `edit=true`: advisory locks, settings
    /// enabled, no executing/completed destruction, and the visible item
    /// still at the expected version with an editor membership. The PMS
    /// production-feature guard is composition-owned, as in the sibling
    /// law-corpus/governance adapters.
    fn guard_changes<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        item_id: &'a str,
        expected_version: i64,
        edit: bool,
    ) -> ReferencesFuture<'a, ()>;
    /// Retained `legal_guard_reference_limit`: fewer than 50 references.
    fn reference_limit_guard<'a>(
        &'a mut self,
        item_id: &'a str,
    ) -> ReferencesFuture<'a, ()>;
    /// Cross-owner target read (`person`, `commerce_order`,
    /// `employee_request`, `expense`); `None` when the target is
    /// unavailable to the actor.
    fn target<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        kind: LegalReferenceKind,
        id: &'a str,
    ) -> ReferencesFuture<'a, Option<ReferenceTargetRow>>;
    /// Retained `legal_native_reference` insert (`ON CONFLICT DO NOTHING`).
    fn add_reference<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        item_id: &'a str,
        target_kind: LegalReferenceKind,
        target_id: &'a str,
        now: i64,
    ) -> ReferencesFuture<'a, ()>;
    /// Writes receipt, audit, outbox, the single item version advance
    /// (compare-and-swap on the expected version) and the event in the
    /// caller's transaction.
    #[allow(clippy::too_many_arguments)]
    fn commit<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        key: &'a CommandKey,
        request_hash: &'a str,
        operation: &'a str,
        aggregate: &'a str,
        version: i64,
        expected_version: i64,
        event_id: &'a str,
        event_action: &'a str,
        note: &'a str,
        result: Value,
        now: i64,
    ) -> ReferencesFuture<'a, Value>;
}

fn forbidden(message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Forbidden, "PERMISSION_REQUIRED", message)
}

/// Execute one `reference.add` command. `request_hash` is the exact body
/// hash used by the retained receipt, so a lost response replays the
/// result before any target work.
#[allow(clippy::too_many_arguments)]
pub async fn execute_reference_add_command<P: LegalReferencePorts>(
    ports: &mut P,
    actor: &LegalAuxiliaryActor,
    key: &CommandKey,
    request_hash: &str,
    raw: &Value,
    identifiers: &mut impl IdentifierSource,
    now: i64,
) -> Result<Value, ReferencesError> {
    let input: LegalReferenceInput = parse_reference_input(raw)?;
    if !actor.can(REFERENCE_PERMISSION) {
        return Err(forbidden("Your selected role cannot run this Legal reference command.").into());
    }
    let item_id = input.id.clone();
    let Some(item) = ports.item(actor, &item_id).await? else {
        return Err(BusinessError::new(
            FailureKind::NotFound,
            "LEGAL_NOT_FOUND",
            "Legal record is unavailable in your current scope.",
        )
        .into());
    };
    if let Some(prior) = ports
        .replay(actor, key, request_hash, REFERENCE_OPERATION, &item_id, raw)
        .await?
    {
        return Ok(prior);
    }
    if input.target_kind == LegalReferenceKind::Person
        && !actor.can(REFERENCE_PEOPLE_PERMISSION)
    {
        return Err(forbidden("Your selected role cannot read people records.").into());
    }
    let Some(row) = ports
        .target(actor, input.target_kind, &input.target_id)
        .await?
    else {
        return Err(BusinessError::new(
            FailureKind::NotFound,
            "LEGAL_NOT_FOUND",
            "Legal reference target is unavailable.",
        )
        .into());
    };
    // Retained `target()` projection; the add path discards it after the
    // reader succeeds, exactly like the retained application.
    let _projected = reference_target(input.target_kind, &input.target_id, &row);
    ports
        .guard_changes(actor, &item_id, input.expected_version, true)
        .await?;
    ports.reference_limit_guard(&item_id).await?;
    ports
        .add_reference(
            actor,
            &item_id,
            input.target_kind,
            &input.target_id,
            now,
        )
        .await?;
    let next_version = item.version + 1;
    let result = json!({
        "id": item_id,
        "version": next_version,
    });
    let event_id = identifiers.next().as_str().to_owned();
    let note = format!("{}:{}", input.target_kind.as_str(), input.target_id);
    ports
        .commit(
            actor,
            key,
            request_hash,
            REFERENCE_OPERATION,
            &item_id,
            next_version,
            input.expected_version,
            &event_id,
            REFERENCE_ADDED_ACTION,
            &note,
            result,
            now,
        )
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::legal_references::LegalReferenceKind;
    use erpx_platform_shared_server::public::{
        AssignmentId, CompanyId, HoldingId, RecordId, UserId,
    };
    use serde_json::json;
    use std::collections::VecDeque;

    fn actor(permissions: &[&str]) -> LegalAuxiliaryActor {
        LegalAuxiliaryActor {
            user_id: UserId::new("user-one").unwrap(),
            assignment_id: AssignmentId::new("assignment-one").unwrap(),
            holding_id: HoldingId::new("holding-one").unwrap(),
            company_id: CompanyId::new("company-one").unwrap(),
            branch_id: None,
            department_id: None,
            role: "legal_manager".into(),
            permissions: permissions
                .iter()
                .map(|value| (*value).to_owned())
                .collect(),
        }
    }

    struct Ids(VecDeque<&'static str>);
    impl IdentifierSource for Ids {
        fn next(&mut self) -> RecordId {
            RecordId::new(self.0.pop_front().unwrap_or("event-fallback")).unwrap()
        }
    }

    macro_rules! ok {
        ($value:expr) => {
            Box::pin(async move { Ok($value) })
        };
    }

    fn code(error: ReferencesError) -> &'static str {
        match error {
            PgTransactionError::Business(error) => error.code,
            PgTransactionError::Persistence(error) => error.code,
        }
    }

    #[derive(Default)]
    struct Fake {
        replay: Option<Value>,
        item: Option<ReferenceItemRow>,
        target: Option<ReferenceTargetRow>,
        guard_fails: bool,
        limit_fails: bool,
        calls: Vec<String>,
        replay_actor: Option<String>,
        replay_binding: Option<(String, String)>,
        committed: Option<(String, String, String, Value)>,
    }

    impl Fake {
        fn ready() -> Self {
            Self {
                item: Some(ReferenceItemRow { version: 2 }),
                target: Some(ReferenceTargetRow {
                    title: Some("Target title".into()),
                    version: Some(7),
                    ..ReferenceTargetRow::default()
                }),
                ..Self::default()
            }
        }
    }

    impl LegalReferencePorts for Fake {
        fn replay<'a>(
            &'a mut self,
            actor: &'a LegalAuxiliaryActor,
            _key: &'a CommandKey,
            _request_hash: &'a str,
            operation: &'a str,
            aggregate: &'a str,
            _raw: &'a Value,
        ) -> ReferencesFuture<'a, Option<Value>> {
            self.calls.push("replay".into());
            self.replay_actor = Some(format!(
                "{}:{}",
                actor.company_id.as_str(),
                actor.user_id.as_str()
            ));
            self.replay_binding = Some((operation.to_owned(), aggregate.to_owned()));
            let prior = self.replay.clone();
            ok!(prior)
        }

        fn item<'a>(
            &'a mut self,
            _actor: &'a LegalAuxiliaryActor,
            _id: &'a str,
        ) -> ReferencesFuture<'a, Option<ReferenceItemRow>> {
            self.calls.push("item".into());
            let item = self.item.clone();
            ok!(item)
        }

        fn guard_changes<'a>(
            &'a mut self,
            _actor: &'a LegalAuxiliaryActor,
            _item_id: &'a str,
            _expected_version: i64,
            _edit: bool,
        ) -> ReferencesFuture<'a, ()> {
            self.calls.push("guards".into());
            if self.guard_fails {
                return Box::pin(async move {
                    Err(BusinessError::new(
                        FailureKind::Conflict,
                        "LEGAL_VERSION_CONFLICT",
                        "The Legal record changed. Refresh before saving.",
                    )
                    .into())
                });
            }
            ok!(())
        }

        fn reference_limit_guard<'a>(
            &'a mut self,
            _item_id: &'a str,
        ) -> ReferencesFuture<'a, ()> {
            self.calls.push("limit".into());
            if self.limit_fails {
                return Box::pin(async move {
                    Err(BusinessError::new(
                        FailureKind::Conflict,
                        "LEGAL_VERSION_CONFLICT",
                        "The Legal record changed. Refresh before saving.",
                    )
                    .into())
                });
            }
            ok!(())
        }

        fn target<'a>(
            &'a mut self,
            _actor: &'a LegalAuxiliaryActor,
            _kind: LegalReferenceKind,
            _id: &'a str,
        ) -> ReferencesFuture<'a, Option<ReferenceTargetRow>> {
            self.calls.push("target".into());
            let row = self.target.clone();
            ok!(row)
        }

        fn add_reference<'a>(
            &'a mut self,
            _actor: &'a LegalAuxiliaryActor,
            _item_id: &'a str,
            _target_kind: LegalReferenceKind,
            _target_id: &'a str,
            _now: i64,
        ) -> ReferencesFuture<'a, ()> {
            self.calls.push("add".into());
            ok!(())
        }

        #[allow(clippy::too_many_arguments)]
        fn commit<'a>(
            &'a mut self,
            _actor: &'a LegalAuxiliaryActor,
            _key: &'a CommandKey,
            _request_hash: &'a str,
            operation: &'a str,
            _aggregate: &'a str,
            _version: i64,
            _expected_version: i64,
            _event_id: &'a str,
            event_action: &'a str,
            note: &'a str,
            result: Value,
            _now: i64,
        ) -> ReferencesFuture<'a, Value> {
            self.calls.push("commit".into());
            self.committed = Some((
                operation.to_owned(),
                event_action.to_owned(),
                note.to_owned(),
                result.clone(),
            ));
            ok!(result)
        }
    }

    fn raw(kind: &str) -> Value {
        json!({
            "id":"item-one","expectedVersion":2,
            "targetKind":kind,"targetId":"target-one"
        })
    }

    async fn run(
        ports: &mut Fake,
        actor: &LegalAuxiliaryActor,
        value: &Value,
    ) -> Result<Value, ReferencesError> {
        let key = CommandKey::new("command-key-one").unwrap();
        let mut ids = Ids(VecDeque::from(["event-one"]));
        execute_reference_add_command(ports, actor, &key, "hash-one", value, &mut ids, 100)
            .await
    }

    #[tokio::test]
    async fn replay_short_circuits_before_target_and_writes() {
        let mut ports = Fake::ready();
        ports.replay = Some(json!({"id":"item-one","version":3}));
        let actor = actor(&["legal.edit", "people.read"]);
        let result = run(&mut ports, &actor, &raw("person")).await.unwrap();
        assert_eq!(result, json!({"id":"item-one","version":3}));
        assert_eq!(ports.calls, ["item", "replay"]);
        assert!(ports.committed.is_none());
    }

    #[tokio::test]
    async fn replay_scopes_to_actor_and_matches_receipt_binding() {
        let mut ports = Fake::ready();
        let first = actor(&["legal.edit", "people.read"]);
        let result = run(&mut ports, &first, &raw("person")).await.unwrap();
        assert_eq!(result, json!({"id":"item-one","version":3}));
        assert_eq!(ports.replay_actor.as_deref(), Some("company-one:user-one"));
        let binding = ports.replay_binding.clone().unwrap();
        assert_eq!(binding, ("legal.reference".into(), "item-one".into()));
        assert_eq!(ports.committed.as_ref().unwrap().0, binding.0);

        let mut other = actor(&["legal.edit", "people.read"]);
        other.company_id = CompanyId::new("company-two").unwrap();
        other.user_id = UserId::new("user-two").unwrap();
        let mut ports = Fake::ready();
        run(&mut ports, &other, &raw("person")).await.unwrap();
        assert_eq!(ports.replay_actor.as_deref(), Some("company-two:user-two"));
        assert_eq!(ports.replay_binding, Some(binding));
    }

    #[tokio::test]
    async fn person_target_is_denied_before_the_reader_without_people_read() {
        let mut ports = Fake::ready();
        let actor = actor(&["legal.edit"]);
        let error = run(&mut ports, &actor, &raw("person")).await.unwrap_err();
        assert_eq!(code(error), "PERMISSION_REQUIRED");
        assert_eq!(ports.calls, ["item", "replay"]);
    }

    #[tokio::test]
    async fn lost_people_read_allows_cached_person_replay() {
        let mut ports = Fake::ready();
        ports.replay = Some(json!({"id":"item-one","version":3}));
        let actor = actor(&["legal.edit"]);
        let result = run(&mut ports, &actor, &raw("person")).await.unwrap();
        assert_eq!(result, json!({"id":"item-one","version":3}));
        assert_eq!(ports.calls, ["item", "replay"]);
        assert!(ports.committed.is_none());
    }

    #[tokio::test]
    async fn happy_path_writes_in_retained_order_and_advances_once() {
        let mut ports = Fake::ready();
        let actor = actor(&["legal.edit", "people.read"]);
        let result = run(&mut ports, &actor, &raw("person")).await.unwrap();
        assert_eq!(result, json!({"id":"item-one","version":3}));
        assert_eq!(
            ports.calls,
            ["item", "replay", "target", "guards", "limit", "add", "commit"]
        );
        let (operation, event_action, note, committed) = ports.committed.unwrap();
        assert_eq!(operation, "legal.reference");
        assert_eq!(event_action, "reference.added");
        assert_eq!(note, "person:target-one");
        assert_eq!(committed, result);
    }

    #[tokio::test]
    async fn missing_edit_permission_missing_item_and_missing_target_fail_closed() {
        let mut ports = Fake::ready();
        let denied = actor(&["legal.read"]);
        let error = run(&mut ports, &denied, &raw("expense")).await.unwrap_err();
        assert_eq!(code(error), "PERMISSION_REQUIRED");
        assert!(ports.calls.is_empty());

        let mut ports = Fake { item: None, ..Fake::default() };
        let actor = actor(&["legal.edit"]);
        let error = run(&mut ports, &actor, &raw("expense")).await.unwrap_err();
        assert_eq!(code(error), "LEGAL_NOT_FOUND");

        let mut ports = Fake::ready();
        ports.target = None;
        let error = run(&mut ports, &actor, &raw("expense")).await.unwrap_err();
        assert_eq!(code(error), "LEGAL_NOT_FOUND");
        assert_eq!(ports.calls, ["item", "replay", "target"]);
        assert!(ports.committed.is_none());
    }

    #[tokio::test]
    async fn stale_version_and_limit_fail_before_the_insert() {
        let actor = actor(&["legal.edit"]);
        let mut ports = Fake::ready();
        ports.guard_fails = true;
        let error = run(&mut ports, &actor, &raw("expense")).await.unwrap_err();
        assert_eq!(code(error), "LEGAL_VERSION_CONFLICT");
        assert_eq!(ports.calls, ["item", "replay", "target", "guards"]);

        let mut ports = Fake::ready();
        ports.limit_fails = true;
        let error = run(&mut ports, &actor, &raw("expense")).await.unwrap_err();
        assert_eq!(code(error), "LEGAL_VERSION_CONFLICT");
        assert_eq!(ports.calls, ["item", "replay", "target", "guards", "limit"]);
        assert!(ports.committed.is_none());
    }

    #[tokio::test]
    async fn bad_wire_is_legal_invalid_before_any_port() {
        let mut ports = Fake::ready();
        let actor = actor(&["legal.edit"]);
        let error = run(&mut ports, &actor, &json!({"id":"item-one"})).await.unwrap_err();
        assert_eq!(code(error), "LEGAL_INVALID");
        assert!(ports.calls.is_empty());
    }
}
