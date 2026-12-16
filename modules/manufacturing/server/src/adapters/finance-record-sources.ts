import "server-only";
import {nativeManufacturingPlan} from './native-manufacturing-read';
/** Native owner journal source statement (kind `finance-journal-sources`,
 * zero binds), planned by the owner registry and spliced by the Finance
 * consumer. The former TS journal text and its private emitters were
 * deleted after the W206 consumer repoint; nothing is cached or executed
 * here and it stays outside the RD_* read registry. */
export function manufacturingFinanceJournalSourceStatement(){
 return nativeManufacturingPlan("finance-journal-sources");
}
