//! Generic standalone record bind executor and its ports.
//!
//! Composition supplies the Workflow command authority, the
//! dispatcher facts ports (behind the blanket
//! [`GenericBindAuthorizePort`]), and the per-family version
//! guard/step implementation, then calls
//! [`bind_generic_record_in_unit`] on its selected serializable
//! Holding unit where the retained generic bind formerly ran in
//! TypeScript. Unbound compositions fail closed through
//! [`NoGenericBindVersionPort`].

pub use crate::adapters::attachment_command_postgres::{
    AuthorizeGenericBindVersions, bind_generic_record,
};
pub use crate::adapters::generic_attachment_bind::bind_generic_record_in_unit;
pub use crate::adapters::generic_attachment_bind::{
    GenericBindAuthorizePort, GenericBindVersionPort, NoGenericBindVersionPort,
};
pub use crate::application::generic_attachment_bind::{
    GenericBindResult, changed, command_input, require_generic_bind_write,
};
