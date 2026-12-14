//! Native-owned Workflow fixed-read and held source statement bytes.
//!
//! The retired Workflow TypeScript statement generators for the approval-step
//! point reads, the command-receipt point reads and the Work settlement
//! source held statements were fixed owner SQL, never caller-supplied
//! statements. Their exact bytes now live as named consts in the wave3
//! planner registry (`domain/workflow_wave3.rs`), whose arms resolve each
//! kind to the const below; this twin only re-exports them beside their
//! digest oracles. Every statement still prepares, binds and executes in its
//! original caller unit; no owner TypeScript SQL literal remains for these
//! sources.
#![allow(dead_code)]

pub use crate::domain::workflow_wave3::{
    APPROVAL_STEP_APPROVER_BY_ORDINAL_SQL, APPROVAL_STEP_BY_ORDINAL_SQL,
    APPROVAL_STEPS_BY_INSTANCE_SQL, COMMAND_RECEIPT_OPERATION_SQL, COMMAND_RECEIPT_RECORD_ID_SQL,
    COMMAND_RECEIPT_RESULT_BY_OPERATION_SQL, WORK_SETTLEMENT_READ_LOCK_SQL,
    WORK_TASK_SOURCE_LOCK_SQL,
};

/// Every fixed statement, keyed exactly as the retired contract read it.
pub const READ_SOURCES: &[(&str, &str)] = &[
    ("approvalStepsByInstance", APPROVAL_STEPS_BY_INSTANCE_SQL),
    ("approvalStepByOrdinal", APPROVAL_STEP_BY_ORDINAL_SQL),
    (
        "approvalStepApproverByOrdinal",
        APPROVAL_STEP_APPROVER_BY_ORDINAL_SQL,
    ),
    ("commandReceiptRecordId", COMMAND_RECEIPT_RECORD_ID_SQL),
    (
        "commandReceiptResultByOperation",
        COMMAND_RECEIPT_RESULT_BY_OPERATION_SQL,
    ),
    ("commandReceiptOperation", COMMAND_RECEIPT_OPERATION_SQL),
    ("workSettlementReadLock", WORK_SETTLEMENT_READ_LOCK_SQL),
    ("workTaskSourceLock", WORK_TASK_SOURCE_LOCK_SQL),
];

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    fn digest(value: &str) -> String {
        format!("{:x}", Sha256::digest(value.as_bytes()))
    }

    /// Byte oracles captured from the retired TypeScript literals before the
    /// native read-source contract moved them into this owner file.
    #[test]
    fn contract_is_byte_exact_to_the_retired_typescript_tokens() {
        let expected = [
            (
                "approvalStepsByInstance",
                "0f8d3ba9d9decb60d659b143be773bb571cb370ce8d70528e00cef770c8228ec",
                65,
                1,
            ),
            (
                "approvalStepByOrdinal",
                "486aaec0293b28eb016fb3a8901ba98c001005bfb64ad76d8e195aa3b4297d1c",
                62,
                2,
            ),
            (
                "approvalStepApproverByOrdinal",
                "79304a2a36a5065f6ddcc8776269d468a556948fe1043efe16e69d62ee112204",
                77,
                2,
            ),
            (
                "commandReceiptRecordId",
                "0e7e6c5065d1d28e17c03cd1e9edab76092d289055070b2b33c77486b551d9ae",
                57,
                1,
            ),
            (
                "commandReceiptResultByOperation",
                "0e4a5b48edecbf8f4932f9830118a103e45a0df526395008decdb1077a45fb99",
                75,
                2,
            ),
            (
                "commandReceiptOperation",
                "d437f3aff79884037e61a7577ae952cbe4a77a33feea70fa7fc8fdb1b8e7f031",
                57,
                1,
            ),
            (
                "workSettlementReadLock",
                "6d3a2eb345ce16fa591bca9805f8ac59228efb4be4dc3ecd9a9b3cadbcedbd72",
                91,
                0,
            ),
            (
                "workTaskSourceLock",
                "e36f685f5b439adcdcd6e6568ff5aa809ef2e6585a3b8544337bf23d9eea3855",
                91,
                0,
            ),
        ];
        assert_eq!(READ_SOURCES.len(), expected.len());
        for (index, (key, sql)) in READ_SOURCES.iter().enumerate() {
            let (_, hash, len, binds) = expected[index];
            assert_eq!(sql.len(), len, "{key} length");
            assert_eq!(digest(sql), hash, "{key} digest");
            assert_eq!(sql.matches('?').count(), binds, "{key} binds");
        }
    }

    /// Reads stay SELECT-only; held statements stay held-table statements; no
    /// statement carries a separator, a write verb or a row-held clause.
    #[test]
    fn contract_is_read_or_held_shape() {
        for (key, sql) in READ_SOURCES {
            let upper = sql.to_ascii_uppercase();
            for forbidden in [
                "INSERT INTO",
                "DELETE FROM",
                "UPDATE ",
                "RETURNING",
                "FOR UPDATE",
                "FOR SHARE",
                "PG_ADVISORY",
                ";",
            ] {
                assert!(!upper.contains(forbidden), "{key} contains {forbidden}");
            }
            if sql.starts_with("LOCK TABLE ") {
                continue;
            }
            assert!(sql.starts_with("SELECT "), "{key} is not a SELECT read");
        }
        assert_eq!(
            WORK_SETTLEMENT_READ_LOCK_SQL,
            "LOCK TABLE approval_instances,approval_steps,approval_decisions,outbox_events IN SHARE MODE",
        );
        assert_eq!(
            WORK_TASK_SOURCE_LOCK_SQL,
            "LOCK TABLE approval_instances,approval_steps,approval_decisions IN SHARE ROW EXCLUSIVE MODE",
        );
    }
}
