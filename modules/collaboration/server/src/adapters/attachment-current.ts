import 'server-only';

import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import {identityAccessWorkforceActorScope} from '@erpx/identity-access-server/public/record-source-authority';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';

export async function isInitiallyCurrent(database:SqlDatabase,actor:WorkContext){
 return !!await (await identityAccessWorkforceActorScope(database,actor)).first();
}
