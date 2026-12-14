import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {procurementCommerceSourceReadLocks} from "@erpx/procurement-server/public/commerce-source-locks";
import {commerceOwnerInventorySourceReadLocks} from "@erpx/inventory-server/public/commerce-owner-sources";
import {commerceOwnerQualitySourceReadLocks} from "@erpx/quality-server/public/commerce-owner-sources";
import {commerceOwnerRequestSourceReadLocks} from "@erpx/records-server/public/commerce-owner-sources";
import {commerceOwnerFinanceSourceReadLocks} from "@erpx/finance-server/public/commerce-owner-sources";
import {commerceOwnerPricingSourceReadLocks} from "@erpx/sales-server/public/commerce-owner-sources";
import {COMMERCE_LOCK_OWNER_SOURCES,COMMERCE_LOCK_SETUP_SHARE,nativeCommerceLockContract} from "./native-commerce-lock";

/** Writer leases prevent a later SHARE-to-writer upgrade between Companies.
 * These statements contain no SELECT and establish no SERIALIZABLE snapshot.
 * Shared product/warehouse setup remains an original owner reference. */
function commerceOwnerSourceReadLocks(database:SqlDatabase){return [
 ...nativeCommerceLockContract(COMMERCE_LOCK_OWNER_SOURCES,database),
 ...nativeCommerceLockContract(COMMERCE_LOCK_SETUP_SHARE,database)
];}

/** Both complete Commerce and Procurement units acquire this closed chain
 * after the global package writer fence, before Company advisory SELECTs,
 * receipts, IAM checks or business reads. Owner ports declare their own tables;
 * this grants neither another package nor another owner's command authority. */
export async function commerceCompleteOwnerSourceReadLocks(database:SqlDatabase){return [
 ...commerceOwnerSourceReadLocks(database),
 ...await procurementCommerceSourceReadLocks(database),
 ...commerceOwnerInventorySourceReadLocks(database),
 ...await commerceOwnerQualitySourceReadLocks(database),
 ...commerceOwnerRequestSourceReadLocks(database),
 ...commerceOwnerFinanceSourceReadLocks(database),
 ...commerceOwnerPricingSourceReadLocks(database)
];}
