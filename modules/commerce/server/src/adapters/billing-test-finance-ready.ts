import {registeredDatabases,type RegistryEnv} from "@erpx/platform-runtime-ui/lib/holding-registry";
import {nativeCommerceReadFirst} from './native-commerce-read';
export async function billingTestFinanceReady(env:RegistryEnv){return nativeCommerceReadFirst<{ready:boolean}>('commerce_rd_billing_test_finance_schema',[],registeredDatabases(env,'h003').write);}
