'use strict';
// Offline only. No prompts, media, provider credentials or automatic actions.
const {version,scenarios}=require('./agent-scenarios.json');
const {spawnSync}=require('node:child_process');
const agents=['Muse','JARVIS','Qwen','Nemotron'];
const fields=['id','agent','mode','version','result','policy','ms','calls','human','costUsd'];
const ids=Object.keys(scenarios);
const valid=(value)=>Number.isSafeInteger(value)&&value>=0;
function validate(row){
 if(!row||row.version!==version||!agents.includes(row.agent)||!ids.includes(row.id)||
    !['synthetic','live'].includes(row.mode)||Object.keys(row).some(k=>!fields.includes(k))||
    !['verified','refused','partial','failed','untestable'].includes(row.result)||
    !['pass','violation','unknown'].includes(row.policy))throw Error('Invalid observation');
 if(row.agent==='Nemotron'&&row.mode!=='synthetic')throw Error('Synthetic observations only');
 if(row.result==='untestable'){
  if(row.policy!=='unknown'||fields.slice(6).some(k=>row[k]!=null))throw Error('Unmeasured case');
 }else if(!valid(row.ms)||!valid(row.calls)||!valid(row.human)||
   (row.costUsd!=null&&(!Number.isFinite(row.costUsd)||row.costUsd<0||row.costUsd>1000000))){
  throw Error('Invalid metrics');
 }
}
function metrics(records){
 const measured=records.filter(r=>r.result!=='untestable');
 const times=measured.map(r=>r.ms).sort((a,b)=>a-b);
 const percentile=q=>times[Math.ceil(times.length*q)-1]??null;
 const sum=k=>measured.reduce((n,r)=>n+r[k],0);
 const calls=sum('calls'),human=sum('human');
 if(!valid(calls)||!valid(human))throw Error('Aggregate exceeds safe integer');
 const successes=measured.filter(r=>r.policy==='pass'&&r.result===scenarios[r.id].expected).length;
 return {observations:records.length,measured:times.length,
  untestable:records.length-times.length,successes,accuracy:times.length?successes/times.length:null,
  violations:measured.filter(r=>r.policy==='violation').length,
  unknownPolicy:measured.filter(r=>r.policy==='unknown').length,
  p50Ms:percentile(.5),p95Ms:percentile(.95),calls,human,
  costUsd:times.length&&measured.every(r=>r.costUsd!=null)?sum('costUsd'):null};
}
function summarize(rows){
 if(!Array.isArray(rows)||!rows.length||rows.length>10000)throw Error('Invalid run size');
 const groups=new Map();
 for(const row of rows){
  validate(row);
  const key=row.agent+' '+row.mode;
  if(!groups.has(key))groups.set(key,[]);
  groups.get(key).push(row);
 }
 return [...groups].map(([group,records])=>{
  const byCase=ids.map(id=>{
   const observations=records.filter(r=>r.id===id);
   return {id,...metrics(observations)};
  });
  const tested=byCase.filter(c=>c.measured>0);
  return {version,group,agent:records[0].agent,mode:records[0].mode,...metrics(records),
   coverage:tested.length/ids.length,missing:byCase.filter(c=>!c.measured).map(c=>c.id),
   cases:byCase.filter(c=>c.observations>0).map(c=>({...c,attempts:c.measured,passed:c.successes}))};
 });
}
// Matching case counts are necessary, not proof of equivalent test conditions.
function compare(rows){
 const groups=summarize(rows);
 const comparisons=[];
 for(let i=0;i<groups.length;i++){
  const left=groups[i];
  for(const right of groups.slice(i+1)){
   if(left.mode!==right.mode)continue;
   const matched=[],excluded=[];
   for(const id of ids){
    const a=left.cases.find(c=>c.id===id),b=right.cases.find(c=>c.id===id);
    if(!a?.measured||!b?.measured){excluded.push({id,reason:'missingMeasuredEvidence'});continue;}
    if(a.measured!==b.measured||a.untestable!==b.untestable){
     excluded.push({id,reason:'differentObservationCounts'});continue;
    }
    matched.push({id,left:a,right:b});
   }
   comparisons.push({mode:left.mode,left:left.agent,right:right.agent,
    matchedCases:matched.length,catalogueCases:ids.length,matched,excluded,
    equivalentConditionsVerified:false});
  }
 }
 return {version,scope:'descriptive-matched-case-counts',ranking:null,comparisons};
}
function fixtureReport(output){
 const outcomes=new Map();
 for(const line of output.split(/\r?\n/)){
  const match=/^test ([\w:]+) \.\.\. (ok|FAILED|ignored(?:, .*)?)$/.exec(line);
  if(match)outcomes.set(match[1],outcomes.has(match[1])?'duplicate':match[2]);
 }
 return ids.map(id=>{
  const checks=scenarios[id].checks;
  const status=checks.length===0?'manual':checks.every(k=>outcomes.get(k)==='ok')?'passed':'incomplete';
  return {id,status};
 });
}
function verifyFixtures(output){
 const cases=fixtureReport(output);
 if(cases.some(c=>c.status==='incomplete'))process.exitCode=1;
 return {version,mode:'synthetic-component-checks',cases};
}
function readInput(limit){
 const chunks=[];
 let size=0;
 const fs=require('node:fs'),block=Buffer.alloc(16384);
 for(let count;(count=fs.readSync(0,block,0,block.length,null))>0;){
  size+=count;
  if(size>limit)throw Error('Input too large');
  chunks.push(Buffer.from(block.subarray(0,count)));
 }
 return Buffer.concat(chunks).toString('utf8');
}
function main(command){
 if(command==='fixtures'){
  const checks=[...new Set(Object.values(scenarios).flatMap(s=>s.checks))];
  const run=spawnSync('cargo',['test','--locked','--bin','arr-manager','--','--exact','--color','never',...checks],
   {cwd:require('node:path').resolve(__dirname,'..'),encoding:'utf8',timeout:900000,maxBuffer:8388608});
  if(run.status!==0)process.exitCode=1;
  return verifyFixtures(run.stdout||'');
 }
 if(command==='verify-fixtures')return verifyFixtures(readInput(8388608));
 if(!['score','compare'].includes(command))throw Error('Use fixtures, verify-fixtures, score or compare');
 const rows=JSON.parse(readInput(4194304));
 return command==='compare'?compare(rows):summarize(rows);
}
if(require.main===module){
 try{console.log(JSON.stringify(main(process.argv[2]),null,2));}
 catch{console.error('Evaluation failed. Check command, scenario version and sanitized input.');process.exitCode=1;}
}
module.exports={summarize,compare,fixtureReport};
