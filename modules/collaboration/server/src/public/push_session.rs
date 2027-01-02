//! Native push-session owner port (register/remove device/session). No
//! transaction, session resolution or authority is minted here; composition
//! supplies the actor, sealing port and caller-owned unit.
pub const CONTRACT_VERSION: &str = "collaboration.push-session.v1";

pub use crate::adapters::push_session_pg::{
    PgPushSessionUnit, SQL_PUSH_DISABLE_OWNER, SQL_PUSH_ENABLE_PREFERENCES,
    SQL_PUSH_ENDPOINT_OWNER, SQL_PUSH_ENDPOINT_REMOVE, SQL_PUSH_JOBS_REMOVE,
    SQL_PUSH_SESSION_REMOVE, SQL_PUSH_SUBSCRIPTION_REMOVE, SQL_PUSH_SUBSCRIPTION_REVOKE,
    SQL_PUSH_SUBSCRIPTION_STORE, SQL_PUSH_SUBSCRIPTION_TABLE,
};
pub use crate::application::push_session::{
    EndpointOwner, PushActor, PushSessionPorts, PushSessionUnit, RegisterPush,
    RegisterPushReceipt,
    RemovePushReceipt, SavePushPreferencesReceipt, StoredSubscription, register_push,
    remove_current_push_session, remove_push_device, remove_push_session,
};
pub use crate::domain::push_session::{
    PushSubscriptionInput, endpoint_hash, endpoint_hash_js, invalid_subscription, origin_forbidden,
    push_disabled, push_origin_allowed, push_origin_forbidden, require_session_id, unauthenticated,
    validate_push_subscription,
};
pub use crate::domain::web_push_codec::{JsString, RawJson, stringify_js_string};
