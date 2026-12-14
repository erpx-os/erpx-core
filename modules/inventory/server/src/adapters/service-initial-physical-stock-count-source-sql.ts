import 'server-only';
import {singleCountLineMarkerSql,countCreateMarkedRowsSql,countEvidenceRowHeadSql} from './read-tail-sql';
import {servicePartsPostingSourceRows} from '@erpx/commerce-server/public/service-parts-posting-proof';
export const serviceInitialPhysicalStockCapabilities=['service.orders','service.parts-assets','finance.service-invoice'] as const;
export const serviceInitialPhysicalStockMarker='_serviceInitialPhysicalStockCount';
/** Existing-table proof keeps pre-1062 ordinary readers schema compatible.
 * 1062 guarantees every committed private Count marker has its native source;
 * the same native Service proof supports distinct initialize and existing confirmation receipts. Invalid markers are never ordinary Supply records.
 * Family-25: the nested posting source rows are the Rust-owned fragment
 * `commerce_rd_service_parts_posting_source_rows`, planned once through the
 * commerce owner route and cached; a rejected plan evicts so the next call retries. */
let cache:Promise<string>|undefined;
export function serviceInitialPhysicalStockCountSourceRows():Promise<string>{
if(!cache){cache=(async()=>{const rows=await servicePartsPostingSourceRows();return `${countEvidenceRowHeadSql(`line.product_id,receipt.command_id source_command_id,receipt.result_json::jsonb->'${serviceInitialPhysicalStockMarker}' source_proof`)}
 FROM inventory_counts c JOIN command_receipts receipt ON receipt.operation='inventory.count.create' AND receipt.record_id=c.id AND c.id='count-'||receipt.command_id AND receipt.actor_id=c.created_by AND receipt.authority_json::jsonb->>'companyId'=c.company_id
 JOIN inventory_count_lines line ON line.count_id=c.id
 JOIN (${rows}) goods ON goods.command_id=receipt.result_json::jsonb->'${serviceInitialPhysicalStockMarker}'->>'serviceSetupCommandId' AND goods.company_id=c.company_id AND goods.request_hash=receipt.result_json::jsonb->'${serviceInitialPhysicalStockMarker}'->>'serviceSetupRequestHash'
 AND goods.mapping->>'chart_id'=receipt.result_json::jsonb->'${serviceInitialPhysicalStockMarker}'->>'chartId' AND goods.mapping->>'inventory_account_id'=receipt.result_json::jsonb->'${serviceInitialPhysicalStockMarker}'->>'inventoryAccountId' AND goods.mapping->>'currency'=receipt.result_json::jsonb->'${serviceInitialPhysicalStockMarker}'->>'currency' 
 WHERE to_regclass('inventory_service_initial_physical_sources') IS NOT NULL AND NOT jsonb_exists(receipt.result_json::jsonb,'_initialPhysicalStockCount') AND NOT jsonb_exists(receipt.result_json::jsonb,'_manufacturingInitialPhysicalStockCount') AND NOT jsonb_exists(receipt.result_json::jsonb,'_posInitialPhysicalStockCount') AND jsonb_exists(receipt.result_json::jsonb,'${serviceInitialPhysicalStockMarker}') AND receipt.result_json::jsonb->'${serviceInitialPhysicalStockMarker}'->>'kind'='service-initial-physical-stock-count'
 AND receipt.result_json::jsonb->'${serviceInitialPhysicalStockMarker}'->>'countId'=c.id AND receipt.result_json::jsonb->'${serviceInitialPhysicalStockMarker}'->>'companyId'=c.company_id
 AND receipt.result_json::jsonb->'${serviceInitialPhysicalStockMarker}'->>'branchId'=c.branch_id AND receipt.result_json::jsonb->'${serviceInitialPhysicalStockMarker}'->>'warehouseId'=c.warehouse_id AND receipt.result_json::jsonb->'${serviceInitialPhysicalStockMarker}'->>'productId'=line.product_id AND receipt.result_json::jsonb->'${serviceInitialPhysicalStockMarker}'->>'countCommandId'=receipt.command_id
 AND receipt.result_json::jsonb->>'id'=c.id AND receipt.result_json::jsonb->>'status'='draft' AND receipt.result_json::jsonb->>'version'='1'
 AND line.snapshot_quantity_milli=0 AND line.snapshot_value_minor=0 AND line.snapshot_version=0 AND c.quality_hold_id IS NULL
 AND ${singleCountLineMarkerSql}`;})();cache.catch(()=>{cache=undefined;});}
return cache;
}

export const serviceInitialPhysicalStockMarkedRows=countCreateMarkedRowsSql(serviceInitialPhysicalStockMarker);
