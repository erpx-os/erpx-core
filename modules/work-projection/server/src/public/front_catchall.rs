//! Public owner port for the native Front catch-all
//! (`GET|POST|PUT /api/v1/front/{holdingSlug}/{companySlug}/{app}/{...path}`).
//! Composition mounts `front_catch_all_router` over exact registered Host
//! targets and binds `FrontCatchAllBackend` to the brand/role authority,
//! the native session-preference transaction, and the POS/PMS/finance/
//! collaboration/files owner stacks.

pub use crate::adapters::front_catchall_http::{front_catch_all_router, FrontCatchAllTarget};
pub use crate::application::front_catchall::{
    handle_front_get, handle_front_post, handle_front_put, FrontActorFacts, FrontAttachmentRequest,
    FrontBrandFacts, FrontCatchAllBackend, FrontCatchAllFuture, FrontCatchAllRequest,
    FrontCatchAllResponse, FrontEnsureRoleRequest, FrontHeaderFacts, FrontPreferenceChange,
    FrontPreferenceFacts, FrontPreferenceReply, FrontRawReply, FrontRoleOptionFact,
    FrontRoleStateFacts, FrontSelectRoleReply, FrontSelectRoleRequest, FrontSessionFacts,
    FrontWorkContextRequest,
};
pub use crate::domain::front_catchall::{
    canonical_guest_account, classify_get, classify_post, classify_put_upload,
    filter_room_charge_reversals, front_pms_attachment_kind, guest_account_operation, is_uuid,
    native_pos_command_required, parse_handover_version, parse_money_preference,
    parse_quick_access_change, parse_roles_input, FrontGetRoute, FrontPostRoute,
    FRONT_PMS_ATTACHMENT_PATHS, NATIVE_POS_COMMANDS,
};
pub use crate::domain::front_quick_access::{
    front_action_ids, front_action_item_ids, FrontActionFact,
};
