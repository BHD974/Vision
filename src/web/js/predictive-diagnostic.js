// Pure diagnostic projection: no raw API body, titles, users, servers or secrets.
const SOURCES=['plex','quven'];
const QUEUES=['radarr','sonarr'];
const STORAGE=['radarr','sonarr'];
const COVERAGE=new Set(['sufficient','insufficient','stale']);
const PRESSURE=new Set(['unknown','review','no_observed_signal']);
const MAX_SAMPLES=14*24*60;
const bounded=(value,max=Number.MAX_SAFE_INTEGER)=>
 Number.isSafeInteger(value)&&value>=0&&value<=max?value:null;

/** Only publish the documented aggregate fields, never server/provider payloads. */
export function safePredictiveDiagnostic(payload){
 const inputs=Array.isArray(payload?.sources)?payload.sources:[];
 const unique=(rows,name)=>{
  const matches=Array.isArray(rows)?rows.filter(item=>item&&item.source===name):[];
  return matches.length===1?matches[0]:{};
 };
 return {
  schemaVersion:1,
  component:'ArrManager Predictive 0.7.9',
  scope:'historical_aggregates_only',
  windowDays:14,
  readOnly:true,
  tdarr:(()=>{
   const row=payload?.tdarr && typeof payload.tdarr==='object'?payload.tdarr:{};
   const coverage=COVERAGE.has(row.coverage)?row.coverage:'unknown';
   return {
    coverage,
    pressure:row.coverage==='sufficient'&&PRESSURE.has(row.pressure)?row.pressure:'unknown',
    samples:bounded(row.samples,MAX_SAMPLES),
    spanHours:bounded(row.spanHours,14*24),
    latestStaged:coverage==='sufficient'?bounded(row.latestStaged):null,
    peakStaged:coverage==='sufficient'?bounded(row.peakStaged):null
   };
  })(),
  storage:STORAGE.map(name=>{
   const row=unique(payload?.storage,name);
   const coverage=COVERAGE.has(row.coverage)?row.coverage:'unknown';
   return {
    source:name,
    coverage,
    snapshots:bounded(row.snapshots,80),
    spanDays:bounded(row.spanDays,30),
    latestBytes:coverage==='sufficient'?bounded(row.latestBytes):null,
    observedDeltaBytes:coverage==='sufficient'&&Number.isSafeInteger(row.observedDeltaBytes)?row.observedDeltaBytes:null,
    observedDailyDeltaBytes:coverage==='sufficient'&&Number.isSafeInteger(row.observedDailyDeltaBytes)?row.observedDailyDeltaBytes:null,
    direction:coverage==='sufficient'&&['growth_observed','decrease_observed','stable_observed'].includes(row.direction)?row.direction:'unknown'
   };
  }),
  queues:QUEUES.map(name=>{
   const row=unique(payload?.queues,name);
   return {
    source:name,
    coverage:COVERAGE.has(row.coverage)?row.coverage:'unknown',
    pressure:row.coverage==='sufficient'&&PRESSURE.has(row.pressure)?row.pressure:'unknown',
    samples:bounded(row.samples,MAX_SAMPLES),
    spanHours:bounded(row.spanHours,14*24),
    latestQueued:bounded(row.latestQueued),
    peakQueued:bounded(row.peakQueued)
   };
  }),
  sources:SOURCES.map(name=>{
   const row=unique(inputs,name);
   return {
    source:name,
    coverage:COVERAGE.has(row.coverage)?row.coverage:'unknown',
    pressure:row.coverage==='sufficient'&&PRESSURE.has(row.pressure)?row.pressure:'unknown',
    samples:bounded(row.samples,MAX_SAMPLES),
    spanHours:bounded(row.spanHours,14*24),
    observedPeakSessions:bounded(row.observedPeakSessions),
    observedPeakBandwidthKbps:bounded(row.observedPeakBandwidthKbps),
    transcodePercent:bounded(row.transcodePercent,100)
   };
  })
 };
}

/** Downloads aggregate-only evidence to support manual real-server validation. */
export function downloadPredictiveDiagnostic(payload,doc=document){
 const bytes=JSON.stringify(safePredictiveDiagnostic(payload),null,2)+'\n';
 const objectUrl=URL.createObjectURL(new Blob([bytes],{type:'application/json'}));
 const anchor=doc.createElement('a');
 anchor.href=objectUrl;anchor.download='arrmanager-predictive-diagnostic.json';
 anchor.hidden=true;doc.body.append(anchor);
 anchor.click();anchor.remove();
 setTimeout(()=>URL.revokeObjectURL(objectUrl),1000);
}
