pub mod workspace;

pub use workspace::{
    parse_projected_document, ProjectedFieldValue, ProjectedParseError,
    ProjectedWorkspaceDocument, ProjectedWorkspaceNode, ProjectedWorkspacePage, MAX_BYTES,
    MAX_ID_CHARS, MAX_LABEL_CHARS, MAX_NODES, MAX_PAGES, MAX_ROUTE_CHARS, MAX_TEXT_CHARS,
    MAX_TITLE_CHARS, MAX_VALUES,
};
