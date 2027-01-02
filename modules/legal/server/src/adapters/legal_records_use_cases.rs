//! Legal record use cases. The owner transaction remains in the adapter.
use crate::domain::legal_records::*;
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, CommandKey};
use serde_json::Value;
use std::{future::Future, pin::Pin};

pub type LegalRecordsError = PgTransactionError<BusinessError>;
pub type LegalRecordsFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, LegalRecordsError>> + Send + 'a>>;

/// The caller supplies one serializable Legal owner transaction. Reads apply
/// current Company/branch/department/membership visibility; `source` locks the
/// record; `commit` re-checks the version and persists receipt/audit/outbox.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum LegalHoldSelection {
    All,
    Exact(String),
}

impl LegalHoldSelection {
    pub fn from_command(command: &LegalCommand) -> Self {
        match command {
            LegalCommand::RequestHoldRelease { hold_id, .. }
            | LegalCommand::ReleaseHold { hold_id, .. }
            | LegalCommand::AcknowledgeNotice { hold_id, .. } => Self::Exact(hold_id.clone()),
            _ => Self::All,
        }
    }

    pub fn id(&self) -> Option<&str> {
        match self {
            Self::All => None,
            Self::Exact(id) => Some(id.as_str()),
        }
    }
}

pub trait LegalRecordsPorts {
    fn register<'a>(
        &'a mut self,
        actor: &'a LegalRecordsActor,
        query: &'a LegalRegisterQuery,
    ) -> LegalRecordsFuture<'a, LegalRegister>;
    fn detail<'a>(
        &'a mut self,
        actor: &'a LegalRecordsActor,
        id: &'a str,
    ) -> LegalRecordsFuture<'a, LegalDetail>;
    fn export<'a>(
        &'a mut self,
        actor: &'a LegalRecordsActor,
        id: &'a str,
        format: Option<&'a str>,
    ) -> LegalRecordsFuture<'a, LegalExport>;
    fn replay<'a>(
        &'a mut self,
        actor: &'a LegalRecordsActor,
        envelope: &'a LegalCommandEnvelope,
        key: &'a str,
        request_hash: &'a str,
    ) -> LegalRecordsFuture<'a, Option<Value>>;
    fn source<'a>(
        &'a mut self,
        actor: &'a LegalRecordsActor,
        id: &'a str,
    ) -> LegalRecordsFuture<'a, LegalCommandSource>;
    fn source_selected<'a>(
        &'a mut self,
        actor: &'a LegalRecordsActor,
        id: &'a str,
        _selection: LegalHoldSelection,
    ) -> LegalRecordsFuture<'a, LegalCommandSource> {
        self.source(actor, id)
    }
    fn commit<'a>(
        &'a mut self,
        actor: &'a LegalRecordsActor,
        key: &'a str,
        request_hash: &'a str,
        plan: &'a LegalCommandPlan,
    ) -> LegalRecordsFuture<'a, Value>;
    /// External-submission download facts behind one share, under the same
    /// Company/branch/department/membership visibility as `export`. The
    /// default fails closed; `PgLegalRecords` overrides it.
    fn submission<'a>(
        &'a mut self,
        _actor: &'a LegalRecordsActor,
        _id: &'a str,
    ) -> LegalRecordsFuture<'a, LegalSubmissionDownload> {
        Box::pin(async move {
            Err(crate::domain::legal_records::provider_unavailable_submission().into())
        })
    }
    /// The `external-submission.download` audit row, written only after the
    /// verified bytes were read. The default fails closed.
    fn record_submission_read<'a>(
        &'a mut self,
        _actor: &'a LegalRecordsActor,
        _facts: &'a LegalSubmissionDownload,
    ) -> LegalRecordsFuture<'a, ()> {
        Box::pin(async move {
            Err(crate::domain::legal_records::provider_unavailable_submission().into())
        })
    }
}

pub async fn legal_register<P: LegalRecordsPorts>(
    ports: &mut P,
    actor: &LegalRecordsActor,
    query: LegalRegisterQuery,
) -> Result<LegalRegister, LegalRecordsError> {
    authorize_register(actor)?;
    ports.register(actor, &query).await
}

