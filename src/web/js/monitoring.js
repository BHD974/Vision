export function plexRecentTmdb(item){
 const ids=(Array.isArray(item.externalIds)?item.externalIds:[]).filter(id=>typeof id==='string'&&/^tmdb:\/\/[1-9][0-9]*$/.test(id));
 const unique=[...new Set(ids)];
 const id=unique.length===1?Number(unique[0].slice(7)):null;
 return Number.isSafeInteger(id)?id:null;
}
export function mergeRecentMedia(rows){
 const groups=new Map();
 for(const row of rows){
  if(!['movie','show'].includes(row.type)||!Number.isSafeInteger(row.tmdbId)||row.tmdbId<=0)continue;
  const key=row.type+':'+row.tmdbId;
  if(!groups.has(key))groups.set(key,[]);
  groups.get(key).push(row);
 }
 const replaced=new Set(),merged=[];
 for(const group of groups.values()){
  if(group.length!==2||!group.some(x=>x.source==='Plex')||!group.some(x=>x.source==='Quven'))continue;
  const [a,b]=group;
  replaced.add(a);replaced.add(b);
  merged.push({...a,source:'Plex + Quven',date:Math.max(a.date??0,b.date??0)||null,poster:a.poster||b.poster});
 }
 return [...rows.filter(row=>!replaced.has(row)),...merged];
}
export function recentPlexPoster(item){
 const id=item.posterId??item.id;
 return /^[1-9][0-9]*$/.test(String(id??''))?'/api/plex/poster/'+id:null;
}

