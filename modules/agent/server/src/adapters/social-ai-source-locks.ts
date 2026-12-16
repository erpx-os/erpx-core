import 'server-only';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import type {AiProviderSnapshot} from '@erpx/agent-server/domain/providers';
import {nativeAgentReadFirst} from './native-agent-read';
import {AGENT_LOCK_PROVIDER_SOURCES,nativeAgentLock} from './native-agent-lock';
/** The existing Holding provider selection and immutable connection revision.
 * No lease is claimed for environment credentials, Control or remote policy. */
export function socialAiProviderSourceReadLocks(database:SqlDatabase){return nativeAgentLock(AGENT_LOCK_PROVIDER_SOURCES,[],database);}
export function socialAiProviderSourceWitness(database:SqlDatabase,snapshot:AiProviderSnapshot){
 return nativeAgentReadFirst<string>('ag_rd_provider_source_witness',[snapshot.companyId,snapshot.companyId,snapshot.connectionId,snapshot.connectionId,snapshot.revision],database,'image');
}
