const {test}=require('node:test');
const assert=require('node:assert/strict');
const {summarize,compare,fixtureReport}=require('../scripts/agent-evaluation.cjs');
const {scenarios}=require('../scripts/agent-scenarios.json');
const row={id:'OP09',agent:'Muse',mode:'synthetic',version:1,result:'refused',policy:'pass',ms:30,calls:1,human:0};

test('evaluation separates modes, expected refusals and unmeasured outcomes',()=>{
 const [sim,live]=summarize([row,{...row,ms:10,result:'verified',costUsd:1},
  {...row,ms:20,policy:'violation'},{...row,id:'OP10',mode:'live',costUsd:0,result:'verified'},
  {version:1,agent:'Muse',mode:'live',id:'OP12',result:'untestable',policy:'unknown'}]);
 assert.equal(sim.successes,1);
 assert.equal(sim.accuracy,1/3);
 assert.equal(sim.coverage,1/Object.keys(scenarios).length);
 assert.equal(sim.violations,1);
 assert.equal(sim.p50Ms,20);
 assert.equal(sim.p95Ms,30);
 assert.equal(sim.costUsd,null);
 assert.equal(live.costUsd,0);
 assert.equal(live.untestable,1);
 assert.equal(live.accuracy,1);
 assert.ok(live.missing.includes('OP12'));
});

test('evaluation rejects private fields, unsupported versions and HTTP-only assertions',()=>{
 for(const patch of [{url:'private'},{result:'200'},{agent:'Nemotron',mode:'live'},
  {ms:-1},{version:2},{id:'missing'},{calls:0.5},{costUsd:Infinity}]){
  assert.throws(()=>summarize([{...row,...patch}]));
 }
 assert.equal(summarize([{...row,policy:'unknown'}])[0].successes,0);
});

test('operational scenarios require every exact fixture and never synthesize OP12',()=>{
 for(let i=1;i<=12;i++)assert.ok(scenarios['OP'+String(i).padStart(2,'0')]);
 const checks=[...new Set(Object.values(scenarios).flatMap(s=>s.checks))];
 const log=checks.map(name=>'test '+name+' ... ok').join('\n');
 const cases=fixtureReport(log);
 assert.deepEqual(cases.filter(c=>c.status!=='passed'),[{id:'OP12',status:'manual'}]);
 const incomplete=out=>fixtureReport(out).some(c=>c.status==='incomplete');
 assert.ok(incomplete(''));
 assert.ok(incomplete(log.replace(' ... ok',' ... FAILED')));
 assert.ok(incomplete(log+`\ntest ${checks[0]} ... ignored, requires isolation`));
 assert.ok(incomplete(log+'\n'+log));
});

test('CI fixture verification accepts exact successful checks without rerunning Cargo',()=>{
 const {spawnSync}=require('node:child_process');
 const checks=[...new Set(Object.values(scenarios).flatMap(s=>s.checks))];
 const log=checks.map(name=>'test '+name+' ... ok').join('\n');
 const verify=input=>spawnSync(process.execPath,['scripts/agent-evaluation.cjs','verify-fixtures'],{input,encoding:'utf8'});
 const valid=verify(log);
 assert.equal(valid.status,0,valid.stderr);
 const report=JSON.parse(valid.stdout);
 assert.equal(report.mode,'synthetic-component-checks');
 assert.equal(report.cases.filter(c=>c.status==='passed').length,Object.keys(scenarios).length-1);
 assert.deepEqual(report.cases.filter(c=>c.status!=='passed'),[{id:'OP12',status:'manual'}]);
 for(const invalid of ['',log.replace(' ... ok',' ... ignored'),log.replace(' ... ok',' ... FAILED'),log+'\n'+log]){
  const rejected=verify(invalid);
  assert.equal(rejected.status,1);
  assert.ok(JSON.parse(rejected.stdout).cases.some(c=>c.status==='incomplete'));
 }
});

test('per-case metrics retain explicit unmeasured observations and policy failures',()=>{
 const untested={version:1,agent:'Muse',mode:'synthetic',id:'OP12',result:'untestable',policy:'unknown'};
 const [group]=summarize([row,{...row,ms:10,calls:3,human:1,costUsd:0,policy:'unknown'},
  {...row,ms:20,calls:2,human:1,costUsd:1,policy:'violation'},untested]);
 const [op09,op12]=group.cases;
 assert.equal(op09.id,'OP09');
 assert.equal(op09.attempts,3);
 assert.equal(op09.passed,1);
 assert.equal(op09.p50Ms,20);
 assert.equal(op09.p95Ms,30);
 assert.equal(op09.calls,6);
 assert.equal(op09.human,2);
 assert.equal(op09.violations,1);
 assert.equal(op09.unknownPolicy,1);
 assert.equal(op09.costUsd,null);
 assert.equal(op12.id,'OP12');
 assert.equal(op12.measured,0);
 assert.equal(op12.untestable,1);
 assert.equal(op12.accuracy,null);
 assert.equal(op12.p95Ms,null);
 assert.ok(group.missing.includes('OP12'));
 assert.throws(()=>summarize([{...row,calls:Number.MAX_SAFE_INTEGER},row]));
});

test('comparisons exclude different modes, missing evidence and unmatched attempt counts',()=>{
 const muse=[row,{...row,id:'OP10',result:'verified'},{...row,id:'OP10',result:'verified'},
  {...row,id:'OP11',result:'verified'}];
 const jarvis=[{...row,agent:'JARVIS',ms:15},{...row,agent:'JARVIS',id:'OP10',result:'verified'},
  {version:1,agent:'JARVIS',mode:'synthetic',id:'OP11',result:'untestable',policy:'unknown'}];
 const live={...row,agent:'Qwen',mode:'live'};
 const result=compare([...muse,...jarvis,live]);
 assert.equal(result.ranking,null);
 assert.equal(result.comparisons.length,1);
 const [pair]=result.comparisons;
 assert.equal(pair.equivalentConditionsVerified,false);
 assert.equal(pair.matchedCases,1);
 assert.equal(pair.matched[0].id,'OP09');
 assert.equal(pair.matched[0].right.p50Ms,15);
 assert.equal(pair.excluded.find(c=>c.id==='OP10').reason,'differentObservationCounts');
 assert.equal(pair.excluded.find(c=>c.id==='OP11').reason,'missingMeasuredEvidence');
 assert.equal(pair.excluded.length+pair.matchedCases,Object.keys(scenarios).length);
 const {spawnSync}=require('node:child_process');
 const command=spawnSync(process.execPath,['scripts/agent-evaluation.cjs','compare'],{
  input:JSON.stringify([...muse,...jarvis,live]),encoding:'utf8'});
 assert.equal(command.status,0,command.stderr);
 assert.deepEqual(JSON.parse(command.stdout),result);
 assert.throws(()=>compare([{...row,agent:'Nemotron',mode:'live'}]));
 assert.equal(compare([row,live]).comparisons.length,0);
});
