import 'server-only';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
export const messagingRoomAccessArgs=(actor:WorkContext)=>[actor.userId,actor.userId,actor.userId,actor.userId,actor.userId];
