export const ephemeralFilesActor={systemUserId:'system:attachment-reconciliation',systemAssignmentId:'system:attachment-reconciliation'};
const validFilesActorId=(value:unknown):value is string=>typeof value==='string'&&value.length>0&&value.length<=200&&!/[\s\x00-\x1f]/.test(value);
export function validatedOfflineFilesConfig(source:string|undefined,enrolled:Record<string,string[]>,options:{allowEphemeralStub?:boolean}={}){
 const allowEphemeralStub=options.allowEphemeralStub===true;
 let parsed:{holdings?:unknown};
 try{parsed=JSON.parse(source??'') as {holdings?:unknown};}catch{throw new Error('OFFLINE_FILES_CONFIG_REQUIRED');}
 if(!parsed||typeof parsed!=='object'||!Array.isArray(parsed.holdings))throw new Error('OFFLINE_FILES_CONFIG_REQUIRED');
 const ambient=new Map<string,{entry:Record<string,unknown>;signature:string}>();
 for(const entry of parsed.holdings as Array<Record<string,unknown>>){
  if(!entry||typeof entry!=='object'||typeof entry.holdingId!=='string'||!entry.holdingId)continue;
  const stripped:Record<string,unknown>={};
  for(const key of Object.keys(entry).sort())if(key!=='companyId')stripped[key]=entry[key];
  const signature=JSON.stringify(stripped),known=ambient.get(entry.holdingId);
  if(known&&known.signature!==signature&&entry.holdingId in enrolled)throw new Error(`OFFLINE_FILES_CONFIG_DUPLICATE_HOLDING:${entry.holdingId}`);
  if(!known)ambient.set(entry.holdingId,{entry,signature});
 }
 const seen=new Set<string>(),holdings:Array<Record<string,unknown>>=[];
 for(const [holdingId,list] of Object.entries(enrolled)){
  const companyIds=[...new Set(list.filter((companyId):companyId is string=>typeof companyId==='string'&&Boolean(companyId)))];
  if(!companyIds.length)throw new Error(`OFFLINE_FILES_ENROLLMENT_EMPTY:${holdingId}`);
  const known=ambient.get(holdingId);
  if(!known)throw new Error(`OFFLINE_FILES_CONFIG_HOLDING_MISSING:${holdingId}`);
  const {systemUserId,systemAssignmentId}=known.entry;
  const pairPresent=systemUserId!==undefined||systemAssignmentId!==undefined;
  if(pairPresent&&(!validFilesActorId(systemUserId)||!validFilesActorId(systemAssignmentId)))throw new Error(`OFFLINE_FILES_SYSTEM_PAIR_INVALID:${holdingId}`);
  if(pairPresent&&systemUserId===ephemeralFilesActor.systemUserId&&systemAssignmentId===ephemeralFilesActor.systemAssignmentId&&!allowEphemeralStub)throw new Error(`OFFLINE_FILES_SYSTEM_PAIR_STUB_REJECTED:${holdingId}`);
  if(!pairPresent&&!allowEphemeralStub)throw new Error(`OFFLINE_FILES_SYSTEM_PAIR_MISSING:${holdingId}`);
  const pair=pairPresent?{systemUserId,systemAssignmentId}:ephemeralFilesActor;
  const origin=known.entry.origin;
  let host='';
  try{const verified=new URL(typeof origin==='string'?origin:'');if(verified.protocol!=='https:'||verified.origin!==origin||verified.port||verified.username||verified.password||!verified.host)throw new Error('invalid');host=verified.host;}catch{throw new Error(`OFFLINE_FILES_ORIGIN_INVALID:${holdingId}`);}
  if(known.entry.host!==undefined&&known.entry.host!==host)throw new Error(`OFFLINE_FILES_HOST_MISMATCH:${holdingId}`);
  for(const companyId of companyIds){
   const key=`${holdingId}\0${companyId}`;
   if(seen.has(key))continue;
   seen.add(key);holdings.push({...known.entry,host,companyId,systemUserId:pair.systemUserId,systemAssignmentId:pair.systemAssignmentId});
  }
 }
 if(!holdings.length)throw new Error('OFFLINE_FILES_ENROLLMENT_EMPTY');
 return JSON.stringify({...parsed,holdings});
}
