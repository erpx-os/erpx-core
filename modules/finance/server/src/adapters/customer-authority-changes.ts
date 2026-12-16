import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import type {Row} from '@erpx/commerce-server/public/commerce';
import {nativeFinanceReadAll} from './native-finance-read';
export async function customerAuthorityCandidates(write:SqlDatabase,companyId:string,kind:'identity'|'duplicates') { return (await nativeFinanceReadAll<Row>(kind==='identity'?'finance_rd_customer_authority_identity':'finance_rd_customer_authority_duplicates',[companyId],write)).results; }
