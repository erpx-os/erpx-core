import "server-only";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { AGENT_LOCK_REQUEST_BUDGET, nativeAgentLock } from './native-agent-lock';

/** Serialize Company request reservations across all AI entry points. */
export function aiRequestQuotaLock(db:SqlDatabase,companyId:string) {
  return nativeAgentLock(AGENT_LOCK_REQUEST_BUDGET,[`ai-request-budget:${companyId}`],db);
}
