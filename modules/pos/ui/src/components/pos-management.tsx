"use client";
import { canonicalUiHref } from "@erpx/work-projection-ui/lib/destination-registry";
import {FormDrawer} from "@erpx/platform-ui/components/dialog";
import {parsePosOptions,parsePosMenuSchedule,parsePosMenuProfiles,posMenuDays,posPriceMinor,type PosMenuSchedule,parsePosCatalogueSettings,type PosCatalogueSettingsView} from "../lib/pos-options";
import { FormDisclosure } from "@erpx/platform-ui/components/form-disclosure";
import { ActionLink as UiActionLink } from "@erpx/platform-ui/components/foundation";
import { Button as UiButton, Field, Select, TextInput, TextArea } from "@erpx/platform-ui/components/foundation";
import { FeatureWidget as FeatureWidgetBase } from "@erpx/platform-shared-ui/components/features/feature-page";
import { accountKeys, type PosAccounts } from "@erpx/pos-server/public/rules/pos";
import { posCommerceAccountDefaults, posGeneratedAccountSpecs } from "@erpx/pos-ui/lib/pos-bootstrap";
import { workFetch } from "@erpx/work-projection-ui/lib/work-fetch";
import type { PosWorkspace } from "@erpx/pos-server/public/pos";
import type {PosRow} from '@erpx/pos-server/public/pos-core';
import Link from "@erpx/platform-workplace/components/workspace-link";
import { useCallback, useEffect, useRef, useState, type ComponentProps, type FormEvent, type ReactNode } from "react";
import styles from "@erpx/pos-ui/components/pos.module.css";
import { useFrontLanguage } from "@erpx/platform-front/components/front-language";
import { frontText } from "@erpx/platform-shared-ui/lib/front-language";
type Row = PosRow;

const s = (r: Row, k: string) => String(r[k] ?? "");

const n = (r: Row, k: string) => Number(r[k] ?? 0);

const fields = (e: FormEvent<HTMLFormElement>) => {
  e.preventDefault();
  return new FormData(e.currentTarget);
};

const text = (f: FormData, k: string) => String(f.get(k) ?? "");

const labels: Record<string, string> = {
  open: "Open",
  held: "Held",
  payment_pending: "Payment pending",
  completed: "Succeeded",
  cancelled: "Cancelled",
  merged: "Merged",
  draft: "Not sent",
  queued: "Kitchen pending",
  preparing: "In progress",
  ready: "Ready",
  delivered: "Delivered",
  requested: "Pending",
  pending: "Awaiting result",
  succeeded: "Succeeded",
  failed: "Failed",
  exception: "Needs review",
  closed: "Cash session closed",
  reviewed: "Reviewed",
  approved: "Approved",
  rejected: "Rejected",
  processing: "Refunding",
  onboarding: "Onboarding",
  unconfigured: "Not configured",
  active: "Active",
  inactive: "Inactive",
  cash: "Cash",
  transfer: "Bank transfer",
  edc: "External EDC",
  stripe_card: "Stripe card",
  stripe_promptpay: "PromptPay / Stripe",
};

const kitchenLabels: Record<string, [string, string]> = {
  draft: ["ยังไม่ส่งครัว", "Not sent"],
  queued: ["รอครัวรับงาน", "Kitchen pending"],
  preparing: ["กำลังทำ", "In progress"],
  ready: ["พร้อมเสิร์ฟ", "Ready to serve"],
  delivered: ["ส่งมอบแล้ว", "Delivered"],
  cancelled: ["ยกเลิกแล้ว", "Cancelled"],
};

function Tag({ value, kitchen = false }: { value: string; kitchen?: boolean }) {
  const language = useFrontLanguage();
  return (
    <span className={styles.tag}>
      {kitchen && kitchenLabels[value]
        ? kitchenLabels[value][language === "th" ? 0 : 1]
        : frontText(labels[value] ?? value, language)}
    </span>
  );
}

function FeatureWidget(props: ComponentProps<typeof FeatureWidgetBase>) {
  const language = useFrontLanguage();
  return <FeatureWidgetBase {...props} title={frontText(props.title, language)} />;
}

function Button({
  children,
  onClick,
  disabled,
  secondary = false,
  type = "button",
}: {
  children: ReactNode;
  onClick?: () => void;
  disabled?: boolean;
  secondary?: boolean;
  type?: "button" | "submit";
}) {
  const language = useFrontLanguage();
  return (
    <UiButton
      variant="secondary"
      type={type}
      clientManaged={type === "submit"}
      onClick={onClick}
      disabled={disabled}
      className={`${styles.button} ${secondary ? styles.secondary : ""}`}
    >
      {typeof children === "string" ? frontText(children, language) : children}
    </UiButton>
  );
}

type Send = (
  op: string,
  input: unknown,
  select?: boolean,
) => Promise<Record<string, unknown> | undefined>;

function CatalogImageUpload({
  product,
  api,
  refresh,
}: {
  product: Row;
  api: string;
  refresh: () => Promise<void>;
}) {
  const [busy, setBusy] = useState(false),
    [error, setError] = useState(""),
    [notice, setNotice] = useState(""),
    [retry, setRetry] = useState(false);
  const pending = useRef<{ file: File; key: string; version: number } | null>(null);
  async function upload(e: FormEvent<HTMLFormElement>) {
    const f = fields(e),
      file = pending.current?.file ?? f.get("image");
    if (!(file instanceof File) || !file.size) return;
    if (file.size > 10 * 1024 * 1024) {
      setError("ใช้ไฟล์ PNG, JPEG หรือ WebP ไม่เกิน 10 MB");
      return;
    }
    const command = pending.current ?? {
      file,
      key: crypto.randomUUID(),
      version: n(product, "catalog_version"),
    };
    pending.current = command;
    setBusy(true);
    setError("");
    setNotice("");
    try {
      const r = await workFetch(`${api}/images/upload`, {
        method: "POST",
        headers: {
          "Content-Type": command.file.type,
          "Idempotency-Key": command.key,
          "x-pos-product": s(product, "id"),
          "x-pos-catalog-version": String(command.version),
        },
        body: command.file,
      });
      const body = await r.json();
      if (!r.ok) {
        if (r.status < 500) pending.current = null;
        throw new Error(body.error?.message ?? "Upload failed");
      }
      pending.current = null;
      setNotice("บันทึกรูปสินค้าและ thumbnail แล้ว");
      await refresh();
    } catch (e) {
      setError(e instanceof Error ? e.message : "Upload failed");
    } finally {
      setBusy(false);
      setRetry(!!pending.current);
    }
  }
  return (
    <form className={styles.form} onSubmit={(e) => void upload(e)}>
      <Field>
        รูปสินค้า / Product image
        <TextInput
          name="image"
          type="file"
          accept="image/png,image/jpeg,image/webp"
          required={!retry}
          disabled={busy || retry}
        />
      </Field>
      {error && <p role="alert">{error}</p>}
      {notice && <p role="status">{notice}</p>}
      <Button type="submit" disabled={busy}>
        {retry ? "ตรวจผล upload เดิม / Retry upload" : "บันทึกรูปสินค้า / Save image"}
      </Button>
    </form>
  );
}

function Ingredients({
  products,
  value,
  onChange,
}: {
  products: Row[];
  value: Array<{
    productId: string;
    quantityMilli: number;
    unitLabel?: string;
    conversionMicros?: number;
  }>;
  onChange: (
    v: Array<{
      productId: string;
      quantityMilli: number;
      unitLabel?: string;
      conversionMicros?: number;
    }>,
  ) => void;
}) {
  return (
    <div className={styles.ingredients}>
      {value.map((v, i) => (
        <div key={i}>
          <Select
            aria-label={`Ingredient ${i + 1}`}
            value={v.productId}
            onChange={(e) =>
              onChange(value.map((p, j) => (j === i ? { ...p, productId: e.target.value } : p)))
            }
          >
            <option value="">Select ingredient</option>
            {products.map((p) => (
              <option key={s(p, "id")} value={s(p, "id")}>
                {s(p, "name")} ({s(p, "unit")})
              </option>
            ))}
          </Select>
          <TextInput
            aria-label={`Ingredient quantity ${i + 1}`}
            type="number"
            min="0.001"
            step="0.001"
            value={v.quantityMilli / 1000}
            onChange={(e) =>
              onChange(
                value.map((p, j) =>
                  j === i ? { ...p, quantityMilli: Math.round(Number(e.target.value) * 1000) } : p,
                ),
              )
            }
          />
          <TextInput
            aria-label={`Ingredient unit ${i + 1}`}
            placeholder="Entered unit"
            value={v.unitLabel ?? ""}
            onChange={(e) =>
              onChange(value.map((p, j) => (j === i ? { ...p, unitLabel: e.target.value } : p)))
            }
          />
          <Field>
            1 unit = base unit
            <TextInput
              aria-label={`Conversion rate ${i + 1}`}
              type="number"
              min="0.000001"
              step="0.000001"
              value={(v.conversionMicros ?? 1000000) / 1000000}
              onChange={(e) =>
                onChange(
                  value.map((p, j) =>
                    j === i
                      ? { ...p, conversionMicros: Math.round(Number(e.target.value) * 1000000) }
                      : p,
                  ),
                )
              }
            />
          </Field>
          <Button secondary onClick={() => onChange(value.filter((_, j) => i !== j))}>
            Remove
          </Button>
        </div>
      ))}
      <Button
        secondary
        onClick={() => onChange([...value, { productId: "", quantityMilli: 1000 }])}
      >
        Add ingredient
      </Button>
    </div>
  );
}

