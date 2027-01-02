//! Pure contract tests for the Files-owned Finance attachment command seam.
//!
//! No database and no HTTP authority here: the PostgreSQL suite drives the
//! caller-connection port and the whole guard/bind/step order against a real
//! transaction. This suite pins the public typed surface and its failure fence.
use erpx_files_server::public::finance_attachment_command::{
    FINANCE_BINDING_TYPE, FinanceAttachmentActor, FinanceAttachmentCommand,
    FinanceAttachmentResult, FinanceVersionStep, accept_step, validate,
};
use erpx_platform_shared_server::public::CommandKey;

fn actor() -> FinanceAttachmentActor {
    FinanceAttachmentActor {
        user_id: "user-1".into(),
        assignment_id: "grant-1".into(),
        company_id: "company".into(),
        role: "finance_writer".into(),
        scope_kind: "company".into(),
        permissions: vec!["finance.write".to_owned()],
    }
}

fn command<'a>(
    key: &'a CommandKey,
    who: &'a FinanceAttachmentActor,
    ids: &'a [String],
) -> FinanceAttachmentCommand<'a> {
    FinanceAttachmentCommand {
        actor: who,
        command: key,
        company_id: "company",
        target_type: "finance_journal",
        target_id: "journal-1",
        expected_version: 4,
        link_ids: ids,
        now: 500,
    }
}

fn step(version: i64) -> FinanceVersionStep {
    FinanceVersionStep {
        target_type: "finance_journal".into(),
        target_id: "journal-1".into(),
        changed: true,
        version,
    }
}

#[test]
fn public_interface_uses_the_single_command_key_and_record_binding() {
    let who = actor();
    let ids = vec!["link-1".to_owned(), "link-2".to_owned()];
    let key = CommandKey::new("finance-attachment-0001").unwrap();
    let cmd = command(&key, &who, &ids);
    assert_eq!(cmd.command.as_str(), "finance-attachment-0001");
    assert_eq!(FINANCE_BINDING_TYPE, "record_document");
    assert_eq!(validate(&cmd), Ok(()));
}

#[test]
fn command_shape_fails_closed_before_io() {
    let key = CommandKey::new("finance-attachment-0001").unwrap();
    let ids = vec!["link-1".to_owned()];

    let who = actor();
    let mut cmd = command(&key, &who, &ids);
    cmd.company_id = "other-company";
    assert_eq!(
        validate(&cmd).unwrap_err().code,
        "FINANCE_ATTACHMENT_COMMAND_INVALID"
    );

    let cmd = command(&key, &who, &[]);
    assert!(validate(&cmd).is_err());

    let cmd = command(&key, &who, &ids);
    let mut cmd = cmd;
    cmd.expected_version = 0;
    assert!(validate(&cmd).is_err());

    let mut foreign = actor();
    foreign.company_id = "other-company".into();
    assert!(validate(&command(&key, &foreign, &ids)).is_err());

    let mut system = actor();
    system.scope_kind = "system".into();
    assert!(validate(&command(&key, &system, &ids)).is_err());
}

#[test]
fn stale_and_foreign_version_steps_are_rejected() {
    let who = actor();
    let ids = vec!["link-1".to_owned()];
    let key = CommandKey::new("finance-attachment-0001").unwrap();
    let cmd = command(&key, &who, &ids);
    assert!(accept_step(&step(5), &cmd).is_ok());
    assert_eq!(
        accept_step(&step(4), &cmd).unwrap_err().code,
        "ATTACHMENT_TARGET_CHANGED"
    );
    let mut no_op = step(5);
    no_op.changed = false;
    assert!(accept_step(&no_op, &cmd).is_err());
    let mut foreign = step(5);
    foreign.target_id = "journal-2".into();
    assert!(accept_step(&foreign, &cmd).is_err());
}

#[test]
fn typed_result_envelope_has_no_sql_or_plan_field() {
    let result = FinanceAttachmentResult {
        set_id: "set-1".into(),
        link_ids: vec!["link-1".to_owned(), "link-2".to_owned()],
        target_type: "finance_journal".into(),
        target_id: "journal-1".into(),
        version: 5,
        changed: true,
        replay: false,
        command_id: "finance-attachment-0001".into(),
    };
    let envelope = result.envelope().to_string();
    assert!(envelope.contains("\"version\":5"));
    assert!(envelope.contains("finance-attachment-0001"));
    for forbidden in ["sql", "sequencing", "plan"] {
        assert!(
            !envelope.contains(forbidden),
            "{forbidden} leaked into envelope"
        );
    }
}
