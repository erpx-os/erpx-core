//! Domain types for the native Operations queue reads.

/// The row shape returned by the queue-policy read.
///
/// It is the byte-for-byte successor of the retired TypeScript
/// `operations_queue_policies` row: every owner column of one
/// `operations_queue_policies` row, in the owner column order.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct QueuePolicyRow {
    pub id: String,
    pub company_id: String,
    pub area: String,
    pub name: String,
    pub revision: i64,
    pub source_kinds_json: String,
    pub target_minutes: i64,
    pub status: String,
    pub created_by: String,
    pub reviewed_by: Option<String>,
    pub version: i64,
    pub created_at: i64,
    pub updated_at: i64,
}

/// The row shape returned by the exception-event read.
///
/// It is the byte-for-byte successor of the retired TypeScript
/// `operations_exception_events` row: every owner column of one
/// `operations_exception_events` row, in the owner column order.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ExceptionEventRow {
    pub id: String,
    pub exception_id: String,
    pub version: i64,
    pub action: String,
    pub actor_id: String,
    pub reason: String,
    pub status: String,
    pub details_json: String,
    pub created_at: i64,
}
