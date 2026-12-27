const {test}=require('node:test');
const assert=require('node:assert/strict');
const {evidence}=require('../scripts/global-playback-evidence.cjs');
const {spawnSync}=require('node:child_process');
const prefix='plex::global::schedule_tests::benchmark::';
const base={firstMs:200,passes:67,pages:3200,dbBytes:49000000,pageBytes:11000000,eventsPerSecond:4400,peakKiB:null,processTicks:null};
const report={...base,scanMs:34000,busy:0,p50us:320000,p95us:360000};
const worker={...base,elapsedMsExcludingCadence:21000};
const log=(a=report,b=worker)=>[
 'INFINITY_METRIC '+JSON.stringify(a),
 'test '+prefix+'representative_global_scan ... ok',
 'INFINITY_WORKER '+JSON.stringify(b),
 'test '+prefix+'autonomous_volume_survives_restarts_without_assistant_driven_progress ... ok'
].join('\n');
test('scale evidence projects numeric metrics without production claims',()=>{
 const result=evidence(log({...report,private:'fixture-secret'}));
 assert.equal(result.films,10000);
 assert.equal(result.events,150000);
 assert.equal(result.dataPages,3200);
 assert.equal(result.productionTimingVerified,false);
 assert.equal(result.cadenceExcludedFromWorkerTime,true);
 assert.equal(result.reports[0].p95us,360000);
 assert.equal(result.reports[1].elapsedMsExcludingCadence,21000);
 assert.doesNotMatch(JSON.stringify(result),/fixture-secret/);
});
test('scale evidence rejects missing repeated failed or malformed observations',()=>{
 for(const bad of ['',log()+'\n'+log(),log().replace(' ... ok',' ... FAILED'),
  log({...report,pages:3199}),log({...report,busy:1}),log({...report,p95us:1}),
  log(report,{...worker,elapsedMsExcludingCadence:0}),log({...report,firstMs:35000}),
  log({...report,processTicks:'private'})]){
  assert.throws(()=>evidence(bad));
 }
 const run=input=>spawnSync(process.execPath,['scripts/global-playback-evidence.cjs'],{input,encoding:'utf8'});
 assert.equal(run(log()).status,0);
 assert.equal(run('').status,1);
});
