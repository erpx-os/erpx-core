import {parsePosServiceCharge} from "../../lib/pos-options";
import 'server-only';
import { ApiError } from '@erpx/platform-runtime-server/public/http';
import type { PosWorkspace } from '@erpx/pos-server/public/pos';
import { Agent, request } from 'node:http';
import { Readable } from 'node:stream';
import type { WorkContext } from '@erpx/identity-access-server/public/authorization';
import {
  NativePosCashError,
  nativePosCashConfiguration,
  resolveNativePosCashConfiguration,
} from './native-pos-cash';

export function nativePosWorkspaceConfigured(): boolean {
  return process.env.ERPX_NATIVE_POS_CASH_CONFIG !== undefined;
}

/** The bounded native workspace read serves the full retained query shape,
 * including history pagination (`cursor`) and finance-source mode
 * (`finance`); both are forwarded verbatim below. */

/** Bounded native POS workspace read. Returns `undefined` only when the native
 * transport is not configured; a configured failure never falls back. */
async function readNativePosWorkspace(
  actor: WorkContext,
  incoming: Pick<Headers, 'get'>,
  query: URLSearchParams,
  signal?: AbortSignal,
  front: boolean | "backoffice-workspace" | "day-report" = false,
): Promise<unknown | undefined> {
  const raw = process.env.ERPX_NATIVE_POS_CASH_CONFIG;
  if (raw === undefined) {
    if (front !== false) throw new NativePosCashError(front==='day-report'?'NATIVE_POS_DAY_REPORT_UNAVAILABLE':front==='backoffice-workspace'?'NATIVE_POS_BACKOFFICE_WORKSPACE_UNAVAILABLE':'NATIVE_POS_FRONT_WORKSPACE_UNAVAILABLE',503,'The POS workspace is unavailable.');
    return undefined;
  }
  const config = resolveNativePosCashConfiguration(nativePosCashConfiguration(raw));
  const host = incoming.get('host');
  const target = host ? config.holdings.get(host) : undefined;
  if (
    !target ||
    target.holdingSlug !== actor.holdingSlug ||
    target.holdingId !== actor.holdingId
  )
    throw new NativePosCashError('NATIVE_POS_CASH_AUTHORITY_INVALID');
  const origin = incoming.get('origin');
  if (origin && origin !== target.origin)
    throw new NativePosCashError('ORIGIN_FORBIDDEN', 403);
  const url = new URL(
    `/api/v1/holdings/${encodeURIComponent(actor.holdingSlug)}/pos/${typeof front==='string'?front:front?'front-workspace':'workspace'}`,
    config.base,
  );
  for (const key of front==='day-report'?['branch','date']:front==='backoffice-workspace'?['tab','finance','sale','q','cursor','movement']:['sale', 'q', 'tab', 'limit', 'cursor', 'finance']) {
    const value = query.get(key);
    if (value !== null && !((key==='cursor'||key==='finance') && value==='')) url.searchParams.set(key, value);
  }
  const headers = new Headers({
    host: host!,
    accept: 'application/json',
    'cache-control': 'no-cache',
    'x-erpx-context-user': actor.userId,
    'x-erpx-context-holding': actor.holdingId,
    'x-erpx-context-company': actor.companyId,
    'x-erpx-context-assignment': actor.assignmentId,
    'x-erpx-context-revision': String(actor.authority?.revision ?? ''),
    'x-erpx-context-assignment-version': String(actor.authority?.assignmentVersion ?? ''),
  });
  if (origin) headers.set('origin', origin);
  const cookie = incoming.get('cookie');
  if (cookie) {
    if (new TextEncoder().encode(cookie).length > 8192)
      throw new NativePosCashError('NATIVE_POS_CASH_COOKIE_LIMIT');
    headers.set('cookie', cookie);
  }
  if (actor.scope.kind !== 'holding' && actor.scope.branchSlug)
    headers.set('x-erpx-workspace-branch', actor.scope.branchSlug);
  if (actor.scope.kind === 'department' && actor.scope.departmentSlug)
    headers.set('x-erpx-workspace-department', actor.scope.departmentSlug);
  const controller = new AbortController();
  const cancel = () => controller.abort();
  signal?.addEventListener('abort', cancel, { once: true });
  if (signal?.aborted) controller.abort();
  const timer = setTimeout(cancel, config.timeout);
  const response = await directGet(url, headers, controller.signal).finally(() => {
    clearTimeout(timer);
    signal?.removeEventListener('abort', cancel);
  });
  if (response.status !== 200) {
    let code = 'NATIVE_POS_WORKSPACE_UNAVAILABLE';
    let message = 'The POS workspace is unavailable.';
    try {
      const body = (await response.json()) as { error?: { code?: unknown; message?: unknown } };
      if (typeof body.error?.code === 'string') code = body.error.code;
      if(typeof body.error?.message==='string'&&body.error.message.length<=500)message=body.error.message;
    } catch {}
    throw new NativePosCashError(code, response.status,message);
  }
  const value = (await response.json()) as { data?: unknown; context?: unknown };
  if (
    !value ||
    typeof value !== 'object' ||
    typeof value.data !== 'object' ||
    value.data === null ||
    typeof value.context !== 'object' ||
    value.context === null
  )
    throw new NativePosCashError('NATIVE_POS_WORKSPACE_RESPONSE_INVALID');
  const context = value.context as Record<string, unknown>;
  if (
    context.userId !== actor.userId ||
    context.holdingId !== actor.holdingId ||
    context.companyId !== actor.companyId ||
    context.assignmentId !== actor.assignmentId ||
    context.revision !== actor.authority?.revision ||
    context.assignmentVersion !== actor.authority?.assignmentVersion
  )
    throw new NativePosCashError('NATIVE_POS_WORKSPACE_CONTEXT_CHANGED', 409,'Your work role changed. Reload and review before retrying.');
  return value.data;
}

