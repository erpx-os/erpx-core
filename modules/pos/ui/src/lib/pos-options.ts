/** Display/entry validation only. The native POS owner validates every sale. */
export type PosModifierSelection = { groupId?: string; choiceId: string; quantity: number };
export type PosOptionChoice = { id: string; name: string; priceMinor: number; maximumQuantity: number; disabled?: boolean; substitution?: boolean };
export type PosOptionGroup = { id: string; name: string; minSelections: number; maxSelections: number; choices: PosOptionChoice[] };
export type PosOptionCatalog = { structured: boolean; groups: PosOptionGroup[] };
export type PosOptionValidation = {
  valid: boolean;
  priceMinor: number;
  selections: PosModifierSelection[];
  error?: 'catalog' | 'duplicate' | 'choice' | 'quantity' | 'required' | 'maximum' | 'price';
  groupId?: string;
};
const row = (value: unknown): value is Record<string, unknown> => value !== null && typeof value === 'object' && !Array.isArray(value);
const label = (value: unknown, maximum = 200): value is string => typeof value === 'string' && value.length > 0 && value.length <= maximum && !/[\u0000-\u001f\u007f]/.test(value);
const integer = (value: unknown, minimum: number, maximum: number): value is number => typeof value === 'number' && Number.isSafeInteger(value) && value >= minimum && value <= maximum;

export function parsePosOptions(input: unknown): PosOptionCatalog | null {
  let value: unknown = input;
  if (typeof input === 'string') {
    try { value = JSON.parse(input); } catch { return null; }
  }
  const ids = new Set<string>();
  const choice = (raw: unknown): PosOptionChoice | null => {
    if (!row(raw) || !label(raw.id) || ids.has(raw.id) || !label(raw.name, 100) || !integer(raw.priceMinor, 0, Number.MAX_SAFE_INTEGER)) return null;
    const maximum = raw.maximumQuantity ?? 1;
    if (!integer(maximum, 1, 99)) return null;
    ids.add(raw.id);
    return { id: raw.id, name: raw.name, priceMinor: raw.priceMinor, maximumQuantity: maximum, ...(raw.disabled===true?{disabled:true}:{}), ...(raw.substitution===true?{substitution:true}:{}) };
  };
  if (Array.isArray(value)) {
    if (value.length > 30) return null;
    const choices: PosOptionChoice[] = [];
    for (const raw of value) {
      const parsed = choice(raw);
      if (!parsed) return null;
      choices.push(parsed);
    }
    return { structured: false, groups: [{ id: '', name: '', minSelections: 0, maxSelections: choices.reduce((sum, item) => sum + item.maximumQuantity, 0), choices }] };
  }
  if (!row(value) || value.version !== 2 || !Array.isArray(value.groups) || value.groups.length > 30) return null;
  const groups: PosOptionGroup[] = [];
  const groupIds = new Set<string>();
  for (const raw of value.groups) {
    if (!row(raw) || !label(raw.id) || groupIds.has(raw.id) || !label(raw.name, 100) || !integer(raw.minSelections, 0, 99) || !integer(raw.maxSelections, raw.minSelections, 99) || !Array.isArray(raw.choices) || raw.choices.length > 100) return null;
    const choices: PosOptionChoice[] = [];
    for (const item of raw.choices) {
      const parsed = choice(item);
      if (!parsed) return null;
      choices.push(parsed);
    }
    if (raw.minSelections > choices.reduce((sum, item) => sum + item.maximumQuantity, 0)) return null;
    groupIds.add(raw.id);
    groups.push({ id: raw.id, name: raw.name, minSelections: raw.minSelections, maxSelections: raw.maxSelections, choices });
  }
  return { structured: true, groups };
}

