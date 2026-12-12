//! AI provider transport public facade. Consumers bind the composition
//! transport ports; no credential or prompt crosses this boundary in logs.
pub use crate::application::transport::{
    AiTransportPorts, DnsAnswer, DnsKind, GeneratedJson, WireResponse, generate_provider_json,
    provider_request,
};
pub use crate::domain::transport::{
    AiContentPart, AiEndpoint, AiGatewayScope, AiMessage, AiMessageContent, AiRole, WirePath,
    billable_units, public_address,
};
