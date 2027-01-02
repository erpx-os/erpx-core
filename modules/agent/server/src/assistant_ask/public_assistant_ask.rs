//! Stable Agent assistant-ask surface: exact POST `/assistant` ingress, the
//! ask application and its PostgreSQL adapter. Composition binds authority,
//! cross-owner sources and AI transport.
pub use crate::assistant_ask::assistant_ask_http::{
    AssistantAskHttpBackend, AssistantAskHttpFuture, AssistantAskHttpRequest,
    AssistantAskHttpTarget, assistant_ask_router_for_holdings,
};
pub use crate::assistant_ask::assistant_ask_postgres::{
    AssistantAskGenerateFuture, AssistantAskGenerator, AssistantAskSources,
    AssistantAskSourcesFuture, PgAssistantAsk, PgAssistantAskContext,
};
pub use crate::assistant_ask::application_assistant_ask::{
    AssistantAskContext, AssistantAskFuture, AssistantAskPorts, GeneratedAnswer, InvocationRecord,
    PreviousTurn, ReserveTurn, ask_assistant,
};
pub use crate::assistant_ask::domain_assistant_ask::{AssistantAskRequest, parse_ask_body, validate_answer};
