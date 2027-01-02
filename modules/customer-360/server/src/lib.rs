//! Native Customer 360 owner: bounded federated timeline, federated timeline
//! activity and Executive activity reads, customer notes, customer directory
//! read/pagination, and the customer portal projection/acknowledgement
//! transaction. Every source owner remains authoritative; portal sessions,
//! purchases, private files, notifications and workflow receipts are consumed
//! through composition ports.
pub(crate) mod directory;
pub(crate) mod timeline;
pub(crate) mod timeline_activity;
pub(crate) mod executive_timeline;
pub(crate) mod sales_summary;
pub(crate) mod notes;
pub(crate) mod portal;
pub(crate) mod portal_attachments;
pub(crate) mod portal_quick_access;
pub(crate) mod package_obligations;
pub(crate) mod native_read;
pub(crate) mod native_lane_37;
pub mod public;