function directGet(
  url: URL,
  headers: Headers,
  signal: AbortSignal,
): Promise<Response> {
  return new Promise((resolve, reject) => {
    const agent = new Agent({
      keepAlive: false,
      maxSockets: 1,
      maxTotalSockets: 1,
      proxyEnv: {} as import('node:http').ProxyEnv,
    });
    const outgoing = request(
      url,
      { method: 'GET', agent, headers: { ...Object.fromEntries(headers) }, signal, maxHeaderSize: 8192 },
      (incoming) => {
        incoming.once('close', () => agent.destroy());
        try {
          const status = incoming.statusCode ?? 502;
          const values = new Headers();
          for (let index = 0; index < incoming.rawHeaders.length; index += 2)
            values.append(incoming.rawHeaders[index]!, incoming.rawHeaders[index + 1]!);
          resolve(
            new Response(Readable.toWeb(incoming) as unknown as ReadableStream<Uint8Array>, {
              status: status >= 200 && status <= 599 ? status : 502,
              headers: values,
            }),
          );
        } catch (error) {
          reject(error);
        }
      },
    );
    outgoing.on('error', reject);
    outgoing.end();
  });
}


export function nativePosWorkspace(actor: WorkContext,incoming: Pick<Headers,'get'>,query:URLSearchParams,signal?:AbortSignal):Promise<unknown|undefined> {
  return readNativePosWorkspace(actor,incoming,query,signal);
}

export type PosFrontWorkspace = PosWorkspace & {
  frontReady: boolean;
  frontSetup: NonNullable<PosWorkspace['frontSetup']> & { accountingReady: boolean };
};
const FRONT_ARRAYS = ['hotelLinks','registers','products','warehouses','shifts','tables','sales','lines','payments','transferEvidence','roomChargeStays','kitchen','refunds','cashMovements','stock','jobs','reports','paymentMix','bankTransactions','customers','branches','dayCloses','accounts','charts','bankAccounts','settlements'] as const;
const FRONT_NULLS = ['salesPage','commerce','roomCharge','settlementConnection','connection'] as const;
const FRONT_REDACTED_ARRAYS = ['hotelLinks','transferEvidence','roomChargeStays','jobs','reports','paymentMix','bankTransactions','branches','dayCloses','accounts','charts','bankAccounts','settlements'] as const;
const FRONT_PRIVATE = new Set(['accounts_json','chart_id','account_id','bank_account','journal_id','finance_payment_id','invoice_id','debit_account_id','credit_account_id','tax_account_id','provider_id','provider_customer_id','provider_payment_intent','provider_received_at','secret_json','payload_json','recipe_json','cost_minor','cost_price','unit_cost_minor','fulfillment_cost','margin_minor','gross_profit_minor','source_key','external_id','bank_transaction_id','returned_cost_minor','stripe_account','replacesProductIds','revenueAccountId']);
function record(value:unknown):value is Record<string,unknown> {return value!==null && typeof value==='object' && !Array.isArray(value);}
function publicValue(value:unknown):boolean {
  if(typeof value==='number')return Number.isSafeInteger(value);
  if(Array.isArray(value))return value.every(publicValue);
  if(record(value))return Object.entries(value).every(([key,child])=>!FRONT_PRIVATE.has(key)&&publicValue(child));
  return value===null || typeof value==='string' || typeof value==='boolean';
}
/** Validate a complete front payload before narrowing it to the UI contract.
 * A configured partial native response is never filled from the TS backend. */
