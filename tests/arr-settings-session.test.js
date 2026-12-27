const {test}=require('node:test');
const assert=require('node:assert/strict');
const {createIntegrationSettings}=require('../src/web/js/integration-settings.js');
test('Arr settings ignore stale reads across logout and reconnect',async()=>{
 const nodes=new Map(),pending=[],oldDocument=global.document,oldFetch=global.fetch;
 global.document={querySelector:()=>null,getElementById(id){
  if(!nodes.has(id))nodes.set(id,{value:'',disabled:false,textContent:'',replaceChildren(){},addEventListener(){}});
  return nodes.get(id);
 }};
 global.fetch=()=>new Promise(resolve=>pending.push(resolve));
 try{
  const settings=createIntegrationSettings(()=>({adminAuthenticated:true}),()=>({}),()=>{});
  for(const name of ['Radarr','Sonarr','Prowlarr']){
   const load=settings['load'+name+'SettingsStatus'];
   const old=load();settings.clearIntegrationSettings();const fresh=load();
   const stale=pending.shift(),latest=pending.shift();
   latest({ok:true,json:async()=>({configured:true,url:'https://new.example'})});await fresh;
   stale({ok:true,json:async()=>({configured:true,url:'https://old.example'})});await old;
   assert.equal(nodes.get(name.toLowerCase()+'-url').value,'https://new.example');
  }
 }finally{global.document=oldDocument;global.fetch=oldFetch;}
});
