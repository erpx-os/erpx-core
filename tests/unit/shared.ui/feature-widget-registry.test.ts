import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { join } from 'node:path';
import ts from 'typescript';
import { expect, it } from 'vitest';
import { widgetDefinitions, pageLayoutSchema, isConfigurablePage } from "@erpx/work-projection-ui/lib/page-layouts";
const files=(dir:string):string[]=>readdirSync(dir,{withFileTypes:true}).flatMap(e=>e.isDirectory()?files(join(dir,e.name)):e.name.endsWith('.tsx')?[join(dir,e.name)]:[]);
it('keeps widget identities unique, validates layouts, and registers declared page types',()=>{
 expect(widgetDefinitions.every(w=>isConfigurablePage(w.page))).toBe(true);
 const keys=widgetDefinitions.map(w=>`${w.page}:${w.id}`);expect(new Set(keys).size).toBe(keys.length);
 expect(pageLayoutSchema.safeParse({schemaVersion:1,widgets:[{id:'x',columns:12,height:null,hidden:false},{id:'x',columns:6,height:null,hidden:false}]}).success).toBe(false);
 const roots = [
  ...readdirSync('modules',{withFileTypes:true}).filter(entry=>entry.isDirectory()).map(entry=>`modules/${entry.name}/ui/src`),
  ...readdirSync('products',{withFileTypes:true}).filter(entry=>entry.isDirectory()).map(entry=>`products/${entry.name}/ui/src`),
  ...readdirSync('platform',{withFileTypes:true}).filter(entry=>entry.isDirectory()).map(entry=>`platform/${entry.name}/ui/src`),
  'platform/workplace/src',
 ];
 for(const file of roots.filter(existsSync).flatMap(files)){
  const source=readFileSync(file,'utf8');if(!source.includes('features/feature-page'))continue;
  const tree=ts.createSourceFile(file,source,ts.ScriptTarget.Latest,true,ts.ScriptKind.TSX);
  const walk=(node:ts.Node)=>{
   if(ts.isJsxOpeningElement(node)||ts.isJsxSelfClosingElement(node)){
    const tag=node.tagName.getText(tree);
    if(['WidgetGrid','FeatureWidget'].includes(tag)){
     const attr=node.attributes.properties.find(a=>ts.isJsxAttribute(a)&&a.name.getText(tree)===(tag==='WidgetGrid'?'pageKey':'id')) as ts.JsxAttribute|undefined;
     if(attr?.initializer&&ts.isStringLiteral(attr.initializer)){
      const id=attr.initializer.text;
      if(tag==='WidgetGrid' && isConfigurablePage(id)) expect(widgetDefinitions.some(w=>w.page===id),`${file}: ${tag} ${id}`).toBe(true);
     }
    }
    if(['FeatureTabs','FeatureTabBar'].includes(tag)){
     let parent:ts.Node|undefined=node.parent;
     while(parent){if(ts.isJsxElement(parent))expect(parent.openingElement.tagName.getText(tree),`${file}: nested feature navigation`).not.toBe('FeatureWidget');parent=parent.parent;}
    }
   }
   ts.forEachChild(node,walk);
  };walk(tree);
 }
});
