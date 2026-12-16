//! Native Commerce product/party/warehouse master owner writes.
pub use crate::adapters::commerce_masters::{
    MasterProbe, SavePartyMaster, WarehouseMasterProbe, party_master_probe, product_master_probe,
    save_party_master,
    save_product_master, save_warehouse_master, warehouse_master_probe,
};
pub use crate::domain::commerce_masters::{
    PartyInput, ProductInput, WarehouseInput, parse_party as parse_party_master,
    parse_product as parse_product_master, parse_warehouse as parse_warehouse_master,
};
