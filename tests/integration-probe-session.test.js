const {test}=require('node:test');
const assert=require('node:assert/strict');
const {createI18n,activateI18n}=require('../src/web/js/i18n.js');
const {createIntegrationProbe}=require('../src/web/js/integration-probe.js');
test('old dashboard probe cannot overwrite or unlock new session',async()=>{
 const nodes=new Map(),pending=[],oldDocument=global.document,oldFetch=global.fetch;
 const listeners=new Map();
 global.document={addEventListener(name,fn){listeners.set(name,fn);},getElementById(id){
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
  const engine=createI18n({fr:require('../src/i18n/fr.json'),en:require('../src/i18n/en.json')},'en');
  activateI18n(engine);
  listeners.get('vision:language')();
  assert.equal(nodes.get('dash-service-radarr').textContent,'Unavailable');
  assert.equal(pending.length,2);
 }finally{activateI18n(null);global.document=oldDocument;global.fetch=oldFetch;}
});