export function validatePosOptionSelections(catalog: PosOptionCatalog | null, selected: readonly PosModifierSelection[]): PosOptionValidation {
  const invalid = (error: PosOptionValidation['error'], groupId?: string): PosOptionValidation => ({ valid: false, priceMinor: 0, selections: [], error, ...(groupId ? { groupId } : {}) });
  if (!catalog) return invalid('catalog');
  if (selected.length > 3000) return invalid('maximum');
  const seen = new Set<string>();
  const counts = new Map<string, number>();
  let priceMinor = 0;
  const selections: PosModifierSelection[] = [];
  for (const entry of selected) {
    if (!label(entry.choiceId)) return invalid('choice');
    if (seen.has(entry.choiceId)) return invalid('duplicate');
    if (!integer(entry.quantity, 1, 99)) return invalid('quantity');
    const group = catalog.groups.find(item => item.choices.some(choice => choice.id === entry.choiceId));
    const choice = group?.choices.find(item => item.id === entry.choiceId);
    if (!group || !choice || choice.disabled || (entry.groupId !== undefined && entry.groupId !== group.id)) return invalid('choice');
    if (entry.quantity > choice.maximumQuantity) return invalid('quantity', group.id);
    seen.add(entry.choiceId);
    counts.set(group.id, (counts.get(group.id) ?? 0) + entry.quantity);
    const subtotal = choice.priceMinor * entry.quantity;
    if (!Number.isSafeInteger(subtotal) || !Number.isSafeInteger(priceMinor + subtotal)) return invalid('price');
    priceMinor += subtotal;
    selections.push({ choiceId: entry.choiceId, quantity: entry.quantity, ...(catalog.structured ? { groupId: group.id } : {}) });
  }
  for (const group of catalog.groups) {
    const count = counts.get(group.id) ?? 0;
    if (count < group.minSelections) return invalid('required', group.id);
    if (count > group.maxSelections) return invalid('maximum', group.id);
  }
  return { valid: true, priceMinor, selections };
}

export function posSelectionsFromLegacy(ids: readonly string[]): PosModifierSelection[] {
  return ids.map(choiceId => ({ choiceId, quantity: 1 }));
}

export type PosModifierSnapshot = { id: string; name: string; priceMinor: number; quantity: number; groupId?: string; groupName?: string };
export function parsePosModifierSnapshot(input: unknown): PosModifierSnapshot[] | null {
  let value: unknown=input;
  if(typeof input==='string'){try{value=JSON.parse(input);}catch{return null;}}
  if(!Array.isArray(value)||value.length>3000)return null;
  const result:PosModifierSnapshot[]=[];
  for(const item of value){
    if(!row(item)||!label(item.id)||!label(item.name)||!integer(item.priceMinor,0,Number.MAX_SAFE_INTEGER)||!integer(item.quantity??1,1,99)||(item.groupId!==undefined&&!label(item.groupId))||(item.groupName!==undefined&&!label(item.groupName)))return null;
    result.push({id:item.id,name:item.name,priceMinor:item.priceMinor,quantity:Number(item.quantity??1),...(typeof item.groupId==='string'?{groupId:item.groupId}:{}),...(typeof item.groupName==='string'?{groupName:item.groupName}:{})});
  }
  return result;
}
export function posOptionSummary(input:unknown):string {
  return parsePosModifierSnapshot(input)?.map(choice=>`${choice.groupName?choice.groupName+': ':''}${choice.name}${choice.quantity>1?' × '+choice.quantity:''}`).join(', ')??'';
}

