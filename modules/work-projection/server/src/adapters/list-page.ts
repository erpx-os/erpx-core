import "server-only";
import {createHash} from "node:crypto";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import type {Cursor,ListPage,ListPagePolicy} from "../domain/list-page";
import {createListPageReader} from "@erpx/work-projection-server/application/list-page";
import {nativeWorkFragmentAll,validListPageFragment,WP_RD_LIST_PAGE_CURSOR_ASC,WP_RD_LIST_PAGE_CURSOR_DESC,WP_RD_LIST_PAGE_NO_CURSOR_ASC,WP_RD_LIST_PAGE_NO_CURSOR_DESC} from "./native-work-plan";
type ListPageRowsRequest={cursor?:Cursor;descending:boolean;limit:number};
export async function readListPageRows<T extends {id:string;page_key:string}>(options:ListPagePolicy,rows:(request:ListPageRowsRequest)=>Promise<T[]>):Promise<ListPage<T>>{
 return createListPageReader<T>({hash:value=>createHash("sha256").update(value).digest("hex"),decode:cursor=>JSON.parse(Buffer.from(cursor,"base64url").toString()),encode:cursor=>Buffer.from(JSON.stringify(cursor)).toString("base64url"),invalidCursor:()=>new ApiError(422,"INVALID_CURSOR","Restart this search to load results."),rows})(options);
}
/** Caller SQL must enforce authorization and return unique id and page_key.
 * The inner SQL is composed server-side by the caller from owner helpers; the
 * fixed outer wrapper is planned natively and the fragment is spliced at the
 * registered marker. Dispatch is native-only and fail-closed: the pre-checks
 * below mirror the Rust list-page planner (plus the JSON-transport bind
 * checks the planner cannot see) and reject with the bridge's 503 before any
 * statement is prepared or executed. */
const listPageNativeValid=(fragment:string,args:unknown[],bindCount:number)=>validListPageFragment(fragment)&&fragment.split("?").length-1===args.length&&bindCount+1<=64&&args.every(value=>value===null||typeof value==="string"||typeof value==="number"||typeof value==="boolean"||Array.isArray(value)||(typeof value==="object"&&!(value instanceof Date)));
export async function readListPage<T extends {id:string;page_key:string}>(db:SqlDatabase,options:ListPagePolicy&{sql:string;args:unknown[]}):Promise<ListPage<T>> {
 return readListPageRows<T>(options,async({cursor,descending,limit})=>{
  const binds=[...options.args,...(cursor?[cursor.key,cursor.id]:[]),limit];
  if(!listPageNativeValid(options.sql,options.args,binds.length))throw new ApiError(503,"NATIVE_WORK_PLAN_UNAVAILABLE","The native Work plan is unavailable.");
  return (await nativeWorkFragmentAll<T>(cursor?descending?WP_RD_LIST_PAGE_CURSOR_DESC:WP_RD_LIST_PAGE_CURSOR_ASC:descending?WP_RD_LIST_PAGE_NO_CURSOR_DESC:WP_RD_LIST_PAGE_NO_CURSOR_ASC,binds,options.sql,db)).results;
 });
}
