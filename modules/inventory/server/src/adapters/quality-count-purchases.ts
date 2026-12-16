import "server-only";
import {countEvidenceRowHeadSql,countLineProductGuardSql} from './read-tail-sql';
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {nativeQualityReadSql} from "@erpx/quality-server/public/native-quality-read";
import {nativeInventoryReadFirst} from './native-inventory-read';
/** Existing controlled disposal only: actual reciprocal source FKs, immutable
 * request event and original Quality command receipt establish Count identity.
 * Manual Count creation/amendment never enters through this reader. */
export async function qualityDisposalCountRows(){
 const source=await nativeQualityReadSql("quality_rd_purchase_source_rows",[]);
 return `${countEvidenceRowHeadSql(`c.quality_hold_id,source.kind,source.stock_capability,source.finance_capability,source.witness source_witness,receipt.command_id source_command_id`)}
 FROM inventory_counts c JOIN inventory_quality_holds h ON h.id=c.quality_hold_id AND h.company_id=c.company_id AND h.branch_id=c.branch_id AND h.warehouse_id=c.warehouse_id
 JOIN inventory_quality_disposition_events e ON e.hold_id=h.id AND e.count_id=c.id AND e.action='request' AND e.actor_id=c.created_by
 JOIN command_receipts receipt ON receipt.operation='quality.hold.disposition.scrap' AND receipt.record_id=h.id AND receipt.actor_id=c.created_by AND receipt.authority_json::jsonb->>'companyId'=c.company_id AND receipt.result_json::jsonb->>'countId'=c.id AND e.id='quality-disposition-'||receipt.command_id AND c.id='quality-scrap-'||receipt.command_id
 JOIN (${source.sql}) source ON source.id=h.id AND source.company_id=h.company_id
 WHERE c.created_by=c.prepared_by AND ${countLineProductGuardSql('=h.product_id AND line.snapshot_quantity_milli>line.counted_quantity_milli)')}
 AND NOT ${countLineProductGuardSql('<>h.product_id)')}
 AND (c.status IN ('rejected','cancelled') OR (h.disposition_count_id=c.id AND h.disposition_kind='scrap' AND h.disposition_quantity_milli>0 AND h.last_result='fail' AND h.status IN ('disposition_pending','disposed')))`;}
export async function qualityDisposalCountSource(database:SqlDatabase,scope:{companyId:string;branchId:string|null},id:string){
 const source=await nativeInventoryReadFirst<{id:string;quality_hold_id:string;stock_capability:'inventory.stock-core';finance_capability:'finance.sales-posting';source_witness:string;source_command_id:string}>('inventory_rd_quality_count_source',[id,scope.companyId,scope.branchId,scope.branchId],database);
 return source?{capabilities:["sales.orders","inventory.stock-core"] as const,stockCapability:source.stock_capability,financeCapability:source.finance_capability,witness:JSON.stringify(source)}:null;
}
