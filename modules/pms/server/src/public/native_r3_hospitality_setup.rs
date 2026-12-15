//! Public surface for the exact-path `GET .../hospitality/setup` route (r15w30).
pub use crate::adapters::hospitality_setup_backend::{SetupActorResolver, SetupWrap};
pub use crate::adapters::native_r3_hospitality_setup::{
    HospitalitySetupHttpRequest, HospitalitySetupR3Target, ROUTE_PATH, SETUP_ACCOUNTS_SQL,
    SETUP_BRANCHES_SQL, SETUP_CHARTS_SQL,
    SETUP_COMMERCE_SQL, SETUP_COMPANY_NAME_SQL, SETUP_PERIODS_SQL, SETUP_PRODUCTS_SQL,
    SETUP_REGISTERS_SQL, SETUP_ROLES_SQL, SETUP_SETTINGS_SQL, SETUP_STOCK_SQL, SETUP_TABLES_SQL,
    SETUP_WAREHOUSES_SQL, SetupActorFacts, SetupActorFuture, SETUP_HOTEL_PROPERTY_SQL,
    SETUP_HOTEL_RECORDS_SQL, SETUP_PROPERTIES_SQL, hospitality_setup_r3_router, mint_actor,
    setup_ports, setup_ports_with_now, system_now_ms,
};
pub use crate::domain::native_r3_hospitality_setup::{SETUP_GATE_PERMISSIONS, gate_setup_access};