type MenuOptionIngredient={productId:string;quantityMilli:number;unitLabel?:string;conversionMicros?:number};
type MenuOptionChoice={id:string;name:string;priceMinor:number;maximumQuantity?:number;ingredients:MenuOptionIngredient[];substitution?:boolean;replacesProductIds?:string[]};
type MenuOptionGroup={id:string;name:string;minSelections:number;maxSelections:number;choices:MenuOptionChoice[]};
function SubstitutionChoiceFields({entry,onChange,base,products,enabled,busy}:{entry:MenuOptionChoice;onChange(patch:Partial<MenuOptionChoice>):void;base:MenuOptionIngredient[];products:Row[];enabled:boolean;busy:boolean}){
 return <div>
  <Field><input type="checkbox" checked={entry.substitution===true} disabled={busy||!enabled} onChange={event=>onChange(event.target.checked?{substitution:true,maximumQuantity:1,priceMinor:0,replacesProductIds:[]}:{substitution:false,replacesProductIds:[]})}/> Ingredient substitution at the approved Company price captured on this bill</Field>
  {entry.substitution&&<><p>Choose base ingredients removed from the recipe. The replacement ingredients below are consumed instead. Each substitution can be selected once.</p>{base.map(part=><Field key={part.productId}><input type="checkbox" checked={entry.replacesProductIds?.includes(part.productId)??false} disabled={busy||!enabled} onChange={event=>onChange({replacesProductIds:event.target.checked?[...(entry.replacesProductIds??[]),part.productId]:(entry.replacesProductIds??[]).filter(id=>id!==part.productId)})}/>{s(products.find(p=>p.id===part.productId)??{},'name')||part.productId}</Field>)}{(!entry.replacesProductIds?.length||!entry.ingredients.length)&&<p role="status">Select at least one base ingredient and add its real replacement ingredient before saving.</p>}</>}
 </div>;
}
function GroupedOptionsEditor({value,onChange,products,recipe,busy,base,substitutionsAllowed}:{value:MenuOptionGroup[];onChange(value:MenuOptionGroup[]):void;products:Row[];recipe:boolean;busy:boolean;base:MenuOptionIngredient[];substitutionsAllowed:boolean}) {
  const change=(index:number,patch:Partial<MenuOptionGroup>)=>onChange(value.map((group,i)=>i===index?{...group,...patch}:group));
  const choice=(index:number,item:number,patch:Partial<MenuOptionChoice>)=>change(index,{choices:value[index]!.choices.map((entry,i)=>i===item?{...entry,...patch}:entry)});
  return <div>{value.map((group,index)=><fieldset key={group.id} className={styles.panel}>
    <legend>Option group {index+1}</legend>
    <Field>Group name<TextInput value={group.name} maxLength={100} required onChange={event=>change(index,{name:event.target.value})}/></Field>
    <Field>Minimum selections<TextInput type="number" min="0" max="99" step="1" value={group.minSelections} required onChange={event=>change(index,{minSelections:Number(event.target.value)})}/></Field>
    <Field>Maximum selections<TextInput type="number" min={group.minSelections} max="99" step="1" value={group.maxSelections} required onChange={event=>change(index,{maxSelections:Number(event.target.value)})}/></Field>
    <p className={styles.muted}>Limits count the total portions chosen in this group.</p>
    {group.choices.map((entry,item)=><div key={entry.id} className={styles.panel}>
      <Field>Choice name<TextInput value={entry.name} maxLength={100} required onChange={event=>choice(index,item,{name:event.target.value})}/></Field>
      {entry.substitution?<p>The approved Company substitution price is captured when a new bill opens.</p>:<Field>Additional price<TextInput type="number" min="0" step="0.01" value={entry.priceMinor/100} required onChange={event=>choice(index,item,{priceMinor:Math.round(Number(event.target.value)*100)})}/></Field>}
      <Field>Maximum portions of this choice<TextInput type="number" min="1" max="99" step="1" value={entry.maximumQuantity??1} disabled={entry.substitution===true} required onChange={event=>choice(index,item,{maximumQuantity:Number(event.target.value)})}/></Field>
      {recipe&&<SubstitutionChoiceFields entry={entry} onChange={patch=>choice(index,item,patch)} base={base} products={products} enabled={substitutionsAllowed} busy={busy}/>}
      {(recipe||entry.ingredients.length>0)&&<>
        {!recipe&&<p role="status">Ingredient choices require a recipe item. Remove their ingredients or choose Recipe before saving.</p>}
        <Ingredients products={products} value={entry.ingredients} onChange={ingredients=>choice(index,item,{ingredients})}/>
      </>}
      <Button secondary disabled={busy} onClick={()=>change(index,{choices:group.choices.filter((_,i)=>i!==item)})}>Remove choice</Button>
    </div>)}
    <Button secondary disabled={busy||group.choices.length>=100} onClick={()=>change(index,{choices:[...group.choices,{id:crypto.randomUUID(),name:'',priceMinor:0,maximumQuantity:1,ingredients:[]}]})}>Add choice</Button>
    <Button secondary disabled={busy} onClick={()=>onChange(value.filter((_,i)=>i!==index))}>Remove group</Button>
  </fieldset>)}
    <Button secondary disabled={busy||value.length>=30} onClick={()=>onChange([...value,{id:crypto.randomUUID(),name:'',minSelections:1,maxSelections:1,choices:[]}])}>Add option group</Button>
  </div>;
}

