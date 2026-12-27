const {test}=require('node:test');
const assert=require('node:assert/strict');
test('sources remain separate even when catalogues report identical sizes',async()=>{
 const {storageSources}=await import('../src/web/js/storage-sources.js');
 const result=storageSources({storage:{knownBytes:200,completeBytes:200}},
  {totalStorageBytes:200,fileCount:3},
  [{id:'totals.spaceSaved',status:'ok',value:40,unit:'GB'}]);
 assert.equal(result.combinedBytes,null);
 assert.equal(result.physicalDiskBytes,null);
 assert.equal(result.sources.radarr.completeBytes,200);
 assert.equal(result.sources.quven.reportedBytes,200);
 assert.deepEqual(result.sources.tdarr.historicalSavings,{value:40,unit:'GB'});
 assert.equal(result.sources.tdarr.estimatedFutureSavings,null);
});
test('missing fields and Tdarr Pro values are unavailable, not zero',async()=>{
 const {storageSources}=await import('../src/web/js/storage-sources.js');
 const result=storageSources({storage:{knownBytes:200,completeBytes:null}},null,
  [{id:'totals.spaceSaved',status:'pro_required',value:15,unit:'GB'}]);
 assert.equal(result.sources.radarr.completeBytes,null);
 assert.equal(result.sources.radarr.complete,false);
 assert.equal(result.sources.quven.reportedBytes,null);
 assert.equal(result.sources.tdarr.historicalSavings,null);
});

test('Tdarr statistics accept both flat metrics and wrapped metrics without guessing',async()=>{
 const {storageSources}=await import('../src/web/js/storage-sources.js');
 const metric={id:'totals.spaceSaved',status:'ok',value:7,unit:'GB'};
 assert.deepEqual(storageSources(null,null,{metrics:[metric]}).sources.tdarr.historicalSavings,{value:7,unit:'GB'});
 assert.deepEqual(storageSources(null,null,[metric]).sources.tdarr.historicalSavings,{value:7,unit:'GB'});
 assert.equal(storageSources(null,null,{metrics:null}).sources.tdarr.historicalSavings,null);
});

test('Quven inventory storage keeps unknown sizes and conflicting duplicates unknown',async()=>{
 const {quvenStorageReview}=await import('../src/web/js/storage-sources.js');
 const id='12345678-1234-1234-1234-123456789abc';
 const item={mediaId:id,kind:'Movie',title:'Film',fileCount:1,sizeBytes:100};
 const page=items=>({data:{items,page:1,pageSize:100,totalCount:items.length},type:'movie'});
 const result=quvenStorageReview([page([item]),page([{...item,sizeBytes:200}])]);
 assert.equal(result.count,1);assert.equal(result.unknown,1);assert.equal(result.knownBytes,null);
 assert.equal(result.physicalBytes,null);
 assert.equal(quvenStorageReview([page([item]),page([item])]).knownBytes,100);
});

test('Quven scan is bounded and round-robin across libraries',async()=>{
 const {scanQuvenStorage}=await import('../src/web/js/storage-sources.js');
 const ids=['12345678-1234-1234-1234-123456789abc','12345678-1234-1234-1234-123456789abd'];
 const calls=[];
 const result=await scanQuvenStorage(async path=>{
  if(path.endsWith('/libraries'))return {items:ids.map(id=>({id,kind:'Movie'}))};
  calls.push(path);const page=Number(path.split('/').at(-1));
  return {page,pageSize:100,totalCount:300,items:Array.from({length:100},(_,i)=>({mediaId:'12345678-1234-1234-1234-'+String(i+page*100).padStart(12,'0'),kind:'Movie',title:'Film',fileCount:1,sizeBytes:1}))};
 },()=>true,{pageBudget:3});
 assert.equal(calls.length,3);assert.ok(calls[0].includes(ids[0]));assert.ok(calls[1].includes(ids[1]));assert.ok(calls[2].endsWith('/2'));assert.equal(result.partial,true);
});

test('Quven inventory distinguishes empty from denied and failed retrieval',async()=>{
 const {scanQuvenStorage}=await import('../src/web/js/storage-sources.js');
 const id='12345678-1234-1234-1234-123456789abc';
 const libraries={items:[{id,kind:'Movie'}]};
 const empty=await scanQuvenStorage(async path=>path.endsWith('/libraries')?libraries:
  {items:[],totalCount:0,page:1,pageSize:100},()=>true);
 assert.equal(empty.state,'empty');
 assert.equal(empty.count,0);
 const denied=await scanQuvenStorage(async path=>{
  if(path.endsWith('/libraries'))return libraries;
  throw Error('Accès interdit (403)');
 },()=>true);
 assert.equal(denied.state,'permission');
 assert.equal(denied.errors,1);
 assert.equal(denied.pages,0);
 const unavailable=await scanQuvenStorage(async path=>{
  if(path.endsWith('/libraries'))return libraries;
  throw Error('Connexion impossible');
 },()=>true);
 assert.equal(unavailable.state,'unavailable');
 assert.equal(unavailable.count,0);
 assert.equal(unavailable.failures.unavailable,1);
});

