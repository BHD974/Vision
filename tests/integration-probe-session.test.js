const {test}=require('node:test');
const assert=require('node:assert/strict');
const {createIntegrationProbe}=require('../src/web/js/integration-probe.js');
test('old dashboard probe cannot overwrite or unlock new session',async()=>{
 const nodes=new Map(),pending=[],oldDocument=global.document,oldFetch=global.fetch;
 global.document={getElementById(id){
  if(!nodes.has(id))nodes.set(id,{disabled:false,textContent:'',addEventListener(){},setAttribute(){},removeAttribute(){}});
  return nodes.get(id);
 }};
 global.fetch=()=>new Promise(resolve=>pending.push(resolve));
 try{
  const probe=createIntegrationProbe(()=>true);
  const old=probe.probeDashboardIntegrations();
  probe.clearIntegrationProbe();
  probe.setDashboardService('radarr','Configuré');
  assert.equal(nodes.get('dash-service-radarr').textContent,'Configuré');
  const fresh=probe.probeDashboardIntegrations();
  pending[0]({ok:true,json:async()=>({services:[{name:'radarr',status:'connected'}]})});await old;
  assert.equal(nodes.get('dash-integrations-refresh').disabled,true);
  assert.equal(nodes.get('dash-service-radarr').textContent,'Test en cours…');
  pending[1]({ok:true,json:async()=>({services:[{name:'radarr',status:'unavailable'}]})});await fresh;
  assert.equal(nodes.get('dash-integrations-refresh').disabled,false);
  assert.equal(nodes.get('dash-service-radarr').textContent,'Indisponible');
 }finally{global.document=oldDocument;global.fetch=oldFetch;}
});