export function Catalog({
  data,
  busy,
  send,
  allowRecipes,
  api,
  refresh,
}: {
  data: Pick<PosWorkspace,"products"|"registers"|"currency">;
  busy: boolean;
  send: Send;
  allowRecipes: boolean;
  api: string;
  refresh: () => Promise<void>;
}) {
  const [selectedProduct,setSelectedProduct]=useState<Row|null>(null),selectedRef=useRef<Row|null>(null),editVersion=useRef(0);
  const [productId, setProductId] = useState(""),
    [catalogKind, setCatalogKind] = useState("stock"),
    [recipe, setRecipe] = useState<
      Array<{
        productId: string;
        quantityMilli: number;
        unitLabel?: string;
        conversionMicros?: number;
      }>
    >([]),
    [modifiers,setModifiers]=useState<MenuOptionChoice[]>([]),
    [optionGroups,setOptionGroups]=useState<MenuOptionGroup[]|null>(null),
    [substitutionsAllowed,setSubstitutionsAllowed]=useState(false),
    [optionError,setOptionError]=useState(''),[schedule,setSchedule]=useState<PosMenuSchedule>({}),[scheduleError,setScheduleError]=useState(''),[price,setPrice]=useState('');
  const product = selectedProduct;
  const latestProduct=data.products.find(p=>p.id===productId),stale=Boolean(product&&latestProduct&&latestProduct.catalog_version!==product.catalog_version);
  const choices=optionGroups?.flatMap(group=>group.choices)??modifiers;
  const substitutionsValid=choices.every(choice=>!choice.substitution||(catalogKind==='recipe'&&choice.maximumQuantity===1&&choice.ingredients.length>0&&Boolean(choice.replacesProductIds?.length)&&choice.replacesProductIds?.every(id=>recipe.some(part=>part.productId===id))));
  const optionsValid=parsePosOptions(optionGroups===null?modifiers:{version:2,groups:optionGroups})!==null&&substitutionsValid;
  return (
    <FeatureWidget
      id="pos-products-menus-recipes"
      title={allowRecipes ? "Products, menus & recipes" : "Product scan details"}
      className={styles.panel}
    >
      <div className={styles.fields}>
        <Field>
          Product
          <Select
            value={productId}
            onChange={(e) => {
              const p = data.products.find((p) => p.id === e.target.value);
              setProductId(e.target.value);setSelectedProduct(p??null);selectedRef.current=p??null;editVersion.current++;
              setCatalogKind(s(p ?? {}, "kind") || "stock");
              setRecipe(JSON.parse(s(p ?? {}, "recipe_json") || "[]"));
              setOptionError('');setPrice((n(p??{},'price_minor')/100).toFixed(2));const loadedSchedule=parsePosMenuSchedule(s(p??{},'schedule_json')||'{}');setSchedule(loadedSchedule??{});setScheduleError(loadedSchedule?'':'This schedule could not be loaded. Reload before saving.');
              try {
                const raw:unknown=JSON.parse(s(p??{},"modifiers_json")||"[]");
                setSubstitutionsAllowed(Boolean(raw&&!Array.isArray(raw)&&typeof raw==='object'&&(raw as {substitutionsAllowed?:unknown}).substitutionsAllowed===true));
                if(!parsePosOptions(raw))throw Error('invalid options');
                const normalize=(choice:MenuOptionChoice)=>({...choice,ingredients:choice.ingredients??[]});
                if(Array.isArray(raw)){setModifiers((raw as MenuOptionChoice[]).map(normalize));setOptionGroups(null);}
                else {const grouped=raw as {version:2;groups:MenuOptionGroup[]};setModifiers([]);setOptionGroups(grouped.groups.map(group=>({...group,choices:group.choices.map(normalize)})));}
              } catch {setOptionError('These menu options could not be loaded. Reload before saving.');setModifiers([]);setOptionGroups(null);}
            }}
          >
            <option value="">Select product</option>
            {data.products.map((p) => (
              <option key={s(p, "id")} value={s(p, "id")}>
                {s(p, "name")}
              </option>
            ))}
          </Select>
        </Field>
      </div>
      {product?.kind === "recipe" && !allowRecipes ? (
        <p className={styles.muted}>
          Recipe details are available after a restaurant register is added.
        </p>
      ) : (
        product && (
          <FormDrawer appearance="standard" open title={s(product,"name")} onClose={()=>{setProductId('');setSelectedProduct(null);selectedRef.current=null;}} dismissDisabled={busy}>
          <form
            key={`${productId}:${product.catalog_version}`}
            className={`${styles.fields} ${styles.spaced}`}
            onChangeCapture={()=>{editVersion.current++;}}
            onSubmit={(e) => {
              const f = fields(e);
              const submittedEditVersion=editVersion.current;
              void send("catalog.save", {
                productId,
                ...(typeof product.schedule_json==='string'?{schedule}:{}),
                ...(posPriceMinor(price)!==n(product,'price_minor')?{priceMinor:posPriceMinor(price),expectedProductVersion:n(product,'version')}:{}),
                barcode: text(f, "barcode"),
                category: text(f, "category"),
                kind: text(f, "kind"),
                station: allowRecipes ? text(f, "station") : "Kitchen",
                taxInclusive: f.get("taxInclusive") === "on",
                enabled: f.get("enabled") === "on",
                registerIds: f.getAll("register").map(String),
                recipe,
                modifiers:optionGroups===null?modifiers:{version:2,groups:optionGroups,...(substitutionsAllowed?{substitutionsAllowed:true}:{})},
                expectedVersion: product.catalog_version,
              }).then(receipt=>{if(receipt&&selectedRef.current===product&&editVersion.current===submittedEditVersion){setProductId('');setSelectedProduct(null);selectedRef.current=null;}});
            }}
          >
            <Field orientation="inline" className={styles.check}>
              <TextInput name="enabled" type="checkbox" defaultChecked={Boolean(product.enabled)} />
              เปิดขายใน POS / Enabled for sale
            </Field>
            <Field>Base price ({data.currency})<TextInput type="number" min="0" step="0.01" value={price} required onChange={e=>setPrice(e.target.value)}/></Field>
            <MenuScheduleFields value={schedule} onChange={setSchedule} busy={busy}/>
            {scheduleError&&<p role="alert">{scheduleError}</p>}
            {stale&&<p role="alert">The saved menu changed. Your draft is retained. Close and reopen this menu to review the current version before saving.</p>}
            {!parsePosMenuSchedule(schedule)&&<p role="alert">Review the menu schedule and demo source note.</p>}
            <fieldset>
              <legend>จุดขายที่เปิดขาย / Register catalog</legend>
              {data.registers.map((r) => (
                <Field orientation="inline" key={s(r, "id")} className={styles.check}>
                  <TextInput
                    type="checkbox"
                    name="register"
                    value={s(r, "id")}
                    defaultChecked={JSON.parse(s(product, "register_ids_json") || "[]").includes(
                      r.id,
                    )}
                  />
                  {s(r, "name")}
                </Field>
              ))}
            </fieldset>
            <Field>
              Barcode
              <TextInput name="barcode" defaultValue={s(product, "barcode")} />
            </Field>
            <Field>
              Category
              <TextInput name="category" defaultValue={s(product, "category")} />
            </Field>
            <Field>
              Type
              <Select
                name="kind"
                value={catalogKind}
                onChange={(event) => setCatalogKind(event.target.value)}
              >
                <option value="stock">Stock item</option>
                {allowRecipes && <option value="recipe">Recipe item</option>}
                <option value="service">Service</option>
              </Select>
            </Field>
            {allowRecipes && catalogKind === "recipe" ? (
              <Field>
                Kitchen station
                <TextInput name="station" defaultValue={s(product, "station")} required />
              </Field>
            ) : (
              <TextInput type="hidden" name="station" value={s(product, "station") || "Kitchen"} />
            )}
            <Field orientation="inline" className={styles.check}>
              <TextInput
                name="taxInclusive"
                type="checkbox"
                defaultChecked={Boolean(product.tax_inclusive)}
              />
              Product price includes tax
            </Field>
            {allowRecipes && (
              <>
                {catalogKind === "recipe" && (
                  <div>
                    <strong>Ingredients per menu unit</strong>
                    <p className={styles.muted}>Base-unit quantity, e.g. 0.2 kg = 200 g</p>
                    <Ingredients products={data.products} value={recipe} onChange={setRecipe} />
                  </div>
                )}
                <div>
                  <strong>{catalogKind === "recipe" ? "Menu modifiers" : "Product options"}</strong>
                  {optionError&&<p role="alert">{optionError}</p>}
                  {optionGroups!==null&&catalogKind==='recipe'&&<Field><input type="checkbox" checked={substitutionsAllowed} disabled={busy} onChange={event=>setSubstitutionsAllowed(event.target.checked)}/> This menu explicitly permits configured ingredient substitutions</Field>}
                  {optionGroups!==null&&<GroupedOptionsEditor value={optionGroups} onChange={setOptionGroups} products={data.products} recipe={catalogKind==='recipe'} busy={busy} base={recipe} substitutionsAllowed={substitutionsAllowed}/>}
                  {optionGroups===null&&modifiers.map((m, i) => (
                    <div key={m.id} className={styles.panel}>
                      <Field>
                        Name
                        <TextInput
                          value={m.name}
                          onChange={(e) =>
                            setModifiers(
                              modifiers.map((v, j) =>
                                j === i ? { ...v, name: e.target.value } : v,
                              ),
                            )
                          }
                        />
                      </Field>
                      <Field>
                        Additional price
                        <TextInput
                          type="number"
                          min="0"
                          step="0.01"
                          value={m.priceMinor / 100}
                          onChange={(e) =>
                            setModifiers(
                              modifiers.map((v, j) =>
                                j === i
                                  ? { ...v, priceMinor: Math.round(Number(e.target.value) * 100) }
                                  : v,
                              ),
                            )
                          }
                        />
                      </Field>
                      {(catalogKind === "recipe" || m.ingredients.length > 0) && (
                        <>
                          {catalogKind !== "recipe" && (
                            <p className={styles.muted}>
                              Ingredient options require a recipe item. Remove ingredients or choose
                              Recipe item before saving.
                            </p>
                          )}
                          <Ingredients
                            products={data.products}
                            value={m.ingredients}
                            onChange={(ingredients) =>
                              setModifiers(
                                modifiers.map((v, j) => (j === i ? { ...v, ingredients } : v)),
                              )
                            }
                          />
                        </>
                      )}
                      <Button
                        secondary
                        onClick={() => setModifiers(modifiers.filter((_, j) => j !== i))}
                      >
                        Remove modifier
                      </Button>
                    </div>
                  ))}
                  {optionGroups===null&&<Button
                    secondary
                    onClick={() =>
                      setModifiers([
                        ...modifiers,
                        { id: crypto.randomUUID(), name: "", priceMinor: 0, ingredients: [] },
                      ])
                    }
                  >
                    Add modifier
                  </Button>}
                  {optionGroups===null&&<Button secondary disabled={busy||!!optionError} onClick={()=>setOptionGroups([{id:crypto.randomUUID(),name:'Options',minSelections:0,maxSelections:Math.min(99,Math.max(1,modifiers.reduce((sum,choice)=>sum+(choice.maximumQuantity??1),0))),choices:modifiers}])}>Organize choices into groups</Button>}
                </div>
              </>
            )}
            {!substitutionsValid&&<p role="status">Review substitution eligibility, the removed base ingredients and their replacement ingredients. Substitutions must allow one portion.</p>}
            {!optionsValid&&<p role="status">Give every choice a name and valid price, and add enough choices to satisfy each group limit.</p>}
            <Button type="submit" disabled={busy||stale||!!optionError||!optionsValid||!!scheduleError||!parsePosMenuSchedule(schedule)||posPriceMinor(price)===null||(posPriceMinor(price)!==n(product,'price_minor')&&n(product,'version')<1)}>
              Save POS product
            </Button>
          </form>
          </FormDrawer>
        )
      )}
      {product && n(product, "catalog_version") > 0 && (
        <CatalogImageUpload key={productId} product={product} api={api} refresh={refresh} />
      )}
    </FeatureWidget>
  );
}

