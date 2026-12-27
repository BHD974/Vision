const {test}=require('node:test');
const assert=require('node:assert/strict');

test('NAS snapshots keep source units and partial coverage without combining shares',async()=>{
 const {nasSnapshot}=await import('../src/web/js/storage-sources.js');
 assert.equal(typeof nasSnapshot,'function');
 const share={name:'private',path:'/private',additional:{volume_status:{totalspace:100,freespace:0,readonly:true}}};
 const dsm=nasSnapshot('dsm',JSON.stringify({success:true,data:{shares:[share,share,{}],total:5}}));
 assert.equal(dsm.items.length,2);
 assert.equal(dsm.items[0].free,0);
 assert.equal(dsm.items[0].unit,'B');
 assert.equal(dsm.items[0].readOnlyVolume,true);
 assert.equal(dsm.coverage,'partial');
 assert.equal(dsm.totalBytes,undefined);
 assert.ok(!JSON.stringify(dsm).includes('private'));
 const pool={name:'private',size:100,free:40,healthy:false,warning:true,topology:{secret:'private'}};
 const zfs=nasSnapshot('truenas',JSON.stringify({jsonrpc:'2.0',result:[pool,{size:null,free:null,healthy:true}]}));
 assert.equal(zfs.items[0].healthy,false);
 assert.equal(zfs.items[0].warning,true);
 assert.equal(zfs.items[1].free,null);
 assert.equal(zfs.items[1].total,null);
 assert.equal(zfs.live,false);
 assert.ok(!JSON.stringify(zfs).includes('private'));
 const array={capacity:{kilobytes:{total:'12345',free:'123',used:'12222'}},name:'private'};
 const unraid=nasSnapshot('unraid',JSON.stringify({data:{array}}));
 assert.equal(unraid.items[0].total,12345);
 assert.equal(unraid.items[0].free,123);
 assert.equal(unraid.items[0].unit,'kB');
 assert.equal(unraid.permissionsVerified,false);
 assert.equal(unraid.automaticAction,false);
 assert.ok(!JSON.stringify(unraid).includes('private'));
});

test('NAS snapshot validation rejects ambiguous input and never turns missing data into zero',async()=>{
 const {nasSnapshot}=await import('../src/web/js/storage-sources.js');
 const array={capacity:{kilobytes:{total:'999999999999999999999999',free:'0'}}};
 for(const [source,raw] of [
  ['dsm','{'],['dsm',' '.repeat(1048577)],['dsm',{success:false,data:{shares:[]}}],
  ['truenas',{result:[{size:10,free:11}]}],['truenas',{result:[{size:100,free:null}]}],
  ['truenas',{result:[{size:10,free:5}],error:{message:'private'}}],
  ['unraid',{data:{array}}],['unraid',{errors:[{message:'private'}],data:{array}}],
  ['zimaos',{data:{array}}],['other',{}],['__proto__',{}]
 ]){
  const report=nasSnapshot(source,typeof raw==='string'?raw:JSON.stringify(raw));
  assert.equal(report.coverage,'unavailable');
  assert.equal(report.items.length,0);
  assert.ok(!JSON.stringify(report).includes('private'));
 }
 const rows=Array.from({length:129},()=>({size:10,free:1}));
 const report=nasSnapshot('truenas',JSON.stringify({result:rows}));
 assert.equal(report.items.length,128);
 assert.equal(report.coverage,'partial');
});

test('DSM read sends only consent and discards malformed, stale and private fields',async t=>{
 const {readDsmCapacity}=await import('../src/web/js/storage-sources.js');
 const signal=new AbortController().signal;
 const share={name:'private',additional:{volume_status:{totalspace:100,freespace:0,readonly:true}}};
 let payload={state:'measured',observedAt:1700000000,data:{total:3,shares:[share,null]}};
 t.mock.method(globalThis,'fetch',async(path,options)=>{
  assert.equal(path,'/api/storage/dsm/capacity');
  assert.equal(options.method,'POST');
  assert.equal(options.signal,signal);
  assert.deepEqual(JSON.parse(options.body),{useDownloadStationAccount:true});
  return Response.json(payload);
 });
 const report=await readDsmCapacity(signal);
 assert.equal(report.coverage,'partial');
 assert.equal(report.items[0].free,0);
 assert.equal(report.observedAt,1700000000);
 assert.equal(report.live,true);
 assert.ok(!JSON.stringify(report).includes('private'));
 for(const state of ['unsupported','denied','unknown','notConfigured','changed','unavailable','logoutFailed']){
  payload={...payload,state};
  assert.deepEqual(await readDsmCapacity(signal),{state});
 }
 for(const observedAt of [null,0,-1,'private',Number.MAX_SAFE_INTEGER]){
  payload={...payload,state:'measured',observedAt};
  assert.deepEqual(await readDsmCapacity(signal),{state:'unknown'});
 }
});

test('NAS capability inventory never equates implementation with live support',async()=>{
 const {nasCapabilities,nasSnapshot}=await import('../src/web/js/storage-sources.js');
 const rows=nasCapabilities();
 assert.deepEqual(rows.map(({platform,mode})=>[platform,mode]),[
  ['Synology DSM','manualRead'],['Unraid','manualRead'],['TrueNAS','manualRead'],
  ['FreeNAS','unsupported'],['ZimaOS','unsupported'],['OMV / Linux','unsupported']
 ]);
 for(const row of rows){
  assert.equal(row.connected,null);
  assert.equal(row.permissionsVerified,false);
  assert.equal(row.smart,null);
  assert.equal(row.automaticAction,false);
 }
 for(const source of ['freenas','zimaos','omv','linux']){
  const report=nasSnapshot(source,JSON.stringify({result:[{size:100,free:40}]}));
  assert.equal(report.coverage,'unavailable');
  assert.equal(report.items.length,0);
 }
 rows[0].mode='unsupported';
 assert.equal(nasCapabilities()[0].mode,'manualRead');
});

test('TrueNAS fixed saved read sends only consent and strips identifiers',async t=>{
 const {readTrueNasCapacity}=await import('../src/web/js/storage-sources.js');
 const original=global.fetch;
 t.after(()=>{global.fetch=original;});
 global.fetch=async(path,options)=>{
  assert.equal(path,'/api/storage/truenas/configured-capacity');
  assert.deepEqual(JSON.parse(options.body),{consent:true});
  return Response.json({state:'measured',observedAt:100,data:[{size:100,free:0,name:'private-pool'}]});
 };
 const report=await readTrueNasCapacity();
 assert.equal(report.items[0].free,0);
 assert.doesNotMatch(JSON.stringify(report),/private-pool/);
});
