//! Native Projects handoff-view read interface.
pub use crate::handoffs::application_project_handoffs::{
    HandoffViewActor, HandoffViewFuture, HandoffViewRepository, read_handoff_views,
};
pub use crate::handoffs::domain_project_handoffs::{HandoffRow, HandoffViewer, project_handoff_view};