function RetailSetup({
  data,
  base,
  busy,
  send,
}: {
  data: PosWorkspace;
  base: string;
  busy: boolean;
  send: Send;
}) {
  const [mode, setMode] = useState<"retail" | "restaurant">("retail"),
    [registerName, setRegisterName] = useState("");
  const activeRetailRegisters = data.registers.filter(
    (row) => s(row, "mode") === mode && Boolean(row.active),
  );
  const existingRetailRegisters = data.registers.filter((row) => s(row, "mode") === mode);
  const [registerId, setRegisterId] = useState(
      activeRetailRegisters.length === 1 ? s(activeRetailRegisters[0], "id") : "",
    ),
    [warehouseId, setWarehouseId] = useState(""),
    [bankAccountId, setBankAccountId] = useState("");
  const commerce = data.commerce,
    chartId = s(commerce ?? {}, "chart_id"),
    currency = s(commerce ?? {}, "currency");
  const chart = data.charts.find((row) => s(row, "id") === chartId);
  const warehouses = data.warehouses;
  const selectedRegister = activeRetailRegisters.find((row) => s(row, "id") === registerId);
  const selectedWarehouse = selectedRegister
    ? warehouses.find((row) => s(row, "id") === s(selectedRegister, "warehouse_id"))
    : (warehouses.find((row) => s(row, "id") === warehouseId) ??
      (warehouses.length === 1 ? warehouses[0] : undefined));
  const bankAccounts = data.bankAccounts.filter(
    (row) =>
      s(row, "chart_id") === chartId && (!s(row, "currency") || s(row, "currency") === currency),
  );
  const commerceAccounts = posCommerceAccountDefaults.map((source) => {
    const accountId = s(commerce ?? {}, source.field);
    const account = data.accounts.find(
      (row) =>
        s(row, "id") === accountId &&
        s(row, "chart_id") === chartId &&
        s(row, "category") === source.category &&
        (!s(row, "currency") || s(row, "currency") === currency),
    );
    return { source, account };
  });
  const issues: string[] = [];
  if (!commerce) issues.push("Set up Commerce and Finance before creating POS settings.");
  else {
    if (!chart || s(chart, "status") !== "active")
      issues.push("Select an active chart of accounts in Commerce and Finance.");
    if (chart && s(chart, "base_currency") !== currency)
      issues.push(
        `Commerce uses ${currency}, but the chart base currency is ${s(chart, "base_currency")}. Align them in Finance before continuing.`,
      );
    if (commerceAccounts.some((item) => !item.account))
      issues.push(
        "One or more Commerce accounts are unavailable or use a different currency. Review Commerce and Finance settings.",
      );
    if (!activeRetailRegisters.length && existingRetailRegisters.length)
      issues.push(
        "The existing retail register is inactive. Add an active retail register in Advanced POS settings before setup; the inactive register will remain unchanged.",
      );
    if (activeRetailRegisters.length > 1 && !selectedRegister)
      issues.push("Choose which active retail register will use the POS settings.");
    if (selectedRegister && !selectedWarehouse)
      issues.push("The chosen retail register must use an active warehouse in its branch.");
    if (!activeRetailRegisters.length && !existingRetailRegisters.length && !warehouses.length)
      issues.push("Add an active warehouse in Commerce before creating a register.");
    if (
      !activeRetailRegisters.length &&
      !existingRetailRegisters.length &&
      warehouses.length > 1 &&
      !warehouses.some((row) => s(row, "id") === warehouseId)
    )
      issues.push("Choose which active warehouse the retail register will use.");
    if (bankAccounts.length > 1 && !bankAccounts.some((row) => s(row, "id") === bankAccountId))
      issues.push("Choose which bank account will receive POS transfer payments.");
  }
  const canBootstrap = Boolean(
    data.permissions["pos.accounting.prepare"] && data.permissions["finance.write"],
  );
  const chosenWarehouse = selectedWarehouse;
  const chosenBank =
    bankAccounts.find((row) => s(row, "id") === bankAccountId) ??
    (bankAccounts.length === 1 ? bankAccounts[0] : undefined);
  const generatedAccounts = posGeneratedAccountSpecs.filter(
    (spec) => spec.key !== "bank" || bankAccounts.length === 0,
  );
  const submit = () =>
    void send("settings.bootstrap", {
      mode,
      ...(registerName.trim() ? { registerName: registerName.trim() } : {}),
      ...(selectedRegister ? { registerId: s(selectedRegister, "id") } : {}),
      ...(!selectedRegister && chosenWarehouse ? { warehouseId: s(chosenWarehouse, "id") } : {}),
      ...(chosenBank ? { bankAccountId: s(chosenBank, "id") } : {}),
    });

  return (
    <section className={styles.setupCard} aria-labelledby="pos-retail-setup-title">
      <div className={styles.setupHeading}>
        <p className={styles.eyebrow}>
          First-time setup · {mode === "restaurant" ? "Restaurant" : "Retail"}
        </p>
        <h2 id="pos-retail-setup-title">
          Set up POS for {mode === "restaurant" ? "a restaurant" : "a retail store"}
        </h2>
        <p>
          POS will reuse your Commerce accounts and add the accounts listed below. You can open a
          cash session after setup.
        </p>
      </div>
      <Field className={styles.setupSelect}>
        Business mode
        <Select
          value={mode}
          onChange={(e) => {
            setMode(e.target.value as "retail" | "restaurant");
            setRegisterId("");
          }}
        >
          <option value="retail">Retail</option>
          <option value="restaurant">Restaurant</option>
        </Select>
      </Field>
      <Field className={styles.setupSelect}>
        New register name
        <TextInput
          value={registerName}
          placeholder={`Main ${mode} register`}
          onChange={(e) => setRegisterName(e.target.value)}
          maxLength={200}
        />
      </Field>
      {!commerce ? (
        <div className={styles.blocker}>
          <strong>Commerce setup is required first.</strong>
          <p>
            POS uses the company chart, currency, accounts, and active warehouse configured in
            Commerce and Finance.
          </p>
          <div className={styles.actions}>
            <UiActionLink variant="primary" className={styles.button} href={`${base}/pos/settings/startup`}>
              Prepare POS accounts and catalogue
            </UiActionLink>
            <UiActionLink variant="secondary" className={styles.button} href={canonicalUiHref(`${base}/commerce`)}>
              Open Commerce setup
            </UiActionLink>
            <UiActionLink
              variant="secondary"
              className={`${styles.button} ${styles.secondary}`}
              href={canonicalUiHref(`${base}/finance/setup`)}
            >
              Open Finance setup
            </UiActionLink>
          </div>
        </div>
      ) : (
        <>
          <dl className={styles.setupSummary}>
            <div>
              <dt>Chart of accounts</dt>
              <dd>
                {s(chart ?? {}, "name") || "Not available"}
                {chart && <> · {s(chart, "base_currency")}</>}
              </dd>
            </div>
            <div>
              <dt>Commerce currency</dt>
              <dd>{currency || "Not configured"}</dd>
            </div>
            <div>
              <dt>{selectedRegister ? "Existing retail register" : "Register warehouse"}</dt>
              <dd>
                {selectedRegister
                  ? `${s(selectedRegister, "name")} · ${s(chosenWarehouse ?? {}, "name") || "Warehouse unavailable"}`
                  : chosenWarehouse
                    ? s(chosenWarehouse, "name")
                    : "Choose an active warehouse"}
              </dd>
            </div>
            <div>
              <dt>POS transfer bank</dt>
              <dd>
                {chosenBank
                  ? `${s(chosenBank, "code")} · ${s(chosenBank, "name")}`
                  : bankAccounts.length
                    ? "Choose a bank account"
                    : "A POS bank account will be created"}
              </dd>
            </div>
          </dl>
          {activeRetailRegisters.length > 1 && (
            <Field className={styles.setupSelect}>
              Retail register to configure
              <Select value={registerId} onChange={(event) => setRegisterId(event.target.value)}>
                <option value="">Choose a retail register</option>
                {activeRetailRegisters.map((row) => (
                  <option key={s(row, "id")} value={s(row, "id")}>
                    {s(row, "name")} · {s(row, "warehouse_name")}
                  </option>
                ))}
              </Select>
            </Field>
          )}
          {!activeRetailRegisters.length &&
            !existingRetailRegisters.length &&
            warehouses.length > 1 && (
              <Field className={styles.setupSelect}>
                Warehouse for the retail register
                <Select
                  value={warehouseId}
                  onChange={(event) => setWarehouseId(event.target.value)}
                >
                  <option value="">Choose a warehouse</option>
                  {warehouses.map((row) => (
                    <option key={s(row, "id")} value={s(row, "id")}>
                      {s(row, "name")}
                    </option>
                  ))}
                </Select>
              </Field>
            )}
          {bankAccounts.length > 1 && (
            <Field className={styles.setupSelect}>
              Bank account for transfer receipts
              <Select
                value={bankAccountId}
                onChange={(event) => setBankAccountId(event.target.value)}
              >
                <option value="">Choose a bank account</option>
                {bankAccounts.map((row) => (
                  <option key={s(row, "id")} value={s(row, "id")}>
                    {s(row, "code")} · {s(row, "name")}
                    {s(row, "currency") ? ` · ${s(row, "currency")}` : ""}
                  </option>
                ))}
              </Select>
            </Field>
          )}
          <div className={styles.accountPlan}>
            <section className={styles.accountGroup} aria-labelledby="pos-commerce-accounts-title">
              <div className={styles.accountGroupHeading}>
                <div>
                  <p className={styles.planKicker}>Reuse from Commerce</p>
                  <h3 id="pos-commerce-accounts-title">Existing accounts</h3>
                </div>
                <span className={styles.planCount}>{commerceAccounts.length} accounts</span>
              </div>
              <ul>
                {commerceAccounts.map(({ source, account }) => (
                  <li key={source.key}>
                    <span>{source.label}</span>
                    <strong>
                      {account ? `${s(account, "code")} · ${s(account, "name")}` : "Unavailable"}
                    </strong>
                  </li>
                ))}
              </ul>
            </section>
            <section className={styles.accountGroup} aria-labelledby="pos-new-accounts-title">
              <div className={styles.accountGroupHeading}>
                <div>
                  <p className={styles.planKicker}>Add to this chart</p>
                  <h3 id="pos-new-accounts-title">POS accounts</h3>
                </div>
                <span className={styles.planCount}>{generatedAccounts.length} accounts</span>
              </div>
              <p className={styles.planNote}>
                If a code is already in use, setup adds a numeric suffix and leaves that account
                unchanged.
              </p>
              <ul>
                {generatedAccounts.map((spec) => (
                  <li key={spec.key}>
                    <span>{spec.name}</span>
                    <strong>
                      {spec.code} · {spec.category}
                      {spec.key === "bank" ? " · bank control" : ""}
                    </strong>
                  </li>
                ))}
              </ul>
            </section>
          </div>
        </>
      )}
      {issues.length > 0 && (
        <div className={styles.blocker} role="alert">
          <strong>Resolve these items before setup</strong>
          <ul>
            {issues.map((issue) => (
              <li key={issue}>{issue}</li>
            ))}
          </ul>
          {commerce && (
            <div className={styles.actions}>
              <UiActionLink
                variant="secondary"
                className={`${styles.button} ${styles.secondary}`}
                href={canonicalUiHref(`${base}/commerce`)}
              >
                Review Commerce
              </UiActionLink>
              <UiActionLink
                variant="secondary"
                className={`${styles.button} ${styles.secondary}`}
                href={canonicalUiHref(`${base}/finance/setup`)}
              >
                Review Finance
              </UiActionLink>
            </div>
          )}
        </div>
      )}
      {!canBootstrap && (
        <p className={styles.muted}>
          A user with both POS configure and Finance write access must run this setup.
        </p>
      )}
      <div className={styles.setupActions}>
        <Button onClick={submit} disabled={busy || issues.length > 0 || !canBootstrap}>
          Set up POS for {mode}
        </Button>
        <span className={styles.muted}>
          {selectedRegister
            ? "Adds POS settings to the existing register without changing it."
            : "Creates POS settings and one register in a single save."}{" "}
          It does not open a cash session.
        </span>
      </div>
    </section>
  );
}