import {scanQuvenStorage} from './storage-sources.js';
import {sharedMusicArtwork} from './app-music-artwork.js';
import {apiFetch} from '../api.js';
import {artworkRenderDiagnostics,monitoringSession,historyRow,monitoringHistory,renderHistory,playbackRings,seerrArtworkPath,tmdbArtwork} from './dom.js';
import {graphValue,drawGraph,recentRankings,mediaKindRankings,historyBreakdown,peakHours,RANKING_LIMIT} from './monitoring-analytics.js';
export {graphValue,recentRankings,mediaKindRankings,historyBreakdown,peakHours} from './monitoring-analytics.js';
/** Checks whether a page can display native playback archives. */
export function archivePageActive(hash){return hash==='#historique';}
/** Selects the archive filter without modifying the live session filter. */
export function archiveSourceForPage(hash,monitoringSource,historySource){
 return hash==='#historique'?historySource:monitoringSource;
}
export function createMonitoring(isAuthenticated){
 const el=id=>document.getElementById(id);
 let generation=0, timer=null, rows=[], states={}, historyGeneration=0, graphGeneration=0, recentGeneration=0, samples=[], stride=60, historyRows=[], historyExpanded=false;
 let overviewGeneration=0, overviewBusy=false, monitoringBusy=false;
 let overviewEpoch=0, monitoringEpoch=0;
 const overviewActive=()=>isAuthenticated()&&(location.hash==='#dashboard'||location.hash==='');
 const archiveActive=()=>isAuthenticated()&&archivePageActive(location.hash);
 function clearOverview(){
  ++overviewGeneration;
  for(const id of ['vision-playback','vision-recent','vision-playback-modes'])el(id).replaceChildren();
  for(const id of ['vision-playback-status','vision-recent-status'])el(id).textContent='En attente';
  for(const metric of ['sessions','bandwidthKbps']){
   const canvas=el('vision-graph-'+metric);canvas.getContext('2d')?.clearRect(0,0,canvas.width,canvas.height);
  }
 }
 async function loadOverview(){
  if(!overviewActive())return;
  if(overviewBusy)return;
  overviewBusy=true;
  const request=++overviewGeneration,epoch=overviewEpoch;
  const valid=()=>request===overviewGeneration&&epoch===overviewEpoch&&overviewActive();
  const get=async url=>{try{const r=await apiFetch(url,{cache:'no-store'});return r.ok?await r.json():null;}catch{return null;}};
  const playback=Promise.all(['plex','quven'].map(async source=>{
   const data=await get('/api/'+source+'/sessions');
   const items=source==='plex'?data?.sessions:data?.items;
   return {source,available:Array.isArray(items),rows:Array.isArray(items)?items.map(x=>monitoringSession(source,x)).filter(Boolean):[]};
  })).then(results=>{
   if(!valid())return;
   const active=results.flatMap(r=>r.rows);
   el('vision-playback-status').textContent=active.length+' session(s) observée(s) · '+results.map(r=>labels[r.source]+': '+(r.available?'disponible':'non disponible')).join(' · ');
   const playbackList=el('vision-playback');
   playbackList.replaceChildren(...active.slice(0,3).map(x=>{
    const card=historyRow(x.series||x.title,[labels[x.source],x.user,modes[x.mode]].filter(Boolean).join(' · '),x.poster,x.series?x.title:'',x.musicArtwork?()=>lazyMusicArtwork(x.musicArtwork):null);
    if(x.progress!==null){const p=document.createElement('progress');p.max=100;p.value=x.progress;p.setAttribute('aria-label','Progression de lecture');card.lastElementChild.append(p);}
    return card;
   }));
   if(!active.length){
    const empty=document.createElement('p');empty.className='muted';
    empty.textContent=results.some(r=>r.available)?'Aucune lecture en cours.':'Lectures indisponibles.';
    playbackList.append(empty);
   }else if(active.length>3){
    const more=document.createElement('a');more.href='#monitoring';more.className='vision-more';
    more.textContent='Voir les '+active.length+' lectures dans Monitoring';
    playbackList.append(more);
   }
  });
  const graphs=get('/api/monitoring/samples?hours=24').then(data=>{
   if(!valid())return;
   for(const metric of ['sessions','bandwidthKbps']){
    const canvas=el('vision-graph-'+metric);
    const items=Array.isArray(data?.items)?data.items:[];
    drawGraph(canvas,items,metric==='sessions'?'all':'plex',metric,24,Number(data?.intervalSeconds)||60);
   }
  });
  const recent=get('/api/plex/recently-added').then(data=>{
   if(!valid())return;
   const items=Array.isArray(data?.items)?data.items:null;
   el('vision-recent-status').textContent=items?'Plex · '+items.length+' ajouts disponibles':'Ajouts Plex indisponibles';
   const recentList=el('vision-recent');
   recentList.replaceChildren(...(items||[]).slice(0,5).map(x=>historyRow(x.title||'Titre inconnu',x.type||'',recentPlexPoster(x),'',()=>lazyMusicArtwork(x))));
   if(!items?.length){
    const empty=document.createElement('p');empty.className='muted';
    empty.textContent=items?'Aucun ajout récent.':'Ajouts Plex indisponibles.';
    recentList.append(empty);
   }
  });
  const modesRequest=get('/api/plex/statistics').then(data=>{
   if(!valid())return;
   el('vision-playback-modes').replaceChildren(...playbackRings(data?.configured?data.observations:null));
  });
  try{await Promise.all([playback,graphs,recent,modesRequest]);}
  finally{if(epoch===overviewEpoch)overviewBusy=false;}
 }
 const labels={plex:'Plex',quven:'Quven'};
 const modes={direct_play:'Direct Play',direct_stream:'Direct Stream',transcode:'Transcodage',direct_or_stream:'Direct ou flux direct',unknown:'Mode inconnu'};
 function render(){
  const source=el('monitoring-source').value;
  const selected=source==='all'?Object.keys(labels):[source];
  const visible=rows.filter(x=>selected.includes(x.source));
  el('monitoring-status').textContent=selected.map(x=>labels[x]+' : '+(states[x]||'En attente')).join(' · ');
  el('monitoring-count').textContent=visible.length+' session(s) observée(s)';
  el('monitoring-sessions').replaceChildren(...visible.map(x=>{
   const card=historyRow(x.series||x.title,
   [labels[x.source],x.user||'Utilisateur inconnu',x.player||'Appareil inconnu',modes[x.mode],({playing:'Lecture',paused:'Pause',buffering:'Mise en mémoire tampon'})[x.state]||x.state].filter(Boolean).join(' · '),
   x.poster,x.series?x.title:'',x.musicArtwork?()=>lazyMusicArtwork(x.musicArtwork):null);
   const body=card.lastElementChild;
   if(x.progress!==null){const p=document.createElement('progress');p.max=100;p.value=x.progress;p.setAttribute('aria-label','Progression de lecture');body.append(p,document.createTextNode(Math.round(x.progress)+' %'));}
   if(x.bandwidthKbps!==null){const line=document.createElement('small');line.textContent='Bande passante déclarée : '+x.bandwidthKbps+' kbit/s';body.append(line);}
   return card;
  }));
 }
 async function load(){
  if(!isAuthenticated()||location.hash!=='#monitoring')return;
  if(monitoringBusy)return;
  monitoringBusy=true;
  const request=++generation,epoch=monitoringEpoch;
  const result=await Promise.all(Object.keys(labels).map(async source=>{
   try{
    const response=await apiFetch('/api/'+source+'/sessions',{cache:'no-store',credentials:'same-origin'});
    if(!response.ok)throw Error();
    const data=await response.json();
    if(data.configured===false)return {source,state:'Non configuré',rows:[]};
    const items=source==='plex'?data.sessions:data.items;
    if(!Array.isArray(items))throw Error();
    return {source,state:'Disponible',rows:items.map(x=>monitoringSession(source,x)).filter(Boolean)};
   }catch{return {source,state:'Indisponible',rows:[]};}
  }));
  if(epoch===monitoringEpoch)monitoringBusy=false;
  if(request!==generation||!isAuthenticated()||location.hash!=='#monitoring')return;
  rows=result.flatMap(x=>x.rows);states=Object.fromEntries(result.map(x=>[x.source,x.state]));render();
 }
 const artworkCache=new Map();
 const lazyMusicArtwork=sharedMusicArtwork;
 window.addEventListener('vision-artwork-diagnostic',event=>event.detail?.resolve?.({...lazyMusicArtwork.diagnostics(),render:artworkRenderDiagnostics()}));
 function lookupArtwork(path){
  const cached=artworkCache.get(path);
  if(cached&&cached.until>Date.now())return cached.promise;
  if(cached)artworkCache.delete(path);
  if(artworkCache.size>=128)artworkCache.delete(artworkCache.keys().next().value);
  const promise=apiFetch(path,{cache:'no-store'})
   .then(response=>response.ok?response.json():null)
   .then(media=>tmdbArtwork(media?.posterPath)).catch(()=>null);
  artworkCache.set(path,{until:Date.now()+300000,promise});
  return promise;
 }
 async function loadHistory(){
  if(!archiveActive())return;
  const request=++historyGeneration;
  const source=archiveSourceForPage(location.hash,el('monitoring-source').value,el('historique-source').value);
  const sources=source==='all'?Object.keys(labels):[source];
  const results=await Promise.all(sources.map(async s=>{
   try{const response=await apiFetch('/api/monitoring/history/'+s,{cache:'no-store'});if(!response.ok)throw Error();const data=await response.json();if(!Array.isArray(data.items))throw Error();return {source:s,items:data.items};}catch{return {source:s,items:null};}
  }));
  if(request!==historyGeneration||!archiveActive())return;
  const coverage=source==='plex'?null:await apiFetch('/api/quven/history/0',{cache:'no-store'}).then(r=>r.ok?r.json():null).catch(()=>null);
  if(request!==historyGeneration||!archiveActive())return;
  const quvenItems=results.find(r=>r.source==='quven')?.items||[];
  const pending=new Map();
  for(const item of quvenItems.slice(0,100)){
   const parent=item.series;
   const path=seerrArtworkPath(parent?'show':item.kind==='Movie'?'movie':null,parent?parent.tmdbId:item.tmdbId);
   if(!path||item.posterUrl)continue;
   if(!pending.has(path)&&pending.size<10)pending.set(path,lookupArtwork(path));
   if(pending.has(path))void pending.get(path).then(poster=>{if(poster)item.posterUrl=poster;});
  }
  await Promise.all(pending.values());
  if(request!==historyGeneration||!archiveActive())return;
  const rankings=recentRankings(results);
  el('monitoring-history-breakdown').replaceChildren(...historyBreakdown(results).map(x=>historyRow(x.label,labels[x.source]+' · '+x.count+' lectures archivées',null)));
  for(const kind of ['media'])
   el('monitoring-ranking-'+kind).replaceChildren(...rankings[kind].slice(0,RANKING_LIMIT).map(x=>historyRow(x.label,labels[x.source]+' · '+x.count+' entrées archivées',x.poster,'',x.musicArtwork?()=>lazyMusicArtwork(x.musicArtwork):null)));
  const categorized=mediaKindRankings(results);
  for(const kind of ['movies','shows','music']){
   const list=el('monitoring-ranking-'+kind);
   list.replaceChildren(...categorized[kind].map(x=>historyRow(x.label,labels[x.source]+' · '+x.count+' entrées archivées',x.poster,'',x.musicArtwork?()=>lazyMusicArtwork(x.musicArtwork):null)));
   if(!categorized[kind].length){
    const empty=document.createElement('p');
    empty.className='muted';empty.textContent=results.every(x=>x.items===null)?'Archive indisponible':'Aucune entrée classable';
    list.append(empty);
   }
  }
  const items=results.flatMap(r=>(r.items||[]).map(x=>monitoringHistory(r.source,x))).sort((a,b)=>(b.time??-1)-(a.time??-1));
  el('monitoring-history-status').textContent='Archive locale · 1 000 entrées maximum par source · '+results.map(r=>labels[r.source]+': '+(r.items===null?'indisponible':r.items.length)).join(' · ')
   +(source==='plex'?'':' · '+quvenCoverageLabel(coverage))
   +(source==='all'?' · archives séparées : imports potentiellement communs, aucun total unique':'');
  historyRows=items.slice(0,100);
  drawHistory();
 }
 function drawHistory(){
  renderHistory(el('monitoring-history-list'),el('monitoring-history-more'),
   historyRows,historyExpanded,x=>historyRow(x.title,
    [labels[x.source],x.user||'Utilisateur inconnu',x.player,x.mode?modes[x.mode]:null,
     x.bitrateKbps===null?null:x.bitrateKbps+' kbit/s',
     x.time===null?'Date inconnue':new Date(x.time).toLocaleString('fr-FR'),
     x.completion].filter(Boolean).join(' · '),
    x.poster,x.subtitle,x.musicArtwork?()=>lazyMusicArtwork(x.musicArtwork):null));
 }
 async function loadRecent(){
  if(!isAuthenticated()||location.hash!=='#historique')return;
  const request=++recentGeneration,source=el('historique-source').value;
  const list=el('monitoring-recent-list'),status=el('monitoring-recent-status');
  list.replaceChildren();
  status.textContent='Chargement des ajouts…';
  const active=()=>request===recentGeneration&&isAuthenticated()&&location.hash==='#historique';
  const get=async path=>{const r=await apiFetch(path,{cache:'no-store'});if(!r.ok)throw Error();return r.json();};
  const [plex,quven]=await Promise.all([
   source==='quven'?null:get('/api/plex/recently-added').catch(()=>null),
   source==='plex'?null:scanQuvenStorage(get,active,{pageBudget:12}).catch(()=>null)
  ]);
  if(!active())return;
  const items=Array.isArray(plex?.items)?plex.items:null;
  status.textContent=[source!=='quven'?(items?'Plex : '+items.length+' ajouts récents':'Plex indisponible'):null,
   source!=='plex'?(quven?'Quven : ajouts datés parmi '+quven.count+' médias inspectés'+(quven.partial?' · échantillon partiel':''):'Quven indisponible'):null].filter(Boolean).join(' · ');
  const rows=(items||[]).map(x=>({title:x.title||'Titre inconnu',type:x.type,date:Number.isFinite(x.addedAt)?x.addedAt*1000:null,source:'Plex',tmdbId:plexRecentTmdb(x),poster:recentPlexPoster(x),musicArtwork:x}));
  const quvenRecent=quven?.recent||[];
  const illustrations=await Promise.all(quvenRecent.slice(0,10).map(async item=>{
   const path=seerrArtworkPath(item.type,item.tmdbId);
   if(!path)return null;
   return lookupArtwork(path);
  }));
  if(!active())return;
  quvenRecent.forEach((x,index)=>rows.push({title:x.title,type:x.type,date:x.addedAt,source:'Quven',tmdbId:x.tmdbId,poster:illustrations[index]||null}));
  list.replaceChildren(...mergeRecentMedia(rows).sort((a,b)=>(b.date??0)-(a.date??0)).map(x=>historyRow(x.title,[x.source,x.type,x.date?new Date(x.date).toLocaleDateString('fr-FR'):'Date inconnue'].filter(Boolean).join(' · '),x.poster,'',x.musicArtwork?()=>lazyMusicArtwork(x.musicArtwork):null)));

 }
 function renderGraphs(){
  const source=el('historique-source').value,hours=Number(el('monitoring-period').value);
  const peaks=peakHours(samples,source,hours).filter(x=>x.average!==null).sort((a,b)=>b.average-a.average).slice(0,5);
  el('monitoring-peaks').replaceChildren(...peaks.map(x=>{const p=document.createElement('p');p.textContent=String(x.hour).padStart(2,'0')+' h · '+x.average.toFixed(1)+' sessions en moyenne · '+x.count+' observations';return p;}));
  for(const metric of ['sessions','transcodes','bandwidthKbps'])drawGraph(el('monitoring-graph-'+metric),samples,source,metric,hours,stride);
 }
 async function loadGraphs(){
  if(!isAuthenticated()||location.hash!=='#historique')return;
  const request=++graphGeneration;
  try{
   const r=await apiFetch('/api/monitoring/samples?hours='+encodeURIComponent(el('monitoring-period').value),{cache:'no-store'});
   if(!r.ok)throw Error();
   const data=await r.json();
   if(!Array.isArray(data.items))throw Error();
   if(request!==graphGeneration||!isAuthenticated()||location.hash!=='#historique')return;
   samples=data.items;stride=Number(data.intervalSeconds)||60;
   el('monitoring-graphs-status').textContent=samples.length+' observations affichées · pas '+data.intervalSeconds+' s · échantillonnage, pas moyenne · bande passante par service lorsqu’elle est fournie';
   renderGraphs();
  }catch{
   if(request!==graphGeneration||!isAuthenticated()||location.hash!=='#historique')return;
   samples=[];
   el('monitoring-graphs-status').textContent='Observations indisponibles';
   renderGraphs();
  }
 }
 function clearMonitoring(){}
 function startMonitoring(){
  clearInterval(timer);timer=null;
  ++overviewGeneration;
  ++overviewEpoch;++monitoringEpoch;
  overviewBusy=false;monitoringBusy=false;
  ++generation;++historyGeneration;++graphGeneration;++recentGeneration;
  if(overviewActive()){
   loadOverview();timer=setInterval(()=>{if(!document.hidden)loadOverview();},30000);
  }else if(isAuthenticated()&&location.hash==='#monitoring'){
   load();
   timer=setInterval(()=>{if(document.hidden)return;load();},30000);
  }else if(isAuthenticated()&&location.hash==='#historique'){
   loadHistory();loadGraphs();loadRecent();
  }
 }
 el('monitoring-source').addEventListener('change',render);
 el('historique-source').addEventListener('change',()=>{historyExpanded=false;loadHistory();loadGraphs();loadRecent();});
 el('monitoring-history-more').addEventListener('click',()=>{historyExpanded=!historyExpanded;drawHistory();});
 el('monitoring-refresh').addEventListener('click',load);
 el('monitoring-history-refresh').addEventListener('click',loadHistory);
 el('monitoring-period').addEventListener('change',()=>{samples=[];renderGraphs();loadGraphs();});
 window.addEventListener('hashchange',startMonitoring);
 return {startMonitoring,clearMonitoring};
}

export function quvenCoverageLabel(page){
 if(!Array.isArray(page?.items))return 'Couverture Quven indisponible';
 const c=page.coverage,number=n=>Number.isSafeInteger(n)&&n>=0?n:'inconnu';
 if(!c)return 'Couverture Quven non documentée';
 return 'Quven : '+number(c.profileCount)+' profils · '+number(c.importedCount)+' importées · '+number(c.recordedCount)+' enregistrées · couverture déclarée, non exhaustive';
}
