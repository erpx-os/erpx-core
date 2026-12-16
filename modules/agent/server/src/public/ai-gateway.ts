/**
 * Retained in-process AI gateway reservation/finish and policy read for the
 * live `ai-transport` and Legal engineering oracles. Native policy, statement,
 * cost and reconciliation commands live in the Rust owner and are reached
 * through the mounted `ai_gateway_http_router`; no TypeScript transport remains.
 */
export { readAiGatewayPolicy } from "@erpx/agent-server/adapters/ai-gateway";