function NativeCatalogueSettings({api,companyId,busy,send}:{api:string;companyId:string;busy:boolean;send:Send}){
 const [source,setSource]=useState<PosCatalogueSettingsView|null>(null),[error,setError]=useState(''),[loading,setLoading]=useState(false),mounted=useRef(false),generation=useRef(0);
 const load=useCallback(async(signal?:AbortSignal)=>{
  const request=++generation.current;setLoading(true);setError('');
  try{const response=await workFetch(`${api}/catalogue-settings`,{signal,cache:'no-store'}),body:unknown=await response.json();if(!response.ok)throw Error('The Company menu catalogue could not be read. Reload to retry.');const parsed=parsePosCatalogueSettings((body as {data?:unknown}).data,companyId);if(!parsed)throw Error('The native menu catalogue does not match this Company.');if(mounted.current&&request===generation.current&&!signal?.aborted)setSource(parsed);}
  catch(cause){if(mounted.current&&request===generation.current&&!signal?.aborted){setSource(null);setError(cause instanceof Error?cause.message:'The menu catalogue is unavailable.');}}
  finally{if(mounted.current&&request===generation.current&&!signal?.aborted)setLoading(false);}
 },[api,companyId]);
 useEffect(()=>{mounted.current=true;const controller=new AbortController();queueMicrotask(()=>{if(!controller.signal.aborted)void load(controller.signal);});return()=>{mounted.current=false;controller.abort();};},[load]);
 const save:Send=async(op,input,select)=>{const receipt=await send(op,input,select);if(receipt&&mounted.current)await load();return receipt;};
 return <section aria-label="Company menu catalogue">{error&&<p role="alert">{error}</p>}{loading&&<p role="status">Loading native menu catalogue…</p>}<Button type="button" disabled={busy||loading} onClick={()=>void load()}>Reload catalogue</Button>
  {source&&(source.products.length?<Catalog data={source} busy={busy||loading} send={save} allowRecipes={source.registers.some(register=>register.mode==='restaurant')} api={api} refresh={()=>load()}/>:<p>No active Company products. Add a product in Commerce before configuring its POS menu.</p>)}
 </section>;
}

function MenuScheduleFields({value,onChange,busy,allowProfile=true}:{value:PosMenuSchedule;onChange(value:PosMenuSchedule):void;busy:boolean;allowProfile?:boolean}){
 const patch=(next:Partial<PosMenuSchedule>)=>onChange({...value,...next});
 return <fieldset disabled={busy}><legend>Menu hours &amp; demo provenance</legend>
  {allowProfile&&<Field>Shared schedule profile<TextInput value={value.profileId??''} placeholder="happy-hour" maxLength={80} onChange={e=>patch({profileId:e.target.value||undefined})}/><span>Shared hours are edited once under Menu hours.</span></Field>}
  <div className={styles.fields}><Field>From (store local time)<TextInput type="time" value={value.availableFromLocal??''} onChange={e=>patch({availableFromLocal:e.target.value||undefined})}/></Field><Field>Until (exclusive)<TextInput type="time" value={value.availableUntilLocal??''} onChange={e=>patch({availableUntilLocal:e.target.value||undefined})}/></Field></div>
  <p className={styles.muted}>Leave both times empty for all day. An end before the start continues into the following day.</p>
  <fieldset><legend>Service weekdays</legend>{posMenuDays.map(day=><Field key={day} orientation="inline"><TextInput type="checkbox" checked={(value.daysOfWeek??posMenuDays).includes(day)} onChange={e=>{const days=value.daysOfWeek??[...posMenuDays];patch({daysOfWeek:e.target.checked?[...days,day]:days.filter(current=>current!==day)});}}/>{day.toUpperCase()}</Field>)}</fieldset>
  <Field orientation="inline"><TextInput type="checkbox" checked={value.disabled??false} onChange={e=>patch({disabled:e.target.checked})}/>Disable this menu schedule</Field>
  <Field orientation="inline"><TextInput type="checkbox" checked={value.demoDefault??false} onChange={e=>patch({demoDefault:e.target.checked})}/>Demo default — pending restaurant confirmation</Field>
  <Field>Source or confirmation note<TextInput value={value.provenance??''} maxLength={500} required={value.demoDefault===true} onChange={e=>patch({provenance:e.target.value||undefined})}/></Field>
 </fieldset>;
}

