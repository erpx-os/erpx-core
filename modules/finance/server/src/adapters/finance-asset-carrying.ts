import "server-only";
import {nativeFinanceReadAll,nativeFinanceReadFirst} from './native-finance-read';
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { sha256 } from "@erpx/platform-runtime-server/public/crypto";
import {createAssetCarryingEvidence} from '@erpx/finance-server/application/asset-carrying';
import type {AssetCarryBook,AssetCarryingRow as Row} from '@erpx/finance-server/domain/asset-carrying';
export type {AssetCarryBasis,AssetCarryBook} from '@erpx/finance-server/domain/asset-carrying';
export const assetCarryingEvidence=(db:SqlDatabase,a:Row,books:AssetCarryBook[])=>createAssetCarryingEvidence({error:(...args)=>new ApiError(...args),hash:sha256,lines:async(ids)=>(await nativeFinanceReadAll<Row>('finance_rd_asset_carrying_journal_lines',[ids.join(',')],db)).results,
legacy:async(assetId)=>(await nativeFinanceReadAll<Row>('finance_rd_asset_depreciations',[assetId],db)).results,
runs:async(assetId)=>(await nativeFinanceReadAll<Row>('finance_rd_asset_carrying_runs',[assetId],db)).results,
openingRule:async(companyId,primaryChartId,secondaryChartId)=>nativeFinanceReadFirst<Row>('finance_rd_asset_carrying_opening_rule',[companyId,primaryChartId,secondaryChartId],db),
primaryOpening:async(companyId,chartId,effectiveDate)=>(await nativeFinanceReadAll<Row>('finance_rd_asset_opening_balance',[companyId, chartId, effectiveDate],db)).results,
mappedOpening:async(ruleId,companyId)=>(await nativeFinanceReadAll<Row>('finance_rd_asset_carrying_mapped_opening',[ruleId,`book-opening-${ruleId}`,companyId],db)).results,
projections:async(afterIds,chartId)=>(await nativeFinanceReadAll<Row>('finance_rd_asset_carrying_postings',[afterIds.join(','),chartId],db)).results,
adjustments:async(companyId,chartId,primaryIds)=>(await nativeFinanceReadAll<Row>('finance_rd_asset_carrying_adjustments',[companyId,chartId,primaryIds.join(',')],db)).results})(a,books);
