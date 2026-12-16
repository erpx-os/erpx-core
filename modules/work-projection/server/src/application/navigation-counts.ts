import type {WorkContext} from "@erpx/identity-access-server/public/authorization";
export function createNavigationCountService(ports:{now():number;base(actor:WorkContext):string;unread(actor:WorkContext,base:string,now:number):Promise<number>}) {return {unreadHomeCount(actor:WorkContext,now=ports.now()){return ports.unread(actor,ports.base(actor),now);}};}
