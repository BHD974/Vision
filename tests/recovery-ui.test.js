const {test}=require('node:test');
const assert=require('node:assert/strict');
test('recovery UI only binds a verified repository to its exact destination',async()=>{
 const {recoveryBinding,recoveryPolicy}=await import('../src/web/js/recovery.js');
 const probe={destination:'sftp',repositoryVerified:true,identity:{repositoryId:'a'.repeat(64)}};
 assert.equal(recoveryBinding(probe,'sftp'),'a'.repeat(64));
 assert.equal(recoveryBinding(probe,'local'),null);
 assert.equal(recoveryBinding({...probe,repositoryVerified:false},'sftp'),null);
 assert.equal(recoveryBinding({...probe,identity:{repositoryId:'bad'}},'sftp'),null);
 assert.deepEqual(recoveryPolicy([7,4,12]),{daily:7,weekly:4,monthly:12});
 for(const bad of [[0,4,12],[366,4,12],[7.5,4,12],[7,4],['7',4,12]])assert.equal(recoveryPolicy(bad),null);
});

test('recovery drill requires exact verified journal binding and server admission',async()=>{
 const {recoveryDrillAllowed}=await import('../src/web/js/recovery.js');
 const job={id:'a'.repeat(32),phase:'verified',destination:'local',receipt:{repositoryId:'b'.repeat(64),snapshotId:'c'.repeat(64)}};
 const report={restoreDrillEnabled:true,restoreDrillEligibleIds:[job.id],executionEnabled:true,jobActive:false,
  reconciliationRequired:false,jobs:[job],destinations:[{id:'local',runnerAvailable:true}]};
 assert.equal(recoveryDrillAllowed(report,job),true);
 for(const change of [{restoreDrillEnabled:false},{restoreDrillEligibleIds:[]},{jobActive:true},
  {reconciliationRequired:true},{jobs:[]},{destinations:[]}])assert.equal(recoveryDrillAllowed({...report,...change},job),false);
 assert.equal(recoveryDrillAllowed(report,{...job}),false);
});

test('recovery panel mounts without requests and ignores late replies after teardown',async t=>{
 const previous={document:global.document,location:global.location,fetch:global.fetch};
 t.after(()=>Object.assign(global,previous));
 class Element{
  children=[];events={};attributes={};textContent='';value='';open=false;isConnected=true;
  setAttribute(key,value){this.attributes[key]=value}
  removeAttribute(key){delete this.attributes[key]}
  addEventListener(name,fn){this.events[name]=fn}
  append(...els){this.children.push(...els)}
  replaceChildren(...els){this.children=els;this.textContent=''}
  before(...els){this.children.push(...els)}
  remove(){this.isConnected=false}
 }
 global.document={createElement:()=>new Element()};
 global.location={hash:'#storage'};
 let reads=0,resolve;
 global.fetch=async path=>{
  assert.equal(path,'/api/recovery/jobs');
  reads++;
  return new Promise(r=>resolve=r);
 };
 const {mountRecovery}=await import('../src/web/js/recovery.js');
 const anchor=new Element();
 const cleanup=mountRecovery(anchor,()=>true);
 const panel=anchor.children[0];
 assert.equal(reads,0);
 panel.open=true;panel.events.toggle();
 assert.equal(reads,1);
 cleanup();
 resolve(Response.json({jobs:[{id:'a'.repeat(32),phase:'verified'}]}));
 await new Promise(r=>setImmediate(r));
 assert.equal(panel.isConnected,false);
 assert.equal(panel.children.at(-1).children.length,0);
 assert.equal(panel.children.at(-2).children.length,0);
});

