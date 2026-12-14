import "server-only";
import {recordAttachmentVersionSteps} from "@erpx/files-server/public/record-version-receipts";
import contract from "./finance-record-head-sources.json" with { type: "json" };
/** Fixed terminal-receipt segments live in the Rust-owned contract `finance-record-head-sources.json` (`include_str!` in adapters/finance_record_head.rs); no statement token remains in TypeScript. */
const heads = contract as { readonly supplyInventoryTerminalReceipts: readonly string[] };

/** Closed owner facts: only a normal terminal decision followed by contiguous
 * actual Files commands can explain a later Count/Landed Cost version. A later
 * version number or a terminal status label alone never establishes history. */
export const supplyInventoryTerminalReceipts=`${heads.supplyInventoryTerminalReceipts[0]}${recordAttachmentVersionSteps}${heads.supplyInventoryTerminalReceipts[1]}`;