/** The editor rechecks the full native settings version before saving profiles. */
function MenuScheduleSettings({api,companyId,busy,send}:{api:string;companyId:string;busy:boolean;send:Send}){
 type Snapshot={version:number;timezone:string;profiles:Record<string,PosMenuSchedule>};
 const [snapshot,setSnapshot]=useState<Snapshot|null>(null),[error,setError]=useState(''),[editing,setEditing]=useState(false),[profileId,setProfileId]=useState(''),[originalId,setOriginalId]=useState(''),[rule,setRule]=useState<PosMenuSchedule>({}),[loading,setLoading]=useState(false);
 const mounted=useRef(false),generation=useRef(0);
 const load=useCallback(async(signal?:AbortSignal)=>{
  const request=++generation.current;setLoading(true);setError('');
  try{
   const response=await workFetch(`${api}/backoffice-workspace?tab=settings`,{signal,cache:'no-store'}),body:unknown=await response.json();
   if(!response.ok)throw Error('Menu hours could not be read. Reload the native settings.');
   const value=body as {data?:{companyId?:unknown;settings?:{version?:unknown;timezone?:unknown;catalogue_schedules_json?:unknown}}},settings=value.data?.settings,profiles=parsePosMenuProfiles(settings?.catalogue_schedules_json);
   if(value.data?.companyId!==companyId||!settings||!Number.isSafeInteger(settings.version)||Number(settings.version)<1||typeof settings.timezone!=='string'||!settings.timezone||!profiles)throw Error('The native menu settings do not match this Company.');
   if(mounted.current&&request===generation.current&&!signal?.aborted)setSnapshot({version:Number(settings.version),timezone:settings.timezone,profiles});
  }catch(cause){if(mounted.current&&request===generation.current&&!signal?.aborted){setSnapshot(null);setError(cause instanceof Error?cause.message:'Menu hours are unavailable.');}}
  finally{if(mounted.current&&request===generation.current&&!signal?.aborted)setLoading(false);}
 },[api,companyId]);
 useEffect(()=>{mounted.current=true;const controller=new AbortController();queueMicrotask(()=>{if(!controller.signal.aborted)void load(controller.signal);});return()=>{mounted.current=false;controller.abort();};},[load]);
 const save=async(profiles:Record<string,PosMenuSchedule>)=>{
  if(!snapshot||busy||!parsePosMenuProfiles(profiles))return;
  const result=await send('settings.schedules',{expectedVersion:snapshot.version,profiles});
  if(result&&mounted.current){setEditing(false);await load();}
 };
 const validId=/^[A-Za-z0-9_-]{1,80}$/.test(profileId)&&(originalId===profileId||!snapshot?.profiles[profileId]),validRule=parsePosMenuSchedule(rule,false)!==null;
 return <FeatureWidget title="Menu hours" id="pos-menu-schedules" className={styles.panel}>
  <p>Shared profiles apply to every linked menu. All hours use {snapshot?.timezone??'the Company timezone'}.</p>
  {error&&<p role="alert">{error}</p>}{loading&&<p role="status">Loading native menu settings…</p>}
  {!snapshot&&<Button type="button" disabled={loading||busy} onClick={()=>void load()}>Reload menu hours</Button>}
  {snapshot&&<><Button type="button" disabled={busy||loading||editing} onClick={()=>void load()}>Reload menu hours</Button><ul>{Object.entries(snapshot.profiles).map(([id,schedule])=><li key={id}><strong>{id}</strong> · {schedule.disabled?'Disabled':`${schedule.availableFromLocal??'00:00'}–${schedule.availableUntilLocal??'end of day'}`} {schedule.demoDefault&&<span> · Demo default — pending restaurant confirmation</span>}<Button type="button" disabled={busy||loading} onClick={()=>{setProfileId(id);setOriginalId(id);setRule(schedule);setEditing(true);}}>Edit hours</Button></li>)}</ul><Button type="button" disabled={busy||loading||Object.keys(snapshot.profiles).length>=20} onClick={()=>{setProfileId('');setOriginalId('');setRule({});setEditing(true);}}>Add schedule profile</Button></>}
  {editing&&snapshot&&<FormDrawer appearance="standard" open title="Menu schedule profile" onClose={()=>setEditing(false)} dismissDisabled={busy}><form className={styles.fields} onSubmit={e=>{e.preventDefault();if(validId&&validRule)void save({...snapshot.profiles,[profileId]:rule});}}>
   <Field>Profile ID<TextInput value={profileId} readOnly={Boolean(originalId)} pattern="[A-Za-z0-9_-]{1,80}" maxLength={80} required onChange={e=>setProfileId(e.target.value)}/></Field>
   <MenuScheduleFields value={rule} onChange={setRule} busy={busy} allowProfile={false}/>
   {!validRule&&<p role="alert">Choose at least one weekday, valid hours and a source note for demo defaults.</p>}
   <Button type="submit" disabled={busy||loading||!validId||!validRule}>Save shared menu hours</Button>
   {snapshot.profiles[profileId]&&<Button type="button" disabled={busy||loading} onClick={()=>{const next={...snapshot.profiles};delete next[profileId];void save(next);}}>Remove unused profile</Button>}
  </form></FormDrawer>}
 </FeatureWidget>;
}

