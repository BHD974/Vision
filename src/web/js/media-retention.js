import {translate as tr,currentLocale} from './i18n.js';
import {renderHistory,safePoster,seerrArtworkPath,tmdbArtwork} from './dom.js';
import {validQuvenPage,quvenRows,crossQuvenEvidence,quvenPlaybackEvidence,extendQuvenHistory,quvenHistoryNext,consolidateCatalogue,editionComparisons,editionNote} from './quven-retention.js';
const PAGE_SIZE=50, MAX_LIBRARIES_PER_PASS=12;
const validId=value=>/^[1-9][0-9]*$/.test(String(value??''))?String(value):null;
const text=value=>typeof value==='string'?value.slice(0,250):'';
const sizeLabel=value=>Number.isSafeInteger(value)&&value>=0?
 (value/1e9).toLocaleString(currentLocale(),{maximumFractionDigits:2})+' Go':tr("retention.unknownSize","taille inconnue");
/** Interprets an explicit Plex counter without converting missing values to zero. */
export function historyEvidence(entries,id,type){
 const matches=(Array.isArray(entries)?entries:[]).filter(e=>
  type==='show'?e.type==='episode'&&validId(e.posterId)===id:
   e.type==='movie'&&validId(e.mediaId)===id);
 const dates=matches.map(e=>e.viewedAt).filter(n=>Number.isSafeInteger(n)&&n>0&&n<=Math.floor(Date.now()/1000));
 return {count:matches.length,last:dates.length?Math.max(...dates):null};
}
// Require at least one shared identifier and reject conflicting known identifiers.
function compatibleIdentity(ids, candidate, fields){
 let matched=false;
 for(const [field,prefix] of fields){
  const value=candidate[field];
  const valid=prefix==='imdb'?typeof value==='string'&&/^tt[0-9]+$/.test(value):
   Number.isSafeInteger(value)&&value>0;
  if(!valid)continue;
  const known=[...ids].filter(id=>typeof id==='string'&&id.startsWith(prefix+'://'));
  if(!known.length)continue;
  if(known.length!==1||known[0]!==prefix+'://'+value)return false;
  matched=true;
 }
 return matched;
}
export function matchRadarr(item,movies){
 const ids=new Set(Array.isArray(item?.externalIds)?item.externalIds:[]);
 const matches=movies.filter(m=>Number.isSafeInteger(m.id)&&m.id>0&&m.hasFile===true&&
  compatibleIdentity(ids,m,[['tmdbId','tmdb'],['imdbId','imdb']]));
 return matches.length===1?matches[0]:null;
}
export function knownStorage(items){
 const unique=new Map();
 for(const item of items){
  if(!item.storageKey||!Number.isSafeInteger(item.size)||item.size<0)continue;
  if(!unique.has(item.storageKey))unique.set(item.storageKey,item.size);
  else if(unique.get(item.storageKey)!==item.size)unique.set(item.storageKey,null);
 }
 let bytes=0,count=0;
 for(const n of unique.values())if(n!==null){bytes+=n;count++;}
 return {bytes:Number.isSafeInteger(bytes)?bytes:null,count};
}
export function inactiveEvidence(item,months,now=Math.floor(Date.now()/1000)){
 return Number.isSafeInteger(item.lastViewed)&&item.lastViewed>0&&
  item.lastViewed<=now-months*30*86400;
}
export function seriesProgress(total,viewed){
 if(!Number.isSafeInteger(total)||total<=0||!Number.isSafeInteger(viewed)||viewed<0||viewed>total)return 'unknown';
 return viewed===0?'zero_declared':viewed===total?'complete':'partial';
}
export function plexWatchStatus(value){
 return Number.isSafeInteger(value)&&value>=0?
  (value===0?'zero_declared':'observed'):'unknown';
}
/** Matches a single native Sonarr identity using Plex GUIDs, never a title. */
export function matchSonarr(item,series){
 const ids=new Set(Array.isArray(item?.externalIds)?item.externalIds:[]);
 const matches=(Array.isArray(series)?series:[]).filter(s=>
  Number.isSafeInteger(s?.id)&&s.id>0&&
  compatibleIdentity(ids,s,[['tvdbId','tvdb'],['tmdbId','tmdb']]));
 return matches.length===1?matches[0]:null;
}
/** Positive evidence is sufficient for a known play; absence never proves global non-viewing. */
export function globalWatchEvidence(item,history){
 const evidence=historyEvidence(history,item.id,item.type);
 return item.quvenObserved===true||evidence.count>0||item.watchStatus==='observed'||item.progress==='partial'||item.progress==='complete'
  ?'observed':'unknown';
}
/** Returns only complete Sonarr-declared season totals, never estimated savings. */
export function declaredSeriesSize(series){
 if(!Array.isArray(series?.seasons)||!series.seasons.length)return null;
 let sum=0;const seen=new Set();
 for(const season of series.seasons){
  if(!Number.isSafeInteger(season?.seasonNumber)||season.seasonNumber<0||seen.has(season.seasonNumber))return null;
  seen.add(season.seasonNumber);
  const n=season?.statistics?.sizeOnDisk;
  if(!Number.isSafeInteger(n)||n<0)return null;
  sum+=n;
  if(!Number.isSafeInteger(sum))return null;
 }
 return sum>0?sum:null;
}
/** Filters inspected rows only; unknown sizes never satisfy size thresholds. */
export function filterAudit(items,{status='all',size=0,age=0,sort='size',inactiveMonths=6}={}){
 const now=Math.floor(Date.now()/1000),seconds=age*30*86400;
 return items.filter(item=>
  (status==='all'||(status==='inactive'?inactiveEvidence(item,inactiveMonths):status==='partial'?item.progress==='partial':
   status==='abandoned'?item.progress==='partial'&&inactiveEvidence(item,inactiveMonths):status==='complete'?item.progress==='complete':
   status==='zero_declared'&&item.type==='show'?item.progress==='zero_declared'&&item.watchStatus!=='observed':item.watchStatus===status))&&
  (size===0||(item.size!==null&&item.size>=size*1e9))&&
  (age===0||(Number.isSafeInteger(item.addedAt)&&item.addedAt>0&&now-item.addedAt>=seconds)))
  .sort((a,b)=>sort==='title'?a.title.localeCompare(b.title,currentLocale()):
   sort==='added'?(a.addedAt??0)-(b.addedAt??0):
   sort==='viewed'?(a.lastViewed??Infinity)-(b.lastViewed??Infinity):
   (b.size??-1)-(a.size??-1));
}
export function createMediaRetention(isAuthenticated,read){
 const el=id=>document.getElementById(id);
 const status=el('doctor-audit-status'),summary=el('doctor-audit-summary');
 const chips=el('doctor-audit-libraries'),list=el('doctor-audit-list');
 const more=el('doctor-audit-more'),next=el('doctor-audit-next');
 const fields=['doctor-audit-watch','doctor-audit-age','doctor-audit-size','doctor-audit-sort'];
 const buttons={show:el('doctor-audit-series'),movie:el('doctor-audit-movies')};
 let generation=0,loaded=false,busy=false,type='show',library='all';
 let quvenHistory=null;
 const artworkCache=new Map(), MAX_ARTWORK_LOOKUPS=40;
 let history=[],historyAvailable=false,historyOffset=0,historyBusy=false,movies=[];
 const historyNext=el('doctor-audit-history-next');
 let sources=[],sonarr=[],items=[],offsets=new Map(),seen=new Set(),ambiguous=new Set(),expanded=false,incomplete=false;
 const active=rev=>generation===rev&&isAuthenticated()&&location.hash==='#doctor';
 const key=source=>source.source+':'+source.id;
 const selectedQuven=()=>sources.some(source=>source.source==='quven'&&key(source)===library);
 const plexSources=()=>sources.filter(source=>source.source==='plex'&&source.type===type&&
  (library==='all'||key(source)===library));
 const quvenSources=()=>sources.filter(source=>source.source==='quven'&&(source.type===type||source.type==='unknown')&&(library==='all'||key(source)===library));
 const complete=()=>[...plexSources(),...quvenSources()].length>0&&[...plexSources(),...quvenSources()].every(source=>offsets.get(key(source))===null);
 function resetRecords(){
  items=[];offsets.clear();seen.clear();ambiguous.clear();expanded=false;incomplete=false;
 }
 function drawChips(){
  chips.replaceChildren();
  const options=[{source:'all',id:'all',title:tr("retention.allLibraries","Toutes les bibliothèques")},...sources.filter(source=>
   source.source==='plex'?source.type===type:source.type===type||source.type==='unknown')];
  if(library!=='all'&&!options.some(source=>key(source)===library))library='all';
  for(const source of options){
   const code=source.source==='all'?'all':key(source);
   const button=document.createElement('button');button.type='button';
   button.className='doctor-audit-chip';
   button.textContent=source.source==='all'?source.title:
    (source.source==='plex'?'Plex · ':'Quven · ')+source.title;
   button.setAttribute('aria-pressed',String(library===code));
   button.addEventListener('click',()=>{
    if(busy||library===code)return;
    library=code;resetRecords();drawChips();void scan();
   });chips.append(button);
  }
  for(const [kind,button] of Object.entries(buttons)){
   button.setAttribute('aria-pressed',String(type===kind));
  }
 }
 function row(item){
  const card=document.createElement('article'),poster=document.createElement('div');
  const body=document.createElement('div'),heading=document.createElement('strong');
  const meta=document.createElement('small'),watch=document.createElement('small');
  card.className='doctor-audit-item';poster.className='doctor-audit-poster';
  body.className='doctor-audit-item-body';
  const picture=item.origin==='quven'?null:safePoster('/api/plex/poster/'+item.id);
  const attach=imageUrl=>{
   if(!imageUrl)return;
   const image=document.createElement('img');image.src=imageUrl;image.alt='';
   image.loading='lazy';image.referrerPolicy='no-referrer';
   image.addEventListener('error',()=>image.remove(),{once:true});poster.replaceChildren(image);
  };
  if(picture)attach(picture);
  else if(item.origin==='quven'){
   const path=seerrArtworkPath(item.type,item.tmdbId);
   if(path&&(artworkCache.has(path)||artworkCache.size<MAX_ARTWORK_LOOKUPS)){
    if(!artworkCache.has(path))artworkCache.set(path,read(path).then(media=>tmdbArtwork(media?.posterPath)).catch(()=>null));
    void artworkCache.get(path).then(imageUrl=>{if(card.isConnected&&isAuthenticated())attach(imageUrl);});
   }
  }
  heading.textContent=item.title;
  meta.textContent=item.sourceTitle+' · '+(item.origin==='quven'?'Quven':item.type==='show'?'Sonarr':'Radarr')+' : '+sizeLabel(item.size);
  watch.textContent=item.origin==='quven'?(item.watchStatus==='observed'?tr("retention.quvenObserved","Lecture Quven observée"):tr("retention.quvenUnconfirmed","Lecture Quven non établie")):
   item.quvenObserved?tr("retention.quvenObserved","Lecture Quven observée"):
   item.watchStatus==='zero_declared'?'Compteur Plex : 0 · Quven inconnu':item.watchStatus==='observed'?tr("retention.plexDeclared","Lecture déclarée Plex"):
   'Compteur Plex inconnu · Quven inconnu';
  body.append(heading,meta,watch);
  if(item.comparison){
   const note=document.createElement('small');note.textContent=editionNote(item.comparison,currentLocale());body.append(note);
  }
  const global=document.createElement('small');
  global.textContent=globalWatchEvidence(item,history)==='observed'?
   tr('media-retention.playbackSource',"Lecture établie sur {source}",{source:item.origin==='quven'||item.quvenObserved?'Quven':'Plex'}):tr('media-retention.display.overallViewingStatusUnknownPlexQuven',"Visionnage global inconnu (Plex + Quven)");
  body.append(global);
  const evidence=historyEvidence(history,item.id,item.type);
  const observed=document.createElement('small');
  observed.textContent=item.origin==='quven'?tr('media-retention.display.partialQuvenHistoryUnwatchedStatusUnconfirmed',"Historique Quven partiel : aucune absence de lecture prouvée"):evidence.count?
   tr('media-retention.observedPlays',"{count} lecture(s) dans les pages Plex consultées",{count:evidence.count})+
    (evidence.last?' · '+tr('retention.lastPlayDate',"Dernière lecture : {date}",{date:new Date(evidence.last*1000).toLocaleDateString(currentLocale())}):''):
   historyAvailable?tr('media-retention.display.noPlaysFoundInThePlexPages',"Aucune lecture retrouvée dans les pages Plex consultées (historique partiel)."):
    'Historique Plex indisponible.';
  body.append(observed);
  if(item.type==='show'){
   const progress=document.createElement('small');
   progress.textContent=item.progress==='unknown'?'Progression Plex inconnue':
    tr('media-retention.watchedEpisodes',"{viewed} / {total} épisodes déclarés vus (compte Plex connecté)",{viewed:item.viewed,total:item.total});
   body.append(progress);
  }
  if(item.type==='show'&&item.origin!=='quven'){
   const button=document.createElement('button'),details=document.createElement('div');
   button.type='button';button.textContent=tr('interface.feedback.inspectSeasons',"Examiner les saisons");
   details.className='doctor-audit-seasons';details.hidden=true;
   button.addEventListener('click',async()=>{
    details.hidden=!details.hidden;
    if(details.hidden||details.dataset.loaded)return;
    const rev=generation;button.disabled=true;details.textContent=tr('interface.feedback.readingPlex',"Lecture Plex…");
    try{
     const page=await read('/api/plex/metadata/'+item.id+'/children/0');
     if(!active(rev))return;
     if(!Array.isArray(page.items))throw Error('Saisons absentes');
     details.replaceChildren();
     for(const season of page.items){
      const line=document.createElement('div');line.className='doctor-audit-season';
      const label=document.createElement('span');
      label.textContent=(text(season.title)||'Saison')+' · '+(
       plexWatchStatus(season.viewCount)==='zero_declared'?tr('media-retention.display.plexCounterAtZero',"compteur Plex à zéro"):
       tr('media-retention.display.thisCounterDoesNotConfirmPlexPlayback',"lecture Plex non établie par ce compteur"));
      line.append(label);
      if(validId(season.id)){
       const episodes=document.createElement('button');episodes.type='button';
       episodes.textContent=tr("retention.episodes","Épisodes");
       episodes.addEventListener('click',async()=>{
        episodes.disabled=true;
        try{
         const result=await read('/api/plex/metadata/'+season.id+'/children/0');
         if(!active(rev))return;
         if(!Array.isArray(result.items))throw Error('Épisodes absents');
         const zero=result.items.filter(e=>plexWatchStatus(e.viewCount)==='zero_declared').length;
         const unknown=result.items.filter(e=>plexWatchStatus(e.viewCount)==='unknown').length;
         const note=document.createElement('small');
         note.textContent=tr('retention.episodePageSummary',"Compteurs à zéro : {zero} · Inconnus : {unknown} · Épisodes sur cette page : {count}",{zero,unknown,count:result.items.length})
          +(result.nextOffset!==null?' · '+tr('retention.partialEpisodePage',"Page partielle"):'')+' · '+tr('retention.quvenUnchecked',"Quven non vérifié");
         line.append(note);
        }catch{if(active(rev)){const note=document.createElement('small');note.textContent=tr("retention.episodesUnavailable","Épisodes indisponibles");line.append(note);}}
        finally{episodes.disabled=false;}
       });line.append(episodes);
      }
      details.append(line);
     }
     if(page.nextOffset!==null)details.append(document.createTextNode(tr('media-retention.display.detailsCoverOnlyThisPageOfSeasons',"Détails limités à cette page de saisons.")));
     details.dataset.loaded='1';
    }catch{if(active(rev))details.textContent=tr('interface.feedback.seasonsUnavailable',"Saisons indisponibles.");}
    finally{button.disabled=false;}
   });body.append(button,details);
  }
  card.append(poster,body);return card;
 }
 function draw(){
  const comparisons=editionComparisons(items,ambiguous);
  const derived=consolidateCatalogue(items.map(item=>{
   const evidence=item.origin==='quven'?quvenPlaybackEvidence({mediaId:item.id},item.type,quvenHistory):crossQuvenEvidence(item.externalIds,item.type,quvenHistory);
   const row={...item,comparison:item.origin==='quven'?null:comparisons.get(item.id),quvenObserved:evidence.watched,lastViewed:Math.max(historyEvidence(history,item.id,item.type).last??0,item.catalogLastViewed??0,evidence.last??0)||null};
   if(globalWatchEvidence(row,history)==='observed')row.watchStatus='observed';
   return row;
  }));
  const filtered=filterAudit(derived,{
   status:el('doctor-audit-watch').value,
   age:Number(el('doctor-audit-age').value),
   size:Number(el('doctor-audit-size').value),
   inactiveMonths:Number(el('doctor-audit-inactive-months').value),
   sort:el('doctor-audit-sort').value});
  renderHistory(list,more,filtered,expanded,row);
  const zero=derived.filter(item=>item.watchStatus==='zero_declared').length;
  const unknown=derived.filter(item=>item.watchStatus==='unknown').length;
  summary.textContent=(type==='show'?tr('retention.seriesScanned',"Séries parcourues : {count}",{count:derived.length}):tr('retention.moviesScanned',"Films parcourus : {count}",{count:derived.length}))
   +' · '+tr('retention.watchCounts',"Compteurs à zéro : {zero} · Inconnus : {unknown}",{zero,unknown})
   +' · '+(complete()&&!incomplete?tr('retention.scanComplete',"Bibliothèque parcourue"):tr('retention.scanPartial',"Couverture partielle"));
  const storage=knownStorage(library==='all'?filtered.filter(item=>item.origin!=='quven'):filtered);
  summary.textContent+=' · '+tr('retention.documentedStorage',"{size} documentés pour {count} médias distincts (pas une estimation récupérable)",{size:sizeLabel(storage.count?storage.bytes:null),count:storage.count})
   +(library==='all'?' · '+tr('retention.excludeQuvenSizes',"Tailles Quven non additionnées"):'');
  historyNext.disabled=historyBusy||((historyOffset===null||!historyAvailable)&&quvenHistoryNext(quvenHistory)===null);
  historyNext.textContent=tr('media-retention.extendHistory',"Étendre les historiques (Plex : {plex} · Quven : {quven})",{plex:history.length,quven:quvenHistory?.items.length??0});
  if(!filtered.length)list.textContent=selectedQuven()?
   tr('media-retention.display.noQuvenMediaOnTheAnalyzedPages',"Aucun média Quven dans les pages analysées ou correspondant aux filtres."):
   items.length?tr("retention.noMatches","Aucun contenu correspondant aux filtres."):tr("retention.noMedia","Aucun média dans les pages analysées.");
  status.textContent=selectedQuven()?tr('media-retention.display.readOnlyQuvenInventoryPartialHistoryCannotConfirm',"Inventaire Quven en lecture seule · couverture historique partielle : aucune absence de lecture ou économie certaine."):
   tr('media-retention.display.plexObservationsAndQuvenHistoryOverallUnwatched',"Observations Plex et historique Quven · aucune conclusion de non-visionnage global ou d’espace récupérable.");
  el('doctor-audit-quven-summary').textContent=quvenHistory?
   tr('retention.quvenHistoryCoverage',"Quven : lectures consultées : {count} / {total} · Rapprochement par identifiants de catalogue.",{count:quvenHistory.items.length,total:Number.isSafeInteger(quvenHistory.totalCount)?quvenHistory.totalCount:tr('retention.totalUnknown',"total inconnu")}):
   tr('retention.quvenHistoryUnavailable',"Historique Quven indisponible.");
  next.disabled=busy||complete()||(plexSources().length+quvenSources().length===0);
 }
 async function scan(){
  if(!isAuthenticated()||busy||location.hash!=='#doctor')return;
  const rev=generation;busy=true;next.disabled=true;
  const targets=plexSources().filter(source=>offsets.get(key(source))!==null).slice(0,MAX_LIBRARIES_PER_PASS);
  let failure=null;
  try{
   for(const source of targets){
    const k=key(source),offset=offsets.get(k)||0;
    const page=await read('/api/plex/libraries/'+source.id+'/'+offset);
    if(!active(rev))return;
    if(!Array.isArray(page.items)||page.items.length>PAGE_SIZE||page.offset!==offset)
     throw Error('Pagination Plex invalide');
    for(const entry of page.items){
     if(entry?.type!==type||!validId(entry.id))continue;
     const id=validId(entry.id);
     if(seen.has(id)){ambiguous.add(id);continue;}
     seen.add(id);
     const matched=type==='show'?matchSonarr(entry,sonarr):matchRadarr(entry,movies);
     items.push({id,externalIds:entry.externalIds,title:text(entry.title)||tr("retention.untitled","Média sans titre"),type,
      edition:entry.edition,duration:entry.duration,media:type==='movie'?entry.media:null,
      sourceTitle:source.title,watchStatus:plexWatchStatus(entry.viewCount),
      progress:seriesProgress(entry.leafCount,entry.viewedLeafCount),
      total:entry.leafCount,viewed:entry.viewedLeafCount,
      catalogLastViewed:Number.isSafeInteger(entry.lastViewedAt)?entry.lastViewedAt:null,
      addedAt:Number.isSafeInteger(entry.addedAt)&&entry.addedAt>0&&entry.addedAt<=Math.floor(Date.now()/1000)?entry.addedAt:null,
      storageKey:matched?type+':'+matched.id:null,
      size:matched?(type==='show'?declaredSeriesSize(matched):
       Number.isSafeInteger(matched.size)&&matched.size>=0?matched.size:null):null});
    }
    if(page.nextOffset===null){
     if(!Number.isSafeInteger(page.total)||offset+page.items.length<page.total)incomplete=true;
     offsets.set(k,null);
    }else if(page.nextOffset===offset+PAGE_SIZE)offsets.set(k,page.nextOffset);
    else{offsets.set(k,null);incomplete=true;}
   }
  }catch{if(active(rev))incomplete=true;}
  try{
   for(const source of quvenSources().filter(s=>offsets.get(key(s))!==null).slice(0,MAX_LIBRARIES_PER_PASS)){
    const k=key(source),page=offsets.get(k)??1;
    try{const data=await read('/api/quven/items/'+encodeURIComponent(source.id)+'/'+type+'/'+page);
     if(!active(rev))return;
     if(!validQuvenPage(data,page,type))throw Error(tr('media-retention.display.inconsistentQuvenInventory',"Inventaire Quven incohérent"));
     for(const entry of quvenRows(data,type,source.title,quvenHistory)){const id='quven:'+entry.id;if(!seen.has(id)){seen.add(id);items.push(entry);}}
     offsets.set(k,page*100>=data.totalCount?null:page+1);
    }catch(error){if(active(rev)){incomplete=true;failure=error.message;}}
   }
  }finally{if(rev===generation){busy=false;if(active(rev)){draw();if(failure)status.textContent=failure;}}}
 }
 async function load(){
  if(loaded||busy||!isAuthenticated()||location.hash!=='#doctor')return;
  loaded=true;const rev=generation;status.textContent=tr("retention.loadingLibraries","Chargement des bibliothèques…");
  const data=await Promise.allSettled([read('/api/plex/overview'),read('/api/quven/libraries'),
   read('/api/sonarr/series'),read('/api/plex/history/0'),read('/api/radarr/movies'),read('/api/quven/history/0')]);
  if(!active(rev))return;
  const plex=data[0].status==='fulfilled'?data[0].value:null;
  const quven=data[1].status==='fulfilled'?data[1].value:null;
  const sonarrResponse=data[2].status==='fulfilled'?data[2].value:null;
  sonarr=Array.isArray(sonarrResponse?.series)?sonarrResponse.series:[];
  const historyPage=data[3].status==='fulfilled'?data[3].value:null;
  historyAvailable=Array.isArray(historyPage?.items);
  history=historyAvailable?historyPage.items:[];
  historyOffset=historyPage?.nextOffset===50?50:null;
  movies=data[4].status==='fulfilled'&&Array.isArray(data[4].value?.movies)?data[4].value.movies:[];
  quvenHistory=data[5].status==='fulfilled'&&Array.isArray(data[5].value?.items)?data[5].value:null;
  sources=[];
  for(const source of Array.isArray(plex?.libraries)?plex.libraries:[]){
   if(!validId(source.id)||!['show','movie'].includes(source.type))continue;
   sources.push({source:'plex',id:validId(source.id),type:source.type,
    title:text(source.title)||'Bibliothèque Plex'});
  }
  for(const source of Array.isArray(quven?.items)?quven.items:[]){
   if(typeof source.id!=='string'||!source.id||source.id.length>200)continue;
   const kind=String(source.kind||'').toLowerCase();
   const category=/show|series|tv/.test(kind)?'show':/movie|film/.test(kind)?'movie':'unknown';
   sources.push({source:'quven',id:source.id,type:category,title:text(source.name)||'Bibliothèque Quven'});
  }
  drawChips();await scan();
 }
 function clear(){
  generation++;loaded=false;busy=false;type='show';library='all';sources=[];sonarr=[];quvenHistory=null;artworkCache.clear();history=[];historyAvailable=false;historyOffset=0;historyBusy=false;movies=[];resetRecords();
  chips.replaceChildren();list.replaceChildren();more.hidden=true;
  status.textContent=tr('doctor.loading',"Chargement à l’ouverture de Media Doctor.");summary.textContent='';el('doctor-audit-quven-summary').textContent='';
  next.disabled=true;el('doctor-audit-inactive-months').value='6';
  for(const [kind,button] of Object.entries(buttons)){
   button.setAttribute('aria-pressed',String(kind==='show'));
  }
  for(const [i,id] of fields.entries())el(id).value=i===3?'size':i===0?'all':'0';
 }
 for(const [kind,button] of Object.entries(buttons))button.addEventListener('click',()=>{
  if(busy||type===kind)return;
  type=kind;library='all';resetRecords();drawChips();void scan();
 });
 el('doctor-audit-inactive-months').addEventListener('change',()=>{expanded=false;draw();});
 for(const id of fields)el(id).addEventListener('change',()=>{expanded=false;draw();});
 more.addEventListener('click',()=>{expanded=!expanded;draw();});
 next.addEventListener('click',()=>void scan());
 historyNext.addEventListener('click',async()=>{
  if(historyBusy||!isAuthenticated()||((historyOffset===null||!historyAvailable)&&quvenHistoryNext(quvenHistory)===null))return;
  const rev=generation;historyBusy=true;historyNext.disabled=true;
  let failure=false;
  try{
   for(let i=0;i<5&&historyOffset!==null;i++){
    const offset=historyOffset,page=await read('/api/plex/history/'+offset);
    if(!active(rev))return;
    if(page.offset!==offset||!Array.isArray(page.items)||page.items.length>50)throw Error('Historique invalide');
    const ids=new Set(history.map(e=>e.historyId).filter(Boolean));
    for(const entry of page.items){
     if(entry.historyId&&ids.has(entry.historyId))continue;
     if(entry.historyId)ids.add(entry.historyId);
     history.push(entry);
    }
    historyOffset=page.nextOffset===offset+50?page.nextOffset:null;
   }
  }catch{failure=true;}
  try{for(let i=0;i<5&&active(rev)&&quvenHistoryNext(quvenHistory)!==null;i++){const offset=quvenHistoryNext(quvenHistory),page=await read('/api/quven/history/'+offset);if(!active(rev))return;quvenHistory=extendQuvenHistory(quvenHistory,page);}}catch{failure=true;}
  finally{if(rev===generation){historyBusy=false;if(active(rev)){draw();if(failure)status.textContent=tr('interface.feedback.partialHistory',"Historique partiel : chargement interrompu.");}}}
 });
 return {clear,load};
}
