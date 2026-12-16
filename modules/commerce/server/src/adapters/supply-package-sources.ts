import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import { COMMERCE_LOCK_SUPPLY_SETTLEMENT_SOURCES, nativeCommerceLockContract } from "./native-commerce-lock";
/** Raw native purchasing lineage for Supply withdrawal and its own source
 * witnesses. A source label does not grant access to a foreign Sales order.
 * The settlement sources are planned from the mounted native fragment kinds
 * (`commerce_rd_supply_package_*` in `native_commerce_read_sql.rs`); no SQL
 * text lives here. The settlement lines fragment is planned by the native
 * owner channel; it is not part of this map. */
export function supplyCommerceSettlementSourceReadLocks(database:SqlDatabase){return nativeCommerceLockContract(COMMERCE_LOCK_SUPPLY_SETTLEMENT_SOURCES,database);}