pub async fn legal_detail<P: LegalRecordsPorts>(
    ports: &mut P,
    actor: &LegalRecordsActor,
    id: &str,
) -> Result<LegalDetail, LegalRecordsError> {
    authorize_detail(actor)?;
    parse_detail_id(id)?;
    ports.detail(actor, id).await
}

pub async fn legal_export<P: LegalRecordsPorts>(
    ports: &mut P,
    actor: &LegalRecordsActor,
    id: &str,
    format: Option<&str>,
) -> Result<LegalExport, LegalRecordsError> {
    authorize_export(actor)?;
    parse_detail_id(id)?;
    if let Some(format) = format
        && !matches!(format, "txt" | "pdf" | "docx") {
            return Err(BusinessError::new(
                erpx_platform_shared_server::public::FailureKind::InvalidInput,
                "LEGAL_EXPORT_FORMAT",
                "Choose the original, text, PDF or DOCX export.",
            )
            .into());
        }
    ports.export(actor, id, format).await
}

/// Replay is deliberately checked before payload validation and current item
/// visibility. A lost response therefore retains its original result even when
/// the action is no longer applicable.
pub async fn legal_command<P: LegalRecordsPorts>(
    ports: &mut P,
    actor: &LegalRecordsActor,
    key: &CommandKey,
    request_hash: &str,
    raw: &Value,
) -> Result<Value, LegalRecordsError> {
    let envelope = parse_envelope(raw)?;
    let permission = if envelope.action == "transition" {
        transition_permission(
            &actor.role,
            raw.get("state").and_then(Value::as_str).unwrap_or(""),
        )
    } else {
        command_permission(&envelope.action)?
    };
    require(actor, permission)?;
    if let Some(prior) = ports
        .replay(actor, &envelope, key.as_str(), request_hash)
        .await?
    {
        return Ok(prior);
    }
    let command = parse_command(raw, &envelope)?;
    let selection = LegalHoldSelection::from_command(&command);
    let source = ports
        .source_selected(actor, &envelope.id, selection)
        .await?;
    let plan = plan_command(actor, &source, &envelope, &command, key.as_str())?;
    ports.commit(actor, key.as_str(), request_hash, &plan).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_shared_server::public::{AssignmentId, CompanyId, HoldingId, UserId};
    use serde_json::json;

    #[derive(Default)]
    struct Fake {
        register: Option<LegalRegister>,
        detail: Option<LegalDetail>,
        replay: Option<Value>,
        replay_company: Option<String>,
        replay_user: Option<String>,
        replay_assignment: Option<String>,
        replay_item: Option<String>,
        replay_args: Vec<(String, String, String, String)>,
        source: Option<LegalCommandSource>,
        committed: Vec<LegalCommandPlan>,
        selection: Option<LegalHoldSelection>,
        reads: Vec<&'static str>,
        fail_source: bool,
    }

    impl LegalRecordsPorts for Fake {
        fn register<'a>(
            &'a mut self,
            _: &'a LegalRecordsActor,
            _: &'a LegalRegisterQuery,
        ) -> LegalRecordsFuture<'a, LegalRegister> {
            self.reads.push("register");
            let value = self.register.take();
            Box::pin(async move {
                value.ok_or_else(|| {
                    BusinessError::new(
                        erpx_platform_shared_server::public::FailureKind::Unavailable,
                        "LEGAL_READ_UNAVAILABLE",
                        "Legal records are unavailable.",
                    )
                    .into()
                })
            })
        }

        fn detail<'a>(
            &'a mut self,
            _: &'a LegalRecordsActor,
            _: &'a str,
        ) -> LegalRecordsFuture<'a, LegalDetail> {
            self.reads.push("detail");
            let value = self.detail.take();
            Box::pin(async move {
                value.ok_or_else(|| {
                    BusinessError::new(
                        erpx_platform_shared_server::public::FailureKind::Unavailable,
                        "LEGAL_READ_UNAVAILABLE",
                        "Legal records are unavailable.",
                    )
                    .into()
                })
            })
        }

        fn export<'a>(
            &'a mut self,
            _: &'a LegalRecordsActor,
            _: &'a str,
            _: Option<&'a str>,
        ) -> LegalRecordsFuture<'a, LegalExport> {
            self.reads.push("export");
            let value = self.detail.take().map(|_| LegalExport {
                id: "document".into(),
                item_id: "item".into(),
                name: "Document".into(),
                media_type: "text/plain".into(),
                checksum: "a".repeat(64),
                bytes: 1,
                body: "text".into(),
                object_key: None,
                requires_provider: false,
            });
            Box::pin(async move {
                value.ok_or_else(|| {
                    BusinessError::new(
                        erpx_platform_shared_server::public::FailureKind::Unavailable,
                        "LEGAL_READ_UNAVAILABLE",
                        "Legal records are unavailable.",
                    )
                    .into()
                })
            })
        }

        fn replay<'a>(
            &'a mut self,
            actor: &'a LegalRecordsActor,
            envelope: &'a LegalCommandEnvelope,
            _: &'a str,
            _: &'a str,
        ) -> LegalRecordsFuture<'a, Option<Value>> {
            self.reads.push("replay");
            self.replay_args.push((
                actor.company_id.as_str().to_owned(),
                actor.user_id.as_str().to_owned(),
                actor.assignment_id.as_str().to_owned(),
                envelope.id.clone(),
            ));
            let authorized = self.replay.is_none()
                || (self.replay_company.as_deref() == Some(actor.company_id.as_str())
                    && self.replay_user.as_deref() == Some(actor.user_id.as_str())
                    && self.replay_assignment.as_deref()
                        == Some(actor.assignment_id.as_str())
                    && self.replay_item.as_deref() == Some(envelope.id.as_str()));
            let value = if authorized { self.replay.take() } else { None };
            Box::pin(async move {
                if authorized {
                    Ok(value)
                } else {
                    Err(BusinessError::new(
                        erpx_platform_shared_server::public::FailureKind::NotFound,
                        "LEGAL_NOT_FOUND",
                        "Legal record is unavailable in your current scope.",
                    )
                    .into())
                }
            })
        }

        fn source<'a>(
            &'a mut self,
            _: &'a LegalRecordsActor,
            _: &'a str,
        ) -> LegalRecordsFuture<'a, LegalCommandSource> {
            self.reads.push("source");
            if self.fail_source {
                return Box::pin(async {
                    Err(BusinessError::new(
                        erpx_platform_shared_server::public::FailureKind::NotFound,
                        "LEGAL_NOT_FOUND",
                        "Legal record is unavailable in your current scope.",
                    )
                    .into())
                });
            }
            let value = self.source.take();
            Box::pin(async move {
                value.ok_or_else(|| {
                    BusinessError::new(
                        erpx_platform_shared_server::public::FailureKind::NotFound,
                        "LEGAL_NOT_FOUND",
                        "Legal record is unavailable in your current scope.",
                    )
                    .into()
                })
            })
        }

        fn source_selected<'a>(
            &'a mut self,
            actor: &'a LegalRecordsActor,
            id: &'a str,
            selection: LegalHoldSelection,
        ) -> LegalRecordsFuture<'a, LegalCommandSource> {
            self.selection = Some(selection);
            self.source(actor, id)
        }

        fn commit<'a>(
            &'a mut self,
            _: &'a LegalRecordsActor,
            _: &'a str,
            _: &'a str,
            plan: &'a LegalCommandPlan,
        ) -> LegalRecordsFuture<'a, Value> {
            self.reads.push("commit");
            self.committed.push(plan.clone());
            let result = serde_json::to_value(&plan.result).unwrap();
            Box::pin(async move { Ok(result) })
        }
    }

    fn actor(permissions: &[&str]) -> LegalRecordsActor {
        LegalRecordsActor {
            holding_id: HoldingId::new("holding").unwrap(),
            holding_slug: "acme".into(),
            company_id: CompanyId::new("company").unwrap(),
            user_id: UserId::new("user").unwrap(),
            assignment_id: AssignmentId::new("assignment").unwrap(),
            branch_id: None,
            department_id: None,
            role: "legal_manager".into(),
            permissions: permissions
                .iter()
                .map(|value| (*value).to_owned())
                .collect(),
            actor_json: "{}".into(),
        }
    }

    fn source(state: &str, editor: bool) -> LegalCommandSource {
        LegalCommandSource {
            item: LegalRecord {
                id: "item".into(),
                company_id: "company".into(),
                branch_id: None,
                department_id: None,
                kind: "contract".into(),
                title: "Synthetic contract".into(),
                description: String::new(),
                classification: "internal".into(),
                country: "TH".into(),
                jurisdiction: "Thailand".into(),
                language: "th".into(),
                currency: "THB".into(),
                timezone: "Asia/Bangkok".into(),
                priority: "normal".into(),
                due_date: None,
                owner_id: "user".into(),
                created_by: "user".into(),
                state: state.into(),
                version: 1,
                created_at: 0,
                updated_at: 0,
                data: json!({}),
            },
            enabled: true,
            editor,
            frozen: false,
            holds: Vec::new(),
            documents: Vec::new(),
            next_document_version: 2,
            data: json!({}),
            same_person_creator: false,
            same_person_last_author: false,
            executed_contract: true,
        }
    }

    fn key() -> CommandKey {
        CommandKey::new("legal-command-key-0001").unwrap()
    }

    fn register() -> LegalRegister {
        LegalRegister {
            records: Vec::new(),
            total: 0,
            page: 1,
            counts: Vec::new(),
            enabled: true,
            can_edit: true,
            can_hold: true,
            can_release_hold: true,
            can_share: true,
        }
    }

    #[test]
    fn register_and_detail_require_legal_read_before_any_owner_query() {
        let mut fake = Fake {
            register: Some(register()),
            detail: None,
            ..Default::default()
        };
        let denied = actor(&[]);
        assert_eq!(
            code(
                block_on(legal_register(
                    &mut fake,
                    &denied,
                    LegalRegisterQuery::parse(None, "", "", 1, false).unwrap()
                ))
                .unwrap_err()
            ),
            Some("PERMISSION_REQUIRED")
        );
        assert!(fake.reads.is_empty());
        assert!(
            block_on(legal_register(
                &mut fake,
                &actor(&["legal.read"]),
                LegalRegisterQuery::parse(None, "", "", 1, false).unwrap()
            ))
            .is_ok()
        );
        assert_eq!(fake.reads, vec!["register"]);
    }

    #[test]
    fn a_lost_response_replays_before_current_source_and_payload_checks() {
        let mut fake = Fake {
            replay: Some(json!({"id":"item","version":2,"state":"draft"})),
            replay_company: Some("company".into()),
            replay_user: Some("user".into()),
            replay_assignment: Some("assignment".into()),
            replay_item: Some("item".into()),
            fail_source: true,
            ..Default::default()
        };
        let raw = json!({"action":"document","id":"item","expectedVersion":1,"name":"Agreement","body":"text"});
        let result = block_on(legal_command(
            &mut fake,
            &actor(&["legal.read", "legal.edit"]),
            &key(),
            "hash",
            &raw,
        ))
        .unwrap();
        assert_eq!(result["version"], 2);
        assert_eq!(fake.reads, vec!["replay"]);
        assert_eq!(
            fake.replay_args,
            vec![(
                "company".to_owned(),
                "user".to_owned(),
                "assignment".to_owned(),
                "item".to_owned()
            )]
        );
        assert!(fake.committed.is_empty());
    }

    #[test]
    fn a_foreign_replay_never_discloses_the_prior_result() {
        let mut fake = Fake {
            replay: Some(json!({"id":"item","version":2,"state":"draft"})),
            replay_company: Some("company".into()),
            replay_user: Some("user".into()),
            replay_assignment: Some("assignment".into()),
            replay_item: Some("item".into()),
            ..Default::default()
        };
        let raw = json!({"action":"document","id":"item","expectedVersion":1,"name":"Agreement","body":"text"});
        let mut foreign = actor(&["legal.read", "legal.edit"]);
        foreign.company_id = CompanyId::new("other-company").unwrap();
        foreign.user_id = UserId::new("other-user").unwrap();
        foreign.assignment_id = AssignmentId::new("other-assignment").unwrap();
        assert_eq!(
            code(
                block_on(legal_command(
                    &mut fake,
                    &foreign,
                    &key(),
                    "hash",
                    &raw
                ))
                .unwrap_err()
            ),
            Some("LEGAL_NOT_FOUND")
        );
        let wrong_item =
            json!({"action":"document","id":"other-item","expectedVersion":1,"name":"Agreement","body":"text"});
        assert_eq!(
            code(
                block_on(legal_command(
                    &mut fake,
                    &actor(&["legal.read", "legal.edit"]),
                    &key(),
                    "hash",
                    &wrong_item
                ))
                .unwrap_err()
            ),
            Some("LEGAL_NOT_FOUND")
        );
        let result = block_on(legal_command(
            &mut fake,
            &actor(&["legal.read", "legal.edit"]),
            &key(),
            "hash",
            &raw,
        ))
        .unwrap();
        assert_eq!(result["version"], 2);
        assert_eq!(fake.reads, vec!["replay", "replay", "replay"]);
        assert!(fake.committed.is_empty());
    }

    #[test]
    fn permission_is_checked_before_the_record_source() {
        let mut fake = Fake {
            source: Some(source("draft", true)),
            ..Default::default()
        };
        let raw = json!({"action":"document","id":"item","expectedVersion":1,"name":"Agreement","body":"text"});
        assert_eq!(
            code(
                block_on(legal_command(
                    &mut fake,
                    &actor(&["legal.read"]),
                    &key(),
                    "hash",
                    &raw
                ))
                .unwrap_err()
            ),
            Some("PERMISSION_REQUIRED")
        );
        assert!(fake.reads.is_empty());
    }

    #[test]
    fn a_planned_document_commits_the_expected_owner_effect() {
        let mut fake = Fake {
            source: Some(source("draft", true)),
            ..Default::default()
        };
        let raw = json!({"action":"document","id":"item","expectedVersion":1,"name":"Agreement","body":"text"});
        let result = block_on(legal_command(
            &mut fake,
            &actor(&["legal.read", "legal.edit"]),
            &key(),
            "hash",
            &raw,
        ))
        .unwrap();
        assert_eq!(result["id"], "item");
        assert_eq!(result["version"], 2);
        assert_eq!(fake.reads, vec!["replay", "source", "commit"]);
        assert_eq!(fake.committed.len(), 1);
        assert!(matches!(
            fake.committed[0].effect,
            LegalCommandEffect::AddDocument { .. }
        ));
    }

    #[test]
    fn a_changed_version_stops_before_commit() {
        let mut fake = Fake {
            source: Some(source("draft", true)),
            ..Default::default()
        };
        let mut current = fake.source.take().unwrap();
        current.item.version = 2;
        fake.source = Some(current);
        let raw = json!({"action":"document","id":"item","expectedVersion":1,"name":"Agreement","body":"text"});
        assert_eq!(
            code(
                block_on(legal_command(
                    &mut fake,
                    &actor(&["legal.read", "legal.edit"]),
                    &key(),
                    "hash",
                    &raw
                ))
                .unwrap_err()
            ),
            Some("LEGAL_VERSION_CONFLICT")
        );
        assert!(fake.committed.is_empty());
    }

    #[test]
    fn transition_to_approved_requires_approve_at_entry_without_edit_or_editor() {
        let mut matter = source("approval", false);
        matter.item.kind = "matter".into();
        let mut fake = Fake {
            source: Some(matter),
            ..Default::default()
        };
        let raw = json!({"action":"transition","id":"item","expectedVersion":1,"state":"approved","reason":"Independent approval recorded."});
        assert_eq!(
            code(
                block_on(legal_command(
                    &mut fake,
                    &actor(&["legal.read", "legal.edit"]),
                    &key(),
                    "hash",
                    &raw
                ))
                .unwrap_err()
            ),
            Some("PERMISSION_REQUIRED")
        );
        assert!(fake.reads.is_empty());
        block_on(legal_command(
            &mut fake,
            &actor(&["legal.read", "legal.approve"]),
            &key(),
            "hash",
            &raw
        ))
        .unwrap();
        assert_eq!(fake.reads, vec!["replay", "source", "commit"]);
        assert_eq!(fake.committed.len(), 1);
        assert_eq!(fake.committed[0].new_state, "approved");
        assert_eq!(fake.committed[0].result.state, "approved");
    }

    #[test]
    fn exact_hold_past_the_first_fifty_reaches_planning() {
        let mut current = source("draft", true);
        current.holds = (0..60)
            .map(|i| LegalHoldSource {
                id: format!("hold-{i:02}"),
                state: if i == 55 {
                    "release_requested".into()
                } else {
                    "active".into()
                },
                created_by: "other".into(),
                release_requested_by: Some("other".into()),
                same_person_creator: false,
                same_person_release_requester: false,
            })
            .collect();
        let mut fake = Fake {
            source: Some(current),
            ..Default::default()
        };
        let raw = json!({"action":"hold.release","id":"item","expectedVersion":1,"holdId":"hold-55","reason":"Independent release"});
        let result = block_on(legal_command(
            &mut fake,
            &actor(&["legal.hold.release"]),
            &key(),
            "hash",
            &raw,
        ))
        .unwrap();
        assert_eq!(
            fake.selection,
            Some(LegalHoldSelection::Exact("hold-55".into()))
        );
        assert_eq!(fake.reads, vec!["replay", "source", "commit"]);
        assert_eq!(fake.committed.len(), 1);
        assert!(matches!(
            &fake.committed[0].effect,
            LegalCommandEffect::ReleaseHold { hold_id } if hold_id == "hold-55"
        ));
        assert_eq!(result["holdId"], "hold-55");
    }

    #[test]
    fn hold_selection_comes_from_the_authoritative_parse() {
        let mut fake = Fake {
            source: Some(source("draft", true)),
            ..Default::default()
        };
        let create = json!({"action":"hold.create","id":"item","expectedVersion":1,"reason":"Preserve evidence"});
        block_on(legal_command(
            &mut fake,
            &actor(&["legal.hold"]),
            &key(),
            "hash",
            &create,
        ))
        .unwrap();
        assert_eq!(fake.selection, Some(LegalHoldSelection::All));

        let mut fake = Fake {
            source: Some(source("draft", true)),
            ..Default::default()
        };
        let acknowledge = json!({"action":"hold.acknowledge","id":"item","expectedVersion":1,"holdId":"hold-55","reason":"Acknowledged the obligation."});
        block_on(legal_command(
            &mut fake,
            &actor(&["legal.read"]),
            &key(),
            "hash",
            &acknowledge,
        ))
        .unwrap();
        assert_eq!(
            fake.selection,
            Some(LegalHoldSelection::Exact("hold-55".into()))
        );

        for raw in [
            json!({"action":"hold.release","id":"item","expectedVersion":1,"holdId":51,"reason":"Independent release"}),
            json!({"action":"hold.release","id":"item","expectedVersion":1,"holdId":"","reason":"Independent release"}),
            json!({"action":"hold.release","id":"item","expectedVersion":1,"reason":"Independent release"}),
        ] {
            let mut fake = Fake {
                source: Some(source("draft", true)),
                ..Default::default()
            };
            assert_eq!(
                code(
                    block_on(legal_command(
                        &mut fake,
                        &actor(&["legal.hold.release"]),
                        &key(),
                        "hash",
                        &raw
                    ))
                    .unwrap_err()
                ),
                Some("LEGAL_HOLD_REQUIRED")
            );
            assert_eq!(fake.reads, vec!["replay"]);
            assert!(fake.committed.is_empty());
        }
    }

    fn code(error: LegalRecordsError) -> Option<&'static str> {
        match error {
            PgTransactionError::Business(error) => Some(error.code),
            PgTransactionError::Persistence(_) => None,
        }
    }

    fn block_on<T>(future: impl Future<Output = T>) -> T {
        let mut future = Box::pin(future);
        let mut context = std::task::Context::from_waker(std::task::Waker::noop());
        match future.as_mut().poll(&mut context) {
            std::task::Poll::Ready(value) => value,
            std::task::Poll::Pending => panic!("test future unexpectedly pending"),
        }
    }
}