test('recovery locks uncertain actions while busy and ignores stale controls',async t=>{
 const previous={document:global.document,location:global.location,fetch:global.fetch,confirm:global.confirm};
 t.after(()=>Object.assign(global,previous));
 class Element{
  children=[];events={};textContent='';value='';open=false;isConnected=true;
  setAttribute(){}
  removeAttribute(){}
  addEventListener(name,fn){this.events[name]=fn}
  append(...els){this.children.push(...els)}
  replaceChildren(...els){this.children=els;this.textContent=''}
  before(...els){this.children.push(...els)}
  remove(){this.isConnected=false}
 }
 global.document={createElement:()=>new Element()};
 global.location={hash:'#storage'};
 let confirms=0,reads=0,resolve;
 global.confirm=()=>{confirms++;return false};
 const job={id:'a'.repeat(32),phase:'uncertain',destination:'sftp',dispatch:{repositoryId:'b'.repeat(64),requestTagged:true}};
 const report={executionEnabled:true,jobActive:false,reconciliationRequired:true,journalFull:false,
  destinations:[{id:'sftp',runnerAvailable:true}],jobs:[job]};
 global.fetch=async path=>{
  assert.equal(path,'/api/recovery/jobs');
  if(++reads===1)return Response.json(report);
  return new Promise(r=>resolve=r);
 };
 const {mountRecovery}=await import('../src/web/js/recovery.js');
 const anchor=new Element(),cleanup=mountRecovery(anchor,()=>true);
 const panel=anchor.children[0];
 panel.open=true;panel.events.toggle();
 await new Promise(r=>setImmediate(r));
 const row=panel.children.at(-1).children.at(-1);
 const close=row.children.at(-1),reconcile=row.children.at(-3);
 assert.equal(close.disabled,false);
 assert.equal(reconcile.disabled,false);
 assert.ok(row.children.some(child=>child.textContent.includes('SFTP')));
 assert.ok(row.children.some(child=>child.textContent.includes('b'.repeat(64))));
 assert.ok(panel.children.at(-1).children.some(child=>child.textContent.includes('Réconciliation requise : Oui')));
 panel.children[2].children.at(-1).events.click();
 assert.equal(close.disabled,true);
 assert.equal(reconcile.disabled,true);
 close.events.click();reconcile.events.click();
 assert.equal(confirms,0);
 resolve(Response.json({...report,jobs:[],reconciliationRequired:false}));
 await new Promise(r=>setImmediate(r));
 close.events.click();reconcile.events.click();
 assert.equal(confirms,0);
 assert.equal(reads,2);
 cleanup();
});

test('recovery requires journal evidence after a lost backup response',async t=>{
 const previous={document:global.document,location:global.location,fetch:global.fetch,
  confirm:global.confirm,isSecureContext:global.isSecureContext};
 t.after(()=>Object.assign(global,previous));
 class Element{
  children=[];events={};textContent='';value='';open=false;isConnected=true;
  setAttribute(){}
  removeAttribute(){}
  addEventListener(name,fn){this.events[name]=fn}
  append(...els){this.children.push(...els)}
  replaceChildren(...els){this.children=els;this.textContent=''}
  before(...els){this.children.push(...els)}
  remove(){this.isConnected=false}
 }
 global.document={createElement:()=>new Element()};
 global.location={hash:'#storage'};
 global.isSecureContext=true;
 global.confirm=()=>true;
 const repositoryId='b'.repeat(64);
 const report={executionEnabled:true,jobActive:false,reconciliationRequired:false,journalFull:false,
  destinations:[{id:'local',runnerAvailable:true}],jobs:[]};
 let sent=null,posts=0;
 global.fetch=async (path,options)=>{
  if(path==='/api/recovery/jobs'&&options.method==='POST'){
   posts++;sent=JSON.parse(options.body);throw Error('response lost');
  }
  if(path==='/api/recovery/jobs')return Response.json(report);
  if(path==='/api/recovery/destinations/probe')return Response.json({
   destination:'local',repositoryVerified:true,identity:{repositoryId}});
  if(path==='/api/recovery/plan')return Response.json({
   mode:'previewOnly',executionAllowed:false,backupCreated:false,sources:[{id:'arrSettings'},{id:'nasSettings'}]});
  throw Error('unexpected path '+path);
 };
 const {mountRecovery}=await import('../src/web/js/recovery.js');
 const anchor=new Element(),cleanup=mountRecovery(anchor,()=>true);
 const panel=anchor.children[0],controls=panel.children[2].children;
 const [destination,probe,source]=controls;
 const preview=controls.find(el=>el.textContent==='Prévisualiser la sélection');
 const start=controls.find(el=>el.textContent==='Créer une sauvegarde'),refresh=controls.at(-1);
 const nas=controls.find(el=>el.textContent.trim()==='Réglages NAS').children[0];
 assert.ok(!nas.checked);
 nas.checked=true;nas.events.change();
 destination.children[0].value='local';
 const checkbox=source.children[0];
 checkbox.checked=true;checkbox.events.change();
 const flush=()=>new Promise(r=>setImmediate(r));
 panel.open=true;panel.events.toggle();await flush();
 await probe.events.click();await preview.events.click();
 assert.equal(start.disabled,false);
 start.events.click();await flush();
 assert.equal(posts,1);
 assert.deepEqual(sent.sources,['arrSettings','nasSettings']);
 assert.match(sent.requestId,/^[a-f0-9]{32}$/);
 assert.ok(panel.children[3].textContent.includes(sent.requestId));
 await refresh.events.click();
 await probe.events.click();await preview.events.click();
 assert.equal(start.disabled,true);
 start.events.click();await flush();assert.equal(posts,1);
 report.jobs=[{id:sent.requestId,phase:'failed',destination:'local'}];
 await refresh.events.click();
 await probe.events.click();await preview.events.click();
 assert.equal(start.disabled,false);
 cleanup();
});

