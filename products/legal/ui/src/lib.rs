pub mod port;
pub mod screens;

pub use port::{
    HttpLegalPort, LegalDetail, LegalError, LegalPort, LegalRecord, RecordPage,
};
pub use screens::{
    ContractList, ContractRecord, LegalHome, RequestList, RequestRecord,
};
