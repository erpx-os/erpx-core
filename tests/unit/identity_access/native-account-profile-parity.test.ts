import {createServer,type Server} from 'node:http';
import type {AddressInfo} from 'node:net';
import {afterEach,beforeEach,expect,it,vi} from 'vitest';
vi.mock('server-only',()=>({}));

import { nativeAccountProfile, parseAccountProfile } from "@erpx/identity-access-server/public/account-profile-native";

type Reply={body:unknown;status:number};
let server:Server|undefined,base='',replies:Reply[]=[],requests:{url:string;headers:Headers}[]=[];
const config=(privateBaseUrl:string)=>JSON.stringify({privateBaseUrl,host:"acme.example.test",holdingSlug:"acme",timeoutMs:2000});
const reply=(body:unknown,status=200):Reply=>({body,status});

beforeEach(async()=>{
  replies=[];requests=[];
  server=createServer((incoming,outgoing)=>{
    const entries:[string,string][]=[];
    for(const [key,value] of Object.entries(incoming.headers)) if(Array.isArray(value)) for(const item of value) entries.push([key,item]); else entries.push([key,value??'']);
    requests.push({url:incoming.url??'',headers:new Headers(entries)});
    const next=replies.shift()??reply({error:{code:'UNEXPECTED_REQUEST',message:'Unexpected request.'}},500);
    outgoing.statusCode=next.status;
    outgoing.setHeader('content-type','application/json');
    outgoing.end(JSON.stringify(next.body));
  });
  await new Promise<void>((resolve,reject)=>{server!.once('error',reject);server!.listen(0,'127.0.0.1',resolve);});
  base=`http://127.0.0.1:${(server.address() as AddressInfo).port}`;
  process.env.ERPX_NATIVE_ACCOUNT_PROFILE_CONFIG=config(base);
});
afterEach(async()=>{delete process.env.ERPX_NATIVE_ACCOUNT_PROFILE_CONFIG;if(server)await new Promise<void>(resolve=>server!.close(()=>resolve()));server=undefined;});

it("validates the exact Rust payload projection", () => {
  expect(parseAccountProfile({
    name: "Ada",
    email: "ada@example.test",
    preferences: { language: "th", appearance: "dark", version: 7 },
  })).toEqual({
    name: "Ada",
    email: "ada@example.test",
    preferences: { language: "th", appearance: "dark", version: 7 },
  });
  expect(() => parseAccountProfile({
    name: "Ada", email: "ada@example.test",
    preferences: { language: "fr", appearance: "dark", version: 7 },
  })).toThrow();
});

it("reads the profile from the native owner with exact host and context headers", async () => {
  replies.push(reply({ data: {
    name: "Ada", email: "ada@example.test",
    preferences: { language: "en", appearance: "system", version: 0 },
  } }));
  const profile = await nativeAccountProfile("user-1");
  expect(profile.preferences).toEqual({ language: "en", appearance: "system", version: 0 });
  const request = requests[0]!;
  expect(new URL(request.url, base).pathname).toBe("/api/v1/holdings/acme/account/profile");
  expect(request.headers.get("host")).toBe("acme.example.test");
  expect(request.headers.get("x-erpx-context-user")).toBe("user-1");
});

it("fails closed when the native runtime is absent or rejects", async () => {
  delete process.env.ERPX_NATIVE_ACCOUNT_PROFILE_CONFIG;
  await expect(nativeAccountProfile("user-1")).rejects.toMatchObject({ code: "ACCOUNT_PROFILE_UNAVAILABLE" });
  process.env.ERPX_NATIVE_ACCOUNT_PROFILE_CONFIG = config(base);
  replies.push(reply({ error: { code: "SIGN_IN_REQUIRED", message: "Sign in." } }, 401));
  await expect(nativeAccountProfile("user-1")).rejects.toMatchObject({ code: "SIGN_IN_REQUIRED", status: 401 });
});
