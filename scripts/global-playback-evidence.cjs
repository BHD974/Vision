'use strict';
// Consume the existing synthetic Cargo output; no provider calls or repeated tests.
const films=10000,events=150000,pages=3200;
const prefix='plex::global::schedule_tests::benchmark::';
const specs=[
 {marker:'INFINITY_METRIC',test:'representative_global_scan',
  integers:['firstMs','scanMs','passes','pages','dbBytes','pageBytes','p50us','p95us'],
  elapsed:'scanMs'},
 {marker:'INFINITY_WORKER',test:'autonomous_volume_survives_restarts_without_assistant_driven_progress',
  integers:['firstMs','elapsedMsExcludingCadence','passes','pages','dbBytes','pageBytes'],
  elapsed:'elapsedMsExcludingCadence'}
];
const positive=n=>Number.isSafeInteger(n)&&n>0;
const optional=n=>n===null||Number.isSafeInteger(n)&&n>=0;
function evidence(output){
 const lines=output.split(/\r?\n/);
 const reports=specs.map(spec=>{
  const test='test '+prefix+spec.test+' ... ';
  const outcomes=lines.filter(line=>line.startsWith(test));
  const records=lines.filter(line=>line.startsWith(spec.marker+' '));
  if(outcomes.length!==1||outcomes[0]!==test+'ok'||records.length!==1)throw Error('Missing or ambiguous scale evidence');
  const metrics=JSON.parse(records[0].slice(spec.marker.length+1));
  if(!metrics||!spec.integers.every(key=>positive(metrics[key]))||metrics.pages!==pages||
   metrics.passes>pages||metrics.firstMs>metrics[spec.elapsed]||
   !Number.isFinite(metrics.eventsPerSecond)||metrics.eventsPerSecond<=0||
   !optional(metrics.peakKiB)||!optional(metrics.processTicks))throw Error('Invalid scale evidence');
  if(spec.marker==='INFINITY_METRIC'&&(metrics.busy!==0||metrics.p50us>metrics.p95us))throw Error('Invalid report evidence');
  const projected=Object.fromEntries(spec.integers.map(key=>[key,metrics[key]]));
  return {test:spec.test,...projected,eventsPerSecond:metrics.eventsPerSecond,
   peakKiB:metrics.peakKiB,processTicks:metrics.processTicks,
   ...(spec.marker==='INFINITY_METRIC'?{busy:metrics.busy}:{})};
 });
 return {scope:'synthetic-loopback-only',films,events,dataPages:pages,
  cadenceExcludedFromWorkerTime:true,processMetricsShared:true,productionTimingVerified:false,reports};
}
function readInput(){
 const fs=require('node:fs'),chunks=[],block=Buffer.alloc(16384);
 let size=0;
 for(let count;(count=fs.readSync(0,block,0,block.length,null))>0;){
  size+=count;
  if(size>8388608)throw Error('Input too large');
  chunks.push(Buffer.from(block.subarray(0,count)));
 }
 return Buffer.concat(chunks).toString('utf8');
}
if(require.main===module){
 try{console.log(JSON.stringify(evidence(readInput()),null,2));}
 catch{console.error('Global Playback scale evidence incomplete or invalid.');process.exitCode=1;}
}
module.exports={evidence};
