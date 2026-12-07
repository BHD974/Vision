import { apiFetch } from '../api.js';
import { safePoster } from './dom.js';

const PAGE_SIZE=25;
const labels={radarr:'Radarr',sonarr:'Sonarr',rdt:'RDT-Client',prowlarr:'Prowlarr'};
const availability={ok:'Disponible',partial:'Données partielles',unconfigured:'Non configuré',unavailable:'Indisponible'};
const states={queued:'En file',processing:'Traitement',waiting_for_files:'Attente des fichiers',downloading:'Téléchargement',finished:'Terminé',uploading:'Envoi',error:'Erreur',unknown:'Inconnu',completed:'Terminé',paused:'En pause',warning:'Avertissement',importPending:'Import en attente',importBlocked:'Import bloqué',importing:'Import en cours',downloadFolderImported:'Import confirmé',grabbed:'Release récupérée'};
const list=value=>Array.isArray(value)?value:[];
const finite=value=>typeof value==='number'&&Number.isFinite(value)&&value>=0;
const stateLabel=value=>states[value]||value||'Inconnu';
export function queueProgress(item){
 return finite(item.size)&&item.size>0&&finite(item.sizeleft)&&item.sizeleft<=item.size?100*(item.size-item.sizeleft)/item.size:null;
}
function bytes(value){
 if(!finite(value))return '—';
 const units=['o','Kio','Mio','Gio','Tio'];let index=0;
 while(value>=1024&&index<units.length-1){value/=1024;index++;}
 return new Intl.NumberFormat('fr-FR',{maximumFractionDigits:1}).format(value)+' '+units[index];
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
export function downloadRows(data,view){
 if(view==='history')return list(data.history).flatMap(group=>list(group.items).map(item=>({source:group.source,mediaId:group.source==='radarr'?item.movieId:item.seriesId,title:item.sourceTitle||'Titre indisponible',detail:item.importConfirmed===true?'Import confirmé':stateLabel(item.eventType),date:item.date,progress:null})));
 const correlations=list(data.correlations);
 const matched=new Map();
 for(const link of correlations){
  if(link.state==='matched'&&link.torrentId)matched.set(link.source+':'+link.queueId,link.torrentId);
 }
 const groups=new Map();
 const rows=[];
 for(const source of ['radarr','sonarr']){
  for(const item of list(data[source]?.items)){
   const row={source,episodeId:item.episodeId,rawState:[item.status,item.trackedDownloadState,item.trackedDownloadStatus].join(' '),mediaId:source==='radarr'?item.movieId:item.seriesId,title:item.title||'Titre indisponible',detail:[stateLabel(item.status),item.trackedDownloadState?stateLabel(item.trackedDownloadState):null,item.trackedDownloadStatus?stateLabel(item.trackedDownloadStatus):null].filter(Boolean).join(' · '),queueState:item.status,progress:queueProgress(item),size:item.size,eta:item.timeleft};
   const key=matched.get(source+':'+item.id);
   if(key){if(!groups.has(key))groups.set(key,[]);groups.get(key).push(row);}
   else rows.push(row);
  }
 }
 const historical=new Map();
 for(const link of list(data.historyCorrelations)){
  if(link.state!=='matched'||!link.torrentId)continue;
  const event=list(list(data.history).find(x=>x.source===link.source)?.items).find(x=>x.id===link.queueId);
  if(!event)continue;
  const mediaId=link.source==='radarr'?event.movieId:event.seriesId;
  if(!Number.isSafeInteger(mediaId)||mediaId<=0)continue;
  if(!historical.has(link.torrentId))historical.set(link.torrentId,[]);
  historical.get(link.torrentId).push({source:link.source,mediaId});
 }
 for(const item of list(data.rdt?.items)){
  const linked=groups.get(item.torrentId)||[];
  groups.delete(item.torrentId);
  rows.push({source:'rdt',transferState:item.state,title:item.title||'Titre indisponible',detail:stateLabel(item.state)+(item.completed?' · transfert local terminé':' · fin locale non confirmée')+(item.manualImportOnly?' · special — import manuel uniquement':''),progress:item.completed===true?100:finite(item.providerProgressPercent)&&item.providerProgressPercent<=100?item.providerProgressPercent:null,localCompleted:item.completed===true,providerProgress:finite(item.providerProgressPercent)&&item.providerProgressPercent<=100?item.providerProgressPercent:null,size:item.sizeBytes,speed:item.providerSpeedBytesPerSecond,category:item.category,posterAssociations:[...(historical.get(item.torrentId)||[]),...list(data.posterAssociations).filter(x=>x.torrentId===item.torrentId).map(x=>({source:x.source,mediaId:x.mediaId}))],linked});
 }
 for(const linked of groups.values())rows.push(...linked);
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
 return {...counts,providerSpeed:knownSpeed?providerSpeed:null,partial:['radarr','sonarr'].some(x=>!['ok','unconfigured'].includes(data[x]?.availability))||!['ok','unconfigured'].includes(data.rdt?.state)};
}
export function createDownloads(isAuthenticated,readCatalog=()=>({})){
 const el=id=>document.getElementById('downloads-'+id);
 let data=null,page=0,generation=0,busy=false;
 const node=(tag,text)=>{const element=document.createElement(tag);element.textContent=text;return element;};
 function render(){
  el('items').replaceChildren();el('sources').replaceChildren();
  if(!data||!isAuthenticated()){el('page').textContent='';el('prev').disabled=true;el('next').disabled=true;return;}
  const view=el('view').value,source=el('source').value,query=el('search').value.trim().toLocaleLowerCase('fr');
  const sources=view==='history'?list(data.history):['radarr','sonarr','rdt'].map(key=>({source:key,availability:data[key]?.availability||data[key]?.state}));
  for(const item of sources)el('sources').append(node('span',(labels[item.source]||item.source)+' : '+(availability[item.availability]||'Inconnu')));
  const rows=downloadRows(data,view).filter(row=>(source==='all'||row.source===source||row.linked?.some(x=>x.source===source))&&[row.title,row.detail,row.category,...(row.linked||[]).map(x=>x.title+' '+x.detail)].join(' ').toLocaleLowerCase('fr').includes(query));
  const pages=Math.max(1,Math.ceil(rows.length/PAGE_SIZE));page=Math.min(page,pages-1);
  for(const row of rows.slice(page*PAGE_SIZE,(page+1)*PAGE_SIZE)){
   const card=node('article','');card.className='download-row';
   const catalog=readCatalog();
   const posters=[downloadPoster(row,catalog)].filter(Boolean);
   const fallback=()=>{const placeholder=node('span','▧');placeholder.className='download-poster download-poster-fallback';placeholder.title='Affiche indisponible : association ou image absente';placeholder.setAttribute('aria-label','Affiche indisponible');return placeholder;};
   if(posters.length===1){const img=document.createElement('img');img.className='download-poster';img.src=posters[0];img.alt='Affiche associée';img.loading='lazy';img.referrerPolicy='no-referrer';img.addEventListener('error',()=>img.replaceWith(fallback()),{once:true});card.append(img);}
   if(posters.length!==1)card.append(fallback());
   card.append(node('strong',row.title),node('small',(labels[row.source]||row.source)+' · '+row.detail));
   if(row.category)card.append(node('small','Catégorie : '+row.category));
   if(row.date){const date=new Date(row.date);if(Number.isFinite(date.getTime()))card.append(node('small',date.toLocaleString('fr-FR')));}
   if(row.progress!==null){const progress=document.createElement('progress');progress.max=100;progress.value=row.progress;progress.setAttribute('aria-label',row.localCompleted?'Transfert local terminé':row.source==='rdt'?'Progression fournisseur':'Progression de la file');card.append(progress,node('small',row.progress.toLocaleString('fr-FR',{maximumFractionDigits:1})+' %'+(row.localCompleted?' transfert local':row.source==='rdt'?' fournisseur':'')));}
   if(finite(row.size))card.append(node('small','Taille : '+bytes(row.size)));
   if(finite(row.speed))card.append(node('small','Débit fournisseur : '+bytes(row.speed)+'/s'));
   if(row.eta)card.append(node('small','Temps restant annoncé : '+row.eta));
   if(row.localCompleted&&row.providerProgress!==null)card.append(node('small','Progression fournisseur : '+row.providerProgress+' %'));
   if(row.linked?.length){
    const details=node('details','');
    const episodes=new Set(row.linked.filter(x=>x.source==='sonarr'&&Number.isSafeInteger(x.episodeId)&&x.episodeId>0).map(x=>x.episodeId));
    details.append(node('summary',row.linked.length+' associations ARR'+(episodes.size?' · '+episodes.size+' épisodes':'')));
    for(const linked of row.linked)details.append(node('small',labels[linked.source]+' · '+linked.title+' · '+linked.detail));
    if(row.linked.some(x=>/importBlocked|importPending|warning|error/i.test(x.rawState)))details.open=true;
    card.append(details);
   }
   el('items').append(card);
  }
  if(!rows.length)el('items').append(node('p','Aucun élément correspondant dans les données disponibles.'));
  el('page').textContent=(page+1)+' / '+pages+' · '+rows.length+' éléments';el('prev').disabled=page===0;el('next').disabled=page>=pages-1;
 }
 async function load(){
  if(!isAuthenticated()||busy)return;
  const request=++generation;busy=true;el('refresh').disabled=true;el('status').textContent='Chargement…';
  try{
   const response=await apiFetch('/api/downloads/center',{cache:'no-store'});
   if(!response.ok)throw Error('Unavailable');
   const snapshot=await response.json();
   if(request!==generation||!isAuthenticated())return;
   data=snapshot;
   el('status').textContent='Données actualisées. Historique limité aux 50 événements récents par service.';render();
  }catch{
   if(request!==generation||!isAuthenticated())return;
   data=null;el('status').textContent='Centre de téléchargements indisponible.';render();
  }finally{if(request===generation){busy=false;el('refresh').disabled=false;}}
 }
 function clearDownloads(){generation++;busy=false;data=null;page=0;el('search').value='';el('status').textContent='En attente de chargement.';el('refresh').disabled=false;render();}
 function loadDownloadsIfVisible(){if(location.hash==='#downloads')load();}
 window.addEventListener('hashchange',loadDownloadsIfVisible);
 el('refresh').addEventListener('click',load);
 for(const id of ['source','view','search'])el(id).addEventListener(id==='search'?'input':'change',()=>{page=0;render();});
 el('prev').addEventListener('click',()=>{page=Math.max(0,page-1);render();});
 el('next').addEventListener('click',()=>{page++;render();});
 render();
 return {clearDownloads,loadDownloadsIfVisible,renderDownloads:render};
}
