import { apiFetch } from '../api.js';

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
 async function read(path, options = {}) {
  const response = await apiFetch(path, {credentials:'same-origin',cache:'no-store',...options});
  const data = await response.json().catch(() => ({}));
  if (!response.ok) throw Error(data.error || 'Service Seerr indisponible');
  return data;
 }
 const post = (path, body) => read(path, {
  method:'POST', headers:{'Content-Type':'application/json'}, body:JSON.stringify(body)
 });
 function clearSeerrPrivateData() {
  mediaReads.clear();
  generation++; requestRevision++; searchRevision++; settingsRevision++; recentRevision++;
  pending = null; requestBusy = false; nextPage = 1; hasMore = false;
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
    ? 'Seerr configuré. Clé API enregistrée côté serveur.' : 'Seerr non configuré.';
   setDashboardService('seerr',data.configured?'Configuré':'Non configuré');
  } catch (error) {
   if (current(g) && revision === settingsRevision) el('seerr-feedback').textContent = error.message;
  }
 }
 async function saveSettings(save) {
  if (!isAuthenticated() || el('seerr-save').disabled || requestBusy || el('seerr-confirm-dialog').open) return;
  const url = el('seerr-url').value.trim(), api_key = el('seerr-api').value.trim();
  if (!url || !api_key) { el('seerr-feedback').textContent = 'Renseigne une adresse et une clé API.'; return; }
  const g = generation, revision = ++settingsRevision;
  el('seerr-api').value = '';
  el('seerr-test').disabled = true; el('seerr-save').disabled = true;
  el('seerr-feedback').textContent = 'Vérification Seerr en cours…';
  try {
   const data = await post('/api/settings/seerr'+(save?'':'/test'),{url,api_key});
   if (!current(g) || revision !== settingsRevision) return;
   el('seerr-feedback').textContent = data.saved?'Seerr enregistré et chiffré.':'Connexion Seerr réussie.';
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
  return ({1:'En attente',2:'Approuvée',3:'Refusée'})[value] || 'Statut de demande inconnu';
 }
 function statusLabel(value) {
  return ({1:'Inconnu',2:'En attente',3:'En traitement',4:'Partiellement disponible',5:'Disponible'})[value] || 'État inconnu';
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
  el('seerr-search-status').textContent='Recherche Seerr…';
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
    const state=item.status == null?'Non demandé (à vérifier)':statusLabel(item.status);
    copy.append(text('p',state));
    card.append(text('span',item.mediaType==='tv'?'SÉRIE':'FILM','seerr-kind'));
    const button=text('button','Demander');button.type='button';
    button.disabled=[2,3,4,5].includes(item.status);
    button.addEventListener('click',()=>preview(item));
    copy.append(button);card.append(copy);el('seerr-search-results').append(card);
   }
   el('seerr-search-status').textContent=(data.results||[]).length+' résultat(s) affiché(s).';
  } catch (error) {
   if(current(g)&&revision===searchRevision)el('seerr-search-status').textContent=error.message;
  } finally {if(current(g)&&revision===searchRevision)el('seerr-search-button').disabled=false;}
 }
 async function preview(item, feedback=el('seerr-search-status'), stillCurrent=()=>true) {
  if(!isAuthenticated())return false;
  if(requestBusy||el('seerr-save').disabled||el('seerr-confirm-dialog').open){
   feedback.textContent='Une vérification Seerr est déjà en cours ou la configuration est momentanément indisponible.';
   return;
  }
  const g=generation, revision=searchRevision;
  requestBusy=true; pending=null;
  feedback.textContent='Vérification Seerr de la suggestion…';
  try {
   const intent={mediaType:item.mediaType,mediaId:item.id,is4k:false};
   const data=await post('/api/seerr/request/validate',intent);
   if(!current(g)||revision!==searchRevision||!stillCurrent())return false;
   if(data.valid!==true||data.availabilityVerified!==true||data.accountId<=0||data.mediaId!==item.id||data.mediaType!==item.mediaType)throw Error('Confirmation Seerr indisponible.');
   pending={intent,accountId:data.accountId};
   el('seerr-confirm-media').textContent=(item.title||'Média')+' · '+(item.mediaType==='tv'?'Série complète':'Film')+(item.overview?' — '+item.overview:'');
   el('seerr-confirm-account').textContent='Demande effectuée via le compte Seerr : '+(data.accountDisplayName||'#'+data.accountId);
   el('seerr-confirm-status').textContent='Disponibilité vérifiée : aucune demande existante détectée pour ce format. Aucun envoi sans confirmation.';
   el('seerr-confirm-dialog').showModal();
   feedback.textContent='Suggestion vérifiée. Aucune demande envoyée : confirmation explicite requise.';
   return true;
  } catch (error) {
   if(current(g)&&stillCurrent())feedback.textContent=error.message;
   return false;
  } finally {if(current(g))requestBusy=false;}
 }
 async function submitRequest() {
  if(!isAuthenticated()||requestBusy||!pending||!el('seerr-confirm-dialog').open||el('seerr-save').disabled)return;
  requestBusy=true;
  const g=generation, chosen=pending; pending=null;
  el('seerr-confirm-submit').disabled=true;
  el('seerr-confirm-status').textContent='Envoi de la demande…';
  try {
   const data=await post('/api/seerr/request',{
    ...chosen.intent,confirmation:{accountId:chosen.accountId,accepted:true}
   });
   if(!current(g))return;
   if(data.submitted!==true)throw Error('Confirmation Seerr incertaine.');
   el('seerr-confirm-dialog').close();
   el('seerr-search-status').textContent='Demande enregistrée (#'+data.requestId+').';
   invalidateRequests();
   void loadSeerrRequests();
   onSubmitted(chosen.intent);
  } catch (error) {
   if(current(g))el('seerr-confirm-status').textContent=error.message+' Vérifie les demandes avant une nouvelle tentative.';
  } finally {if(current(g)){requestBusy=false;el('seerr-confirm-submit').disabled=false;}}
 }
 async function loadRecentlyAdded(g,revision) {
  const list=el('seerr-recent-list'), status=el('seerr-recent-status');
  list.replaceChildren();status.textContent='Chargement…';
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
   status.textContent=list.childElementCount?'':'Aucun média récent.';
  }catch(error){if(current(g)&&revision===recentRevision)status.textContent=error.message;}
 }
 async function loadSeerrRequests(more=false) {
  if(!isAuthenticated()||(more&&(!hasMore||el('seerr-requests-more').disabled)))return;
  const g=generation, revision=++requestRevision, page=more?nextPage:1;
  if(!more)void loadRecentlyAdded(g,++recentRevision);
  el('seerr-requests-more').disabled=true;
  el('seerr-requests-status').textContent='Chargement des demandes…';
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
   el('seerr-requests-status').textContent=(data.results||[]).length+' demande(s) chargée(s)'+(hasMore?' · autres pages disponibles':'');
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
   feedback.textContent='Suggestion invalide : vérification impossible.';
   return;
  }
  return preview(item,feedback,stillCurrent);
 }
 return {clearSeerrPrivateData,loadSeerrSettingsStatus,loadSeerrRequests,previewDiscoveryMedia};
}
