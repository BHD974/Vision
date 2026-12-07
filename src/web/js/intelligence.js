import {translate as tr,currentLocale} from './i18n.js';
import { apiFetch } from '../api.js';
import { libraryRow, historyRow } from './dom.js';
import { downloadPredictiveDiagnostic } from './predictive-diagnostic.js';

const SOURCES={radarr:'Radarr',sonarr:'Sonarr',plex:'Plex',quven:'Quven',tdarr:'Tdarr',rdt:'RDT-Client',media_doctor:'Media Doctor',storage_optimizer:'Storage Optimizer'};
const STATES={confirmed:'verified',partial:'partial',unknown:'unknown',unavailable:'unavailable'};
const stateLabel=value=>tr('predictive.runtime.'+{verified:0,partial:1,unknown:2,unavailable:3}[value],{verified:'vérifiée',partial:'partielle',unknown:'non inspectée',unavailable:'indisponible'}[value]??value);
const LABELS={radarr_monitored_missing:tr('predictive.runtime.4',"Film suivi sans fichier"),radarr_zero_size:tr('predictive.runtime.5',"Taille nulle"),radarr_unknown_size:tr('predictive.runtime.6',"Taille inconnue"),radarr_unknown_codec:tr('predictive.runtime.7',"Codec inconnu"),radarr_unknown_resolution:tr('predictive.runtime.8',"Résolution inconnue"),radarr_invalid_identity:tr('predictive.runtime.9',"Identité invalide"),radarr_duplicate_identity:tr('predictive.runtime.10',"Identité en doublon"),radarr_codec_review_candidate:tr('predictive.runtime.11',"Candidat AV1 à examiner (gain et qualité non garantis)"),sonarr_large_series:tr('predictive.runtime.12',"Série volumineuse (au moins 100 Gio)")};
const findingText=code=>{
 const key={radarr_monitored_missing:4,radarr_zero_size:5,radarr_unknown_size:6,
  radarr_unknown_codec:7,radarr_unknown_resolution:8,radarr_invalid_identity:9,
  radarr_duplicate_identity:10,radarr_codec_review_candidate:11,sonarr_large_series:12}[code];
 return tr('predictive.runtime.'+key,LABELS[code]);
};
const MAX_DISPLAYED=10, MIN_REFRESH_MS=300000;
const REQUEST_TIMEOUT_MS=30000;
// Priority is an ordinal review order, not a predicted impact or probability.
const SERVICE_LOGOS={Radarr:'radarr',Sonarr:'sonarr',Plex:'plex',Quven:'quven',Tdarr:'tdarr','RDT-Client':'rdtclient'};
function serviceRow(title,detail,service=title,kind='documentaries'){
 const row=libraryRow(title,detail,kind),logo=SERVICE_LOGOS[service];
 if(logo){
  const frame=row.firstElementChild,img=document.createElement('img');
  img.alt='';img.className='intelligence-source-logo';
  img.addEventListener('load',()=>frame.replaceChildren(img),{once:true});
  img.src='/service-logos/'+logo+'.png';
 }
 return row;
}
export function findingPriority(item,sources){
 const verified=item.availability==='confirmed'&&item.confidence!=='unverified'
  &&item.evidence.every(proof=>sources[proof.source]==='confirmed');
 if(!verified)return 'verify';
 if(item.severity==='warning'&&item.confidence==='high')return 'high';
 if(item.severity==='warning'||item.kind==='opportunity')return 'review';
 return 'info';
}
const PRIORITY_ORDER={high:0,review:1,info:2,verify:3};
const PRIORITY_LABEL={high:'Prioritaire',review:'À examiner',info:'Information',verify:'À vérifier'};
const priorityText={high:13,review:14,info:15,verify:16};
export function intelligenceModel(report,options={}){
 const sources=report?.sources && typeof report.sources==='object' && !Array.isArray(report.sources)?report.sources:{};
 const coverage=Object.entries(SOURCES).map(([key,label])=>({label,state:Object.hasOwn(STATES,sources[key])?STATES[sources[key]]:STATES.unknown}));
 const raw=Array.isArray(report?.findings)?report.findings:[];
 const entries=raw.filter(item=>item && typeof item==='object' && !Array.isArray(item));
 const trustworthy=entries.filter(item=>{
  if(typeof item.code!=='string'||!Object.hasOwn(LABELS,item.code))return false;
  if(!['high','limited','unverified'].includes(item.confidence))return false;
  if(!Array.isArray(item.evidence)||item.evidence.length===0||item.evidence.length>8)return false;
  if(!['confirmed','partial','unknown','unavailable'].includes(item.availability))return false;
  if(!['warning','information'].includes(item.severity))return false;
  return item.evidence.every(proof=>proof && typeof proof==='object'
   && Object.hasOwn(SOURCES,proof.source)
   && Number.isSafeInteger(proof.nativeId) && proof.nativeId>0);
 });
 const validTotal=Number.isSafeInteger(report?.totalFindings)&&report.totalFindings>=raw.length;
 const validOmitted=Number.isSafeInteger(report?.omittedFindings)&&report.omittedFindings>=0;
 const total=validTotal?report.totalFindings:raw.length;
 const omitted=(validOmitted?report.omittedFindings:0)+(raw.length-trustworthy.length);
 const mismatchedCounts=validTotal&&validOmitted
  && report.totalFindings!==raw.length+report.omittedFindings;
 const unsupportedTrust=trustworthy.some(item=>item.confidence!=='unverified'&&(
  item.availability!=='confirmed'||item.evidence.some(proof=>sources[proof.source]!=='confirmed')
 ));
 const unverifiedFindings=trustworthy.some(item=>item.confidence==='unverified');
 const incomplete=report?.incomplete!==false || !validTotal || !validOmitted || mismatchedCounts
  || unsupportedTrust || unverifiedFindings || raw.length!==trustworthy.length
  || coverage.some(item=>item.state!==STATES.confirmed);
 const ranked=trustworthy.map(item=>({...item,priority:findingPriority(item,sources)}));
 const filtered=ranked.filter(item=>(!options.priority||options.priority==='all'||item.priority===options.priority)&&((options.source==='all'||!options.source||item.evidence.some(proof=>proof.source===options.source))
  &&(options.kind==='all'||!options.kind||item.kind===options.kind)))
  .sort((a,b)=>PRIORITY_ORDER[a.priority]-PRIORITY_ORDER[b.priority]);
 const limit=Number.isSafeInteger(options.limit)?Math.min(100,Math.max(MAX_DISPLAYED,options.limit)):MAX_DISPLAYED;
 return {coverage,entries:filtered.slice(0,limit),total,omitted,incomplete,hidden:Math.max(0,filtered.length-limit),filteredCount:filtered.length};
}
// Reuse the existing effective objective assessment; never infer a failed goal from missing metadata.
export function qualityObservations(movies,assessMovie){
 const items=Array.isArray(movies)?movies:[];
 const counts=new Map();
 for(const movie of items)if(Number.isSafeInteger(movie?.id)&&movie.id>0)counts.set(movie.id,(counts.get(movie.id)||0)+1);
 const result=[];
 for(const movie of items){
  if(counts.get(movie?.id)!==1||movie.hasFile!==true)continue;
  const assessment=assessMovie(movie);
  if(!assessment||!['upgrade','unknown'].includes(assessment.status))continue;
  const missing=Array.isArray(assessment.missing)?assessment.missing.filter(x=>typeof x==='string'): [];
  const unknown=Array.isArray(assessment.unknown)?assessment.unknown.filter(x=>typeof x==='string'): [];
  if(!missing.length&&!unknown.length)continue;
  result.push({id:movie.id,title:movie.title,poster:movie.poster,missing,unknown});
 }
 return result;
}
// Samples are observations, not distinct plays or proof of historical completeness.
export function playbackObservations(payload,now=Math.floor(Date.now()/1000)){
 const raw=Array.isArray(payload?.items)?payload.items:[];
 const unique=new Map();
 for(const item of raw){
  if(!Number.isSafeInteger(item?.time)||item.time<now-86400||item.time>now)continue;
  if(unique.has(item.time))unique.set(item.time,null);else unique.set(item.time,item);
 }
 return ['plex','quven'].map(source=>{
  let samples=0,known=0,transcodes=0,sessions=0,peak=null,last=null,bandwidthSamples=0;
  for(const [time,item] of unique){
   const value=item?.[source];
   if(!Number.isSafeInteger(value?.sessions)||value.sessions<0)continue;
   samples++;last=Math.max(last??0,time);
   if(Number.isSafeInteger(value.transcodes)&&value.transcodes>=0&&value.transcodes<=value.sessions){
    known++;sessions+=value.sessions;transcodes+=value.transcodes;
   }
   if(Number.isSafeInteger(value.bandwidthKbps)&&value.bandwidthKbps>=0){
    bandwidthSamples++;peak=Math.max(peak??0,value.bandwidthKbps);
   }
  }
  return {source,samples,known,sessions,transcodes,peak,bandwidthSamples,stale:last===null||now-last>300,
   ratio:sessions>0?Math.round(100*transcodes/sessions):null};
 });
}
export function createIntelligence(isAuthenticated,readMovies=()=>[],readSeries=()=>[],assessMovie=()=>null){
 const button=document.getElementById('intelligence-refresh'),status=document.getElementById('intelligence-status');
 const sources=document.getElementById('intelligence-sources'),list=document.getElementById('intelligence-findings');
 const sourceFilter=document.getElementById('intelligence-source-filter'),kindFilter=document.getElementById('intelligence-kind-filter');
 const more=document.getElementById('intelligence-more'),priorityFilter=document.getElementById('intelligence-priority-filter');
 const exportButton=document.getElementById('predictive-export');
 let request=0,lastSuccess=0,loading=false,controller=null,lastReport=null,lastPlayback=null,lastPredictive=null,visibleLimit=MAX_DISPLAYED;
 function clearIntelligence(){
  request++;lastSuccess=0;loading=false;lastReport=null;lastPlayback=null;lastPredictive=null;
  document.getElementById('intelligence-playback').replaceChildren();
  document.getElementById('predictive-signals').replaceChildren();exportButton.disabled=true;
  controller?.abort();controller=null;
  button.disabled=false;status.textContent=tr('predictive.runtime.17',"Analyse non lancée.");
  sources.replaceChildren();list.replaceChildren();document.getElementById('intelligence-quality').replaceChildren();
  sourceFilter.value='all';kindFilter.value='all';priorityFilter.value='all';visibleLimit=MAX_DISPLAYED;more.hidden=true;
 }
 function render(report){
  const model=intelligenceModel(report,{source:sourceFilter.value,kind:kindFilter.value,priority:priorityFilter.value,limit:visibleLimit});
  more.hidden=model.hidden===0||visibleLimit>=100;
  sources.replaceChildren(...model.coverage.map(item=>{
   const kind=item.label==='Media Doctor'?'diagnostics':item.label==='Storage Optimizer'?'storage':'documentaries';
   return serviceRow(item.label,tr('predictive.runtime.availability','Disponibilité : {state}',{state:stateLabel(item.state)}),item.label,kind);
  }));
  const playback=document.getElementById('intelligence-playback');
  playback.replaceChildren();
  for(const item of playbackObservations(lastPlayback)){
   const parts=[tr('predictive.dynamic.samples24','{count} relevés sur 24 h (lectures actives ou non)',{count:item.samples}),item.stale?tr('predictive.runtime.19',"Données anciennes ou absentes"):tr('predictive.runtime.20',"Dernier échantillon récent")];
   parts.push(item.ratio===null?tr('predictive.runtime.21',"Part de transcodage inconnue"):tr('predictive.dynamic.transcodeRate','{ratio} % des sessions échantillonnées en transcodage',{ratio:item.ratio}));
   parts.push(tr('predictive.dynamic.sessions','{count} observations de sessions avec mode connu',{count:item.sessions}));
   if(item.peak!==null)parts.push(tr('predictive.dynamic.peakBandwidth','Pic observé : {value} Mbit/s ({count} échantillons)',{value:(item.peak/1000).toLocaleString(currentLocale(),{maximumFractionDigits:1,minimumFractionDigits:1}),count:item.bandwidthSamples}));
   if(!item.stale&&item.known>=10&&item.sessions>=10&&item.ratio>=50)parts.push(tr('predictive.runtime.22',"Transcodage fréquent à examiner"));
   playback.append(serviceRow(SOURCES[item.source],parts.join(' · ')));
  }
  exportButton.disabled=!Array.isArray(lastPredictive?.sources);
  const predictive=document.getElementById('predictive-signals');
  predictive.replaceChildren();
  if(!Array.isArray(lastPredictive?.sources)){
   const pending=document.createElement('p');pending.className='muted';
   pending.textContent=tr('predictive.runtime.18',"Historique local indisponible ou incomplet.");predictive.append(pending);
  }else for(const item of lastPredictive.sources){
   const label=item.source==='plex'?'Plex':item.source==='quven'?'Quven':null;
   if(!label)continue;
   const safe=Number.isSafeInteger(item.samples)&&item.samples>=0?item.samples:0;
   const complete=item.coverage==='sufficient';
   const details=[tr('predictive.dynamic.minute14','{count} relevés minute · 14 jours',{count:safe}),complete?tr('predictive.runtime.23',"Échantillonnage suffisant"):item.coverage==='stale'?tr('predictive.runtime.24',"Données anciennes"):tr('predictive.runtime.25',"Échantillonnage insuffisant")];
   if(complete&&Number.isSafeInteger(item.observedPeakSessions))details.push(tr('predictive.dynamic.peakSessions','Pic observé : {count} sessions',{count:item.observedPeakSessions}));
   if(complete&&Number.isSafeInteger(item.transcodePercent))details.push(tr('predictive.dynamic.rateSessions','Transcodage : {ratio} % des sessions échantillonnées',{ratio:item.transcodePercent}));
   details.push(complete&&item.pressure==='review'?tr('predictive.runtime.26',"Charge historique à examiner"):complete?tr('predictive.runtime.27',"Aucun signal détecté sur la période"):tr('predictive.runtime.28',"Risque non évaluable"));
   predictive.append(serviceRow(label,details.join(' · ')));
  }
  if(Array.isArray(lastPredictive?.queues)){
   for(const item of lastPredictive.queues){
    const label=item.source==='radarr'?'Radarr':item.source==='sonarr'?'Sonarr':null;
    if(!label)continue;
    const complete=item.coverage==='sufficient';
    const details=[tr('predictive.dynamic.queueCount','{count} observations de file',{count:Number.isSafeInteger(item.samples)?item.samples:0})];
    details.push(complete?tr('predictive.runtime.29',"Historique suffisant"):item.coverage==='stale'?tr('predictive.runtime.30',"Mesures anciennes"):tr('predictive.runtime.31',"Historique insuffisant"));
    if(complete&&Number.isSafeInteger(item.latestQueued))details.push(tr('predictive.dynamic.queueLatest','File observée : {count}',{count:item.latestQueued}));
    if(complete&&Number.isSafeInteger(item.peakQueued))details.push(tr('predictive.dynamic.peakCount','Pic observé : {count}',{count:item.peakQueued}));
    details.push(!complete?tr('predictive.runtime.32',"Tendance inconnue"):item.pressure==='review'?tr('predictive.runtime.33',"File à examiner"):tr('predictive.runtime.27',"Aucun signal détecté sur la période"));
    predictive.append(serviceRow(label+' · '+tr('predictive.dynamic.queue','file'),details.join(' · '),label));
   }
  }
  if(Array.isArray(lastPredictive?.storage)){
   for(const item of lastPredictive.storage){
    const label=item.source==='radarr'?'Radarr':item.source==='sonarr'?'Sonarr':null;
    if(!label)continue;
    const complete=item.coverage==='sufficient';
    const parts=[tr('predictive.dynamic.inventoryCount','{count} inventaires complets ou partiels',{count:Number.isSafeInteger(item.snapshots)?item.snapshots:0})];
    parts.push(complete?tr('predictive.runtime.34',"Historique vérifié"):item.coverage==='stale'?tr('predictive.runtime.30',"Mesures anciennes"):tr('predictive.runtime.35',"Historique incomplet"));
    if(complete&&Number.isSafeInteger(item.latestBytes))
     parts.push(tr('predictive.dynamic.logicalSize','Taille logique : {value} Gio',{value:(item.latestBytes/1073741824).toLocaleString(currentLocale(),{minimumFractionDigits:1,maximumFractionDigits:1})}));
    if(complete&&Number.isSafeInteger(item.observedDeltaBytes))
     parts.push(tr('predictive.dynamic.delta','Variation observée : {value} Gio',{value:(item.observedDeltaBytes/1073741824).toLocaleString(currentLocale(),{minimumFractionDigits:2,maximumFractionDigits:2})}));
    parts.push(tr('predictive.runtime.36',"Ne mesure pas l’espace libre physique du NAS"));
    predictive.append(serviceRow(label+' · '+tr('predictive.dynamic.storage','stockage'),parts.join(' · '),label));
   }
  }
  if(lastPredictive?.tdarr && typeof lastPredictive.tdarr==='object'){
   const item=lastPredictive.tdarr;
   const complete=item.coverage==='sufficient';
   const parts=[tr('predictive.dynamic.tdarrSamples','{count} observations Tdarr · live.staged',{count:Number.isSafeInteger(item.samples)?item.samples:0})];
   parts.push(complete?tr('predictive.runtime.29',"Historique suffisant"):item.coverage==='stale'?tr('predictive.runtime.30',"Mesures anciennes"):tr('predictive.runtime.37',"Métrique absente ou historique insuffisant"));
   if(complete&&Number.isSafeInteger(item.latestStaged))parts.push(tr('predictive.dynamic.stagedLatest','Fichiers staged observés : {count}',{count:item.latestStaged}));
   if(complete&&Number.isSafeInteger(item.peakStaged))parts.push(tr('predictive.dynamic.stagedPeak','Pic observé : {count}',{count:item.peakStaged}));
   parts.push(!complete?tr('predictive.runtime.38',"Pression inconnue"):item.pressure==='review'?tr('predictive.runtime.39',"Files staged à examiner"):tr('predictive.runtime.27',"Aucun signal détecté sur la période"));
   predictive.append(serviceRow('Tdarr Free · staging',parts.join(' · '),'Tdarr'));
  }
  const availableMovies=readMovies();
  const tdarrNote=document.createElement('p');
  const tdarrState=stateLabel(model.coverage.find(item=>item.label==='Tdarr')?.state||STATES.unknown);
  tdarrNote.textContent=tr('predictive.dynamic.tdarrNote','Tdarr Free : {state} · Les candidats AV1 proviennent de Radarr, sans correspondance fichier Tdarr confirmée.',{state:tdarrState});
  sources.append(tdarrNote);
  const quality=document.getElementById('intelligence-quality');
  const radarrVerified=report?.sources?.radarr==='confirmed';
  const observations=radarrVerified?qualityObservations(availableMovies,assessMovie):[];
  observations.sort((a,b)=>Number(b.missing.length>0)-Number(a.missing.length>0));
  quality.replaceChildren();
  const summary=document.createElement('p');
  summary.textContent=!radarrVerified?tr('predictive.runtime.40',"Objectifs indisponibles : source Radarr non vérifiée."):observations.length?tr('predictive.dynamic.qualityCount','{count} film(s) avec objectifs non atteints ou à vérifier.',{count:observations.length}):tr('predictive.runtime.41',"Aucun écart identifié dans les données chargées ; couverture non garantie.");
  quality.append(summary);
  for(const item of observations.slice(0,visibleLimit)){
   const detail=[item.missing.length?tr('predictive.dynamic.missing','Non atteint : {items}',{items:item.missing.join(' · ')}):'',item.unknown.length?tr('predictive.dynamic.unknown','À vérifier : {items}',{items:item.unknown.join(' · ')}):''].filter(Boolean).join(' — ');
   quality.append(historyRow(item.title||'Film Radarr #'+item.id,detail,item.poster));
  }
  if(observations.length>visibleLimit){const note=document.createElement('p');note.textContent=tr('predictive.dynamic.extraMovies','{count} autres films non affichés',{count:observations.length-visibleLimit});quality.append(note);}
  more.hidden=(model.hidden===0&&observations.length<=visibleLimit)||visibleLimit>=100;
  const movies=new Map((Array.isArray(availableMovies)?availableMovies:[]).filter(movie=>
   Number.isSafeInteger(movie?.id)&&movie.id>0).map(movie=>[movie.id,movie]));
  const availableSeries=readSeries();
  const series=new Map((Array.isArray(availableSeries)?availableSeries:[]).filter(item=>
   Number.isSafeInteger(item?.id)&&item.id>0).map(item=>[item.id,item]));
  list.replaceChildren(...model.entries.map(item=>{
   const id=item.evidence.find(e=>e.source==='radarr')?.nativeId;
   const seriesId=item.evidence.find(e=>e.source==='sonarr')?.nativeId;
   const verified=item.availability==='confirmed' && item.evidence.every(e=>model.coverage.some(s=>
    s.label===SOURCES[e.source]&&s.state===STATES.confirmed));
   const confidence=verified&&item.confidence==='high'?tr('predictive.runtime.42',"Confiance élevée")
    :verified&&item.confidence==='limited'?tr('predictive.runtime.43',"Confiance limitée"):tr('predictive.runtime.44',"Non vérifié");
   const movie=movies.get(id),seriesItem=series.get(seriesId);
   const media=movie||seriesItem;
   const reason=item.code==='radarr_monitored_missing'?tr('predictive.runtime.45',"Film surveillé dans Radarr, fichier manquant"):findingText(item.code);
   const detail=tr('predictive.runtime.'+priorityText[item.priority],PRIORITY_LABEL[item.priority])+' · '+reason+' · '+confidence+' · '+tr('predictive.runtime.readonly','Lecture seule');
   if(media && typeof media.title==='string' && media.title.trim()){
    const title=media.title+(media.year?' ('+media.year+')':'');
    return historyRow(title,detail,media.poster);
   }
   return libraryRow(id?'Film Radarr #'+id:seriesId?'Série Sonarr #'+seriesId:reason,detail,'movie');
  }));
  const narrowed=sourceFilter.value!=='all'||kindFilter.value!=='all'||priorityFilter.value!=='all';
  status.textContent=tr('predictive.dynamic.coverage','{coverage} · {count} observations',{coverage:model.incomplete?tr('predictive.runtime.47','Couverture incomplète'):tr('predictive.runtime.48','Couverture confirmée'),count:model.total})+(narrowed?tr('predictive.dynamic.matches',' · {count} correspondance(s)',{count:model.filteredCount}):'')+(model.hidden?tr('predictive.dynamic.hidden',' · {count} autres non affichées',{count:model.hidden}):'')+(model.omitted?tr('predictive.dynamic.omitted',' · {count} sans détail',{count:model.omitted}):'')+(model.total===0?tr('predictive.dynamic.noProof',' · Aucune observation ne garantit pas une médiathèque saine.'):'');
 }
 async function loadIntelligence(force=false){
  if(!isAuthenticated()||loading||(!force&&lastSuccess&&Date.now()-lastSuccess<MIN_REFRESH_MS))return;
  const ticket=++request,active=()=>isAuthenticated()&&ticket===request;
  const current=new AbortController();controller=current;
  loading=true;button.disabled=true;status.textContent=tr('predictive.runtime.49',"Analyse en cours…");
  try{
   const predictiveRequest=apiFetch('/api/predictive/summary',{
    credentials:'same-origin',cache:'no-store',signal:AbortSignal.any([current.signal,AbortSignal.timeout(8000)])
   }).then(response=>response.ok?response.json():null).catch(()=>null);
   const playbackRequest=apiFetch('/api/monitoring/samples?hours=24',{
    credentials:'same-origin',cache:'no-store',signal:AbortSignal.any([current.signal,AbortSignal.timeout(8000)])
   }).then(response=>response.ok?response.json():null).catch(()=>null);
   const response=await apiFetch('/api/intelligence/summary',{
    credentials:'same-origin',cache:'no-store',signal:AbortSignal.any([
     current.signal,AbortSignal.timeout(REQUEST_TIMEOUT_MS)
    ])
   });
   if(!response.ok)throw Error(tr('predictive.runtime.50',"Analyse indisponible"));
   const data=await response.json();if(!active())return;
   const [playback,predictive]=await Promise.all([playbackRequest,predictiveRequest]);
   if(!active())return;
   lastPlayback=playback;lastPredictive=predictive;
   lastReport=data;render(data);lastSuccess=Date.now();
  }catch(error){
   if(active()){
    current.abort();lastSuccess=0;lastReport=null;lastPlayback=null;lastPredictive=null;
    sources.replaceChildren();
    document.getElementById('predictive-signals').replaceChildren();exportButton.disabled=true;list.replaceChildren();more.hidden=true;
    document.getElementById('intelligence-quality').replaceChildren();
    document.getElementById('intelligence-playback').replaceChildren();
    status.textContent=error?.name==='TimeoutError'?tr('predictive.runtime.51',"Analyse trop longue, réessaie."):tr('predictive.runtime.50',"Analyse indisponible");
   }
  }finally{
   if(active()){loading=false;controller=null;button.disabled=false;}
  }
 }
 for(const filter of [sourceFilter,kindFilter,priorityFilter])filter.addEventListener('change',()=>{
  visibleLimit=MAX_DISPLAYED;if(lastReport)render(lastReport);
 });
 more.addEventListener('click',()=>{
  visibleLimit=Math.min(100,visibleLimit+MAX_DISPLAYED);if(lastReport)render(lastReport);
 });
 document.addEventListener?.('vision:language',()=>{if(isAuthenticated()&&lastReport)render(lastReport);});
 button.addEventListener('click',()=>loadIntelligence(true));
 exportButton.addEventListener('click',()=>{if(isAuthenticated()&&Array.isArray(lastPredictive?.sources))downloadPredictiveDiagnostic(lastPredictive);});
 return {clearIntelligence,loadIntelligence,refreshIntelligenceMetadata:()=>{if(isAuthenticated()&&lastReport)render(lastReport);}};
}
