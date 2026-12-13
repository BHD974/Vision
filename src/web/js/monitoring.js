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
  if(group.length<2||new Set(group.map(x=>x.source)).size!==group.length)continue;
  const a=group[0];
  group.forEach(row=>replaced.add(row));
  merged.push({...a,source:group.map(x=>x.source).join(' + '),date:Math.max(...group.map(x=>x.date??0))||null,poster:group.find(x=>x.poster)?.poster||null});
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
import {translate as tr,currentLocale} from './i18n.js';
import {artworkRenderDiagnostics,monitoringSession,historyRow,monitoringHistory,renderHistory,playbackRings,seerrArtworkPath,tmdbArtwork} from './dom.js';
import {graphValue,drawGraph,recentRankings,mediaKindRankings,historyBreakdown,peakHours,RANKING_LIMIT,ANALYTICS_KINDS,analyticsSummary,drawAnalyticsTimeline,analyticsBuckets,renderAnalyticsBars,technicalSamples,renderAnalyticsRankings} from './monitoring-analytics.js';
export {graphValue,recentRankings,mediaKindRankings,historyBreakdown,peakHours} from './monitoring-analytics.js';
/** Checks whether a page can display native playback archives. */
export function archivePageActive(hash){return hash==='#historique'||hash==='#monitoring';}
/** Selects the archive filter without modifying the live session filter. */
export function archiveSourceForPage(hash,monitoringSource,historySource){
 return hash==='#historique'?historySource:monitoringSource;
}
export function createMonitoring(isAuthenticated){
 const el=id=>document.getElementById(id);
 let generation=0, timer=null, rows=[], states={}, historyGeneration=0, graphGeneration=0, recentGeneration=0, samples=[], stride=60, historyRows=[], historyExpanded=false;
 let overviewGeneration=0, overviewBusy=false, monitoringBusy=false;
 let analyticsGeneration=0, analyticsItems=[], analyticsAvailable=[], analyticsSelection=null;
 const visibleAnalyticsKinds=new Set(ANALYTICS_KINDS.map(x=>x.key));
 let overviewEpoch=0, monitoringEpoch=0;
 let overviewAnalytics=[];
 const overviewPeriod=el('vision-analytics-period');
 const renderOverviewAnalytics=()=>{if(overviewActive()&&overviewPeriod)drawAnalyticsTimeline(el('vision-analytics-timeline'),analyticsSummary(overviewAnalytics).days,new Set(ANALYTICS_KINDS.map(x=>x.key)),overviewPeriod.value);};
 overviewPeriod?.addEventListener('change',renderOverviewAnalytics);
 const overviewActive=()=>isAuthenticated()&&(location.hash==='#dashboard'||location.hash==='');
 const archiveActive=()=>isAuthenticated()&&archivePageActive(location.hash);
 document.addEventListener('vision:language',()=>{
  if(!isAuthenticated())return;
  if(overviewActive())renderOverviewAnalytics();
  if(location.hash==='#monitoring'){render();renderAnalytics();}
  if(location.hash==='#historique'){drawHistory();renderGraphs();}
 });
 function clearOverview(){
  ++overviewGeneration;overviewAnalytics=[];
  const chart=el('vision-analytics-timeline');
  if(chart){chart.getContext('2d')?.clearRect(0,0,chart.width,chart.height);chart.tabIndex=-1;chart.onpointermove=chart.onpointerdown=chart.onfocus=chart.onkeydown=null;const output=chart.nextElementSibling;if(output?.classList.contains('muted'))output.textContent='';}
  if(el('vision-analytics-status'))el('vision-analytics-status').textContent=tr('monitoring.status.waiting','En attente');
  for(const id of ['vision-playback-modes'])el(id).replaceChildren();
 }
 async function loadOverview(){
  if(!overviewActive())return;
  if(overviewBusy)return;
  overviewBusy=true;
  const request=++overviewGeneration,epoch=overviewEpoch;
  const valid=()=>request===overviewGeneration&&epoch===overviewEpoch&&overviewActive();
  const get=async url=>{try{const r=await apiFetch(url,{cache:'no-store',signal:AbortSignal.timeout(15000)});return r.ok?await r.json():null;}catch{return null;}};
  const modesRequest=get('/api/plex/statistics').then(data=>{
   if(!valid())return;
   el('vision-playback-modes').replaceChildren(...playbackRings(data?.configured?data.observations:null));
  });
  const analyticsRequest=overviewPeriod?get('/api/monitoring/analytics?source=all&days=365&offset_minutes='+(-new Date().getTimezoneOffset())).then(data=>{
   if(!valid())return;
   overviewAnalytics=Array.isArray(data?.items)?data.items:[];
   el('vision-analytics-status').textContent=data?.availableSources?.length?'365 derniers jours · '+data.availableSources.join(' + ')+' · couverture non exhaustive':tr('monitoring.status.unavailable','Statistiques indisponibles');
   renderOverviewAnalytics();
  }):Promise.resolve();
  try{await Promise.all([modesRequest,analyticsRequest]);}
  finally{if(epoch===overviewEpoch)overviewBusy=false;}
 }
 const labels={plex:'Plex',quven:'Quven',jellyfin:'Jellyfin'};
 const modes={direct_play:'Direct Play',direct_stream:'Direct Stream',transcode:'Transcodage',direct_or_stream:'Direct ou flux direct',unknown:'Mode inconnu'};
 function renderAnalytics(){
  const summary=analyticsSummary(analyticsItems),total=Object.values(summary.sources).reduce((a,b)=>a+b,0);
  const kpis=el('analytics-kpis');
  kpis.replaceChildren(...[['Plex',summary.sources.plex],['Quven',summary.sources.quven],[tr('monitoring.archivedEvents','Événements archivés'),total]].map(([label,count])=>{
   const card=document.createElement('article'),caption=document.createElement('span'),value=document.createElement('strong');
   caption.textContent=label;value.textContent=label==='Plex'&&!analyticsAvailable.includes('plex')||label==='Quven'&&!analyticsAvailable.includes('quven')||!analyticsAvailable.length?'—':count.toLocaleString(currentLocale());card.append(caption,value);return card;
  }));
  const legend=el('analytics-legend');
  legend.replaceChildren(...ANALYTICS_KINDS.map(kind=>{
   const button=document.createElement('button');button.type='button';
   const symbol=document.createElement('span');symbol.textContent='● ';symbol.style.color=kind.color;
   button.append(symbol,document.createTextNode(kind.label));
   button.setAttribute('aria-pressed',String(visibleAnalyticsKinds.has(kind.key)));
   button.addEventListener('click',()=>{
    if(visibleAnalyticsKinds.has(kind.key))visibleAnalyticsKinds.delete(kind.key);
    else visibleAnalyticsKinds.add(kind.key);
    renderAnalytics();
   });
   return button;
  }));
  const breakdown=el('analytics-breakdown');
  breakdown.replaceChildren(...ANALYTICS_KINDS.map(kind=>{
   const card=document.createElement('article'),title=document.createElement('strong'),meta=document.createElement('small');
   const track=document.createElement('div'),fill=document.createElement('div');
   const count=summary.types[kind.key],percentage=total?Math.round(count/total*100):0;
   title.textContent=kind.label;meta.textContent=tr('monitoring.events',count.toLocaleString(currentLocale())+' événements · '+percentage+' %',{count:count.toLocaleString(currentLocale()),percent:percentage});
   track.className='monitoring-analytics-track';fill.className='monitoring-analytics-fill';
   fill.style.width=percentage+'%';fill.style.backgroundColor=kind.color;
   track.append(fill);card.append(title,meta,track);return card;
  }));
  drawAnalyticsTimeline(el('analytics-timeline'),summary.days,visibleAnalyticsKinds,el('analytics-granularity').value);
  const buckets=analyticsBuckets(analyticsItems);
  renderAnalyticsBars(el('analytics-hours'),buckets.hours,Array.from({length:24},(_,i)=>String(i).padStart(2,'0')+' h'),visibleAnalyticsKinds);
  renderAnalyticsBars(el('analytics-weekdays'),buckets.weekdays,['Lun','Mar','Mer','Jeu','Ven','Sam','Dim'],visibleAnalyticsKinds);
 }
 async function loadAnalytics(){
  if(!isAuthenticated()||location.hash!=='#monitoring')return;
  const request=++analyticsGeneration,source=el('analytics-source').value,days=el('analytics-days').value;
  const offset=-new Date().getTimezoneOffset();
  const selectionChanged=source!==analyticsSelection?.source||days!==analyticsSelection?.days;
  analyticsSelection={source,days};
  if(selectionChanged){
   analyticsItems=[];analyticsAvailable=[];renderAnalytics();
   for(const id of ['analytics-users','analytics-platforms'])el(id).replaceChildren();
  }
  const status=el('analytics-status');status.textContent=tr('monitoring.status.analyticsLoading','Chargement des statistiques…');
  el('analytics-technical-status').textContent=tr('monitoring.status.observationsLoading','Chargement des observations…');
  if(selectionChanged)for(const name of ['plex','quven'])for(const metric of ['sessions','transcodes','bandwidthMbps'])el('analytics-'+name+'-'+metric)?.getContext('2d')?.clearRect(0,0,el('analytics-'+name+'-'+metric).width,el('analytics-'+name+'-'+metric).height);
  const hours=Number(days)*24;
  const active=()=>request===analyticsGeneration&&analyticsSelection?.source===source&&analyticsSelection?.days===days&&isAuthenticated()&&location.hash==='#monitoring';
  void (async()=>{
   let observations=[],interval=60;
   try{
    const response=await apiFetch('/api/monitoring/samples?hours='+hours,{cache:'no-store',signal:AbortSignal.timeout(15000)});
    if(!response.ok)throw Error();
    const data=await response.json();if(!Array.isArray(data.items))throw Error();
    observations=data.items;interval=Number(data.intervalSeconds)||60;
   }catch{}
   if(!active())return;
   const sources=source==='all'?['plex','quven']:[source];
   for(const name of ['plex','quven']){
    const panel=el('analytics-technical-'+name);panel.hidden=!sources.includes(name);
    if(panel.hidden)continue;
    const points=technicalSamples(observations,name);
    for(const metric of ['sessions','transcodes','bandwidthMbps']){
     drawGraph(el('analytics-'+name+'-'+metric),points,name,metric,hours,interval);
    }
   }
   el('analytics-technical-status').textContent=observations.length?tr('monitoring.observationsSampled',observations.length+' observations échantillonnées · pas '+interval+' s · valeurs manquantes non interpolées',{count:observations.length,interval}):tr('monitoring.noObservations','Aucune observation disponible');
  })();
  try{
   const response=await apiFetch('/api/monitoring/analytics?source='+encodeURIComponent(source)+'&days='+encodeURIComponent(days)+'&offset_minutes='+offset,{cache:'no-store',signal:AbortSignal.timeout(15000)});
   if(!response.ok)throw Error();
   const data=await response.json();if(!Array.isArray(data.items)||!Array.isArray(data.availableSources))throw Error();
   if(!active())return;
   analyticsItems=data.items;analyticsAvailable=data.availableSources;
   renderAnalyticsRankings(el('analytics-users'),data.rankings?.users);
   renderAnalyticsRankings(el('analytics-platforms'),data.rankings?.platforms);
   status.textContent=days+' jours · '+analyticsAvailable.map(s=>labels[s]||s).join(' + ')+
    ' · UTC'+(offset>=0?'+':'−')+Math.floor(Math.abs(offset)/60)+':'+String(Math.abs(offset)%60).padStart(2,'0')+' · couverture non exhaustive'+
    (source==='all'&&analyticsAvailable.length<2?' · un serveur indisponible':'');
   renderAnalytics();
  }catch{
   if(!active())return;
   if(selectionChanged){analyticsItems=[];analyticsAvailable=[];renderAnalyticsRankings(el('analytics-users'),[]);renderAnalyticsRankings(el('analytics-platforms'),[]);}
   status.textContent=tr('monitoring.analyticsUnavailableSelection','Statistiques indisponibles pour cette sélection')+(!selectionChanged?' · '+tr('downloads.stale','Données précédentes conservées'):'');renderAnalytics();
  }
 }
 function render(){
  const source=el('monitoring-source').value;
  const selected=source==='all'?Object.keys(labels):[source];
  const visible=rows.filter(x=>selected.includes(x.source));
  el('monitoring-status').textContent=selected.map(x=>labels[x]+' : '+(states[x]?tr('monitoring.state.'+states[x],states[x]):tr('monitoring.status.waiting','En attente'))).join(' · ');
  el('monitoring-count').textContent=tr('monitoring.sessionsObserved',visible.length+' session(s) observée(s)',{count:visible.length});
  el('monitoring-sessions').replaceChildren(...visible.map(x=>{
   const card=historyRow(x.series||x.title,
   [labels[x.source],x.user||tr('monitoring.unknownUser','Utilisateur inconnu'),x.player||tr('monitoring.unknownDevice','Appareil inconnu'),modes[x.mode],({playing:tr('monitoring.playing','Lecture'),paused:tr('monitoring.paused','Pause'),buffering:tr('monitoring.buffering','Mise en mémoire tampon')})[x.state]||x.state].filter(Boolean).join(' · '),
   x.poster,x.series?x.title:'',x.musicArtwork?()=>lazyMusicArtwork(x.musicArtwork):null);
   const body=card.lastElementChild;
   if(x.progress!==null){const p=document.createElement('progress');p.max=100;p.value=x.progress;p.setAttribute('aria-label','Progression de lecture');body.append(p,document.createTextNode(Math.round(x.progress)+' %'));}
   if(x.bandwidthKbps!==null){const line=document.createElement('small');line.textContent=tr('monitoring.bandwidthDeclared','Bande passante déclarée : '+x.bandwidthKbps+' kbit/s',{value:x.bandwidthKbps});body.append(line);}
   return card;
  }));
 }
 async function load(){
  if(!isAuthenticated()||location.hash!=='#monitoring')return;
  if(monitoringBusy)return;
  monitoringBusy=true;
  const request=++generation,epoch=monitoringEpoch;
  const active=()=>request===generation&&isAuthenticated()&&location.hash==='#monitoring';
  try{
   await Promise.all(Object.keys(labels).map(async source=>{
    let state='unavailable',items=[];
    try{
     const response=await apiFetch('/api/'+source+'/sessions',{cache:'no-store',credentials:'same-origin',signal:AbortSignal.timeout(15000)});
     if(!response.ok)throw Error();
     const data=await response.json();
     if(data.configured===false)state='unconfigured';
     else{
      const entries=source==='plex'?data.sessions:data.items;
      if(!Array.isArray(entries))throw Error();
      items=entries.map(x=>monitoringSession(source,x)).filter(Boolean);
      state='available';
     }
    }catch{}
    if(!active())return;
    rows=[...rows.filter(x=>x.source!==source),...items];
    states[source]=state;render();
   }));
  }finally{if(epoch===monitoringEpoch)monitoringBusy=false;}
 }
 const artworkCache=new Map();
 const lazyMusicArtwork=sharedMusicArtwork;
 window.addEventListener('vision-artwork-diagnostic',event=>event.detail?.resolve?.({...lazyMusicArtwork.diagnostics(),render:artworkRenderDiagnostics()}));
 function lookupArtwork(path){
  const cached=artworkCache.get(path);
  if(cached&&cached.until>Date.now())return cached.promise;
  if(cached)artworkCache.delete(path);
  if(artworkCache.size>=128)artworkCache.delete(artworkCache.keys().next().value);
  const promise=apiFetch(path,{cache:'no-store',signal:AbortSignal.timeout(10000)})
   .then(response=>response.ok?response.json():null)
   .then(media=>tmdbArtwork(media?.posterPath)).catch(()=>null);
  artworkCache.set(path,{until:Date.now()+300000,promise});
  return promise;
 }
 async function loadHistory(){
  if(!archiveActive())return;
  const request=++historyGeneration,page=location.hash;
  const source=archiveSourceForPage(location.hash,el('monitoring-source').value,el('historique-source').value);
  const sources=source==='all'?['plex','quven']:source==='jellyfin'?[]:[source];
  if(page==='#monitoring')for(const id of ['movies','shows','music','media'])el('monitoring-ranking-'+id).textContent=tr('monitoring.loading','Chargement…');
  const results=await Promise.all(sources.map(async s=>{
   try{const response=await apiFetch('/api/monitoring/history/'+s,{cache:'no-store',signal:AbortSignal.timeout(15000)});if(!response.ok)throw Error();const data=await response.json();if(!Array.isArray(data.items))throw Error();return {source:s,items:data.items};}catch{return {source:s,items:null};}
  }));
  if(request!==historyGeneration||!archiveActive()||location.hash!==page)return;
  if(page==='#monitoring')renderArchiveRankings(results);
  if(page==='#monitoring'&&source==='jellyfin'){
   for(const id of ['monitoring-ranking-movies','monitoring-ranking-shows','monitoring-ranking-music','monitoring-ranking-media','monitoring-history-breakdown'])el(id).textContent=tr('monitoring.jellyfinHistoryUnavailable','Historique de lecture Jellyfin non disponible');
   return;
  }
  const active=()=>request===historyGeneration&&archiveActive()&&location.hash===page;
  const drawArchive=coverage=>{
   if(!active())return;
   if(page==='#monitoring'){renderArchiveRankings(results);return;}
   const items=results.flatMap(r=>(r.items||[]).map(x=>monitoringHistory(r.source,x))).sort((a,b)=>(b.time??-1)-(a.time??-1));
   el('monitoring-history-status').textContent=tr('monitoring.archiveLocal','Archive locale · 1 000 entrées maximum par source')+' · '+results.map(r=>labels[r.source]+': '+(r.items===null?tr('monitoring.unavailableLower','indisponible'):r.items.length)).join(' · ')
    +(['all','quven'].includes(source)?' · '+quvenCoverageLabel(coverage):'')
    +(['all','jellyfin'].includes(source)?' · '+tr('monitoring.jellyfinRecentOnly','Jellyfin : historique de lecture non disponible, ajouts récents uniquement'):'')
    +(source==='all'?' · '+tr('monitoring.separateArchives','archives séparées : imports potentiellement communs, aucun total unique'):'');
   historyRows=items.slice(0,100);
   drawHistory();
  };
  if(page==='#historique')drawArchive(null);
  const coverageRequest=page!=='#historique'||!['all','quven'].includes(source)?Promise.resolve(null):apiFetch('/api/quven/history/0',{cache:'no-store',signal:AbortSignal.timeout(15000)}).then(r=>r.ok?r.json():null).catch(()=>null);
  const quvenItems=results.find(r=>r.source==='quven')?.items||[];
  const pending=new Map();
  for(const item of quvenItems.slice(0,100)){
   const parent=item.series;
   const path=seerrArtworkPath(parent?'show':item.kind==='Movie'?'movie':null,parent?parent.tmdbId:item.tmdbId);
   if(!path||item.posterUrl)continue;
   if(!pending.has(path)&&pending.size<10)pending.set(path,lookupArtwork(path));
   if(pending.has(path))void pending.get(path).then(poster=>{if(poster)item.posterUrl=poster;});
  }
  const [coverage]=await Promise.all([coverageRequest,...pending.values()]);
  drawArchive(coverage);
 }
 function renderArchiveRankings(results){
  const rankings=recentRankings(results);
  el('monitoring-history-breakdown').replaceChildren(...historyBreakdown(results).map(x=>historyRow(x.label,labels[x.source]+' · '+tr('monitoring.archivedPlays',x.count+' lectures archivées',{count:x.count}),null)));
  el('monitoring-ranking-media').replaceChildren(...rankings.media.slice(0,RANKING_LIMIT).map(x=>historyRow(x.label,labels[x.source]+' · '+tr('monitoring.archivedEntries',x.count+' entrées archivées',{count:x.count}),x.poster,'',x.musicArtwork?()=>lazyMusicArtwork(x.musicArtwork):null)));
  const categorized=mediaKindRankings(results);
  for(const kind of ['movies','shows','music']){
   const list=el('monitoring-ranking-'+kind);
   list.replaceChildren(...categorized[kind].map(x=>historyRow(x.label,labels[x.source]+' · '+tr('monitoring.archivedEntries',x.count+' entrées archivées',{count:x.count}),x.poster,'',x.musicArtwork?()=>lazyMusicArtwork(x.musicArtwork):null)));
   if(!categorized[kind].length){
    const empty=document.createElement('p');
    empty.className='muted';empty.textContent=results.every(x=>x.items===null)?tr('monitoring.archiveUnavailable','Archive indisponible'):tr('monitoring.archiveEmpty','Aucune entrée classable');
    list.append(empty);
   }
  }
  for(const id of ['monitoring-ranking-media','monitoring-history-breakdown'])if(!el(id).childNodes.length)el(id).textContent=results.every(x=>x.items===null)?tr('monitoring.archiveUnavailable','Archive indisponible'):tr('monitoring.archiveEmpty','Aucune entrée classable');
 }
 function drawHistory(){
  renderHistory(el('monitoring-history-list'),el('monitoring-history-more'),
   historyRows,historyExpanded,x=>historyRow(x.title,
    [labels[x.source],x.user||tr('monitoring.unknownUser','Utilisateur inconnu'),x.player,x.mode?modes[x.mode]:null,
     x.bitrateKbps===null?null:x.bitrateKbps+' kbit/s',
     x.time===null?tr('monitoring.unknownDate','Date inconnue'):new Date(x.time).toLocaleString(currentLocale()),
     x.completion].filter(Boolean).join(' · '),
    x.poster,x.subtitle,x.musicArtwork?()=>lazyMusicArtwork(x.musicArtwork):null));
 }
 async function loadRecent(){
  if(!isAuthenticated()||location.hash!=='#historique')return;
  const request=++recentGeneration,source=el('historique-source').value;
  const list=el('monitoring-recent-list'),status=el('monitoring-recent-status');
  list.replaceChildren();
  status.textContent=tr('monitoring.status.recentLoading','Chargement des ajouts…');
  const active=()=>request===recentGeneration&&isAuthenticated()&&location.hash==='#historique';
  const get=async path=>{const r=await apiFetch(path,{cache:'no-store',signal:AbortSignal.timeout(15000)});if(!r.ok)throw Error();return r.json();};
  const [plex,quven,jellyfin]=await Promise.all([
   ['all','plex'].includes(source)?get('/api/plex/recently-added').catch(()=>null):null,
   ['all','quven'].includes(source)?scanQuvenStorage(get,active,{pageBudget:12}).catch(()=>null):null,
   ['all','jellyfin'].includes(source)?get('/api/settings/jellyfin').then(settings=>settings.configured?get('/api/jellyfin/recently-added'):({configured:false})).catch(()=>null):null
  ]);
  if(!active())return;
  const items=Array.isArray(plex?.items)?plex.items:null;
  status.textContent=[['all','plex'].includes(source)?(items?tr("monitoring.recent.sourceCount","{source} : {count} ajouts récents",{source:'Plex',count:items.length}):tr("monitoring.recent.sourceUnavailable","{source} indisponible",{source:'Plex'})):null,
   ['all','quven'].includes(source)?(quven?tr("monitoring.recent.quvenScanned","Quven : ajouts datés parmi {count} médias inspectés",{count:quven.count})+(quven.partial?tr("monitoring.recent.partialSample"," · échantillon partiel"):''):tr("monitoring.recent.sourceUnavailable","{source} indisponible",{source:'Quven'})):null,
   ['all','jellyfin'].includes(source)?(jellyfin?.configured===false?tr("monitoring.recent.jellyfinUnconfigured","Jellyfin non configuré"):Array.isArray(jellyfin?.items)?tr("monitoring.recent.sourceCount","{source} : {count} ajouts récents",{source:'Jellyfin',count:jellyfin.items.length}):tr("monitoring.recent.sourceUnavailable","{source} indisponible",{source:'Jellyfin'})):null].filter(Boolean).join(' · ');
  const rows=(items||[]).map(x=>({title:x.title||tr('monitoring.unknownTitle','Titre inconnu'),type:x.type,date:Number.isFinite(x.addedAt)?x.addedAt*1000:null,source:'Plex',tmdbId:plexRecentTmdb(x),poster:recentPlexPoster(x),musicArtwork:x}));
  const quvenRecent=quven?.recent||[];
  const quvenRows=quvenRecent.map(x=>({title:x.title,type:x.type,date:x.addedAt,source:'Quven',tmdbId:x.tmdbId,poster:null}));
  rows.push(...quvenRows);
  for(const x of jellyfin?.items||[]){
   const type=({Movie:'movie',Series:'show',Episode:'episode',MusicAlbum:'album'})[x.type]||x.type;
   const date=Date.parse(x.dateCreated);
   rows.push({title:x.title,type,date:Number.isFinite(date)?date:null,source:'Jellyfin',tmdbId:x.tmdbId,poster:x.posterUrl||null});
  }
  const draw=()=>list.replaceChildren(...mergeRecentMedia(rows).sort((a,b)=>(b.date??0)-(a.date??0)).map(x=>historyRow(x.title,[x.source,x.type,x.date?new Date(x.date).toLocaleDateString(currentLocale()):tr('monitoring.unknownDate','Date inconnue')].filter(Boolean).join(' · '),x.poster,'',x.musicArtwork?()=>lazyMusicArtwork(x.musicArtwork):null)));
  draw();
  await Promise.all(quvenRows.slice(0,10).map(async item=>{
   const path=seerrArtworkPath(item.type,item.tmdbId);
   if(path)item.poster=await lookupArtwork(path);
  }));
  if(active()&&quvenRows.some(x=>x.poster))draw();
 }
 function renderGraphs(){
  const source=el('historique-source').value,hours=Number(el('monitoring-period').value);
  const peaks=peakHours(samples,source,hours).filter(x=>x.average!==null).sort((a,b)=>b.average-a.average).slice(0,5);
  el('monitoring-peaks').replaceChildren(...peaks.map(x=>{const p=document.createElement('p');p.textContent=tr('monitoring.peak',String(x.hour).padStart(2,'0')+' h · '+x.average.toFixed(1)+' sessions en moyenne · '+x.count+' observations',{hour:String(x.hour).padStart(2,'0'),average:x.average.toLocaleString(currentLocale(),{maximumFractionDigits:1}),count:x.count.toLocaleString(currentLocale())});return p;}));
  for(const metric of ['sessions','transcodes','bandwidthKbps'])drawGraph(el('monitoring-graph-'+metric),samples,source,metric,hours,stride);
 }
 async function loadGraphs(){
  if(!isAuthenticated()||location.hash!=='#historique')return;
  const request=++graphGeneration;
  try{
   const r=await apiFetch('/api/monitoring/samples?hours='+encodeURIComponent(el('monitoring-period').value),{cache:'no-store',signal:AbortSignal.timeout(15000)});
   if(!r.ok)throw Error();
   const data=await r.json();
   if(!Array.isArray(data.items))throw Error();
   if(request!==graphGeneration||!isAuthenticated()||location.hash!=='#historique')return;
   samples=data.items;stride=Number(data.intervalSeconds)||60;
   el('monitoring-graphs-status').textContent=tr('monitoring.graphsStatus',samples.length+' observations affichées · pas '+data.intervalSeconds+' s · échantillonnage, pas moyenne · bande passante par service lorsqu’elle est fournie',{count:samples.length.toLocaleString(currentLocale()),interval:data.intervalSeconds});
   renderGraphs();
  }catch{
   if(request!==graphGeneration||!isAuthenticated()||location.hash!=='#historique')return;
   samples=[];
   el('monitoring-graphs-status').textContent=tr('monitoring.status.observationsUnavailable','Observations indisponibles');
   renderGraphs();
  }
 }
 function clearMonitoring(){
  ++analyticsGeneration;analyticsItems=[];analyticsAvailable=[];analyticsSelection=null;
  for(const id of ['analytics-kpis','analytics-legend','analytics-breakdown','analytics-hours','analytics-weekdays','analytics-users','analytics-platforms'])el(id)?.replaceChildren();
  for(const id of ['analytics-status','analytics-technical-status']){const node=el(id);if(node)node.textContent=tr('monitoring.status.waiting','En attente');}
  for(const canvas of document.querySelectorAll('.monitoring-analytics-panel canvas'))canvas.getContext('2d')?.clearRect(0,0,canvas.width,canvas.height);
 }
 function startMonitoring(){
  clearInterval(timer);timer=null;
  ++overviewGeneration;
  ++overviewEpoch;++monitoringEpoch;
  overviewBusy=false;monitoringBusy=false;
  ++generation;++historyGeneration;++graphGeneration;++recentGeneration;++analyticsGeneration;
  if(overviewActive()){
   loadOverview();timer=setInterval(()=>{if(!document.hidden)loadOverview();},30000);
  }else if(isAuthenticated()&&location.hash==='#monitoring'){
   load();loadAnalytics();loadHistory();
   timer=setInterval(()=>{if(document.hidden)return;load();},30000);
  }else if(isAuthenticated()&&location.hash==='#historique'){
   loadHistory();loadGraphs();loadRecent();
  }
 }
 el('monitoring-source').addEventListener('change',()=>{render();loadHistory();});
 el('historique-source').addEventListener('change',()=>{historyExpanded=false;loadHistory();loadGraphs();loadRecent();});
 el('monitoring-history-more').addEventListener('click',()=>{historyExpanded=!historyExpanded;drawHistory();});
 el('monitoring-refresh').addEventListener('click',()=>{load();loadAnalytics();loadHistory();});
 el('analytics-granularity').addEventListener('change',renderAnalytics);
 for(const id of ['analytics-source','analytics-days'])el(id).addEventListener('change',loadAnalytics);
 el('monitoring-history-refresh').addEventListener('click',loadHistory);
 el('monitoring-period').addEventListener('change',()=>{samples=[];renderGraphs();loadGraphs();});
 window.addEventListener('hashchange',startMonitoring);
 return {startMonitoring,clearMonitoring};
}
export function quvenCoverageLabel(page){
 if(!Array.isArray(page?.items))return tr('monitoring.coverageUnavailable','Couverture Quven indisponible');
 const c=page.coverage,number=n=>Number.isSafeInteger(n)&&n>=0?n:tr('monitoring.coverageUnknown','inconnu');
 if(!c)return tr('monitoring.coverageUndocumented','Couverture Quven non documentée');
 return tr('monitoring.coverageSummary','Quven : '+number(c.profileCount)+' profils · '+number(c.importedCount)+' importées · '+number(c.recordedCount)+' enregistrées · couverture déclarée, non exhaustive',{profiles:number(c.profileCount),imported:number(c.importedCount),recorded:number(c.recordedCount)});
}
