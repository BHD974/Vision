const {test}=require('node:test');
const assert=require('node:assert/strict');
const {registerHooks}=require('node:module');
const {pathToFileURL}=require('node:url');

class Element {
 constructor(tag){this.tag=tag;this.children=[];}
 append(...nodes){this.children.push(...nodes);}
 after(node){this.append(node);}
 replaceChildren(...nodes){this.children=nodes;}
 reset(){}
 remove(){this.children=[];}
 setAttribute(name,value){this[name]=value;}
 addEventListener(name,fn){this[name]=fn;}
 querySelectorAll(tag){return this.children.flatMap(n=>[...(n.tag===tag?[n]:[]),...n.querySelectorAll(tag)]);}
 get text(){return [this.textContent,...this.children.map(n=>n.text)].join(' ');}
}

test('JARVIS mounts a local, opt-in timeline and discards late private replies',async t=>{
 const hooks=registerHooks({resolve(name,context,next){
  if(name==='/web/api.js')return {url:pathToFileURL(require.resolve('../src/web/api.js')).href,shortCircuit:true};
  return next(name,context);
 }});
 t.after(()=>hooks.deregister());
 const {mountGateway}=await import('../src/web/js/gateway.js');
 const {activateI18n,createI18n}=await import('../src/web/js/i18n.js');
 const {document,window,location,fetch,confirm}=globalThis;
 t.after(()=>{Object.assign(globalThis,{document,window,location,fetch,confirm});activateI18n(null);});
 for(const [lang,label] of Object.entries({fr:'Chronologie',en:'Timeline',es:'Cronología',it:'Cronologia',de:'Zeitverlauf'})){
  activateI18n(createI18n({},lang));
  const fields=new Map(),calls=[];
  function field(id){
   if(!fields.has(id))fields.set(id,new Element('div'));
   return fields.get(id);
  }
  globalThis.document={body:{classList:{contains:()=>false}},getElementById:field,createElement:tag=>new Element(tag)};
  globalThis.window=new Element('window');
  globalThis.location={hash:'#other'};
  let release;
  globalThis.fetch=async(url,options)=>{
   calls.push([url,options]);
   const data={matchedStatistics:{
    activityUtc:{unknownDate:1,earlierMonthsOmitted:true,hours:[1,0,2,...Array(21).fill(0)],
     months:[{month:'2026-03',observations:3,completed:1,topGenres:[{genre:'crime',observations:2}]}]},
    totals:{observations:51,completed:3,notMarkedComplete:0,unknownCompletion:48},topGenres:[{genre:'documentary',observations:19}]},
    items:[{source:'plex',title:'<img onerror=fixture>',viewedAt:100,completion:'unknown'}],
    sourceCoverage:[{source:'plex',status:'indexed',events:51},{source:'quven',status:'unavailable',events:null}],nextPage:1};
   if(calls.length===3)await new Promise(resolve=>{release=resolve;});
   return {ok:true,json:async()=>data};
  };
  const gateway=mountGateway();
  const personal=field('gateway-personal-form');
  assert.equal(calls.length,0);
  const buttons=()=>personal.querySelectorAll('button');
  const memory=buttons().find(b=>b.textContent===({fr:'Mémoire',en:'Memory',es:'Memoria',it:'Memoria',de:'Gedächtnis'})[lang]);
  assert.ok(memory,'missing memory editor for '+lang);
  const open=buttons().find(b=>b.textContent===label);
  assert.ok(open,'missing personal timeline control for '+lang);
  globalThis.location.hash='#jarvis';
  await open.click();
  assert.equal(calls[0][0],'/api/settings/gateway/personal-timeline?page=0');
  assert.equal(calls[0][1].cache,'no-store');
  assert.match(personal.text,/<img onerror=fixture>/);
  assert.match(personal.text,/Quven/);
  assert.equal(personal.querySelectorAll('img').length,0);
  assert.match(personal.text,/documentary/);
  assert.match(personal.text,/2026-03/);
  assert.match(personal.text,/crime/);
  assert.equal(personal.querySelectorAll('meter').length,26);
  assert.match(personal.text,/02:00/);
  const dates=personal.querySelectorAll('input');
  assert.equal(dates.length,2);
  dates[0].value='2026-01-01';
  dates[0].input();
  assert.doesNotMatch(personal.text,/fixture/);
  dates[0].value='';dates[0].input();
  await open.click();
  const next=buttons().at(-1);
  const pending=next.click();
  await next.click();
  assert.equal(calls.length,3);
  assert.match(calls[2][0],/page=1$/);
  gateway.clear();
  release();
  await pending;
  assert.doesNotMatch(personal.text,/fixture/);
  dates[0].value='2026-01-01';dates[1].value='2026-01-31';
  await open.click();
  assert.match(calls[3][0],/page=0&after=2026-01-01&before=2026-01-31$/);
  let saved;
  globalThis.fetch=async(url,options)=>{
   assert.equal(url,'/api/settings/gateway/memory');
   if(options.method==='POST')saved=JSON.parse(options.body);
   return {ok:true,json:async()=>({revision:saved?5:4,entry:saved?saved.entry:{audioLanguage:'fr',preferredGenres:['crime'],avoidedGenres:[]}})};
  };
  await memory.click();
  const selects=personal.querySelectorAll('select');
  assert.equal(selects[0].value,'fr');
  selects[0].value='es';
  const save=buttons().find(b=>b.name==='saveMemory');
  await save.click();
  assert.equal(saved.revision,4);
  assert.equal(saved.entry.audioLanguage,'es');
  assert.deepEqual(saved.entry.preferredGenres,['crime']);
  assert.ok(!JSON.stringify(saved).includes('authorization'));
  const erase=buttons().find(b=>b.name==='eraseMemory');
  globalThis.confirm=()=>false;
  await erase.click();
  assert.equal(saved.revision,4);
  globalThis.confirm=()=>true;
  await erase.click();
  assert.equal(saved.revision,5);
  assert.equal(saved.entry,null);
  let deliver;
  globalThis.fetch=()=>new Promise(resolve=>{deliver=resolve;});
  const late=memory.click();
  gateway.clear();
  deliver({ok:true,json:async()=>({revision:6,entry:{audioLanguage:'de'}})});
  await late;
  assert.equal(personal.querySelectorAll('select').length,0);
 }
});
