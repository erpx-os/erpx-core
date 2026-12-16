//! People-owned overtime evidence binder for the overtime command
//! port: guards-first prepare plus collected bind steps (the
//! leave-evidence-modeled wrapper; see the adapter module docs).
pub use crate::adapters::overtime_evidence::{
    OvertimeEvidenceBindingInput, OvertimeEvidenceContext, OvertimeEvidencePrepared,
    OvertimeEvidenceStep, PgOvertimeEvidenceBinding, prepare_overtime_evidence,
};