test('Quven inventory reports partial pages and ignores non-video libraries',async()=>{
 const {scanQuvenStorage}=await import('../src/web/js/storage-sources.js');
 const id='12345678-1234-1234-1234-123456789abc';
 let requests=0;
 const result=await scanQuvenStorage(async path=>{
  if(path.endsWith('/libraries'))return {items:[{id,kind:'Movie'},{id:'invalid',kind:'Music'}]};
  requests++;
  return {page:1,pageSize:100,totalCount:1,
   items:[{mediaId:id,kind:'Movie',title:'Film',fileCount:1,sizeBytes:null}]};
 },()=>true);
 assert.equal(result.state,'complete');
 assert.equal(result.count,1);
 assert.equal(result.unknown,1);
 assert.equal(requests,1);
});

test('Quven library-list permission failures remain distinguishable',async()=>{
 const {scanQuvenStorage}=await import('../src/web/js/storage-sources.js');
 const denied=await scanQuvenStorage(async()=>{throw Error("Clé d'intégration Quven refusée");},()=>true);
 assert.equal(denied.state,'permission');
 assert.equal(denied.pages,0);
 assert.equal(denied.failures.permission,1);
 const unavailable=await scanQuvenStorage(async()=>{throw Error('Quven inaccessible');},()=>true);
 assert.equal(unavailable.state,'unavailable');
 assert.equal(unavailable.errors,1);
});


test('Quven recent catalogue propagates validated TMDb identity without guessing',async()=>{
 const {quvenStorageReview}=await import('../src/web/js/storage-sources.js');
 const mediaId='12345678-1234-1234-1234-123456789abc';
 const page=tmdbId=>[{type:'movie',data:{
  items:[{mediaId,kind:'Movie',title:'Film',fileCount:1,
   sizeBytes:100,addedUtc:'2025-01-01T00:00:00Z',tmdbId}],
  page:1,pageSize:100,totalCount:1
 }}];
 assert.equal(quvenStorageReview(page(123)).recent[0].tmdbId,123);
 assert.equal(quvenStorageReview(page('123')).recent[0].tmdbId,null);
});

test('cancelled Quven scan never starts or continues catalogue reads',async()=>{
 const {scanQuvenStorage}=await import('../src/web/js/storage-sources.js');
 let calls=0,active=false;
 const read=async()=>{calls++;active=false;return {items:[]};};
 assert.equal(await scanQuvenStorage(read,()=>active),null);
 assert.equal(calls,0);
 active=true;
 assert.equal(await scanQuvenStorage(read,()=>active),null);
 assert.equal(calls,1);
});
test('null Tdarr metric entries do not hide valid historical savings',async()=>{
 const {storageSources}=await import('../src/web/js/storage-sources.js');
 assert.equal(storageSources(null,null,[null,{id:'totals.spaceSaved',status:'ok',value:7}]).sources.tdarr.historicalSavings.value,7);
});

test('saved NAS reads send consent only and never retry with manual credentials',async()=>{
 const {readDsmCapacity,readUnraidCapacity}=await import('../src/web/js/storage-sources.js');
 const previous=global.fetch,calls=[];
 global.fetch=async(path,options)=>{
  calls.push([path,JSON.parse(options.body)]);
  return {ok:true,json:async()=>({state:'notConfigured'})};
 };
 try{
  assert.equal((await readDsmCapacity(undefined,true)).state,'notConfigured');
  assert.equal((await readUnraidCapacity('ignored','ignored',undefined,true)).state,'notConfigured');
  assert.deepEqual(calls,[
   ['/api/storage/dsm/configured-capacity',{consent:true}],
   ['/api/storage/unraid/configured-capacity',{consent:true}]
  ]);
 }finally{global.fetch=previous;}
});

test('NAS settings clear secrets and discard late status after closing',async()=>{
 const {bindNasSettings}=await import('../src/web/js/integration-settings.js');
 const oldDocument=global.document,oldFetch=global.fetch;
 const nodes=new Map(),requests=[];
 function node(id){
  if(!nodes.has(id))nodes.set(id,{id,value:'',textContent:'',open:true,checkValidity:()=>true,
   addEventListener(name,fn){this[name]=fn;}});
  return nodes.get(id);
 }
 global.document={getElementById:node,querySelector:()=>node('edit')};
 global.fetch=(path,options)=>new Promise(resolve=>requests.push({path,options,resolve}));
 try{
  for(const id of ['dsm','unraid','truenas']){
   nodes.clear();requests.length=0;
   const field=name=>node('nas-'+id+'-'+name);
   const clear=bindNasSettings(id,()=>true);
   node('edit').click();
   field('title-dialog').close();
   assert.ok(requests[0].options.signal.aborted);
   requests[0].resolve({ok:true,json:async()=>({configured:true,url:'https://stale.invalid'})});
   await new Promise(resolve=>setImmediate(resolve));
   assert.equal(field('url').value,'');
   field('url').value='https://example.invalid';
   field('user').value='fixture';
   field('secret').value='fixture-secret';
   const done=field('test').click();
   assert.equal(field('secret').value,'');
   assert.equal(requests[1].path,'/api/settings/nas/'+id+'/test');
   const body=JSON.parse(requests[1].options.body);
   if(id==='truenas')assert.equal(body.username,'fixture');
   assert.equal(body[id==='dsm'?'password':'apiKey'],'fixture-secret');
   requests[1].resolve({ok:true,json:async()=>({state:'measured'})});
   await done;
   assert.ok(!field('feedback').textContent.includes('fixture-secret'));
   clear();
   assert.equal(field('feedback').textContent,'');
  }
 }finally{global.document=oldDocument;global.fetch=oldFetch;}
});