export function validPosFrontWorkspace(value:unknown):value is PosFrontWorkspace {
  if(!record(value)||!FRONT_ARRAYS.every(key=>Array.isArray(value[key])&&(value[key] as unknown[]).length<=1000&&(value[key] as unknown[]).every(row=>record(row)&&publicValue(row)))||!FRONT_NULLS.every(key=>value[key]===null))return false;
  if(!FRONT_REDACTED_ARRAYS.every(key=>(value[key] as unknown[]).length===0))return false;
  if(typeof value.companyId!=='string'||typeof value.userId!=='string'||typeof value.companyName!=='string'||!value.companyName||(value.branchId!==null&&typeof value.branchId!=='string')||(value.currency!==null&&!(typeof value.currency==='string'&&/^[A-Z]{3}$/.test(value.currency)))||typeof value.frontReady!=='boolean'||value.roomChargeEnabled!==false)return false;
  const permissions=value.permissions;
  if(!record(permissions)||!['pos.read','pos.sell','pos.kitchen','pos.approve'].every(key=>typeof permissions[key]==='boolean')||Object.keys(permissions).length!==4)return false;
  if(!record(value.frontSetup)||typeof value.frontSetup.hasProducts!=='boolean'||typeof value.frontSetup.accountingReady!=='boolean'||!Array.isArray(value.frontSetup.blockedRegisters)||value.frontSetup.blockedRegisters.length!==0)return false;
  if(value.settings!==null&&(!record(value.settings)||typeof value.settings.enabled!=='boolean'||typeof value.settings.currency!=='string'||typeof value.settings.timezone!=='string'||!publicValue(value.settings)))return false;
  if(!Array.isArray(value.availableTenderMethods)||!value.availableTenderMethods.every(method=>typeof method==='string'&&['cash','transfer','edc','stripe_card','stripe_promptpay'].includes(method)))return false;
  if(value.sale!==null&&(!record(value.sale)||!publicValue(value.sale)))return false;
  if(record(value.sale)&&'service_charge' in value.sale)return false;
  if(record(value.sale)&&value.sale.service_charge_json!==undefined){const charge=parsePosServiceCharge(value.sale.service_charge_json);if(!charge||!publicValue(charge.policy))return false;}
  if(value.taxDocumentInvoiceId!==null&&typeof value.taxDocumentInvoiceId!=='string')return false;
  if(value.purchases!==null&&!record(value.purchases))return false;
  if(value.receipt!==null) {
    const r=value.receipt;
    if(!record(r)||r.schema!==1||!['saleId','number','currency','businessDate'].every(key=>typeof r[key]==='string')||!record(r.issuer)||!['subtotalMinor','discountMinor','taxMinor','totalMinor'].every(key=>typeof r[key]==='number'&&Number.isSafeInteger(r[key]))||!Array.isArray(r.lines)||!Array.isArray(r.payments)||!publicValue(r))return false;
  }
  return true;
}
export async function nativePosFrontWorkspace(actor:WorkContext,incoming:Pick<Headers,'get'>,query:URLSearchParams,signal?:AbortSignal):Promise<PosFrontWorkspace> {
  let value:unknown;
  try {
    const selected=new URLSearchParams(query);
    if(selected.get('cursor')==='')selected.delete('cursor');
    value=await readNativePosWorkspace(actor,incoming,selected,signal,true);
  }
  catch(error){if(error instanceof NativePosCashError)throw new ApiError(error.status??503,error.code,error.message);throw new ApiError(503,'NATIVE_POS_FRONT_WORKSPACE_UNAVAILABLE','The front POS workspace is unavailable.');}
  if(!validPosFrontWorkspace(value)||value.companyId!==actor.companyId||value.userId!==actor.userId||value.branchId!==actor.branchId)throw new ApiError(503,'NATIVE_POS_FRONT_WORKSPACE_RESPONSE_INVALID','The front POS response is incomplete.');
  return value;
}

