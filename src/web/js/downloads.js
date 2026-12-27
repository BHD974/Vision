import { apiFetch, readApiJson } from '../api.js';
import { safePoster } from './dom.js';
import {translate as tr,currentLocale} from './i18n.js';

const PAGE_SIZE=25;
const labels={radarr:'Radarr',sonarr:'Sonarr',whisparr:'Whisparr',rdt:'RDT-Client',qbittorrent:'qBittorrent',transmission:'Transmission',downloadStation:'Download Station',prowlarr:'Prowlarr'};
const availability={ok:'Disponible',partial:'Données partielles',unconfigured:'Non configuré',unavailable:'Indisponible'};
const availabilityLabel=value=>Object.hasOwn(availability,value)?tr('downloads.availability.'+value,availability[value]):tr('common.unknown','Inconnu');
const states={queued:'En file',processing:'Traitement',waiting_for_files:'Attente des fichiers',downloading:'Téléchargement',finished:'Terminé',uploading:'Envoi',error:'Erreur',unknown:'Inconnu',completed:'Terminé',paused:'En pause',
    warning:'Avertissement',importPending:'Import en attente',importBlocked:'Import bloqué',importing:'Import en cours',downloadFolderImported:'Import confirmé',grabbed:'Release récupérée'};
const list=value=>Array.isArray(value)?value:[];
const finite=value=>typeof value==='number'&&Number.isFinite(value)&&value>=0;
const stateLabel=value=>Object.hasOwn(states,value)?tr('downloads.state.'+value,states[value]):value||tr('common.unknown','Inconnu');
export function queueProgress(item){
 return finite(item.size)&&item.size>0&&finite(item.sizeleft)&&item.sizeleft<=item.size?100*(item.size-item.sizeleft)/item.size:null;
}
function bytes(value){
 if(!finite(value))return '—';
 const units=['o','Kio','Mio','Gio','Tio'];let index=0;
 while(value>=1024&&index<units.length-1){value/=1024;index++;}
 return new Intl.NumberFormat(currentLocale(),{maximumFractionDigits:1}).format(value)+' '+units[index];
}
export function mediaPoster(row,catalog){
 const items=row.source==='radarr'?catalog.libraryMovies:row.source==='sonarr'?catalog.sonarrSeries:null;
 if(!Number.isSafeInteger(row.mediaId)||row.mediaId<=0)return null;
 const matches=list(items).filter(item=>item.id===row.mediaId);
 return matches.length===1?safePoster(matches[0].poster):null;
}
export function downloadPoster(row,catalog){
 const associations=[row,...list(row.linked),...list(row.posterAssociations)].filter(x=>['radarr','sonarr'].includes(x.source)&&Number.isSafeInteger(x.mediaId)&&x.mediaId>0);
 const identities=new Set(associations.map(x=>x.source+':'+x.mediaId));
 return identities.size===1?mediaPoster(associations[0],catalog):null;
}
const torrentHash=value=>typeof value==='string'&&/^(?:[a-f0-9]{40}|[a-f0-9]{64})$/i.test(value)?value.toLowerCase():null;
const qbitState={
 downloading:'downloading',forcedDL:'downloading',metaDL:'processing',forcedMetaDL:'processing',
 uploading:'uploading',forcedUP:'uploading',stalledDL:'waiting_for_files',queuedDL:'queued',
 queuedUP:'queued',pausedDL:'paused',pausedUP:'paused',stoppedDL:'paused',stoppedUP:'paused',
 stalledUP:'finished',error:'error',missingFiles:'error'
};
export function downloadRows(data,view){
 if(view==='history')return list(data.history).flatMap(group=>list(group.items).map(item=>({source:group.source,mediaId:group.source==='radarr'?item.movieId:item.seriesId,title:item.sourceTitle||tr('downloads.unknownTitle','Titre indisponible'),
    detail:item.importConfirmed===true?'Import confirmé':stateLabel(item.eventType),date:item.date,progress:null})));
 const correlations=list(data.correlations);
 const matched=new Map();
 for(const link of correlations){
  if(link.state==='matched'&&link.torrentId)matched.set(link.source+':'+link.queueId,link.torrentId);
 }
 const groups=new Map(),torrentLinks=new Map(),nativeHashes=new Map(),externalHashes=new Set();
 const rdtItems=list(data.rdt?.items);
 const torrentSources=['qbittorrent','transmission'];
 const completeNative=['rdt',...torrentSources].every(source=>data[source]?.state!=='unavailable');
 const torrents=torrentSources.flatMap(source=>list(data[source]?.items).map(item=>({source,item})));
 for(const {item} of torrents){const hash=torrentHash(item.hash);if(hash)externalHashes.add(hash);}
 for(const item of [...rdtItems,...torrents.map(entry=>entry.item)]){
  const hash=torrentHash(item.hash);
  if(hash)nativeHashes.set(hash,(nativeHashes.get(hash)||0)+1);
 }
 const rows=[];
 for(const source of ['radarr','sonarr','whisparr']){
  for(const item of list(data[source]?.items)){
   const row={source,episodeId:item.episodeId,rawState:[item.status,item.trackedDownloadState,item.trackedDownloadStatus].join(' '),mediaId:source==='radarr'?item.movieId:source==='whisparr'?(item.movieId??item.seriesId):item.seriesId,
    title:item.title||tr('downloads.unknownTitle','Titre indisponible'),detail:[stateLabel(item.status),item.trackedDownloadState?stateLabel(item.trackedDownloadState):null,item.trackedDownloadStatus?
    stateLabel(item.trackedDownloadStatus):null].filter(Boolean).join(' · '),queueState:item.status,progress:queueProgress(item),size:item.size,eta:item.timeleft};
   const key=matched.get(source+':'+item.id);
   const hash=torrentHash(item.downloadId);
   if(!completeNative||hash&&nativeHashes.get(hash)>1){rows.push(row);continue;}
   if(key){if(!groups.has(key))groups.set(key,[]);groups.get(key).push(row);}
   else{
    if(hash&&externalHashes.has(hash)&&nativeHashes.get(hash)===1){
     if(!torrentLinks.has(hash))torrentLinks.set(hash,[]);
     torrentLinks.get(hash).push(row);
    }else rows.push(row);
   }
  }
 }
 const historyBySource=new Map();
 for(const group of list(data.history)){
  if(historyBySource.has(group.source))continue;
  const events=new Map();
  for(const event of list(group.items))events.set(event.id,events.has(event.id)?null:event);
  historyBySource.set(group.source,events);
 }
 const historical=new Map();
 for(const link of list(data.historyCorrelations)){
  if(link.state!=='matched'||!link.torrentId)continue;
  const event=historyBySource.get(link.source)?.get(link.queueId);
  if(!event)continue;
  const mediaId=link.source==='radarr'?event.movieId:event.seriesId;
  if(!Number.isSafeInteger(mediaId)||mediaId<=0)continue;
  if(!historical.has(link.torrentId))historical.set(link.torrentId,[]);
  historical.get(link.torrentId).push({source:link.source,mediaId});
 }
 const posterAssociations=new Map();
 for(const association of list(data.posterAssociations)){
  const key=association.torrentId;
  if(typeof key!=='string'||!key.trim())continue;
  if(!posterAssociations.has(key))posterAssociations.set(key,[]);
  posterAssociations.get(key).push({source:association.source,mediaId:association.mediaId});
 }
 for(const item of rdtItems){
  const hash=torrentHash(item.hash);
  const identityAmbiguous=hash!==null&&nativeHashes.get(hash)>1;
  const linked=identityAmbiguous?[]:groups.get(item.torrentId)||[];
  if(!identityAmbiguous)groups.delete(item.torrentId);
  rows.push({source:'rdt',identityAmbiguous,transferState:item.state,title:item.title||tr('downloads.unknownTitle','Titre indisponible'),detail:stateLabel(item.state)+(item.completed?' · '+tr('downloads.localComplete',
    'transfert local terminé'):' · '+tr('downloads.localUnconfirmed','fin locale non confirmée'))+(item.manualImportOnly?' · '+tr('downloads.manualOnly','special — import manuel uniquement'):''),progress:item.completed===true?
    100:finite(item.providerProgressPercent)&&item.providerProgressPercent<=100?item.providerProgressPercent:null,localCompleted:item.completed===true,providerProgress:finite(item.providerProgressPercent)&&item.providerProgressPercent<=100?
    item.providerProgressPercent:null,size:item.sizeBytes,speed:item.providerSpeedBytesPerSecond,category:item.category,posterAssociations:!completeNative||identityAmbiguous?[]:[...(historical.get(item.torrentId)||[]),...(posterAssociations.get(item.torrentId)||[])],linked});
 }
 for(const linked of groups.values())rows.push(...linked);
 for(const {source,item} of torrents){
  const hash=torrentHash(item.hash);
  const transferState=(source==='qbittorrent'?qbitState[item.state]:item.state)||'unknown';
  const progress=finite(item.progress)&&item.progress<=1?100*item.progress:null;
  rows.push({source,identityAmbiguous:hash!==null&&nativeHashes.get(hash)>1,transferState,title:item.name||tr('downloads.unknownTitle','Titre indisponible'),
   detail:transferState==='unknown'?item.state||'Inconnu':stateLabel(transferState),
   progress,localCompleted:progress===100&&transferState!=='error',size:item.size,speed:item.dlspeed,
   uploadSpeed:item.upspeed,ratio:item.ratio,category:item.category,linked:torrentLinks.get(hash)||[]});
 }
 for(const task of list(data.downloadStation?.items)){
  const state={waiting:'queued',paused:'paused',checking:'processing',extracting:'processing',seeding:'uploading'}[task.status]||task.status;
  const metric=value=>typeof value==='string'&&/^\d+$/.test(value)?Number(value):value;
  const size=metric(task.size),transfer=task.additional?.transfer,done=metric(transfer?.size_downloaded);
  const localCompleted=['finished','seeding'].includes(task.status);
  rows.push({source:'downloadStation',transferState:state,
   taskRef:data.downloadStation.state==='ok'?task.taskRef:null,reviewRequired:task.reviewRequired===true,stationStatus:task.status,title:task.title||tr('downloads.unknownTitle','Titre indisponible'),detail:stateLabel(state),
   progress:localCompleted?100:finite(size)&&size>0&&finite(done)&&done<=size?100*done/size:null,
   localCompleted,size,speed:metric(transfer?.speed_download),uploadSpeed:metric(transfer?.speed_upload)});
 }
 return rows;
}
export function downloadSummary(data){
 const rows=downloadRows(data,'active');
 const counts={active:0,waiting:0,finished:0,error:0,imports:0,unknown:0};
 let providerSpeed=0,knownSpeed=0;
 for(const row of rows){
  const state=row.transferState||row.queueState;
  if(state==='error'||state==='failed')counts.error++;
  else if(row.localCompleted)counts.finished++;
  else if(['downloading','uploading','processing'].includes(state))counts.active++;
  else if(['queued','waiting_for_files','paused','delay'].includes(state))counts.waiting++;
  else counts.unknown++;
  if([row,...(row.linked||[])].some(x=>/importBlocked|importPending/.test(x.rawState||'')))counts.imports++;
  if(row.source==='rdt'&&finite(row.speed)){providerSpeed+=row.speed;knownSpeed++;}
 }
 return {...counts,providerSpeed:knownSpeed?providerSpeed:null,partial:rows.some(row=>row.identityAmbiguous)||['radarr','sonarr'].some(x=>!['ok','unconfigured'].includes(data[x]?.availability))||!['ok','unconfigured'].includes(data.whisparr?.availability??'unconfigured')||!['ok',
    'unconfigured'].includes(data.rdt?.state)||!['ok','unconfigured'].includes(data.qbittorrent?.state??'unconfigured')||!['ok','unconfigured'].includes(data.downloadStation?.state??'unconfigured')||!['ok','unconfigured'].includes(data.transmission?.state??'unconfigured')};
}
// Search strings are built only for rows that pass the source filter.
function downloadSearchText(row){
 return [row.title,row.detail,row.category,...(row.linked||[]).map(x=>x.title+' '+x.detail)].join(' ').toLocaleLowerCase('fr');
}
export function stationAction(row){
 if(row.source!=='downloadStation'||typeof row.taskRef!=='string'||!/^[a-f0-9]{64}$/.test(row.taskRef))return null;
 if(row.reviewRequired)return 'review';
 if(row.stationStatus==='paused')return 'resume';
 return ['downloading','waiting'].includes(row.stationStatus)?'pause':null;
}

