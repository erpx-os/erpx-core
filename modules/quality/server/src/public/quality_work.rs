//! Native Quality owner Work projection, injectable source gate and the
//! PostgreSQL hold-rows port composition binds for Work Projection.
pub use crate::adapters::quality_work::{
    FnSourceAccess, MappedSourceAccess, PgQualitySourcedWork, PgQualityWork,
    quality_work_rows_denied, read_quality_hold_rows, read_quality_work, visible_quality_holds,
};
pub use crate::application::quality::{
    QualitySourceAccess, QualityWork, QualityWorkItem, QualityWorkSource, SourceAccess,
    quality_work, quality_work_from_workspace, quality_work_with_same_person,
};