const BACKOFFICE_NULLS=['salesPage','roomCharge','frontSetup','frontReady'] as const;
const BACKOFFICE_DAILY_ARRAYS=['shifts','sales','roomChargeStays','kitchen','cashMovements','customers'] as const;
const BACKOFFICE_SECRETS=new Set(['secret_json','payload_json','details_json','access_token','refresh_token','client_secret']);
function validBackofficeValue(value:unknown):boolean {
  if(typeof value==='number')return Number.isSafeInteger(value);
  if(Array.isArray(value))return value.length<=1000&&value.every(validBackofficeValue);
  if(record(value))return Object.entries(value).every(([key,child])=>!BACKOFFICE_SECRETS.has(key)&&validBackofficeValue(child));
  return value===null||typeof value==='string'||typeof value==='boolean';
}
export function validPosBackofficeWorkspace(value:unknown):value is PosWorkspace {
  if(!record(value)||!validBackofficeValue(value)||!FRONT_ARRAYS.every(key=>Array.isArray(value[key])&&(value[key] as unknown[]).every(record))||!BACKOFFICE_NULLS.every(key=>value[key]===null)||!BACKOFFICE_DAILY_ARRAYS.every(key=>(value[key] as unknown[]).length===0))return false;
  if(typeof value.companyId!=='string'||typeof value.userId!=='string'||typeof value.companyName!=='string'||!value.companyName||(value.branchId!==null&&typeof value.branchId!=='string')||(value.currency!==null&&!(typeof value.currency==='string'&&/^[A-Z]{3}$/.test(value.currency)))||value.roomChargeEnabled!==false)return false;
  if(!record(value.permissions)||!['pos.read','pos.sell','pos.kitchen','pos.approve','pos.configure','pos.accounting.prepare','pos.accounting.approve','pos.payments.configure','pos.reports','finance.read','finance.write','finance.approve','pms.approve'].every(key=>typeof value.permissions==='object'&&typeof (value.permissions as Record<string,unknown>)[key]==='boolean'))return false;
  if(value.settings!==null&&(!record(value.settings)||typeof value.settings.enabled!=='boolean'||typeof value.settings.currency!=='string'||typeof value.settings.timezone!=='string'||!Number.isSafeInteger(value.settings.version)))return false;
  if((value.commerce!==null&&!record(value.commerce))||(value.connection!==null&&!record(value.connection))||(value.settlementConnection!==null&&!record(value.settlementConnection)))return false;
  if(value.sale!==null&&!record(value.sale))return false;
  if(value.taxDocumentInvoiceId!==null&&typeof value.taxDocumentInvoiceId!=='string')return false;
  if(value.receipt!==null&&(!record(value.receipt)||value.receipt.schema!==1||!Array.isArray(value.receipt.lines)||!Array.isArray(value.receipt.payments)))return false;
  const permissions=value.permissions as Record<string,boolean>;
  const accounting=permissions['pos.accounting.prepare']||permissions['pos.accounting.approve'];
  const reporting=permissions['pos.reports']||permissions['finance.read'];
  if(!accounting&&(value.commerce!==null||['accounts','charts','bankAccounts'].some(key=>(value[key] as unknown[]).length>0)))return false;
  if(!accounting&&!reporting&&record(value.settings)&&'accounts_json' in value.settings)return false;
  if((!permissions['pos.payments.configure']&&!permissions['finance.approve']||value.branchId!==null)&&value.connection!==null)return false;
  if(!permissions['finance.approve']&&(value.transferEvidence as unknown[]).length>0)return false;
  if(value.branchId!==null&&(['settlements','bankTransactions'].some(key=>(value[key] as unknown[]).length>0)||value.settlementConnection!==null))return false;
  if(!permissions['pos.configure']){
    for(const product of value.products as Record<string,unknown>[]){
      if('recipe_json' in product)return false;
      if(typeof product.modifiers_json==='string'){
        try{const parsed:unknown=JSON.parse(product.modifiers_json);const hasIngredients=(item:unknown):boolean=>Array.isArray(item)?item.some(hasIngredients):record(item)?Object.entries(item).some(([key,child])=>key==='ingredients'||hasIngredients(child)):false;if(hasIngredients(parsed))return false;}catch{return false;}
      }
    }
  }
  return Array.isArray(value.availableTenderMethods)&&value.availableTenderMethods.length===0;
}
export async function nativePosBackofficeWorkspace(actor:WorkContext,incoming:Pick<Headers,'get'>,query:URLSearchParams,signal?:AbortSignal):Promise<PosWorkspace>{
  const tab=query.get('tab');
  if(!['settings','reports'].includes(tab??''))throw new ApiError(422,'NATIVE_POS_BACKOFFICE_QUERY_INVALID','Choose settings or reports.');
  let value:unknown;
  try{value=await readNativePosWorkspace(actor,incoming,query,signal,'backoffice-workspace');}
  catch(error){if(error instanceof NativePosCashError)throw new ApiError(error.status??503,error.code,error.message);throw new ApiError(503,'NATIVE_POS_BACKOFFICE_WORKSPACE_UNAVAILABLE','POS settings and reports are unavailable.');}
  if(!validPosBackofficeWorkspace(value)||value.companyId!==actor.companyId||value.userId!==actor.userId||value.branchId!==actor.branchId||(query.get('sale')&&value.sale?.id!==query.get('sale')))throw new ApiError(503,'NATIVE_POS_BACKOFFICE_RESPONSE_INVALID','The POS settings/report response is incomplete.');
  return value;
}
export type PosDayReport={
  companyId:string;branchId:string;businessDate:string;currency:string;digest:string;
  totals:{bills:number;grossMinor:number;discountMinor:number;salesMinor:number;taxMinor:number;refundMinor:number;refundTaxMinor:number;netTaxMinor:number;netMinor:number;costMinor:number;wasteMinor:number;cashVarianceMinor:number;roomChargeMinor:number;received:Record<string,number>;returned:Record<string,number>};
  blockers:Array<{code:string;id:string;message:string}>;
  sources:Record<'sales'|'shifts'|'payments'|'refunds'|'refundPayments'|'stockMoves'|'journals'|'kitchen'|'pendingCash',import('@erpx/pos-server/public/pos-core').PosRow[]>;
  pendingPayouts:import('@erpx/pos-server/public/pos-core').PosRow[];stripeClearingMinor:number;
};
export function validPosDayReport(value:unknown):value is PosDayReport {
  if(!record(value)||!validBackofficeValue(value)||!['companyId','branchId','businessDate','currency','digest'].every(key=>typeof value[key]==='string')||!/^[a-f0-9]{64}$/.test(String(value.digest))||!record(value.totals)||!record(value.sources)||!Array.isArray(value.blockers)||!Array.isArray(value.pendingPayouts)||!Number.isSafeInteger(value.stripeClearingMinor))return false;
  const totals=value.totals,sources=value.sources;
  return ['bills','grossMinor','discountMinor','salesMinor','taxMinor','refundMinor','refundTaxMinor','netTaxMinor','netMinor','costMinor','wasteMinor','cashVarianceMinor','roomChargeMinor'].every(key=>Number.isSafeInteger(totals[key]))&&['received','returned'].every(key=>record(totals[key])&&Object.values(totals[key]).every(Number.isSafeInteger))&&['sales','shifts','payments','refunds','refundPayments','stockMoves','journals','kitchen','pendingCash'].every(key=>Array.isArray(sources[key])&&sources[key].every(record))&&value.blockers.every(row=>record(row)&&['code','id','message'].every(key=>typeof row[key]==='string'));
}
export async function nativePosDayReport(actor:WorkContext,incoming:Pick<Headers,'get'>,query:URLSearchParams,signal?:AbortSignal):Promise<PosDayReport>{
  let value:unknown;
  try{value=await readNativePosWorkspace(actor,incoming,query,signal,'day-report');}
  catch(error){if(error instanceof NativePosCashError)throw new ApiError(error.status??503,error.code,error.message);throw new ApiError(503,'NATIVE_POS_DAY_REPORT_UNAVAILABLE','The POS day report is unavailable.');}
  if(!validPosDayReport(value)||value.companyId!==actor.companyId||value.branchId!==query.get('branch')||value.businessDate!==query.get('date')||(actor.branchId!==null&&value.branchId!==actor.branchId))throw new ApiError(503,'NATIVE_POS_DAY_REPORT_RESPONSE_INVALID','The POS day report response is incomplete.');
  return value;
}
