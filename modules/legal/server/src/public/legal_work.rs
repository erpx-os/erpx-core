//! Owner-local Legal work-rows port for Work Projection.
//!
//! Composition/WP binding applies the production `legal` module gate
//! itself (the Legal job is never beta-skipped), projects the
//! authorized context onto [`LegalWorkActor`], resolves
//! [`LegalWorkScope`] (variant + scheduled predicate from the legal
//! purchase scope / scheduled-feature / engineering context, exactly
//! as the retained dispatch), calls [`read_legal_work_rows`] on the
//! Holding transaction, then in enforced mode executes the
//! `legal_rd_work_rows_*` filter read and finishes with
//! [`filter_legal_work_rows`]. The WP transport rows are
//! [`LegalWorkRow`] / [`LegalAssignedTaskWorkRow`] /
//! [`LegalApprovalWorkRow`] field-for-field.

pub use crate::adapters::legal_work::{
    CONTRACT_VERSION, LEGAL_TASK_CATEGORIES, LEGAL_WORK_TYPE, LegalApprovalWorkRow,
    LegalAssignedTaskWorkRow, LegalWorkActor, LegalWorkRow, LegalWorkRows, LegalWorkScope,
    LegalWorkVariant, filter_legal_work_rows, read_legal_work_rows,
};