export async function controlStation(row,valid,ask){
 const action=stationAction(row),taskRef=row.taskRef;
 if(!action||!valid())return null;
 const post=(step,body)=>readApiJson('/api/downloads/station/'+step,{
  method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify(body),signal:AbortSignal.timeout(20000)
 },()=>tr('downloads.station.previewError','Tâche indisponible. Actualisez la liste.'));
 if(action==='review'){
  const prompt=await post('preview',{taskRef,review:true});
  if(!valid()||prompt.taskRef!==taskRef||prompt.title!==row.title||prompt.state!==row.stationStatus||
     !['pause','resume'].includes(prompt.action)||!/^[a-f0-9]{32}$/.test(prompt.reviewToken)||
     !(prompt.expiresAt>Date.now()/1000))return 'previewError';
  const label=prompt.action==='pause'?tr('downloads.station.pause','Mettre en pause'):tr('downloads.station.resume','Reprendre');
  const message=tr('downloads.station.inspect','Après contrôle manuel dans DSM, clôturer « {title} » ({action}, état actuel {state}) sans renvoyer la commande ?',
   {title:prompt.title,action:label,state:prompt.state});
  if(!ask(message)||!valid()||prompt.expiresAt<=Date.now()/1000)return null;
  const result=await post('preview',{taskRef,review:true,close:prompt.reviewToken});
  return result.taskRef===taskRef&&result.closed===true&&result.dispatched===false&&result.verified===false?'closed':'unknown';
 }
 const preview=await post('preview',{taskRef,action});
 if(!valid())return null;
 if(preview.taskRef!==taskRef||preview.action!==action||preview.title!==row.title||preview.state!==row.stationStatus||
    !/^[a-f0-9]{32}$/.test(preview.confirmation)||!(preview.expiresAt>Date.now()/1000))return 'previewError';
 const label=action==='pause'?tr('downloads.station.pause','Mettre en pause'):tr('downloads.station.resume','Reprendre');
 if(!ask(tr('downloads.station.confirm','{action} « {title} » dans Download Station ?',{action:label,title:preview.title})))return null;
 if(!valid()||preview.expiresAt<=Date.now()/1000)return 'previewError';
 try{
  const result=await post('confirm',{taskRef,action,confirmation:preview.confirmation,confirm:true});
  const expected=action==='pause'?['paused']:['downloading','waiting'];
  return result.taskRef===taskRef&&result.verified===true&&result.receiptConfirmed===true&&expected.includes(result.state)?'verified':'unknown';
 }catch{return 'unknown';}
}

