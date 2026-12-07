const {test}=require('node:test');
const assert=require('node:assert/strict');
const fs=require('node:fs');
const source=fs.readFileSync('src/web/js/console.js','utf8');
test('Gotify test requires confirmation and is separate from report',()=>{
 assert.match(source,/if\(\(command==='gotify-test'\|\|importTest\)&&!confirm\(/);
 assert.match(source,/else if\(command==='gotify-test'\|\|importTest\)\{/);
 assert.equal((source.match(/\/api\/gotify\/test-message/g)||[]).length,1);
 assert.match(source,/method:'POST'/);
 assert.match(source,/data.sent!==true/);
 assert.match(source,/if\(!isAuthenticated\(\)\)return/);
});
test('console cancels stale requests and uses safe text output',()=>{
 assert.match(source,/controller\?\.abort\(\)/);
 assert.match(source,/if\(controller\)return/);
 assert.match(source,/if\(token!==serial\|\|!isAuthenticated\(\)\)return/);
 assert.match(source,/output\.textContent=/);
});

test('media previews are allowlisted and excluded from reports',()=>{
 for(const kind of ['movie','series','anime'])assert.ok(source.includes("'gotify-test-"+kind+"':'"+kind+"'"));
 assert.match(source,/Object\.hasOwn\(IMPORT_TESTS,command\)/);
 assert.match(source,/\/api\/gotify\/test-import\//);
 assert.match(source,/run\('report'\)/);
});

test('Discovery diagnostic remains a read-only authenticated console command',()=>{
 assert.match(source,/\x27discovery\x27/);
 assert.match(source,/\/api\/settings\/console\/discovery/);
 assert.match(source,/else result=await collectReport\(read,signal,\{/);
 assert.doesNotMatch(source,/\/api\/seerr\/request\x27,\{method:\x27POST\x27/);
});

test('Gateway diagnostic is read-only and available in aggregate reports',()=>{
 assert.ok(source.includes("'gateway'"));
 assert.match(source,/\/api\/settings\/console\/gateway/);
 assert.match(source,/gateway:'\/api\/settings\/console\/gateway'/);
});

test('Seerr safety diagnostics are included without sending requests',()=>{
 assert.ok(source.includes("'seerr'"));
 assert.match(source,/\/api\/settings\/console\/seerr/);
 assert.match(source,/seerr:'\/api\/settings\/console\/seerr'/);
});

test('aggregate report preserves successful sections and skips remaining reads after abort',async()=>{
 const {collectReport}=await import('../src/web/js/console.js');
 const controller=new AbortController();
 const calls=[];
 const result=await collectReport(async path=>{
  calls.push(path);
  if(path.endsWith('/notifications'))throw Error('private upstream body');
  if(path.endsWith('/discovery'))controller.abort();
  return {checks:[{status:'PASS'}]};
 },controller.signal);
 assert.equal(result.integrations.checks[0].status,'PASS');
 assert.equal(result.notifications.checks[0].status,'FAIL');
 assert.equal(result.discovery.checks[0].status,'PASS');
 assert.equal(result.gateway.checks[0].status,'SKIP');
 assert.equal(result.seerr.checks[0].status,'SKIP');
 assert.equal(calls.length,3);
 assert.ok(!JSON.stringify(result).includes('private upstream body'));
});

test('artwork diagnostics are local, bounded and never include media titles',async()=>{
 const {localArtworkReport}=await import('../src/web/js/console.js');
 const empty=localArtworkReport({dispatchEvent(){}});
 assert.equal(empty.checks[0].status,'SKIP');
 const originalEvent=global.CustomEvent;
 global.CustomEvent=class {constructor(type,options){this.type=type;this.detail=options.detail;}};
 try{
  const snapshot={schemaVersion:1,mode:'local-observation',readOnly:true,capacity:128,
   concurrency:3,cacheEntries:5,activeLookups:1,queuedLookups:2,
   attempts:15,matched:7,missing:6,cacheHits:9};
  const source={dispatchEvent(event){
   assert.equal(event.type,'vision-artwork-diagnostic');
   event.detail.resolve(snapshot);
  }};
  const result=localArtworkReport(source);
  assert.equal(result.checks[0].status,'PASS');
  assert.equal(result.cacheEntries,5);
  assert.equal(result.checks[1].status,'WARN');
  for(const [counts,status] of [
   [{attempts:0,matched:0,missing:0},'SKIP'],
   [{attempts:3,matched:0,missing:3},'WARN'],
   [{attempts:3,matched:3,missing:0},'PASS']
  ]){
   const observed=localArtworkReport({dispatchEvent(event){
    event.detail.resolve({...snapshot,...counts});
   }});
   assert.equal(observed.checks[1].status,status);
  }
  assert.ok(!JSON.stringify(result).includes('secret'));
  const broken=localArtworkReport({dispatchEvent(event){
   event.detail.resolve({...snapshot,activeLookups:4,apiKey:'SECRET',title:'Private Album'});
  }});
  assert.equal(broken.checks[0].status,'FAIL');
  assert.ok(!JSON.stringify(broken).includes('SECRET'));
  assert.ok(!JSON.stringify(broken).includes('Private Album'));
  const forged=localArtworkReport({dispatchEvent(event){
   event.detail.resolve({...snapshot,capacity:'128',apiKey:'SECRET'});
  }});
  assert.equal(forged.checks[0].status,'FAIL');
  assert.ok(!JSON.stringify(forged).includes('SECRET'));
  const circular={};circular.self=circular;
  const unsafe=localArtworkReport({dispatchEvent(event){
   event.detail.resolve({...snapshot,capacity:'PRIVATE TOKEN',matched:circular});
  }});
  assert.equal(unsafe.checks[0].status,'FAIL');
  assert.ok(!JSON.stringify(unsafe).includes('PRIVATE TOKEN'));
  assert.equal(unsafe.capacity,undefined);
  const crashed=localArtworkReport({dispatchEvent(){throw Error('SECRET');}});
  assert.equal(crashed.checks[0].status,'FAIL');
  assert.ok(!JSON.stringify(crashed).includes('SECRET'));
  const malformed=localArtworkReport({dispatchEvent(event){
   event.detail.resolve('not a valid snapshot');
  }});
  assert.equal(malformed.checks[0].status,'FAIL');
  const hostile=localArtworkReport({dispatchEvent(event){
   event.detail.resolve(new Proxy({}, {get(){throw Error('SECRET');}}));
  }});
  assert.equal(hostile.checks[0].status,'FAIL');
  assert.ok(!JSON.stringify(hostile).includes('SECRET'));
 }finally{global.CustomEvent=originalEvent;}
});
test('artwork command is read-only and available in console selector',()=>{
 const html=fs.readFileSync('src/dashboard.html','utf8');
 assert.match(html,/<option value="artwork" data-i18n="[^"]+">/);
 assert.match(source,/else if\(command==='artwork'\)result=localArtworkReport\(\)/);
 assert.doesNotMatch(source,/vision-artwork-diagnostic[^\n]*POST/);
});

test('aggregate report rejects malformed section payloads without skipping healthy sections',async()=>{
 const {collectReport}=await import('../src/web/js/console.js');
 const controller=new AbortController();
 const result=await collectReport(async path=>path.endsWith('/discovery')?null
  :path.endsWith('/gateway')?['unexpected']:{checks:[{check:'ok',status:'PASS'}]},controller.signal);
 assert.equal(result.integrations.checks[0].status,'PASS');
 assert.equal(result.discovery.checks[0].status,'FAIL');
 assert.equal(result.gateway.checks[0].status,'FAIL');
 assert.equal(result.seerr.checks[0].status,'PASS');
});

test('aggregate report rejects empty objects but accepts valid notification status',async()=>{
 const {collectReport}=await import('../src/web/js/console.js');
 const controller=new AbortController();
 const result=await collectReport(async path=>path.endsWith('/notifications')
  ?{status:'PASS',configuration:{enabled:false}}:{},controller.signal);
 assert.equal(result.integrations.checks[0].status,'FAIL');
 assert.equal(result.notifications.status,'PASS');
 assert.equal(result.discovery.checks[0].status,'FAIL');
 assert.equal(result.gateway.checks[0].status,'FAIL');
 assert.equal(result.seerr.checks[0].status,'FAIL');
});

test('aggregate report rejects empty checks and forged status values without losing healthy sections',async()=>{
 const {collectReport}=await import('../src/web/js/console.js');
 const controller=new AbortController();
 const result=await collectReport(async path=>{
  if(path.endsWith('/validate'))return {checks:[]};
  if(path.endsWith('/notifications'))return {status:'SUCCESS',token:'PRIVATE'};
  if(path.endsWith('/discovery'))return {checks:[{status:'PASS'},{status:'UNKNOWN'}]};
  if(path.endsWith('/gateway'))return {checks:[{status:'SKIP'}]};
  return {checks:[{status:'WARN'}]};
 },controller.signal);
 for(const name of ['integrations','notifications','discovery'])
  assert.equal(result[name].checks[0].status,'FAIL');
 assert.equal(result.gateway.checks[0].status,'SKIP');
 assert.equal(result.seerr.checks[0].status,'WARN');
 assert.ok(!JSON.stringify(result).includes('PRIVATE'));
});

test('aggregate report does not accept a notification-style summary from other endpoints',async()=>{
 const {collectReport}=await import('../src/web/js/console.js');
 const controller=new AbortController();
 const result=await collectReport(async path=>path.endsWith('/notifications')
  ?{status:'PASS'}:{status:'PASS',token:'PRIVATE'},controller.signal);
 for(const name of ['integrations','discovery','gateway','seerr'])
  assert.equal(result[name].checks[0].status,'FAIL');
 assert.equal(result.notifications.status,'PASS');
 assert.ok(!JSON.stringify(result).includes('PRIVATE'));
});

test('module visibility diagnostic is a local read-only command',()=>{
 const html=fs.readFileSync('src/dashboard.html','utf8');
 assert.ok(/<option value="modules" data-i18n="[^"]+">/.test(html));
 assert.match(source,/browserModuleReport\(document,window\)/);
 assert.ok(source.includes("'modules'"));
});

test('module diagnostic survives blocked localStorage access',async()=>{
 const {browserModuleReport}=await import('../src/web/js/console.js');
 const result=browserModuleReport({querySelector:()=>null,querySelectorAll:()=>[]},{get localStorage(){throw Error('PRIVATE');}});
 assert.equal(result.checks[1].status,'SKIP');
 assert.ok(!JSON.stringify(result).includes('PRIVATE'));
});

 test('aggregate report includes independent local observations',async()=>{
 const {collectReport}=await import('../src/web/js/console.js');
 const result=await collectReport(async()=>({checks:[{status:'PASS'}]}),new AbortController().signal,{
  artwork:()=>({checks:[{status:'SKIP'}]}),modules:()=>{throw Error('PRIVATE');}
 });
 assert.equal(result.artwork.checks[0].status,'SKIP');
 assert.equal(result.modules.checks[0].status,'FAIL');
 assert.ok(!JSON.stringify(result).includes('PRIVATE'));
});

test('artwork console exports only allowed numeric render and reason counters',async()=>{
 const {localArtworkReport}=await import('../src/web/js/console.js');
 const result=localArtworkReport({dispatchEvent(event){
  event.detail.resolve({capacity:128,concurrency:3,cacheEntries:0,activeLookups:0,
   queuedLookups:0,attempts:2,matched:1,missing:1,cacheHits:0,
   ambiguous:1,requestErrors:0,invalidCover:-1,title:'PRIVATE',
   render:{nativeLoads:2,nativeErrors:1,fallbackLoads:1,fallbackErrors:'PRIVATE',token:'PRIVATE'}});
 }});
 assert.equal(result.reasons.ambiguous,1);
 assert.equal(result.reasons.invalidCover,undefined);
 assert.equal(result.render.nativeLoads,2);
 assert.equal(result.render.fallbackLoads,1);
 assert.equal(result.render.fallbackErrors,undefined);
 assert.ok(!JSON.stringify(result).includes('PRIVATE'));
});
