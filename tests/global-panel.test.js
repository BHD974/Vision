const {test}=require('node:test');
const assert=require('node:assert/strict');

class Element {
 constructor(tag){this.tag=tag;this.children=[];this.isConnected=true;}
 append(...nodes){this.children.push(...nodes);}
 prepend(el){this.children.unshift(el);}
 replaceChildren(){this.children=[];}
 querySelectorAll(tag){return this.children.flatMap(n=>[...(n.tag===tag?[n]:[]),...n.querySelectorAll(tag)]);}
 reportValidity(){return Number.isInteger(this.valueAsNumber)&&this.valueAsNumber>=+this.min&&this.valueAsNumber<=+this.max;}
 get valueAsNumber(){return Number(this.value);}
 addEventListener(event,fn){this[event]=fn;}
 get text(){return [this.textContent,...this.children.map(n=>n.text)].join(' ');}
}

async function setup(t){
 const {document,fetch}=globalThis;
 const {globalPanel}=await import('../src/web/js/plex.js');
 const {activateI18n,createI18n}=await import('../src/web/js/i18n.js');
 t.after(()=>{Object.assign(globalThis,{document,fetch});activateI18n(null);});
 globalThis.document={createElement:tag=>new Element(tag)};
 const calls=[];
 let current=true;
 async function render(data,lang='fr'){
  activateI18n(createI18n({},lang));
  globalThis.fetch=async(url,options)=>{
   calls.push({url,options});
   return typeof data==='function'?data():Response.json(data);
  };
  const root=new Element('div');
  await globalPanel(root,()=>current);
  return root.children[0];
 }
 return {render,calls,logout:()=>{current=false;}};
}

test('global panel translates coverage, sources, errors and freshness in all five locales',async t=>{
 const {render}=await setup(t);
 for(const [lang,title,history] of [
  ['fr','Index global Plex','Historique'],['en','Plex global index','History'],
  ['es','Índice global Plex','Historial'],['it','Indice globale Plex','Cronologia'],
  ['de','Globaler Plex-Index','Verlauf']
 ]){
  const panel=await render({phase:'backoff',lastError:'rateLimited',lastSuccessAtUnix:1700000000,
   nextAtUnix:1700000060,intervalSeconds:15,pages:8,progress:{coverageComplete:false,progressPercent:25,
    sourceCoverage:[{kind:'history',rowsScanned:50,reportedTotal:200,state:'inProgress'}]}},lang);
  assert.ok(panel.text.includes(title));
  assert.ok(panel.text.includes(history),panel.text);
  assert.match(panel.text,/50 \/ 200/);
  assert.match(panel.text,/25 %/);
  assert.match(panel.text,/15 s/);
  assert.ok(panel.text.includes(new Date(1700000000000).toLocaleString(lang)));
  assert.ok(panel.text.includes(new Date(1700000060000).toLocaleString(lang)));
  assert.doesNotMatch(panel.text,/rateLimited|inProgress|undefined|NaN/);
 }
});

test('global panel restricts commands by phase and validates cadence before POST',async t=>{
 const {render,calls}=await setup(t);
 for(const [phase,expected] of Object.entries({
  disabled:[],cancelled:[],running:['pause','cancel'],scheduled:['pause','cancel'],
  finished:['pause','cancel'],backoff:['pause','cancel'],paused:['resume','cancel'],failed:['resume']
 })){
  const panel=await render({phase});
  assert.match(panel.text,/Estimation indisponible/);
  const buttons=()=>panel.querySelectorAll('button');
  assert.equal(buttons().length,expected.length+(expected.length?1:2));
  for(const [i,command] of expected.entries()){
   await buttons()[i].click();
   assert.equal(calls.at(-1).options.body,JSON.stringify(command));
  }
  await buttons().at(-1).click();
  assert.equal(calls.at(-1).options.body,undefined);
 }
 const panel=await render({phase:'disabled'});
 const [seconds,pages]=panel.querySelectorAll('input');
 const start=panel.querySelectorAll('button')[0];
 const before=calls.length;
 for(const [s,p] of [[4,8],[3601,8],[5,0],[5,49],[5,1.5]]){
  seconds.value=s;pages.value=p;start.click();
 }
 assert.equal(calls.length,before);
 seconds.value=5;pages.value=48;
 await Promise.all([start.click(),start.click()]);
 assert.ok(panel.querySelectorAll('button').every(b=>!b.disabled));
 assert.equal(calls.length,before+1);
 assert.deepEqual(JSON.parse(calls.at(-1).options.body),{start:{intervalSeconds:5,pages:48}});
 for(const {url,options} of calls){
  assert.equal(url,'/api/plex/global-index');
  assert.equal(options.credentials,'same-origin');
  if(options.body)assert.equal(options.method,'POST');
 }
});

test('global panel discards late responses and never renders provider errors',async t=>{
 const {render,logout,calls}=await setup(t);
 const error=await render(()=>Response.json({error:'private'},{status:500}));
 assert.match(error.text,/Collecte indisponible/);
 assert.doesNotMatch(error.text,/private/);
 let release;
 const panel=await render(()=>release?new Promise(resolve=>{release=resolve;}):Response.json({phase:'running'}));
 release=true;
 const buttons=panel.querySelectorAll('button');
 const pending=buttons[0].click();
 const before=calls.length;
 await buttons[1].click();
 logout();
 release(Response.json({phase:'paused'}));
 await pending;
 await buttons[1].click();
 assert.equal(calls.length,before);
 assert.doesNotMatch(panel.text,/En pause/);
});
