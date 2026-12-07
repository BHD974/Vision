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