export function Settings({
  data,
  base,
  busy,
  send,
  dailyPosRoot,
  storeMode = true,
}: {
  data: PosWorkspace;
  base: string;
  busy: boolean;
  send: Send;
  dailyPosRoot: string;
  storeMode?: boolean;
  refresh: () => Promise<void>;
}) {
  const fallback = data.commerce ?? {},
    stored = data.settings,
    accounts = stored ? (JSON.parse(s(stored, "accounts_json") || "{}") as PosAccounts) : null;
  const savedChartId = accounts?.chartId ?? s(fallback, "chart_id");
  const initialMappings = Object.fromEntries(
    accountKeys.map((key) => [key, accounts?.[key] ?? ""]),
  );
  const [chartId, setChartId] = useState(savedChartId);
  const [mappingValues, setMappingValues] = useState<Record<string, string>>(initialMappings);
  const [accountingOpen, setAccountingOpen] = useState(false),
    [showMappingErrors, setShowMappingErrors] = useState(false);
  const [enabled, setEnabled] = useState(Boolean(stored?.enabled)),
    [discount, setDiscount] = useState(n(stored ?? {}, "cashier_discount_bps") / 100);
  const accountNames: Record<string, string> = {
    cash: "Cash",
    bank: "Bank deposits",
    edc: "EDC clearing",
    stripe: "Stripe clearing",
    receivable: "POS receivables",
    revenue: "Revenue",
    outputTax: "Output tax",
    inventory: "Inventory",
    cogs: "Cost of sales",
    advance: "Advances received",
    wip: "Work in progress",
    waste: "Waste",
    refund: "Customer refunds payable",
    fees: "Fees and losses",
    cashDifference: "Cash variance",
    cashTransfer: "Cash drawer transfers",
    disputes: "Disputes pending",
  };
  const mappingGroups: { title: string; keys: (typeof accountKeys)[number][] }[] = [
    { title: "Payments and clearing", keys: ["cash", "bank", "edc", "stripe", "receivable"] },
    { title: "Sales and liabilities", keys: ["revenue", "outputTax", "advance", "disputes"] },
    { title: "Inventory and fulfilment", keys: ["inventory", "cogs", "wip", "waste"] },
    {
      title: "Refunds and adjustments",
      keys: ["refund", "fees", "cashDifference", "cashTransfer"],
    },
  ];
  const chart = data.charts.find((row) => s(row, "id") === chartId),
    chartChanged = Boolean(chartId && chartId !== savedChartId);
  const isMappingValid = (key: string, value = mappingValues[key] ?? "") =>
    Boolean(
      chartId &&
      value &&
      data.accounts.some((row) => s(row, "id") === value && s(row, "chart_id") === chartId),
    );
  const missingMappings = accountKeys.filter((key) => !isMappingValid(key));
  const activeRegisters = data.registers.filter((row) => Boolean(row.active));
  const barcodedProducts = data.products.filter((row) => s(row, "barcode").trim()).length;
  const accountingSummary = !data.permissions["pos.accounting.prepare"]&&!data.permissions["pos.accounting.approve"]
    ? stored?.accounting_approved_by ? "Accounting approved" : "Awaiting Finance approval"
    : chart ? `${s(chart, "name")} · ${accountKeys.length - missingMappings.length}/${accountKeys.length} mappings ready` : "Select a chart of accounts";
  const registerSummary = data.registers.length
    ? `${activeRegisters.length} active · ${data.registers.length} total`
    : "No registers configured";
  const productSummary = data.products.length
    ? `${data.products.length} products · ${barcodedProducts} with barcode`
    : "No active products";
  const companyScope = !data.branchId;
  const canConfigure = storeMode && Boolean(data.permissions["pos.configure"]);
  const canConfigureCompany = companyScope && canConfigure;
  const canPrepare = companyScope && Boolean(data.permissions["pos.accounting.prepare"]);
  const canApprove = companyScope && Boolean(data.permissions["pos.accounting.approve"]);
  const scopeNotice = !companyScope && <p className={styles.notice} role="status">
    Sales, accounting and menu policies are edited in the Company area. Select the Company workspace to change them. Registers and tables can be managed for this branch.
  </p>;
  const handleChartChange = (nextChartId: string) => {
    setChartId(nextChartId);
    setMappingValues(
      nextChartId === savedChartId
        ? initialMappings
        : Object.fromEntries(accountKeys.map((key) => [key, ""])),
    );
    setShowMappingErrors(false);
    if (nextChartId !== savedChartId) setAccountingOpen(true);
  };
  const saveSettings = (event: FormEvent<HTMLFormElement>) => {
    if (!companyScope) {
      event.preventDefault();
      return;
    }
    const f = fields(event),
      nextChartId = text(f, "chartId");
    const nextMappings = Object.fromEntries(accountKeys.map((key) => [key, text(f, key)]));
    if (!canPrepare) {
      void send("settings.operations", { enabled:f.get("enabled")==="on", cashierDiscountBps:Math.round(Number(f.get("discount"))*100), expectedVersion:stored?.version??0 });
      return;
    }
    const missing = accountKeys.filter(
      (key) =>
        !nextChartId ||
        !text(f, key) ||
        !data.accounts.some(
          (row) => s(row, "id") === text(f, key) && s(row, "chart_id") === nextChartId,
        ),
    );
    if (missing.length) {
      setShowMappingErrors(true);
      setAccountingOpen(true);
      return;
    }
    void send("accounting.prepare", {
      enabled: f.get("enabled") === "on",
      currency: text(f, "currency"),
      timezone: text(f, "timezone"),
      cashierDiscountBps: Math.round(Number(f.get("discount")) * 100),
      expectedVersion: stored?.version ?? 0,
      accounts: { ...nextMappings, chartId: nextChartId },
    });
  };
  const setupContent = stored ? (
    <section className={styles.setupCard} aria-labelledby="pos-setup-status">
      <div>
        <p className={styles.eyebrow}>POS setup</p>
        <h2 id="pos-setup-status">{stored.enabled ? "POS is ready" : "POS is paused"}</h2>
        <p>
          {stored.enabled
            ? "Registers and accounting policy are configured. Open a cash session with the opening float when the location is ready to trade."
            : "POS settings are saved, but new sales are paused."}
        </p>
      </div>
      <div className={styles.actions}>
        <UiActionLink
          variant="primary"
          className={styles.button}
          href={`${dailyPosRoot}?tab=shifts`}
        >
          Open a cash session
        </UiActionLink>
        <UiActionLink
          variant="secondary"
          className={`${styles.button} ${styles.secondary}`}
          href={`${dailyPosRoot}?tab=sale`}
        >
          Go to sales
        </UiActionLink>
      </div>
      {data.products.length === 0 && (
        <p className={styles.notice}>
          Add products in <Link href={canonicalUiHref(`${base}/commerce`)}>Commerce</Link> before the first sale.
        </p>
      )}
    </section>
  ) : canPrepare ? (
    <RetailSetup data={data} base={base} busy={busy} send={send} />
  ) : (
    <section className={styles.setupCard}>
      <div>
        <p className={styles.eyebrow}>POS setup</p>
        <h2>POS is not configured</h2>
        <p>A POS administrator must complete the first-time setup.</p>
      </div>
    </section>
  );
  if (!canConfigure && !canPrepare && !canApprove) return <>{setupContent}{scopeNotice}</>;
  return (
    <>
      {setupContent}
      {scopeNotice}
      {canConfigureCompany&&<MenuScheduleSettings key={`${data.companyId}:${base}`} api={`/api/v1${base}/pos`} companyId={data.companyId} busy={busy} send={send}/>}
      {(canConfigureCompany || canPrepare || canApprove) && <FeatureWidget id="pos-sales-settings" title="Sales settings" className={styles.panel}>
        <form className={styles.settingsForm} onSubmit={saveSettings}>
          {canConfigureCompany ? <div className={styles.salesSettings}>
            <Field orientation="inline" className={styles.salesToggle}>
              <TextInput
                name="enabled"
                type="checkbox"
                checked={enabled}
                onChange={(event) => setEnabled(event.target.checked)}
              />
              <span>
                <strong>Accept new POS sales</strong>
                <small>Pause POS sales without changing the register or accounting setup.</small>
              </span>
            </Field>
            <Field>
              Maximum cashier discount (%)
              <TextInput
                name="discount"
                type="number"
                min="0"
                max="100"
                step="0.01"
                value={discount}
                onChange={(event) => setDiscount(Number(event.target.value))}
              />
            </Field>
          </div> : <><input type="hidden" name="enabled" value={enabled ? "on" : ""}/><input type="hidden" name="discount" value={discount}/></>}
          {(canPrepare || canApprove) && <details
            className={styles.settingsDisclosure}
            open={accountingOpen || chartChanged}
            onToggle={(event) => {
              if (!chartChanged) setAccountingOpen(event.currentTarget.open);
            }}
          >
            <summary>
              <span>Accounting</span>
              <span className={styles.disclosureSummaryValue}>{accountingSummary}</span>
            </summary>
            <div className={styles.disclosureBody}>
              <p className={styles.muted}>
                These mappings connect POS payments, sales, inventory and adjustments to the company
                chart.
              </p>
              {chartChanged && (
                <p className={styles.mappingNotice} role="status">
                  Chart changed. Select an account from this chart for each mapping before saving.
                </p>
              )}
              {showMappingErrors && missingMappings.length > 0 && (
                <p className={styles.mappingErrorSummary} role="alert">
                  Select accounts for: {missingMappings.map((key) => accountNames[key]).join(", ")}.
                </p>
              )}
              <div className={styles.accountingControls}>
                <Field>
                  Currency
                  <TextInput
                    name="currency"
                    defaultValue={s(stored ?? fallback, "currency") || data.currency || ""}
                    pattern="[A-Z]{3}"
                    required
                  />
                </Field>
                <Field>
                  Business timezone
                  <TextInput name="timezone" defaultValue={s(stored ?? {}, "timezone")} placeholder="America/Los_Angeles" maxLength={100} required />
                  <span className={styles.muted}>IANA timezone used for sales dates and menu schedules.</span>
                </Field>
                <Field>
                  Chart of accounts
                  <Select
                    name="chartId"
                    value={chartId}
                    onChange={(event) => handleChartChange(event.target.value)}
                  >
                    <option value="">Select chart of accounts</option>
                    {data.charts.map((row) => (
                      <option key={s(row, "id")} value={s(row, "id")}>
                        {s(row, "name")} · {s(row, "base_currency")}
                      </option>
                    ))}
                  </Select>
                </Field>
              </div>
              {mappingGroups.map((group) => (
                <section
                  className={styles.accountMappingGroup}
                  key={group.title}
                  aria-label={group.title}
                >
                  <div className={styles.mappingGroupHeading}>
                    <h3>{group.title}</h3>
                    <span>{group.keys.length} mappings</span>
                  </div>
                  <div className={styles.accountMappingGrid}>
                    {group.keys.map((key) => {
                      const invalid = (showMappingErrors || chartChanged) && !isMappingValid(key);
                      const helpId = `pos-account-${key}-help`;
                      return (
                        <Field key={key} className={styles.mappingField}>
                          {accountNames[key]}
                          <Select
                            name={key}
                            value={mappingValues[key] ?? ""}
                            onChange={(event) =>
                              setMappingValues((current) => ({
                                ...current,
                                [key]: event.target.value,
                              }))
                            }
                            aria-invalid={invalid}
                            aria-describedby={helpId}
                          >
                            <option value="">Select account</option>
                            {data.accounts
                              .filter((row) => s(row, "chart_id") === chartId)
                              .map((row) => (
                                <option key={s(row, "id")} value={s(row, "id")}>
                                  {s(row, "code")} · {s(row, "name")}
                                </option>
                              ))}
                          </Select>
                          <span
                            id={helpId}
                            className={invalid ? styles.mappingFieldError : styles.mappingFieldHelp}
                          >
                            {invalid
                              ? "Select an account from the selected chart."
                              : "Account used for this POS posting."}
                          </span>
                        </Field>
                      );
                    })}
                  </div>
                </section>
              ))}
              {!data.accounts.some((row) => s(row, "chart_id") === chartId) && (
                <p className={styles.mappingNotice}>
                  No active accounts are available in this chart. Add or activate accounts in{" "}
                  <Link href={canonicalUiHref(`${base}/finance/accounting`)}>Finance</Link> first.
                </p>
              )}
            </div>
          </details>}
          <div className={styles.settingsActions}>
            <Button type="submit" disabled={busy || (!canPrepare && !canConfigureCompany)}>
              {canPrepare ? "Prepare accounting mapping" : "Save store settings"}
            </Button>
            <span className={styles.muted}>
              {stored?.accounting_approved_by ? "Accounting mapping approved" : "Independent accounting approval required"}
            </span>
          </div>
        </form>
      </FeatureWidget>}
      {canApprove && stored && <Button disabled={busy || Boolean(stored.accounting_approved_by)} onClick={() => void send("accounting.approve", {expectedVersion:stored.version})}>Approve accounting mapping</Button>}
      {companyScope&&stored&&(canPrepare||canApprove)&&<ServicePolicySettings data={data} busy={busy} send={send} canPrepare={canPrepare}/>}
      {canConfigure && <FormDisclosure className={styles.settingsDisclosure}>
        <summary>
          <span>Registers</span>
          <span className={styles.disclosureSummaryValue}>{registerSummary}</span>
        </summary>
        <div className={styles.disclosureBody}>
          {data.registers.length > 0 && (
            <ul className={styles.registerList}>
              {data.registers.map((row) => (
                <li key={s(row, "id")}>
                  <strong>{s(row, "name")}</strong>
                  <span>
                    {s(row, "mode") === "restaurant" ? "Restaurant" : "Retail"} ·{" "}
                    {s(row, "warehouse_name")}
                  </span>
                  <Tag value={row.active ? "active" : "inactive"} />
                </li>
              ))}
            </ul>
          )}
          <section className={styles.panel}>
            <h2>Add register</h2>
            <form
              className={styles.fields}
              onSubmit={(event) => {
                const f = fields(event);
                void send("register.save", {
                  name: text(f, "name"),
                  warehouseId: text(f, "warehouse"),
                  propertyId: text(f, "property") || null,
                  mode: text(f, "mode"),
                  active: true,
                  expectedVersion: 0,
                });
              }}
            >
              <Field>
                Register name
                <TextInput name="name" required />
              </Field>
              <Field>
                Warehouse
                <Select name="warehouse" required>
                  <option value="">Select a warehouse</option>
                  {data.warehouses.map((row) => (
                    <option key={s(row, "id")} value={s(row, "id")}>
                      {s(row, "name")}
                    </option>
                  ))}
                </Select>
              </Field>
              <Field>
                Register type
                <Select name="mode">
                  <option value="retail">Retail</option>
                  <option value="restaurant">Restaurant</option>
                </Select>
              </Field>
              <Field>
                Linked hotel (restaurant only)
                <Select name="property"><option value="">Independent shop</option>{data.hotelLinks.map(row=><option key={s(row,"id")} value={s(row,"id")}>{s(row,"name")}</option>)}</Select>
              </Field>
              <Button type="submit" disabled={busy || !data.warehouses.length}>
                Add register
              </Button>
            </form>
            {!data.warehouses.length && (
              <p className={styles.muted}>
                Add a warehouse in <Link href={canonicalUiHref(`${base}/commerce`)}>Commerce</Link> first.
              </p>
            )}
          </section>
          {data.registers.some((row) => row.mode === "restaurant") && (
            <section className={`${styles.panel} ${styles.spaced}`}>
              <h2>Restaurant tables</h2>
              <form
                className={styles.fields}
                onSubmit={(event) => {
                  const f = fields(event);
                  void send("table.create", {
                    registerId: text(f, "register"),
                    name: text(f, "name"),
                    seats: Number(f.get("seats")),
                  });
                }}
              >
                <Field>
                  Restaurant register
                  <Select name="register">
                    {data.registers
                      .filter((row) => row.mode === "restaurant")
                      .map((row) => (
                        <option key={s(row, "id")} value={s(row, "id")}>
                          {s(row, "name")}
                        </option>
                      ))}
                  </Select>
                </Field>
                <Field>
                  Table name
                  <TextInput name="name" required />
                </Field>
                <Field>
                  Seats
                  <TextInput type="number" name="seats" min="1" defaultValue="2" required />
                </Field>
                <Button type="submit" disabled={busy}>
                  Add table
                </Button>
              </form>
            </section>
          )}
        </div>
      </FormDisclosure>}
      {canConfigureCompany && <details className={styles.settingsDisclosure}>
        <summary>
          <span>Products &amp; scanning</span>
          <span className={styles.disclosureSummaryValue}>{productSummary}</span>
        </summary>
        <div className={styles.disclosureBody}>
          <p className={styles.muted}>
            Products come from Commerce. Set barcodes, categories and restaurant menu details here.
          </p>
          <NativeCatalogueSettings key={`${data.companyId}:${base}`} api={`/api/v1${base}/pos`} companyId={data.companyId} busy={busy} send={send}/>

        </div>
      </details>}
    </>
  );
}

