import test from 'node:test';
import assert from 'node:assert/strict';
import {mountLanguageSettings} from '../src/web/js/language-settings.js';

test('language settings initialize English, switch live and restore independent preferences', async t=>{
 let saved=null;
 const cache=new Map();
 const writes=[];
 const events=[];
 const originals=Object.fromEntries(['document','localStorage','fetch','CustomEvent'].map(key=>[key,Object.getOwnPropertyDescriptor(globalThis,key)]));
 t.after(()=>{for(const [key,descriptor] of Object.entries(originals)){if(descriptor)Object.defineProperty(globalThis,key,descriptor);else delete globalThis[key];}});
 const install=(key,value)=>Object.defineProperty(globalThis,key,{value,configurable:true,writable:true});
 install('localStorage',{getItem:key=>cache.get(key),setItem:(key,value)=>cache.set(key,value)});
 install('CustomEvent',class{constructor(type,options){this.type=type;this.detail=options.detail;}});
 install('fetch',async(url,options)=>{
  if(url.startsWith('/web/i18n/')){
   const language=url.split('/').pop();
   return {ok:true,json:async()=>({'languages.followApplication':language,'sample':language==='fr'?'Bonjour':'Hello'})};
  }
  assert.equal(url,'/api/settings/interface/languages');
  if(options.method==='POST'){
   const body=JSON.parse(options.body);writes.push(body);
   if(!body.initialize||saved===null)saved=body.value;
  }
  return {ok:true,json:async()=>saved};
 });
 function mount(){
  const node=()=>({children:[],value:'',append(child){this.children.push(child);},addEventListener(type,fn){this[type]=fn;}});
  const nodes=Object.fromEntries(['application','notifications','save','status'].map(key=>['language-'+key,node()]));
  const label={...node(),dataset:{i18n:'sample'}};
  const doc={documentElement:{},getElementById:id=>nodes[id],createElement:node,addEventListener(){},querySelectorAll:selector=>selector==='[data-i18n]'?[label]:[],dispatchEvent:event=>events.push(event.type)};
  install('document',doc);
  return {settings:mountLanguageSettings(),doc,label,app:nodes['language-application'],notifications:nodes['language-notifications'],save:nodes['language-save']};
 }
 let view=mount();
 await view.settings.load();
 assert.deepEqual(saved,{application:'en',notifications:'application'});
 assert.equal(view.label.textContent,'Hello');
 view.app.value='fr';
 await view.save.click();
 assert.equal(view.doc.documentElement.lang,'fr');
 assert.equal(view.label.textContent,'Bonjour');
 assert.ok(events.includes('vision:language'));
 view=mount();
 await view.settings.load();
 assert.equal(view.app.value,'fr');
 view.notifications.value='it';
 await view.save.click();
 assert.deepEqual(saved,{application:'fr',notifications:'it'});
 view=mount();
 await view.settings.load();
 assert.equal(view.app.value,'fr');
 assert.equal(view.notifications.value,'it');
 assert.equal(writes.filter(write=>write.initialize).length,1);
});
