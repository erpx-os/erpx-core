//! Public owner port for the Front catch-all POS legs (G1, G17,
//! P18–P21). Composition (lead S0) binds these executors behind the
//! work-projection `FrontCatchAllBackend` POS ports; no
//! work-projection type crosses into this crate.

pub use crate::application::front::{
    execute_front_cash_create, execute_front_native_command, execute_front_pms_room_charge,
    execute_front_pos_command, execute_front_room_charges, front_native_available,
    front_native_permission, front_native_permission_gate, front_pos_image_headers,
    front_room_charge_query, require_front_context_echo, serve_front_pos_image, validate_front_key,
};
pub use crate::domain::front::{
    FRONT_CONTEXT_KEYS, FRONT_NATIVE_COMMANDS, FrontPosContext, front_context_keys_exact,
    front_native_command, front_pos_context_from_actor, parse_front_pos_context,
};