/** Company rules are prepared on the native owner and require the existing
 * independent accounting approval before any new bill captures them. */
function ServicePolicySettings({data,busy,send,canPrepare}:{data:PosWorkspace;busy:boolean;send:Send;canPrepare:boolean}){
 const [editing,setEditing]=useState(false),[error,setError]=useState(""),[draft,setDraft]=useState<{version:number;policy:Record<string,unknown>}|null>(null);
 const stored=data.settings;
 let policy:Record<string,unknown>|null=null;
 try{const value:unknown=JSON.parse(s(stored??{},"service_policy_json"));if(value&&typeof value==='object'&&!Array.isArray(value))policy=value as Record<string,unknown>;}catch{}
 if(!stored||!policy)return <p role="status">Pricing policy is unavailable. Reload Company settings before editing.</p>;
 const captured=draft?.policy??policy;
 const choiceStyle={width:18,height:18,minHeight:18,padding:0,flexShrink:0};
 const accounts:PosAccounts=JSON.parse(s(stored,"accounts_json")||"{}");
 async function save(event:FormEvent<HTMLFormElement>){
  event.preventDefault();setError("");const element=event.currentTarget,form=new FormData(element),image=JSON.stringify(Array.from(form));
  const number=(name:string)=>Number(form.get(name));
  const next={...captured,enabled:form.get("enabled")==="on",rateBps:Math.round(number("rate")*100),minimumGuests:number("guests"),base:String(form.get("base")),rounding:String(form.get("rounding")),dineInOnly:form.get("dineInOnly")==="on",taxBps:Math.round(number("tax")*100),taxInclusive:form.get("taxInclusive")==="on",revenueAccountId:String(form.get("account")||"")||null,substitutionsEnabled:form.get("substitutions")==="on",substitutionPriceMinor:posPriceMinor(String(form.get("substitutionPrice"))),demoDefault:form.get("demoDefault")==="on",provenance:String(form.get("provenance")||"").trim()};
  if(next.substitutionPriceMinor===null){setError("Enter a valid substitution amount in the Company currency.");return;}
  const result=await send("settings.service_policy",{expectedVersion:draft?.version,policy:next});
  if(result?.state==="prepared"&&element.isConnected&&JSON.stringify(Array.from(new FormData(element)))===image){setEditing(false);setDraft(null);}
 }
 return <FeatureWidget id="pos-service-policy" title="Gratuity and substitutions" className={styles.panel}>
  <p>{captured.enabled?`${Number(captured.rateBps)/100}% mandatory gratuity for ${captured.minimumGuests}+ guests`:'Mandatory gratuity is disabled.'} · {captured.dineInOnly?'Dine-in only':'All service modes'}</p>
  <p>{captured.substitutionsEnabled?`Substitution charge: ${Number(captured.substitutionPriceMinor)/100} ${data.currency}`:'Substitution choices are disabled.'} Only explicitly eligible menu choices replace ingredients. Ordinary meal choices keep their menu prices.</p>
  <p>{captured.demoDefault?'Demo default — pending restaurant confirmation. ':''}{String(captured.provenance??'')}</p>
  <p>Changes apply to new bills after independent accounting approval. Open bills keep their captured policy.</p>
  {canPrepare&&<Button type="button" disabled={busy} onClick={()=>{setError("");setDraft({version:n(stored,"version"),policy:{...policy}});setEditing(true);}}>Prepare pricing policy</Button>}
  {editing&&<FormDrawer appearance="standard" open title="Company gratuity and substitution policy" onClose={()=>{setEditing(false);setDraft(null);}} dismissDisabled={busy}><form style={{display:'grid',gridTemplateColumns:'repeat(auto-fit, minmax(min(100%, 18rem), 1fr))',gap:'1.25rem',alignItems:'start',minWidth:0}} onSubmit={event=>void save(event)}>
   <Field appearance="standard" orientation="inline" style={{gridColumn:'1 / -1'}}><TextInput appearance="standard" style={choiceStyle} name="enabled" type="checkbox" defaultChecked={Boolean(captured.enabled)}/> Enable mandatory gratuity</Field>
   <Field appearance="standard">Gratuity percentage<TextInput appearance="standard" name="rate" type="number" min="0" max="100" step="0.01" defaultValue={Number(captured.rateBps)/100} required/></Field>
   <Field appearance="standard">Minimum guests<TextInput appearance="standard" name="guests" type="number" min="1" max="100" step="1" defaultValue={Number(captured.minimumGuests)} required/></Field>
   <Field appearance="standard">Calculation base<Select appearance="standard" name="base" defaultValue={String(captured.base)}><option value="net_items_excluding_tax">Discounted items and options, excluding tax</option><option value="net_items_including_tax">Discounted items and options, including tax</option></Select></Field>
   <Field appearance="standard">Rounding<Select appearance="standard" name="rounding" defaultValue={String(captured.rounding)}><option value="half_up">Nearest cent, half up</option><option value="down">Round down to a cent</option></Select></Field>
   <Field appearance="standard" orientation="inline" style={{gridColumn:'1 / -1'}}><TextInput appearance="standard" style={choiceStyle} name="dineInOnly" type="checkbox" defaultChecked={Boolean(captured.dineInOnly)}/> Apply to dine-in bills only</Field>
   <Field appearance="standard">Gratuity tax percentage<TextInput appearance="standard" name="tax" type="number" min="0" max="100" step="0.01" defaultValue={Number(captured.taxBps)/100} required/></Field>
   <Field appearance="standard" orientation="inline" style={{gridColumn:'1 / -1'}}><TextInput appearance="standard" style={choiceStyle} name="taxInclusive" type="checkbox" defaultChecked={Boolean(captured.taxInclusive)}/> Gratuity percentage includes its tax</Field>
   <Field appearance="standard">Separate gratuity revenue account<Select appearance="standard" name="account" defaultValue={String(captured.revenueAccountId??'')}><option value="">Choose when enabling gratuity</option>{data.accounts.filter(a=>a.chart_id===accounts.chartId&&a.category==='revenue'&&a.status==='active'&&a.id!==accounts.revenue).map(a=><option key={s(a,'id')} value={s(a,'id')}>{s(a,'code')} · {s(a,'name')}</option>)}</Select></Field>
   <Field appearance="standard" orientation="inline" style={{gridColumn:'1 / -1'}}><TextInput appearance="standard" style={choiceStyle} name="substitutions" type="checkbox" defaultChecked={Boolean(captured.substitutionsEnabled)}/> Enable explicitly configured ingredient substitutions</Field>
   <Field appearance="standard">Substitution price ({data.currency})<TextInput appearance="standard" name="substitutionPrice" type="number" min="0" step="0.01" defaultValue={Number(captured.substitutionPriceMinor)/100} required/></Field>
   <Field appearance="standard" orientation="inline" style={{gridColumn:'1 / -1'}}><TextInput appearance="standard" style={choiceStyle} name="demoDefault" type="checkbox" defaultChecked={Boolean(captured.demoDefault)}/> Demo default awaiting restaurant confirmation</Field>
   <Field appearance="standard" style={{gridColumn:'1 / -1'}}>Policy source and confirmation notes<TextArea appearance="standard" name="provenance" rows={4} maxLength={500} defaultValue={String(captured.provenance)} required/></Field>
   <p style={{gridColumn:'1 / -1'}}>The published menu states 18% for parties of 6 or more and $2 substitutions. Calculation base, tax treatment, service modes and eligible replacements require restaurant review.</p>
   {error&&<p role="alert" style={{gridColumn:'1 / -1'}}>{error}</p>}<div style={{gridColumn:'1 / -1',display:'flex',justifyContent:'flex-end'}}><Button type="submit" disabled={busy}>Prepare for approval</Button></div>
  </form></FormDrawer>}
 </FeatureWidget>;
}