export const posMenuDays=['mon','tue','wed','thu','fri','sat','sun'] as const;
export type PosMenuDay=typeof posMenuDays[number];
export type PosMenuSchedule={availableFromLocal?:string;availableUntilLocal?:string;daysOfWeek?:PosMenuDay[];profileId?:string;demoDefault?:boolean;provenance?:string;disabled?:boolean};
export function parsePosMenuSchedule(input:unknown,allowProfile=true):PosMenuSchedule|null{
 let value:unknown=input;if(typeof value==='string'){try{value=JSON.parse(value);}catch{return null;}}
 if(!row(value)||Object.keys(value).some(key=>!['availableFromLocal','availableUntilLocal','daysOfWeek','profileId','demoDefault','provenance','disabled'].includes(key)))return null;
 const time=(v:unknown)=>typeof v==='string'&&/^(?:[01]\d|2[0-3]):[0-5]\d$/.test(v);
 for(const key of ['availableFromLocal','availableUntilLocal'])if(value[key]!==undefined&&value[key]!==null&&!time(value[key]))return null;
 if(value.availableFromLocal&&value.availableFromLocal===value.availableUntilLocal)return null;
 if(value.daysOfWeek!==undefined&&value.daysOfWeek!==null&&(!Array.isArray(value.daysOfWeek)||value.daysOfWeek.length<1||value.daysOfWeek.length>7||new Set(value.daysOfWeek).size!==value.daysOfWeek.length||value.daysOfWeek.some(day=>!posMenuDays.includes(day))))return null;
 if(value.profileId!==undefined&&value.profileId!==null&&(!allowProfile||typeof value.profileId!=='string'||! /^[A-Za-z0-9_-]{1,80}$/.test(value.profileId)))return null;
 for(const key of ['demoDefault','disabled'])if(value[key]!==undefined&&typeof value[key]!=='boolean')return null;
 if(value.provenance!==undefined&&value.provenance!==null&&(!label(value.provenance,500)||!value.provenance.trim()))return null;
 if(value.demoDefault===true&&!label(value.provenance,500))return null;
 return value as PosMenuSchedule;
}
export function parsePosMenuProfiles(input:unknown):Record<string,PosMenuSchedule>|null{
 let value:unknown=input;if(typeof value==='string'){try{value=JSON.parse(value);}catch{return null;}}
 if(!row(value)||Object.keys(value).length>20||JSON.stringify(value).length>32768)return null;
 const result:Record<string,PosMenuSchedule>={};for(const [id,schedule] of Object.entries(value)){if(!/^[A-Za-z0-9_-]{1,80}$/.test(id))return null;const rule=parsePosMenuSchedule(schedule,false);if(!rule)return null;result[id]=rule;}return result;
}
export function posPriceMinor(value:string):number|null{
 if(!/^\d+(?:\.\d{1,2})?$/.test(value))return null;
 const [whole,fraction='']=value.split('.'),minor=BigInt(whole!)*100n+BigInt(fraction.padEnd(2,'0'));
 return minor<=BigInt(Number.MAX_SAFE_INTEGER)?Number(minor):null;
}

export type PosCatalogueSettingsView={companyId:string;userId:string;currency:string;timezone:string;settingsVersion:number;products:Record<string,string|number|boolean|null>[];registers:Record<string,string|number|boolean|null>[]};
export function parsePosCatalogueSettings(input:unknown,companyId:string):PosCatalogueSettingsView|null{
 if(!row(input)||input.companyId!==companyId||!label(input.userId)||typeof input.currency!=='string'||! /^[A-Z]{3}$/.test(input.currency)||!label(input.timezone,100)||!integer(input.settingsVersion,1,Number.MAX_SAFE_INTEGER))return null;
 const rows=(value:unknown):value is PosCatalogueSettingsView['products']=>Array.isArray(value)&&value.length<=1000&&value.every(item=>row(item)&&Object.values(item).every(v=>v===null||typeof v==='string'||typeof v==='boolean'||typeof v==='number'&&Number.isSafeInteger(v)));
 if(!rows(input.products)||!rows(input.registers)||input.products.some(product=>product.company_id!==companyId||!label(product.id)||!integer(product.price_minor,0,Number.MAX_SAFE_INTEGER)||!integer(product.version,1,Number.MAX_SAFE_INTEGER)||!integer(product.catalog_version,0,Number.MAX_SAFE_INTEGER)||typeof product.schedule_json!=='string'||!parsePosMenuSchedule(product.schedule_json))||input.registers.some(register=>register.company_id!==companyId||!label(register.id)))return null;
 return input as PosCatalogueSettingsView;
}

export type PosServiceChargeView={label:string;guestCount:number;baseMinor:number;subtotalMinor:number;taxMinor:number;totalMinor:number;policy:Record<string,unknown>};
/** Scalar PosRow wire parity: money is parsed from the native charge snapshot;
 * the browser never calculates a gratuity or supplies its own account. */
export function parsePosServiceCharge(input:unknown):PosServiceChargeView|null{
 let value:unknown=input;if(typeof input==='string'){try{value=JSON.parse(input);}catch{return null;}}
 if(!row(value)||!label(value.label)||!integer(value.guestCount,0,100)||!['baseMinor','subtotalMinor','taxMinor','totalMinor'].every(key=>integer(value[key],0,Number.MAX_SAFE_INTEGER))||Number(value.subtotalMinor)+Number(value.taxMinor)!==value.totalMinor||!row(value.policy)||'revenueAccountId' in value.policy)return null;
 return value as PosServiceChargeView;
}
