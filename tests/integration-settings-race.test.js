const {test}=require('node:test');
const assert=require('node:assert/strict');
const {createPlex}=require('../src/web/js/plex.js');
const {createRdt}=require('../src/web/js/rdt.js');
const {createTdarr}=require('../src/web/js/tdarr.js');

for(const [name,create,load] of [
 ['plex',createPlex,'loadPlexSettingsStatus'],
 ['rdt',createRdt,'loadRdtSettingsStatus'],
 ['tdarr',createTdarr,'loadTdarrSettingsStatus']
]){
 test(name+' ignores stale settings reads',async()=>{
  const nodes=new Map(),pending=[],oldDocument=global.document,oldFetch=global.fetch;
  global.document={getElementById(id){
   // The settings-only fixture has no optional Plex collection disclosure.
   if(id==='plex-collection-controls'||id==='plex-collection-content')return null;
   if(!nodes.has(id))nodes.set(id,{value:'',disabled:false,textContent:'',addEventListener(){}});
   return nodes.get(id);
  }};
  global.fetch=()=>new Promise(resolve=>pending.push(resolve));
  try{
   const module=create(()=>true);
   const old=module[load](),fresh=module[load]();
   pending[1]({ok:true,json:async()=>({url:'https://new.example',configured:true})});
   await fresh;
   pending[0]({ok:true,json:async()=>({url:'https://old.example',configured:false})});
   await old;
   assert.equal(nodes.get(name+'-url').value,'https://new.example');
  }finally{global.document=oldDocument;global.fetch=oldFetch;}
 });
}

test('Plex historical controls load only on opening and discard a closed dialog reply',async()=>{
 const oldDocument=global.document,oldFetch=global.fetch;
 const nodes=new Map(),pending=[];
 function node(){
  return {value:'',disabled:false,textContent:'',open:false,isConnected:true,
   children:[],listeners:new Map(),
   addEventListener(name,fn){this.listeners.set(name,fn);},
   replaceChildren(){for(const child of this.children)child.isConnected=false;this.children=[];},
   prepend(child){this.children.unshift(child);},
   append(child){this.children.push(child);},
   querySelectorAll(){return [];},
   fire(name){return this.listeners.get(name)?.();}
  };
 }
 const disclosure=node(),root=node(),dialog=node();
 disclosure.closest=selector=>{assert.equal(selector,'dialog');return dialog;};
 nodes.set('plex-collection-controls',disclosure);
 nodes.set('plex-collection-content',root);
 global.document={createElement:()=>node(),getElementById(id){
  if(!nodes.has(id))nodes.set(id,node());
  return nodes.get(id);
 }};
 global.fetch=(url,options)=>new Promise(resolve=>pending.push({url,options,resolve}));
 try{
  createPlex(()=>true);
  assert.equal(pending.length,0);
  disclosure.fire('toggle');
  assert.equal(pending.length,0);
  dialog.open=true;
  disclosure.open=true;
  disclosure.fire('toggle');
  assert.equal(pending.length,1);
  assert.equal(pending[0].url,'/api/plex/global-index');
  assert.equal(pending[0].options.method,undefined);
  assert.equal(root.children.length,1);
  const oldPanel=root.children[0];
  dialog.open=false;
  dialog.fire('close');
  assert.equal(disclosure.open,false);
  assert.equal(root.children.length,0);
  pending[0].resolve({ok:true,json:async()=>({phase:'scheduled'})});
  await new Promise(resolve=>setImmediate(resolve));
  assert.equal(oldPanel.children.length,0);
  assert.equal(root.children.length,0);
 }finally{global.document=oldDocument;global.fetch=oldFetch;}
});
