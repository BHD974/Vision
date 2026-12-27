import { mountPreferences } from './seerr-prefs.js';
import {translate as tr} from './i18n.js';
import { readApiJson } from '../api.js';

export function seasonOptions(rows){
 const counts=new Map();
 for(const row of Array.isArray(rows)?rows:[]){
  const n=row?.seasonNumber;
  if(Number.isSafeInteger(n)&&n>0)counts.set(n,(counts.get(n)||0)+1);
 }
 return [...counts.keys()].filter(n=>counts.get(n)===1).sort((a,b)=>a-b);
}

export function selectedSeasons(options,full,selected){
 if(full)return selected.length?null:{};
 if(!selected.length||selected.length>100||new Set(selected).size!==selected.length)return null;
 return selected.every(n=>options.includes(n))?{seasons:[...selected].sort((a,b)=>a-b)}:null;
}

export function createSeerr(isAuthenticated, setDashboardService, onSubmitted = () => {}) {
 const el = id => document.getElementById(id);
 let generation = 0, requestRevision = 0, searchRevision = 0, settingsRevision = 0, recentRevision = 0;
 let nextPage = 1, hasMore = false, pending = null, requestBusy = false;
 const current = g => isAuthenticated() && generation === g;
 const mediaReads = new Map();
 function readMedia(type,id) {
  const key=type+':'+id;
  if(mediaReads.has(key))return mediaReads.get(key);
  const promise=read('/api/seerr/media/'+type+'/'+id).finally(()=>{
   if(mediaReads.get(key)===promise)mediaReads.delete(key);
  });
  mediaReads.set(key,promise);
  return promise;
 }
 const read = (path, options = {}) => readApiJson(path, options, () => tr('seerr.message.seerrUnavailable','Service Seerr indisponible'));
 const post = (path, body) => read(path, {
  method:'POST', headers:{'Content-Type':'application/json'}, body:JSON.stringify(body)
 });
 function seasonPicker(options){
  const box=el('seerr-confirm-seasons');
  if(!box)return null;
  box.replaceChildren();box.hidden=!options.length;
  if(!options.length)return null;
  const legend=document.createElement('legend');
  legend.textContent=tr('seerr.seasons.choice','Choisissez les saisons à demander');
  box.append(legend);
  function option(label){
   const line=document.createElement('label'),input=document.createElement('input');
   input.type='checkbox';line.append(input,document.createTextNode(label));box.append(line);
   return input;
  }
  const full=option(tr('discovery.dynamic.tvFull','Série complète'));
  const checks=options.map(number=>option(tr('library.sonarr.seasonNumber','Saison {number}',{number})));
  full.addEventListener('change',()=>{if(full.checked)for(const check of checks)check.checked=false;});
  for(const check of checks)check.addEventListener('change',()=>{if(check.checked)full.checked=false;});
  return ()=>selectedSeasons(options,full.checked,options.filter((_,i)=>checks[i].checked));
 }
 const clearPreferences = mountPreferences(el('seerr-feedback'),post,isAuthenticated);
 function clearSeerrPrivateData() {
  clearPreferences();
  seasonPicker([]);
  mediaReads.clear();
  generation++; requestRevision++; searchRevision++; settingsRevision++; recentRevision++;
  pending = null; requestBusy = false; nextPage = 1; hasMore = false;
  el("seerr-confirm-destination").replaceChildren();
  for (const id of ['seerr-url','seerr-api','seerr-query']) el(id).value = '';
  for (const id of ['seerr-feedback','seerr-search-status','seerr-requests-status','seerr-confirm-status','seerr-recent-status']) el(id).textContent = '';
  for (const id of ['seerr-search-results','seerr-request-list','seerr-recent-list']) el(id).replaceChildren();
  for (const id of ['seerr-test','seerr-save','seerr-search-button','seerr-confirm-submit']) el(id).disabled = false;
  el('seerr-requests-more').hidden = true;
  el('seerr-confirm-media').textContent = '';
  el('seerr-confirm-account').textContent = '';
  if (el('seerr-confirm-dialog').open) el('seerr-confirm-dialog').close();
 }
 async function loadSeerrSettingsStatus() {
  if (!isAuthenticated() || el('seerr-save').disabled) return;
  const g = generation, revision = ++settingsRevision;
  try {
   const data = await read('/api/settings/seerr');
   if (!current(g) || revision !== settingsRevision) return;
   el('seerr-url').value = data.url || '';
   el('seerr-feedback').textContent = data.configured
    ? tr('seerr.message.seerrConfiguredApiKeyStoredOnTheServer','Seerr configuré. Clé API enregistrée côté serveur.') : tr('integration.unconfigured.seerr','Seerr non configuré.');
   setDashboardService('seerr',data.configured?'Configuré':'Non configuré');
  } catch (error) {
   if (current(g) && revision === settingsRevision) el('seerr-feedback').textContent = error.message;
  }
 }
 async function saveSettings(save) {
  if (!isAuthenticated() || el('seerr-save').disabled || requestBusy || el('seerr-confirm-dialog').open) return;
  const url = el('seerr-url').value.trim(), api_key = el('seerr-api').value.trim();
  if (!url || !api_key) { el('seerr-feedback').textContent = tr('interface.feedback.addressKey',"Renseigne une adresse et une clé API."); return; }
  const g = generation, revision = ++settingsRevision;
  el('seerr-api').value = '';
  el('seerr-test').disabled = true; el('seerr-save').disabled = true;
  el('seerr-feedback').textContent = tr('interface.feedback.checkingSeerr',"Vérification Seerr en cours…");
  try {
   const data = await post('/api/settings/seerr'+(save?'':'/test'),{url,api_key});
   if (!current(g) || revision !== settingsRevision) return;
   el('seerr-feedback').textContent = data.saved?tr('seerr.message.seerrSettingsSavedAndEncrypted','Seerr enregistré et chiffré.'):tr('seerr.message.connectedToSeerr','Connexion Seerr réussie.');
   if (data.saved) { setDashboardService('seerr','Configuré'); invalidateRequests(); }
  } catch (error) {
   if (current(g) && revision === settingsRevision) el('seerr-feedback').textContent = error.message;
  } finally {
   if (current(g) && revision === settingsRevision) {
    el('seerr-test').disabled = false; el('seerr-save').disabled = false;
   }
  }
 }
 function invalidateRequests() {
  mediaReads.clear();
  requestRevision++; searchRevision++; recentRevision++; nextPage=1; hasMore=false; pending=null;
  el("seerr-confirm-destination").replaceChildren();
  el('seerr-search-button').disabled=false;
  el('seerr-request-list').replaceChildren(); el('seerr-search-results').replaceChildren();
  el('seerr-recent-list').replaceChildren();el('seerr-recent-status').textContent='';
  el('seerr-requests-more').hidden=true;
  if(el('seerr-confirm-dialog').open)el('seerr-confirm-dialog').close();
 }
 const text = (tag,value,className) => {
  const node = document.createElement(tag);
  node.textContent = String(value ?? '');
  if (className) node.className=className;
  return node;
 };
 function requestStatusLabel(value) {
  return ({1:'En attente',2:'Approuvée',3:'Refusée'})[value] || tr('seerr.message.unknownRequestStatus','Statut de demande inconnu');
 }
 function statusLabel(value) {
  return ({1:'Inconnu',2:'En attente',3:tr('seerr.message.processing','En traitement'),4:tr('seerr.message.partiallyAvailable','Partiellement disponible'),5:'Disponible'})[value] || 'État inconnu';
 }
 function poster(path) {
  if (typeof path !== 'string' || !/^\/[A-Za-z0-9._-]+$/.test(path)) return null;
  const img=document.createElement('img');
  img.src='https://image.tmdb.org/t/p/w185'+path;
  img.alt='Affiche';img.loading='lazy';
  img.referrerPolicy='no-referrer';
  return img;
 }
 async function search(event) {
  event.preventDefault();
  if (!isAuthenticated() || requestBusy || el('seerr-confirm-dialog').open) return;
  const query=el('seerr-query').value.trim(); if (!query) return;
  const g=generation, revision=++searchRevision;
  el('seerr-search-button').disabled=true;
  el('seerr-search-status').textContent=tr("library.feedback.searchingSeerr","Recherche Seerr…");
  el('seerr-search-results').replaceChildren();
  try {
   const data=await read('/api/seerr/search?query='+encodeURIComponent(query));
   if (!current(g)||revision!==searchRevision)return;
   for (const item of data.results||[]) {
    if(!['movie','tv'].includes(item.mediaType)||!Number.isSafeInteger(item.id)||item.id<=0)continue;
    const card=text('article','','seerr-result');
    const img=poster(item.posterPath); if(img)card.append(img);else card.append(text('div','Affiche indisponible','seerr-poster-placeholder'));
    const copy=text('div','','seerr-result-copy');
    copy.append(text('h4',item.title||'Sans titre'));
    const kind=item.mediaType==='tv'?'Série entière':'Film';
    copy.append(text('p',kind+(item.date?' · '+item.date.slice(0,4):'')));
    const state=item.status == null?tr('seerr.message.noRequestFoundVerify','Non demandé (à vérifier)'):statusLabel(item.status);
    copy.append(text('p',state));
    card.append(text('span',item.mediaType==='tv'?'SÉRIE':'FILM','seerr-kind'));
    const button=text('button','Demander');button.type='button';
    button.disabled=[2,3,4,5].includes(item.status);
    button.addEventListener('click',()=>preview(item));
    copy.append(button);card.append(copy);el('seerr-search-results').append(card);
   }
   el('seerr-search-status').textContent=(data.results||[]).length+tr('seerr.message.resultsShown',' résultat(s) affiché(s).');
  } catch (error) {
   if(current(g)&&revision===searchRevision)el('seerr-search-status').textContent=error.message;
  } finally {if(current(g)&&revision===searchRevision)el('seerr-search-button').disabled=false;}
 }
 async function preview(item, feedback=el('seerr-search-status'), stillCurrent=()=>true, approvalId=null) {
  if(!isAuthenticated())return false;
  if(requestBusy||el('seerr-save').disabled||el('seerr-confirm-dialog').open){
   feedback.textContent=tr('interface.feedback.busySeerr',"Une vérification Seerr est déjà en cours ou la configuration est momentanément indisponible.");
   return;
  }
  const g=generation, revision=searchRevision;
  requestBusy=true; pending=null;
  feedback.textContent=tr("library.feedback.checkingSuggestion","Vérification Seerr de la suggestion…");
  try {
   const intent={mediaType:item.mediaType,mediaId:item.id,is4k:false};
   if(approvalId&&item.mediaType==='tv')intent.seasons=[...item.seasons];
   const data=await post('/api/seerr/request/validate',intent);
   if(intent.seasons&&JSON.stringify(data.requestPreview?.seasons)!==JSON.stringify(intent.seasons))throw Error(tr('approvals.i18n.notExecutable','Cette proposition ne peut pas être exécutée.'));
   if(!current(g)||revision!==searchRevision||!stillCurrent())return false;
   if(data.valid!==true||data.availabilityVerified!==true||data.accountId<=0||data.mediaId!==item.id||data.mediaType!==item.mediaType)throw Error(tr('seerr.message.seerrConfirmationUnavailable','Confirmation Seerr indisponible.'));
   const destinations=await read('/api/seerr/destinations?mediaType='+encodeURIComponent(item.mediaType)+'&is4k=false');
   if(!current(g)||revision!==searchRevision||!stillCurrent())return false;
   const select=el('seerr-confirm-destination');select.replaceChildren();
   for(const destination of destinations.destinations||[]){
    if(!Number.isSafeInteger(destination.serverId)||destination.serverId<0||typeof destination.rootFolder!=='string')continue;
    const option=document.createElement('option');
    option.value=String((destinations.destinations||[]).indexOf(destination));
    option.textContent=(destination.serverName||'Serveur')+' · '+destination.rootFolder;
    select.append(option);
   }
   if(!select.options.length)throw Error(tr('seerr.message.noRadarrSonarrDestinationAvailableInSeerr','Aucune destination Radarr/Sonarr disponible dans Seerr.'));
   const choices=destinations.destinations||[];
   const animeIndex=item.discoveryCategory==='anime'?choices.findIndex(d=>d.isAnimeDefault===true):-1;
   const index=animeIndex>=0?animeIndex:choices.findIndex(d=>d.isDefault===true);
   if(index>=0&&Array.from(select.options).some(option=>option.value===String(index)))select.value=String(index);
   const options=item.mediaType==='tv'&&!approvalId?seasonOptions(data.seasonOptions):[];
   const picker=seasonPicker(options);
   const pick=intent.seasons?()=>({seasons:[...intent.seasons]}):picker;
   if(options.length&&!pick)throw Error(tr('seerr.seasons.choice','Choisissez les saisons à demander'));
   pending={intent,pick,accountId:data.accountId,destinations:destinations.destinations,approvalId,stillCurrent};
   el('seerr-confirm-media').textContent=(item.title||'Média')+' · '+(pick?tr('storage.runtime.series','Série'):item.mediaType==='tv'?tr("discovery.dynamic.tvFull","Série complète"):'Film')+(item.overview?' — '+item.overview:'');
   if(intent.seasons)el('seerr-confirm-media').textContent+=' · '+intent.seasons.map(number=>tr('library.sonarr.seasonNumber','Saison {number}',{number})).join(', ');
   el('seerr-confirm-account').textContent=tr("seerr.display.account","Demande effectuée via le compte Seerr : {account}",{account:data.accountDisplayName||'#'+data.accountId});
   el('seerr-confirm-status').textContent=tr("seerr.display.checked","Disponibilité vérifiée : aucune demande existante détectée pour ce format. Aucun envoi sans confirmation.");
   el('seerr-confirm-dialog').showModal();
   feedback.textContent=tr("seerr.display.confirmRequired","Suggestion vérifiée. Aucune demande envoyée : confirmation explicite requise.");
   return true;
  } catch (error) {
   if(current(g)&&stillCurrent())feedback.textContent=error.message;
   return false;
  } finally {if(current(g))requestBusy=false;}
 }
 async function submitRequest() {
  if(!isAuthenticated()||requestBusy||!pending||!el('seerr-confirm-dialog').open||el('seerr-save').disabled)return;
  if (!pending.stillCurrent()) { pending=null; el('seerr-confirm-dialog').close(); return; }
  const selection=el('seerr-confirm-destination');
  const destination=pending.destinations?.[Number(selection.value)];
  if(!selection.value||!destination||!Number.isSafeInteger(destination.serverId)||destination.serverId<0||typeof destination.rootFolder!=='string'){
   el('seerr-confirm-status').textContent=tr("library.feedback.validDestination","Choisis une destination valide avant confirmation.");
   return;
  }
  requestBusy=true;
  const fields=pending.pick?pending.pick():{};
  if(!fields){
   requestBusy=false;
   el('seerr-confirm-status').textContent=tr('seerr.seasons.required','Sélectionnez 1 à 100 saisons ou la série complète.');
   return;
  }
  const g=generation, chosen=pending; pending=null;
  chosen.intent={...chosen.intent,...fields};
  el('seerr-confirm-submit').disabled=true;
  el('seerr-confirm-status').textContent=tr("library.feedback.sendingRequest","Envoi de la demande…");
  try {
   if(chosen.intent.seasons){
    const proposal={...chosen.intent,serverId:destination.serverId,rootFolder:destination.rootFolder};
    const check=await post('/api/seerr/request/validate',proposal);
    if(!current(g)||!chosen.stillCurrent()||!el('seerr-confirm-dialog').open)return;
    const same=JSON.stringify(check.requestPreview?.seasons)===JSON.stringify(chosen.intent.seasons);
    if(!same||check.accountId!==chosen.accountId||check.mediaId!==chosen.intent.mediaId||
       check.mediaType!=='tv'||check.valid!==true||check.availabilityVerified!==true||
       selection.value!==String(chosen.destinations.indexOf(destination))||
       JSON.stringify(chosen.pick()?.seasons)!==JSON.stringify(chosen.intent.seasons)){
     throw Error(tr('seerr.message.seerrConfirmationUnavailable','Confirmation Seerr indisponible.'));
    }
   }
   if(chosen.approvalId){
    const check=await read('/api/approvals/'+encodeURIComponent(chosen.approvalId)+'/preflight-seerr');
    if(!current(g)||!chosen.stillCurrent())return;
    const target=check.target;
    if(check.proposalId!==chosen.approvalId||check.readyForHumanConfirmation!==true||
       check.humanSessionRequired!==true||check.gatewayExecutionAllowed!==false||
       check.reviewPhase!=='approved_not_executed'||!target||
       JSON.stringify(check.seasons??null)!==JSON.stringify(chosen.intent.seasons??null)||
       target.source!=='tmdb'||!Number.isSafeInteger(target.externalId)||
       target.externalId<=0||target.externalId!==chosen.intent.mediaId||
       (target.mediaType==='series'?'tv':target.mediaType)!==chosen.intent.mediaType){
     throw Error(tr('approvals.i18n.notExecutable','Cette proposition ne peut pas être exécutée.'));
    }
   }
   const data=await post(chosen.approvalId ? '/api/approvals/'+encodeURIComponent(chosen.approvalId)+'/execute-seerr' : '/api/seerr/request',{
    ...chosen.intent,serverId:destination.serverId,rootFolder:destination.rootFolder,confirmation:{accountId:chosen.accountId,accepted:true}
   });
   if(!current(g))return;
   const result=chosen.approvalId ? {submitted:data.execution?.state==='submitted',requestId:data.execution?.requestId} : data;
   if(result.submitted!==true)throw Error(tr('seerr.message.seerrConfirmationUnclear','Confirmation Seerr incertaine.'));
   el('seerr-confirm-dialog').close();
   el('seerr-search-status').textContent=tr('seerr.requestSaved',"Demande enregistrée (#{id}).",{id:result.requestId});
   invalidateRequests();
   void loadSeerrRequests();
   onSubmitted(chosen.intent);
   if(chosen.approvalId) document.dispatchEvent(new Event('vision:approval-executed'));
  } catch (error) {
   if(current(g)){
    el('seerr-confirm-status').textContent=error.message+tr('seerr.message.checkRequestsBeforeRetrying',' Vérifie les demandes avant une nouvelle tentative.');
    if(chosen.approvalId) document.dispatchEvent(new Event('vision:approval-executed'));
   }
  } finally {if(current(g)){requestBusy=false;el('seerr-confirm-submit').disabled=false;}}
 }
 async function loadRecentlyAdded(g,revision) {
  const list=el('seerr-recent-list'), status=el('seerr-recent-status');
  list.replaceChildren();status.textContent=tr("monitoring.loading","Chargement…");
  try {
   const data=await read('/api/seerr/recently-added');
   if(!current(g)||revision!==recentRevision)return;
   for(const item of (data.results||[]).slice(0,12)){
    if(!['movie','tv'].includes(item.mediaType)||!Number.isSafeInteger(item.id)||item.id<=0)continue;
    const card=text('article','','seerr-result');
    card.append(text('div','TMDb '+item.id,'seerr-poster-placeholder'));
    list.append(card);
    try {
     const media=await readMedia(item.mediaType,item.id);
     if(!current(g)||revision!==recentRevision)return;
     if(media.id!==item.id)continue;
     const img=poster(media.posterPath);
     if(img){img.alt=media.title||'Affiche';card.replaceChildren(img);}
     card.append(text('span',item.mediaType==='tv'?'SÉRIE':'FILM','seerr-kind'));
     const copy=text('div','','seerr-result-copy');
     copy.append(text('h4',media.title||'Sans titre'));
     card.append(copy);
    }catch{ /* Keep the explicit identity fallback. */ }
   }
   if(!current(g)||revision!==recentRevision)return;
   status.textContent=list.childElementCount?'':tr('seerr.message.noRecentMedia','Aucun média récent.');
  }catch(error){if(current(g)&&revision===recentRevision)status.textContent=error.message;}
 }
 async function loadSeerrRequests(more=false) {
  if(!isAuthenticated()||(more&&(!hasMore||el('seerr-requests-more').disabled)))return;
  const g=generation, revision=++requestRevision, page=more?nextPage:1;
  if(!more)void loadRecentlyAdded(g,++recentRevision);
  el('seerr-requests-more').disabled=true;
  el('seerr-requests-status').textContent=tr("library.feedback.loadingRequests","Chargement des demandes…");
  try {
   const data=await read('/api/seerr/requests?page='+page);
   if(!current(g)||revision!==requestRevision)return;
   if(!more)el('seerr-request-list').replaceChildren();
   for(const item of data.results||[]) {
    const row=text('div','','seerr-request-row');
    const title=text('span',(item.mediaType==='tv'?'Série':'Film')+' · TMDb '+item.tmdbId);
    const artwork=text('div','Affiche indisponible','seerr-request-artwork');
    const state=text('span',requestStatusLabel(item.status)+(item.is4k?' · 4K':''),'seerr-request-state');
    const availability=item.is4k?item.mediaStatus4k:item.mediaStatus;
    if([3,4,5].includes(availability)){
     state.textContent=statusLabel(availability)+(item.is4k?' · 4K':'');
     state.dataset.availability=String(availability);
    }
    row.append(artwork,title);
    if(['movie','tv'].includes(item.mediaType)&&Number.isSafeInteger(item.tmdbId)&&item.tmdbId>0){
     void readMedia(item.mediaType,item.tmdbId).then(media=>{
      if(current(g)&&title.isConnected&&media.id===item.tmdbId&&media.title){
       title.textContent=media.title+' · '+(item.mediaType==='tv'?'Série':'Film')+(media.date?' · '+media.date.slice(0,4):'');
       const image=poster(media.posterPath);if(image)artwork.replaceChildren(image);
       const availability=item.is4k?media.status4k:media.status;
       if([3,4,5].includes(availability)){
        state.textContent=statusLabel(availability)+(item.is4k?' · 4K':'');
        state.dataset.availability=String(availability);
       }
      }
     }).catch(()=>{ /* Keep the explicit TMDb fallback on lookup failure. */ });
    }
    row.append(state);
    el('seerr-request-list').append(row);
   }
   nextPage=page+1;hasMore=data.hasMore===true;
   el('seerr-requests-more').hidden=!hasMore;
   el('seerr-requests-status').textContent=(data.results||[]).length+tr('seerr.message.requestsLoaded',' demande(s) chargée(s)')+(hasMore?tr('seerr.message.MorePagesAvailable',' · autres pages disponibles'):'');
  }catch(error){if(current(g)&&revision===requestRevision)el('seerr-requests-status').textContent=error.message;}
  finally{if(current(g)&&revision===requestRevision)el('seerr-requests-more').disabled=false;}
 }
 el('seerr-test').addEventListener('click',()=>saveSettings(false));
 el('seerr-save').addEventListener('click',()=>saveSettings(true));
 el('seerr-search-form').addEventListener('submit',search);
 el('seerr-requests-refresh').addEventListener('click',()=>loadSeerrRequests());
 el('seerr-requests-more').addEventListener('click',()=>loadSeerrRequests(true));
 el('seerr-confirm-cancel').addEventListener('click',()=>el('seerr-confirm-dialog').close());
 el('seerr-confirm-dialog').addEventListener('close',()=>{if(!requestBusy)pending=null;});
 el('seerr-confirm-submit').addEventListener('click',submitRequest);
 function previewDiscoveryMedia(item,feedback=el('discovery-media-action-status'),stillCurrent=()=>true){
  if(!['movie','tv'].includes(item?.mediaType)||!Number.isSafeInteger(item?.id)||item.id<=0){
   feedback.textContent=tr("library.feedback.invalidSuggestion","Suggestion invalide : vérification impossible.");
   return;
  }
  return preview(item,feedback,stillCurrent);
 }
 function previewApprovedMedia(item,feedback,stillCurrent) {
  const t=item?.input?.target,seasons=item?.input?.seasons;
  const exact=Array.isArray(seasons)&&seasons.length>0&&seasons.length<=100&&
   seasons.every((n,i)=>Number.isSafeInteger(n)&&n>0&&n<=9999&&(!i||n>seasons[i-1]));
  if((t?.mediaType==='series'?!exact:seasons!=null)||item?.status!=='approved'||item.executionAttemptedAt!=null||item.executionRequestId!=null||
     item.input?.kind!=='seerr_request'||t?.source!=='tmdb'||
     !['movie','series'].includes(t.mediaType)||!Number.isSafeInteger(t.externalId)||
     t.externalId<=0||!Number.isFinite(item.expiresAt)||item.expiresAt<=Date.now()/1000){
   feedback.textContent=tr('approvals.i18n.notExecutable','Cette proposition ne peut pas être exécutée.');
   return false;
  }
  return preview({mediaType:t.mediaType==='series'?'tv':'movie',id:t.externalId,seasons,title:item.input.title+' · TMDb #'+t.externalId},feedback,stillCurrent,item.id);
 }
 return {clearSeerrPrivateData,loadSeerrSettingsStatus,loadSeerrRequests,previewDiscoveryMedia,previewApprovedMedia};
}