test('isolated drill confirms exact job, rejects stale controls and displays evidence',async t=>{
 const previous={document:global.document,location:global.location,fetch:global.fetch,confirm:global.confirm};
 t.after(()=>Object.assign(global,previous));
 class Element{
  children=[];events={};textContent='';value='';open=false;isConnected=true;
  setAttribute(){}
  removeAttribute(){}
  addEventListener(name,fn){this.events[name]=fn}
  append(...els){this.children.push(...els)}
  replaceChildren(...els){this.children=els;this.textContent=''}
  before(...els){this.children.push(...els)}
  remove(){this.isConnected=false}
 }
 global.document={createElement:()=>new Element()};
 global.location={hash:'#storage'};
 const job={id:'a'.repeat(32),phase:'verified',destination:'local',receipt:{repositoryId:'b'.repeat(64),snapshotId:'c'.repeat(64)}};
 const report={restoreDrillEnabled:true,restoreDrillEligibleIds:[job.id],executionEnabled:true,jobActive:false,
  reconciliationRequired:false,jobs:[job],destinations:[{id:'local',runnerAvailable:true}]};
 let confirms=0,posts=0,resolve,confirm=false;
 global.confirm=()=>{confirms++;return confirm};
 global.fetch=async(path,options)=>{
  if(path==='/api/recovery/jobs')return Response.json(report);
  assert.equal(path,'/api/recovery/jobs/drill');posts++;
  assert.deepEqual(JSON.parse(options.body),{requestId:job.id,confirm:true});
  return new Promise(r=>resolve=r);
 };
 const {mountRecovery}=await import('../src/web/js/recovery.js');
 const anchor=new Element(),cleanup=mountRecovery(anchor,()=>true),panel=anchor.children[0];
 const flush=()=>new Promise(r=>setImmediate(r));
 panel.open=true;panel.events.toggle();await flush();
 const button=panel.children.at(-1).children.at(-1).children.at(-1);
 assert.equal(button.disabled,false);
 button.events.click();assert.equal(confirms,1);assert.equal(posts,0);
 confirm=true;button.events.click();assert.equal(posts,1);assert.equal(button.disabled,true);
 button.events.click();assert.equal(posts,1);
 resolve(Response.json({requestId:job.id,repositoryId:job.receipt.repositoryId,snapshotId:job.receipt.snapshotId,
  persistentRestore:false,evidence:{members:['personalIdentity'],bytes:42,playbackValidated:false,
   unverifiedHistoryConnections:[],isolatedReadbackVerified:true,liveRestoreAllowed:false}}));
 await flush();
 assert.ok(panel.children.at(-2).children[0].children.some(el=>el.textContent.includes('Relecture isolée vérifiée')));
 button.events.click();assert.equal(posts,1);
 cleanup();
});
