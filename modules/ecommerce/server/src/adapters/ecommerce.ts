import {commerceOwnerTransaction} from "@erpx/commerce-server/public/purchase-boundary";
import "server-only";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type {Row} from '@erpx/commerce-server/public/commerce';
import { holdingResources } from "../../../../../platform/runtime/server/src/public/runtime";
import { requirePermission } from "@erpx/identity-access-server/public/iam-permissions";
import { hasModuleAccess } from "@erpx/platform-catalogue/module-access";
import {replayCommand} from "@erpx/workflow-server/public/commands";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { decimalToMinor } from "@erpx/finance-ui/lib/finance-money";
import {quoteMoney} from '@erpx/finance-server/public/company-money';
import { isTransactionalSqlDatabase, type SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import {changeOrderReservation,orderSchema,requestCommerceReturn,returnRequestSchema,saveOrder,transitionOrder} from '@erpx/commerce-server/public/commerce';
import {getOrder} from '@erpx/commerce-server/public/commerce-order-read';
import { createEcommerceApplication, type EcommerceRepository } from "@erpx/ecommerce-server/application/commerce";
import { ecommerceCurrencyConfiguration, ecommerceProductCandidates, ecommerceWarehouseCandidates, ecommerceWarehouse, ecommerceFulfillmentCurrent } from "@erpx/commerce-server/public/ecommerce-sources";
import { ecommerceCustomerCandidates } from "@erpx/finance-server/public/ecommerce-customers";
import {commercePackageEnforcementMode} from '@erpx/commercial-server/adapters/development-package-enforcement';
import {channelSchema} from '@erpx/ecommerce-server/domain/channel';
import {listingSchema,cartSchema,lineSchema,checkoutSchema,actionSchema} from '@erpx/ecommerce-server/domain/commerce';
import {requireEcommercePurchasedRead,ecommercePurchaseControls,withEcommercePurchasedCommand,type EcommercePurchaseCommand} from '@erpx/ecommerce-server/adapters/purchase-boundary';
import {nativeEcommerceOwnerWrite,NativeEcommerceWave2Error,type EcommerceOwnerWriteKind} from '@erpx/ecommerce-server/adapters/native-wave2';
import { LOCK_CART, LOCK_CHECKOUT, RD_CART, RD_CART_LINES, RD_CHANNEL_REVIEW, RD_CHECKOUT_DETAIL, RD_LISTING, RD_LISTING_REVIEW, ecommerceNativeLock, ecommerceNativeRead } from './ecommerce-read-tail-r3-sources';
import { nativeWorkspaceLists, nativeWorkspaceRows } from './native-lane-39/client';
import { nativeDetailLinks } from './native-detail-links/client';
/** Single fail-closed bridge to the owner axum command router. No SQL, no fallback. */
async function nativeWrite(kind:EcommerceOwnerWriteKind,values:readonly unknown[],recordId:string,actor:WorkContext,key:string){
 try{return await nativeEcommerceOwnerWrite(kind,values,recordId,actor,key);}
 catch(error){if(error instanceof NativeEcommerceWave2Error)throw new ApiError(error.status,error.code,error.message);throw error;}
}
function access(a: WorkContext, write = false) {
  requirePermission(a, write ? "commerce.sales" : "commerce.read");
  if (!hasModuleAccess(a.modules, "ecommerce"))
    throw new ApiError(
      403,
      "MODULE_FORBIDDEN",
      "Your current role cannot access E-commerce.",
    );
}
function scopeValues(a:WorkContext){return [a.companyId,a.branchId,a.branchId,a.departmentId,a.departmentId];}
/** Lane 918: the listing, cart-line, review and checkout-detail reads are
 *  native r3 plan kinds now; they prepare on the caller's open unit with the
 *  same binds and transaction scope these retired TS frames served. */

function bindRepository(write: SqlDatabase, a: WorkContext, canStartTransaction: boolean): EcommerceRepository {
 type MoneyFacts = { currencyScale: number; amountUnits: string; usdUnits: string; rateId: string | null; usedLatestFallback: boolean; capturedAt: number };
 let money: MoneyFacts | undefined;
 return {
  ...(canStartTransaction && isTransactionalSqlDatabase(write) ? { transaction: <Result>(action: (repository: EcommerceRepository) => Promise<Result>) => commerceOwnerTransaction(write,a,tx => action(bindRepository(tx, a, false))) } : {}),
  replay: command => replayCommand(write, a, command.key, command.operation, command.id, command.input),
  async workspace() {
  // Lane 39: the owner axum service executes both owner-local list reads
  // (channels and carts) and projects the exact rows; no TS SQL and no
  // (listings and checkouts row reads now also come from the owner axum service).
  const scope = { companyId: a.companyId, branchId: a.branchId, departmentId: a.departmentId };
  const [lists, rows, products, parties, warehouses] =
      await Promise.all([
        nativeWorkspaceLists(scope, a),
        nativeWorkspaceRows(scope, a),
        ecommerceProductCandidates(write, a.companyId),
        ecommerceCustomerCandidates(write, a.companyId),
        ecommerceWarehouseCandidates(write, a),
      ]);
  return {
    channels: [...lists.channels] as unknown as Row[],
    listings: rows.listings as unknown as Row[],
    carts: [...lists.carts] as unknown as Row[],
    checkouts: rows.checkouts as unknown as Row[],
    products,
    parties,
    warehouses,
  };
  },
  async createChannel(command, now) {
   // The native owner route executes and ledgers this write atomically in Rust.
   await nativeWrite('channel.create', [command.id, a.companyId, command.input.name, command.input.channelType, JSON.stringify(command.input.configuration), a.userId, now, now], command.id, a, command.key);
   return { id: command.id, status: "draft", version: 1 };
  },
  functionalCurrency: () => ecommerceCurrencyConfiguration(write, a.companyId),
  async prepareQuote(input) { money = await quoteMoney(write, a, input); },
  async createListing(command, now) {
   const { input: i, id, key } = command;
   if (!money) throw new Error("ECOMMERCE_MONEY_NOT_PREPARED");
   // The native write guards the active channel/product and commits the Finance
   // unit-price snapshot with the listing in one serializable unit.
   const snapshot = [a.companyId,"ecommerce_listing",id,"unit_price",new Date(now).toISOString().slice(0,10),i.currency,money.currencyScale,money.amountUnits,money.usdUnits,money.rateId,money.usedLatestFallback,money.capturedAt];
   await nativeWrite('listing.create', [id, i.channelId, i.productId, i.title, i.currency, decimalToMinor(i.price), a.userId, now, now, JSON.stringify(snapshot)], id, a, key);
   return { id, status: "draft", version: 1 };
  },
  warehouse: id => ecommerceWarehouse(write, a, id),
  async createCart(command, warehouse, now) {
   const { input: i, id, key } = command;
   // The native owner write guards the active channel/customer and ledgers.
   await nativeWrite('cart.create', [id, a.companyId, warehouse.branch_id, a.departmentId, i.channelId, i.partyId, i.warehouseId, i.currency, a.userId, now, now], id, a, key);
   return { id, status: "open", version: 1 };
  },
  cart: (id, lock) => (lock ? ecommerceNativeLock(write, LOCK_CART, [id, ...scopeValues(a)]) : ecommerceNativeRead(write, RD_CART, [id, ...scopeValues(a)])).first<Row>(),
  async listing(id) {
  return await ecommerceNativeRead(write, RD_LISTING, [id, a.companyId]).first<Row>();
  },
  async addCartLine(command, cart, listing, lineId, now, lineCreatedAt) {
   const { input: i, key } = command;
   if (!money) throw new Error("ECOMMERCE_MONEY_NOT_PREPARED");
   // The native write guards the open/version cart and published listing, bumps
   // the cart version and commits the Finance quote snapshot in one Rust unit.
   const snapshot = [a.companyId,"ecommerce_cart_command",key,"added_subtotal",new Date(now).toISOString().slice(0,10),String(cart.currency),money.currencyScale,money.amountUnits,money.usdUnits,money.rateId,money.usedLatestFallback,money.capturedAt];
   await nativeWrite('cart.add-line', [lineId, i.cartId, i.listingId, i.listingVersion, listing.product_id, decimalToMinor(i.quantity, 3), listing.price_minor, lineCreatedAt, i.expectedVersion, JSON.stringify(snapshot)], i.cartId, a, key);
   return { id: i.cartId, lineId, status: "open", version: i.expectedVersion + 1 };
  },
  cartLines: async id => (await ecommerceNativeRead(write, RD_CART_LINES, [id]).all<Row>()).results,
  async abandonCart(command,now){const {key,input,id}=command;
   return nativeWrite('cart.abandon',[now,id,input.expectedVersion],id,a,key);},
  saveSalesOrder: (actor, input, key) => saveOrder(actor, null, orderSchema.parse(input), key, write),
  transitionSalesOrder: (actor, id, input, key) => transitionOrder(actor, id, input, key, write),
  async checkout(command, cart, orderId, now) {
   const { input: i, id: checkoutId, key } = command;
   const order = { id: orderId }, result = { id: checkoutId, cartId: cart.id, salesOrderId: order.id, status: "submitted", version: 1 };
   // The native owner write guards the open cart version and ledgers.
   await nativeWrite('checkout.create', [now, i.cartId, checkoutId, i.cartId, i.expectedVersion, String(order.id), 2, a.userId, now, now], checkoutId, a, key);
   return result;
  },
  async reviewRecord(kind, id) {
   return ecommerceNativeRead(write, kind === "channel" ? RD_CHANNEL_REVIEW : RD_LISTING_REVIEW, [id, a.companyId]).first<Row>();
  },
  async commitReview(command, kind, expected, status, now) {
   const { input: i, id, key } = command;
   // The native owner write guards version/status/independent review and ledgers.
   await nativeWrite(kind === 'channel' ? 'channel.review' : 'listing.review', [status, a.userId, now, id, i.expectedVersion, expected, i.action], id, a, key);
   return { id, status, version: i.expectedVersion + 1 };
  },
  async checkoutRecord(id, detail) {
   if (detail) {
   return await ecommerceNativeRead(write, RD_CHECKOUT_DETAIL, [id, ...scopeValues(a)]).first<Row>();

   }
  return ecommerceNativeLock(write, LOCK_CHECKOUT, [id, ...scopeValues(a)]).first<Row>();
  },
  salesOrder: (actor, id) => getOrder(actor, id, write),
  reserveSalesOrder: (actor, id, input, key) => changeOrderReservation(actor, id, input, key, write),
  async confirmCheckout(command, v, now) {
   const { input: i, id, key } = command;
   return nativeWrite('checkout.confirm',[Number(v),now,id,i.expectedVersion],id,a,key);
  },
  async syncFulfillment(command, order, now) {
   const { input: i, id, key } = command;
    const linkValues=order.fulfillments.map(f=>[
      `ecommerce-fulfillment-${f.id}`, id, f.id, order.order.version, order.order.state, now,
    ]);
    // The native owner write guards the checkout version and ledgers.
    await nativeWrite('checkout.fulfillment',[order.order.state, order.order.version, now, id, JSON.stringify(linkValues), i.expectedVersion],id,a,key);
    return { id, status: order.order.state, version: i.expectedVersion + 1 };
  },
  fulfillmentCurrent: (id, orderId, version) => ecommerceFulfillmentCurrent(write, id, orderId, version),
  requestReturn: (actor, id, input, key) => requestCommerceReturn(actor, id, returnRequestSchema.parse(input), key, write),
  async commitReturn(command, ret, now) {
   const { input: i, id, key } = command;
    // The native owner write guards the checkout version and ledgers.
    await nativeWrite('checkout.return',[`ecommerce-return-${key}`,id,i.fulfillmentId,ret.id,i.fulfillmentVersion,ret.status,now,now,id,i.expectedVersion],id,a,key);
    return { id, status: "return_requested", commerceReturnId: ret.id, version: i.expectedVersion + 1 };
  },
  // Checkout detail links are owner-executed in Rust; no TS SQL and no fallback.
  fulfillmentLinks: async id => (await nativeDetailLinks(id, a)).fulfillmentLinks as unknown as Row[],
  returnLinks: async id => (await nativeDetailLinks(id, a)).returnLinks as unknown as Row[],
 };
}
function application(a: WorkContext, ownerWrite?: SqlDatabase) {
 return createEcommerceApplication({ actor: a, authorize: write => access(a, write), authorizeReview: () => requirePermission(a, "commerce.approve"), clock: { now: () => Date.now() }, error: (status, code, message) => new ApiError(status, code, message), repository: async () => bindRepository(ownerWrite ?? (await holdingResources(a.holdingId)).write, a, !ownerWrite) });
}
async function command(a:WorkContext,metadata:EcommercePurchaseCommand,run:(owner:ReturnType<typeof application>)=>Promise<Record<string,unknown>>,provided?:SqlDatabase){
 if(await commercePackageEnforcementMode()==='disabled')return run(application(a,provided));
 return withEcommercePurchasedCommand(a,metadata,database=>run(application(a,database)),provided);
}
export async function ecommerceWorkspace(a: WorkContext) {access(a);const write=(await holdingResources(a.holdingId)).write;await requireEcommercePurchasedRead(write,a);const data=await application(a,write).ecommerceWorkspace(),purchase=await ecommercePurchaseControls(write,a);return {...data,...(purchase?{purchase}: {})};}
export async function createChannel(a: WorkContext, raw: unknown, key: string) {access(a,true);const input=channelSchema.parse(raw),id=`ecommerce-channel-${key}`;return command(a,{operation:'ecommerce.channel.create',key,id,purpose:'new-work',after:{kind:'channel',id}},owner=>owner.createChannel(input,key));}
export async function createListing(a: WorkContext, raw: unknown, key: string) {access(a,true);const input=listingSchema.parse(raw),id=`ecommerce-listing-${key}`;return command(a,{operation:'ecommerce.listing.create',key,id,purpose:'new-work',after:{kind:'listing',id}},owner=>owner.createListing(input,key));}
export async function createCart(a: WorkContext, raw: unknown, key: string) {access(a,true);const input=cartSchema.parse(raw),id=`ecommerce-cart-${key}`;return command(a,{operation:'ecommerce.cart.create',key,id,purpose:'new-work',after:{kind:'cart',id}},owner=>owner.createCart(input,key));}
export async function addCartLine(a: WorkContext, raw: unknown, key: string) {access(a,true);const input=lineSchema.parse(raw),target={kind:'cart' as const,id:input.cartId};return command(a,{operation:'ecommerce.cart.add',key,id:input.cartId,purpose:'new-work',before:target,after:target},owner=>owner.addCartLine(input,key));}
export async function checkoutCart(a: WorkContext, raw: unknown, key: string, ownerWrite?: SqlDatabase) {access(a,true);const input=checkoutSchema.parse(raw),id=`ecommerce-checkout-${input.cartId}`;return command(a,{operation:'ecommerce.checkout',key,id,purpose:'new-work',before:{kind:'cart',id:input.cartId},after:{kind:'checkout',id}},owner=>owner.checkoutCart(input,key),ownerWrite);}
export async function changeEcommerce(a: WorkContext, kind: "channel" | "listing" | "checkout" | "cart", id: string, raw: unknown, key: string, ownerWrite?: SqlDatabase) {access(a,true);if(!['channel','listing','checkout','cart'].includes(kind))throw new ApiError(422,'ECOMMERCE_ENTITY_REQUIRED','Choose an original Ecommerce command.');const input=actionSchema.parse(raw),target={kind,id},purpose=['activate','publish','approve-order'].includes(input.action)?'new-work' as const:'settle-existing' as const;return command(a,{operation:`ecommerce.${kind}.${input.action}`,key,id,purpose,review:kind==='channel'||kind==='listing',before:target,after:target},owner=>owner.changeEcommerce(kind,id,input,key),ownerWrite);}
export async function ecommerceCheckoutParts(a: WorkContext, id: string) {access(a);const write=(await holdingResources(a.holdingId)).write;await requireEcommercePurchasedRead(write,a,{kind:'checkout',id});const data=await application(a,write).ecommerceCheckoutParts(id),purchase=await ecommercePurchaseControls(write,a);return {...data,...(purchase?{purchase}: {})};}
