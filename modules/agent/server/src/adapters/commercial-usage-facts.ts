import 'server-only';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import type {CommercialAiUsageRow as AiRow} from "@erpx/commercial-server/public/usage-contract";
import {nativeAgentReadAll,nativeAgentReadFirst} from './native-agent-read';
export function commercialAIUsage(db:SqlDatabase,binding:{id:string},start:number,end:number,branchId:string|null){
  return nativeAgentReadAll<AiRow>('ag_rd_commercial_ai_usage',[start,end,binding.id,branchId,branchId],db);
}
export function commercialEarliestAIUsage(db:SqlDatabase){
  return nativeAgentReadFirst<{ earliest: number | null }>('ag_rd_commercial_earliest_ai_usage',[],db);
}