export function createDownloads(isAuthenticated,readCatalog=()=>({})){
 const el=id=>document.getElementById('downloads-'+id);
 let data=null,activeRows=[],historyRows=[],searchText=new WeakMap(),page=0,generation=0,busy=false,directBusy=false,directGeneration=0,refreshQueued=false;
 const node=(tag,text)=>{const element=document.createElement(tag);element.textContent=text;return element;};
 let stationBusy=false,stationGeneration=0,stationNotice=null;
 async function changeStation(row){
  if(stationBusy||!isAuthenticated())return;
  const token=++stationGeneration;
  const valid=()=>token===stationGeneration&&isAuthenticated()&&location.hash==='#downloads';
  stationBusy=true;stationNotice=null;render();
  try{
   const result=await controlStation(row,valid,message=>window.confirm(message));
   if(valid()&&result)stationNotice={result,title:row.title};
  }catch{if(valid())stationNotice={result:'previewError',title:row.title};}
  finally{
   if(token===stationGeneration){
    stationBusy=false;render();
    if(stationNotice)void load(true);
   }
  }
 }
 function render(){
  el('items').replaceChildren();el('sources').replaceChildren();
  const directPanel=el('direct-form').closest('[data-vision-module="direct-download"]');
  directPanel.hidden=!isAuthenticated()||!data?.downloadStation||data.downloadStation.state==='unconfigured';
  const destination=el('direct-destination'),selected=destination.value;
  destination.replaceChildren(...list(data?.downloadStation?.destinations).map(path=>{
   const option=node('option',path);option.value=path;return option;
  }));
  if(list(data?.downloadStation?.destinations).includes(selected))destination.value=selected;
  el('direct-submit').disabled=directBusy||!destination.value||!isAuthenticated();
  if(!data||!isAuthenticated()){el('page').textContent='';el('prev').disabled=true;el('next').disabled=true;return;}
  if(stationNotice){
   const messages={
    closed:tr('downloads.station.closed','Incident clôturé manuellement. Aucune commande envoyée.'),
    verified:tr('downloads.station.verified','Nouvel état confirmé.'),
    unknown:tr('downloads.station.unknown','Résultat incertain. Vérifiez Download Station avant de réessayer.'),
    previewError:tr('downloads.station.previewError','Tâche indisponible. Actualisez la liste.')
   };
   const notice=node('p',stationNotice.title+' — '+messages[stationNotice.result]);
   notice.setAttribute('role','status');el('items').append(notice);
  }
  const view=el('view').value;
  const configuredSources=(view==='history'?list(data.history):['radarr','sonarr','whisparr','rdt','qbittorrent','transmission','downloadStation'].map(key=>({source:key,availability:data[key]?.availability||data[key]?.state}))).filter(item=>item.availability&&item.availability!=='unconfigured');
  const sourceSelect=el('source'),previous=sourceSelect.value;
  sourceSelect.replaceChildren(...[['all',tr('downloads.allSources','Toutes')],...configuredSources.map(item=>[item.source,labels[item.source]||item.source])].map(([value,label])=>{const option=node('option',label);option.value=value;return option;}));
  if(Array.from(sourceSelect.options).some(option=>option.value===previous))sourceSelect.value=previous;
  const source=sourceSelect.value,query=el('search').value.trim().toLocaleLowerCase('fr');
  const sources=configuredSources;
  for(const item of sources){
   const state=item.availability==='ok'&&view!=='history'&&activeRows.some(row=>row.source===item.source&&row.identityAmbiguous)?'partial':item.availability;
   el('sources').append(node('span',(labels[item.source]||item.source)+' : '+availabilityLabel(state)));
  }
  const rows=(view==='history'?historyRows:activeRows).filter(row=>(source==='all'||row.source===source||row.linked?.some(x=>x.source===source))&&(!query||searchText.get(row).includes(query)));
  const pages=Math.max(1,Math.ceil(rows.length/PAGE_SIZE));page=Math.min(page,pages-1);
  const catalog=readCatalog();
  for(const row of rows.slice(page*PAGE_SIZE,(page+1)*PAGE_SIZE)){
   const card=node('article','');card.className='download-row';
   const poster=downloadPoster(row,catalog);
   const fallback=()=>{const placeholder=node('span','▧');placeholder.className='download-poster download-poster-fallback';placeholder.title=tr('downloads.posterMissing','Affiche indisponible : association ou image absente');
    placeholder.setAttribute('aria-label',tr('downloads.posterLabel','Affiche indisponible'));return placeholder;};
   if(poster){const img=document.createElement('img');img.className='download-poster';img.src=poster;img.alt=tr('downloads.posterLinked','Affiche associée');img.loading='lazy';img.referrerPolicy='no-referrer';img.addEventListener('error',
    ()=>img.replaceWith(fallback()),{once:true});card.append(img);}
   if(!poster)card.append(fallback());
   card.append(node('strong',row.title),node('small',(labels[row.source]||row.source)+' · '+row.detail));
   if(row.category)card.append(node('small',tr('downloads.category','Catégorie : '+row.category,{value:row.category})));
   if(row.date){const date=new Date(row.date);if(Number.isFinite(date.getTime()))card.append(node('small',date.toLocaleString(currentLocale())));}
   if(row.progress!==null){const progress=document.createElement('progress');progress.max=100;progress.value=row.progress;progress.setAttribute('aria-label',row.localCompleted?tr('downloads.progressLocal',
    'Transfert local terminé'):row.source==='rdt'?tr('downloads.progressProvider','Progression fournisseur'):tr('downloads.progressQueue','Progression de la file'));card.append(progress,node('small',row.progress.toLocaleString(currentLocale(),
    {maximumFractionDigits:1})+' %'+(row.localCompleted?tr('downloads.progressLocalSuffix',' transfert local'):row.source==='rdt'?tr('downloads.progressProviderSuffix',' fournisseur'):'')));}
   if(finite(row.size))card.append(node('small',tr('downloads.size','Taille : '+bytes(row.size),{value:bytes(row.size)})));
   if(finite(row.speed))card.append(node('small',tr(row.source==='rdt'?'downloads.providerSpeed':'downloads.speed',(row.source==='rdt'?'Débit fournisseur : ':'Réception : ')+bytes(row.speed)+'/s',{value:bytes(row.speed)})));
   if(finite(row.uploadSpeed))card.append(node('small',tr('downloads.uploadSpeed','Envoi : '+bytes(row.uploadSpeed)+'/s',{value:bytes(row.uploadSpeed)})));
   if(finite(row.ratio))card.append(node('small',tr('downloads.ratio','Ratio : '+row.ratio.toLocaleString(currentLocale(),{maximumFractionDigits:2}),{value:row.ratio.toLocaleString(currentLocale(),{maximumFractionDigits:2})})));
   if(row.eta)card.append(node('small',tr('downloads.eta','Temps restant annoncé : '+row.eta,{value:row.eta})));
   if(row.localCompleted&&row.providerProgress!==null)card.append(node('small',tr('downloads.providerProgress','Progression fournisseur : '+row.providerProgress+' %',{value:row.providerProgress})));
   if(row.linked?.length){
    const details=node('details','');
    const episodes=new Set(row.linked.filter(x=>x.source==='sonarr'&&Number.isSafeInteger(x.episodeId)&&x.episodeId>0).map(x=>x.episodeId));
    details.append(node('summary',tr('downloads.associations',row.linked.length+' associations ARR',{count:row.linked.length})+(episodes.size?tr('downloads.episodesSuffix',' · '+episodes.size+' épisodes',{count:episodes.size}):'')));
    for(const linked of row.linked)details.append(node('small',labels[linked.source]+' · '+linked.title+' · '+linked.detail));
    if(row.linked.some(x=>/importBlocked|importPending|warning|error/i.test(x.rawState)))details.open=true;
    card.append(details);
   }
   const action=stationAction(row);
   if(action){
    const button=node('button',action==='review'?tr('downloads.station.review','Vérifier l’incident'):action==='pause'?tr('downloads.station.pause','Mettre en pause'):tr('downloads.station.resume','Reprendre'));
    button.type='button';button.disabled=stationBusy;
    button.addEventListener('click',()=>changeStation(row));card.append(button);
   }
   el('items').append(card);
  }
  if(!rows.length)el('items').append(node('p',tr('downloads.empty','Aucun élément correspondant dans les données disponibles.')));
  el('page').textContent=tr('downloads.pagination',(page+1)+' / '+pages+' · '+rows.length+' éléments',{page:page+1,pages,count:rows.length});el('prev').disabled=page===0;el('next').disabled=page>=pages-1;
 }
 async function load(afterMutation=false){
  if(!isAuthenticated()||location.hash!=='#downloads')return;
  if(busy){if(afterMutation===true)refreshQueued=true;return;}
  const request=++generation;busy=true;el('refresh').disabled=true;el('status').textContent=tr('downloads.loading','Chargement…');
  try{
   const response=await apiFetch('/api/downloads/center',{cache:'no-store',signal:AbortSignal.timeout(20000)});
   if(!response.ok)throw Error('Unavailable');
   const snapshot=await response.json();
   if(request!==generation||!isAuthenticated()||location.hash!=='#downloads')return;
   data=snapshot;activeRows=downloadRows(data,'active');historyRows=downloadRows(data,'history');
   searchText=new WeakMap();for(const row of [...activeRows,...historyRows])searchText.set(row,downloadSearchText(row));
   el('status').textContent=tr('downloads.loaded','Données actualisées. Historique limité aux 50 événements récents par service.');render();
  }catch{
   if(request!==generation||!isAuthenticated()||location.hash!=='#downloads')return;
   el('status').textContent=tr('downloads.unavailable','Centre de téléchargements indisponible.')+(data?' · '+tr('downloads.stale','Données précédentes conservées'):'');
   if(!data)render();
  }finally{if(request===generation){busy=false;el('refresh').disabled=false;if(refreshQueued){refreshQueued=false;void load();}}}
 }
 function clearDownloads(){stationGeneration++;stationNotice=null;stationBusy=false;generation++;directGeneration++;refreshQueued=false;busy=false;directBusy=false;el('direct-url').value='';el('direct-feedback').textContent='';
    data=null;activeRows=[];historyRows=[];searchText=new WeakMap();page=0;el('search').value='';el('status').textContent=tr('downloads.waiting','En attente de chargement.');el('refresh').disabled=false;render();}
 function loadDownloadsIfVisible(){if(location.hash==='#downloads')load();else{generation++;busy=false;stationGeneration++;stationBusy=false;stationNotice=null;refreshQueued=false;el('refresh').disabled=false;}}
 document.addEventListener('vision:language',render);
 window.addEventListener('hashchange',loadDownloadsIfVisible);
 el('refresh').addEventListener('click',load);
 el('direct-form').addEventListener('submit',async event=>{
  event.preventDefault();
  if(directBusy||!isAuthenticated())return;
  const destination=el('direct-destination').value;
  if(!destination)return;
  const request=++directGeneration;
  directBusy=true;el('direct-submit').disabled=true;
  const url=el('direct-url').value;
  try{
   const response=await apiFetch('/api/downloads/direct',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({url,destination})});
   const result=await response.json();
   if(request!==directGeneration||!isAuthenticated())return;
   if(!response.ok||result.created!==true)throw Error(result.error||tr('downloads.directRejected','Ajout refusé.'));
   el('direct-url').value='';
   el('direct-feedback').textContent=tr('downloads.directAdded','Lien ajouté à Download Station.');
   void load(true);
  }catch(error){
   if(request===directGeneration&&isAuthenticated())el('direct-feedback').textContent=error.message;
  }finally{if(request===directGeneration){directBusy=false;render();}}
 });
 for(const id of ['source','view','search'])el(id).addEventListener(id==='search'?'input':'change',()=>{page=0;render();});
 el('prev').addEventListener('click',()=>{page=Math.max(0,page-1);render();});
 el('next').addEventListener('click',()=>{page++;render();});
 render();
 return {clearDownloads,loadDownloadsIfVisible,renderDownloads:render};
}
