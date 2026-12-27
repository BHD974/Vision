const {test}=require('node:test');
const assert=require('node:assert/strict');

class Element {
 constructor(tag){this.tag=tag;this.children=[];this.events={};this.style={};this.value='';}
 append(...nodes){this.children.push(...nodes);}
 before(node){this.previous=node;}
 replaceChildren(...nodes){this.children=nodes;this.value=nodes[0]?.value||'';}
 setAttribute(key,value){this[key]=value;}
 addEventListener(name,fn){this.events[name]=fn;}
 querySelectorAll(tag){return this.children.flatMap(n=>[...(n.tag===tag?[n]:[]),...n.querySelectorAll(tag)]);}
 get text(){return [this.textContent,...this.children.map(n=>n.text)].join(' ');}
 click(){return this.events.click();}
}

test('Portainer map is opt-in, filterable, zoomable and cleared across sessions',async t=>{
 const {createPortainer}=await import('../src/web/js/portainer.js');
 const {activateI18n,createI18n}=await import('../src/web/js/i18n.js');
 const {document,fetch}=globalThis;
 t.after(()=>{Object.assign(globalThis,{document,fetch});activateI18n(null);});
 for(const lang of ['en','fr','it','de','es']){
  activateI18n(createI18n({},lang));
  const fields=new Map();
  function get(id){
   if(!fields.has(id))fields.set(id,new Element('div'));
   return fields.get(id);
  }
  globalThis.document={getElementById:get,createElement:tag=>new Element(tag),createElementNS:(_,tag)=>new Element(tag),addEventListener(){}};
  const calls=[];
  let release;
  globalThis.fetch=async(path,options)=>{
   assert.equal(options.body,undefined);
   if(path.endsWith('/environments'))return Response.json({items:[{id:2,name:'Fixture'}]});
   if(path.endsWith('/containers'))return Response.json({items:[],installation:'fixture'});
   if(path.endsWith('/alerts'))return Response.json({containers:[],grace_seconds:120});
   calls.push(path);
   if(calls.length===2)await new Promise(resolve=>{release=resolve;});
   return Response.json({environment:2,readOnly:true,executionAllowed:false,observedAt:100,total:51,offset:0,nextOffset:50,items:[
    {id:'a'.repeat(64),names:['/frontend'],state:'running',health:'healthy',possibleImpact:{source:'2/service/2',hops:1,causeVerified:false},links:[
     {kind:'network',target:'2/network/1',evidence:'confirmed'},
     {kind:'dependsOn',target:'2/service/2',evidence:'declared',source:'manualLabel'},
     {kind:'dependsOn',target:'2/service/3',evidence:'hypothesis',source:'possibleDependencyLabel'}]},
    {id:'b'.repeat(64),names:['/backend'],state:'exited',health:'unknown',incidentSignal:'stopped',stopIntent:'unknown',monitoring:{exactWatch:true,alertDelivered:true},links:[
     {kind:'service',target:'2/service/2',evidence:'declared'}]}
   ]});
  };
  const app=createPortainer(()=>true);
  await app.refresh();
  assert.equal(calls.length,0);
  const panel=get('portainer-containers').previous;
  const control=name=>panel.querySelectorAll('button').find(b=>b.name===name);
  assert.ok(control('mapOpen'),'missing infrastructure map in '+lang);
  await control('mapOpen').click();
  assert.deepEqual(calls,['/api/portainer/2/topology?offset=0']);
  assert.match(panel.text,/frontend/);
  assert.match(panel.text,/backend/);
  assert.match(panel.text,/2\/service\/2/);
  if(lang==='fr'){
   assert.match(panel.text,/Impact possible/);
   assert.match(panel.text,/Déclaration manuelle/);
   assert.match(panel.text,/Hypothèse/);
   assert.match(panel.text,/En marche/);
   assert.doesNotMatch(panel.text,/running|healthy|exited|unknown/);
   assert.match(panel.text,/intention inconnue/);
   assert.match(panel.text,/Alerte envoyée/);
  }
  assert.equal(panel.querySelectorAll('path').length,4);
  const width=()=>Number(panel.querySelectorAll('svg')[0].width);
  const initial=width();
  await control('mapZoomIn').click();
  assert.ok(width()>initial);
  const search=panel.querySelectorAll('input')[0];
  search.value='front';search.events.input();
  assert.doesNotMatch(panel.text,/backend/);
  assert.equal(panel.querySelectorAll('path').length,3);
  assert.equal(calls.length,1);
  const next=control('mapNext');
  const pending=next.click();
  await next.click();
  assert.equal(calls.length,2);
  assert.match(calls[1],/offset=50$/);
  app.clear();
  release();await pending;
  assert.doesNotMatch(panel.text,/frontend|backend/);
  assert.equal(panel.querySelectorAll('svg').length,0);
 }
});
