const assert=require('node:assert/strict');
const {test}=require('node:test');

test('DSM panel only reads on demand and drops late replies after logout',async t=>{
 const previous={document:global.document,location:global.location,fetch:global.fetch};
 t.after(()=>Object.assign(global,previous));
 const panels=[];
 class Element{
  children=[]; events={};textContent='';
  setAttribute(){}
  removeAttribute(){}
  addEventListener(name,fn){this.events[name]=fn}
  append(...els){this.children.push(...els)}
  replaceChildren(){this.children=[];this.textContent=''}
  before(...els){panels.push(...els)}
  remove(){this.removed=true}
 }
 global.document={getElementById:()=>new Element(),createElement:()=>new Element()};
 global.location={hash:'#storage'};
 let reads=0,resolve,finish;
 global.fetch=async path=>{
  if(path!='/api/storage/dsm/capacity')return new Promise(r=>finish=r);
  reads++;
  if(reads===2)await new Promise(r=>resolve=r);
  return Response.json({state:'measured',observedAt:1700000000,data:{total:2,shares:[{name:'private',additional:{volume_status:{totalspace:100,freespace:0,readonly:true}}}]}});
 };
 const storage=(await import('../src/web/js/storage.js')).createStorage(()=>true,()=>[]);
 const load=storage.loadStorage();
 const live=panels[1];live.open=true;
 const [run,output]=live.children.slice(-2);
 assert.equal(reads,0);
 await run.events.click();
 const result=output.children.map(e=>e.textContent).join(' ');
 assert.match(result,/Couverture partielle/);
 assert.match(result,/0 B \/ 100 B/);
 assert.doesNotMatch(result,/private/);
 const late=run.events.click();
 await run.events.click();
 assert.equal(reads,2);
 storage.clearStorage();
 resolve();finish(Response.json({}));await late;await load;
 assert.equal(output.children.length,0);
 assert.ok(live.removed);
});

test('Unraid panel keeps the key transient and discards late results',async t=>{
 const previous={document:global.document,location:global.location,fetch:global.fetch};
 t.after(()=>Object.assign(global,previous));
 const panels=[];
 class Element{
  children=[];events={};textContent='';value='';
  setAttribute(){}
  removeAttribute(){}
  addEventListener(name,fn){this.events[name]=fn}
  append(...els){this.children.push(...els)}
  replaceChildren(){this.children=[];this.textContent=''}
  before(...els){panels.push(...els)}
  remove(){this.removed=true}
 }
 global.document={getElementById:()=>new Element(),createElement:()=>new Element()};
 global.location={hash:'#storage'};
 let reads=0,resolve,finish,signal;
 global.fetch=async(path,options)=>{
  if(path!='/api/storage/unraid/capacity')return new Promise(r=>finish=r);
  reads++;
  assert.equal(options.method,'POST');
  assert.deepEqual(JSON.parse(options.body),{url:'https://nas',apiKey:'fixture-key',consent:true});
  signal=options.signal;
  if(reads===2)await new Promise(r=>resolve=r);
  return Response.json({state:'measured',observedAt:1700000000,data:{array:{name:'private',capacity:{kilobytes:{total:'100',free:'0'}}}}});
 };
 const storage=(await import('../src/web/js/storage.js')).createStorage(()=>true,()=>[]);
 const load=storage.loadStorage();
 const unraid=panels[2];
 const [stored,manual,output]=unraid.children.slice(-3);
 assert.equal(stored.type,'button');
 const [urlLabel,keyLabel,run]=manual.children.slice(-3);
 manual.open=true;
 const url=urlLabel.children[0],key=keyLabel.children[0];
 assert.equal(key.type,'password');
 assert.equal(reads,0);
 unraid.open=true;url.value='https://nas';key.value='fixture-key';
 await run.events.click();
 assert.equal(key.value,'');
 assert.equal(reads,1);
 const rendered=output.children.map(e=>e.textContent).join(' ');
 assert.match(rendered,/0 kB \/ 100 kB/);
 assert.doesNotMatch(rendered,/private|fixture-key/);
 key.value='fixture-key';
 const late=run.events.click();
 assert.equal(key.value,'');
 await run.events.click();
 assert.equal(reads,2);
 storage.clearStorage();
 assert.equal(signal.aborted,true);
 assert.equal(url.value,'');
 assert.equal(key.value,'');
 resolve();finish(Response.json({}));await late;await load;
 assert.equal(output.children.length,0);
 assert.ok(unraid.removed);
});
