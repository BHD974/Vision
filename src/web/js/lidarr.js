import {translate as tr} from './i18n.js';
import { apiFetch } from '../api.js';

export function safeMusicArt(value){
 if(typeof value!=='string')return null;
 try{
  const url=new URL(value);
  return url.protocol==='https:'&&
   ['assets.fanart.tv','cdn-images.dzcdn.net'].includes(url.hostname)&&
   !url.username&&!url.password&&!url.port&&!url.search&&!url.hash?url.href:null;
 }catch{return null;}
}

export function createLidarr(isAuthenticated, setDashboardService) {
 const el=id=>document.getElementById(id);
 let generation=0, settingsRevision=0, searchRevision=0, optionsRevision=0;
 let configured=false, busy=false, selected=null, preview=null, optionsReady=false, submitting=false;
 let intentRevision=0, verifiedRevision=-1;
 const valid=token=>isAuthenticated()&&generation===token;
 const text=(tag,value,className)=>{
  const node=document.createElement(tag);node.textContent=String(value??'');
  if(className)node.className=className;
  return node;
 };
 async function read(path,settings={}) {
  const response=await apiFetch(path,{credentials:'same-origin',cache:'no-store',...settings});
  const data=await response.json().catch(()=>({}));
  if(!response.ok)throw Error(data.error||tr('lidarr.message.lidarrUnavailable','Lidarr indisponible'));
  return data;
 }
 const post=(path,body)=>read(path,{
  method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify(body)
 });
 function closePreview(){
  intentRevision++;verifiedRevision=-1;selected=null;preview=null;
  const dialog=el('lidarr-confirm-dialog');
  if(dialog.open)dialog.close();
 }
 function resetOptions(){
  intentRevision++;verifiedRevision=-1;preview=null;
  el('lidarr-confirm-button').disabled=true;
  optionsReady=false;optionsRevision++;
  for(const name of ['quality','metadata','root']){
   const select=el('lidarr-'+name+'-profile');
   select.replaceChildren(new Option(tr('lidarr.message.selectAnOption','Choisir explicitement…'),''));
  }
  el('lidarr-options-status').textContent='';
 }
 function invalidate(){
  searchRevision++;closePreview();
  el('lidarr-results').replaceChildren();el('lidarr-search-status').textContent='';
  resetOptions();
 }
 function clearLidarrPrivateData(){
  generation++;settingsRevision++;configured=false;busy=false;submitting=false;
  el('lidarr-url').value='';el('lidarr-api').value='';el('lidarr-query').value='';
  el('lidarr-settings-status').textContent='';
  el('lidarr-confirm-status').textContent='';
  el('lidarr-confirm-button').disabled=true;
  el('lidarr-confirm-cancel').disabled=false;
  el('lidarr-confirm-verify').disabled=false;
  el('lidarr-search-button').disabled=false;
  el('lidarr-save').disabled=false;el('lidarr-test').disabled=false;
  invalidate();
 }
 async function loadLidarrSettingsStatus(){
  if(!isAuthenticated())return;
  const token=generation, revision=++settingsRevision;
  try{
   const data=await read('/api/settings/lidarr');
   if(!valid(token)||revision!==settingsRevision)return;
   const changed=configured!== (data.configured===true);
   configured=data.configured===true;
   if(changed)invalidate();
   el('lidarr-url').value=data.url||'';
   el('lidarr-settings-status').textContent=configured?tr('lidarr.message.lidarrConfiguredApiKeyStoredOnTheServer','Lidarr configuré, clé API conservée côté serveur.'):tr('integration.unconfigured.lidarr','Lidarr non configuré.');
   setDashboardService('lidarr',configured?'Configuré':'Non configuré');
  }catch(error){
   if(valid(token)&&revision===settingsRevision)el('lidarr-settings-status').textContent=error.message;
  }
 }
 async function saveSettings(save){
  if(!isAuthenticated()||busy||el('lidarr-save').disabled)return;
  const url=el('lidarr-url').value.trim(),api_key=el('lidarr-api').value.trim();
  if(!url||!api_key){el('lidarr-settings-status').textContent=tr('interface.feedback.addressKey',"Renseigne une adresse et une clé API.");return;}
  const token=generation,revision=++settingsRevision;
  el('lidarr-api').value='';
  el('lidarr-test').disabled=true;el('lidarr-save').disabled=true;
  el('lidarr-settings-status').textContent=tr('interface.feedback.checkingLidarr',"Vérification Lidarr…");
  try{
   const data=await post('/api/settings/lidarr'+(save?'':'/test'),{url,api_key});
   if(!valid(token)||revision!==settingsRevision)return;
   el('lidarr-settings-status').textContent=save&&data.saved?tr('lidarr.message.lidarrSettingsSavedAndEncrypted','Lidarr enregistré et chiffré.'):tr('lidarr.message.connectedToLidarr','Connexion Lidarr réussie.');
   if(save&&data.saved){configured=true;setDashboardService('lidarr','Configuré');invalidate();}
  }catch(error){
   if(valid(token)&&revision===settingsRevision)el('lidarr-settings-status').textContent=error.message;
  }finally{
   if(valid(token)&&revision===settingsRevision){
    el('lidarr-test').disabled=false;el('lidarr-save').disabled=false;
   }
  }
 }
 function populateSelect(name,values,description){
  const node=el('lidarr-'+name+'-profile');
  node.replaceChildren(new Option(tr('lidarr.message.choose','Choisir ')+description+'…',''));
  if(!Array.isArray(values))throw Error(tr('lidarr.message.invalidLidarrOptions','Options Lidarr invalides'));
  const seen=new Set();
  for(const item of values){
   const id=item?.id,path=name==='root'?item.path:item.name;
   if(!Number.isSafeInteger(id)||id<=0||typeof path!=='string'||!path.trim()||seen.has(id))throw Error(tr('lidarr.message.ambiguousLidarrOptions','Options Lidarr ambiguës'));
   seen.add(id);node.add(new Option(path,String(id)));
  }
  node.value='';
  return values.length>0;
 }
 async function loadLidarrOptions(){
  if(!isAuthenticated()||!configured)return;
  const token=generation,revision=++optionsRevision;
  const artistId=selected?.foreignArtistId;
  optionsReady=false;el('lidarr-options-status').textContent=tr('interface.feedback.profiles',"Chargement des profils et dossiers…");
  try{
   const data=await read('/api/lidarr/options');
   if(!valid(token)||revision!==optionsRevision||!selected||selected.foreignArtistId!==artistId||!el('lidarr-confirm-dialog').open)return;
   const quality=populateSelect('quality',data.qualityProfiles,tr('lidarr.message.aQualityProfile','un profil de qualité'));
   const metadata=populateSelect('metadata',data.metadataProfiles,tr('lidarr.message.aMetadataProfile','un profil de métadonnées'));
   const root=populateSelect('root',data.rootFolders,tr('lidarr.message.aRootFolder','un dossier racine'));
   optionsReady=quality&&metadata&&root;
   el('lidarr-options-status').textContent=optionsReady?tr('lidarr.message.selectAllThreeOptionsNoDefaultsArePreselected','Choisis les trois options, sans valeurs présélectionnées.'):tr('lidarr.message.incompleteLidarrOptions','Options Lidarr incomplètes.');
  }catch(error){
   if(valid(token)&&revision===optionsRevision&&selected?.foreignArtistId===artistId)el('lidarr-options-status').textContent=error.message;
  }
 }
 function renderResults(items){
  const list=el('lidarr-results');list.replaceChildren();
  for(const item of items){
   if(typeof item.artistName!=='string')continue;
   const verified=/^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$/i.test(item.foreignArtistId||'');
   if(!verified&&item.source!=='deezer')continue;
   const card=text('article','','lidarr-result');
   const picture=text('div','♫','lidarr-result-art');picture.setAttribute('aria-hidden','true');
   const image=safeMusicArt(item.imageUrl);
   if(image){
    const img=document.createElement('img');img.src=image;img.alt='';
    img.loading='lazy';img.referrerPolicy='no-referrer';
    img.addEventListener('error',()=>img.remove(),{once:true});
    picture.replaceChildren(img);
   }
   const copy=text('div','','lidarr-result-body');
   copy.append(text('h4',item.artistName));
   if(item.disambiguation)copy.append(text('p',item.disambiguation));
   if(item.matchedTitle)copy.append(text('p',
    (item.matchType==='song'?'Chanson':item.matchType==='album'?'Album':'Correspondance')+
    ' : '+item.matchedTitle));
   if(item.artistType)copy.append(text('small','Type : '+item.artistType));
   if(Number.isSafeInteger(item.fanCount)&&item.fanCount>0)
    copy.append(text('small',item.fanCount.toLocaleString('fr-FR')+' fans Deezer'));
   if(Number.isSafeInteger(item.popularity)&&item.popularity>0)
    copy.append(text('small','Popularité Deezer : '+item.popularity.toLocaleString('fr-FR')));
   if(item.source==='deezer')copy.append(text('small',verified?'Catalogue Deezer · identité MusicBrainz vérifiée':'Catalogue Deezer · identité à vérifier'));
   if(item.artworkSource==='deezer')copy.append(text('small','Image : Deezer'));
   if(item.matchType==='song'||item.matchType==='album'){
    const label=item.matchType==='song'?'Chanson':'Album';
    copy.append(text('small',label+' trouvé via Deezer'));
   }
   const action=text('button',!verified?tr('lidarr.message.verifyIdentity','Identité à vérifier'):item.alreadyAdded?tr('lidarr.message.alreadyInLidarr','Déjà dans Lidarr'):tr('lidarr.message.addArtist','Ajouter l’artiste'));
   action.type='button';action.disabled=!verified||item.alreadyAdded===true;
   action.addEventListener('click',()=>selectArtist(item));
   copy.append(action);card.append(picture,copy);list.append(card);
  }
  if(!list.childElementCount)list.append(text('p',tr('lidarr.message.noMatchingArtists','Aucun artiste correspondant.'),'muted'));
 }
 async function search(event){
  if(event)event.preventDefault();
  if(!isAuthenticated()||busy)return;
  if(!configured){el('lidarr-search-status').textContent=tr('interface.feedback.configureLidarr',"Configure d’abord Lidarr dans Paramètres.");return;}
  const query=el('lidarr-query').value.trim(),kind=el('lidarr-kind').value;
  if(!query||!['artist','song','album'].includes(kind))return;
  const token=generation,revision=++searchRevision;
  el('lidarr-search-button').disabled=true;
  el('lidarr-search-status').textContent=tr('interface.feedback.searchLidarr',"Recherche Lidarr en cours…");
  el('lidarr-results').replaceChildren();closePreview();
  try{
   const path='/api/lidarr/artists/search?query='+encodeURIComponent(query)+'&kind='+kind;
   const data=await read(path+'&preview=true');
   if(!valid(token)||revision!==searchRevision)return;
   if(!Array.isArray(data.results))throw Error(tr('lidarr.message.invalidLidarrResults','Résultats Lidarr invalides'));
   renderResults(data.results.slice(0,30));
   el('lidarr-search-status').textContent=data.results.length+tr('lidarr.message.artistsFoundCheckingIdentities',' artiste(s) trouvés · vérification des identités…');
   if(data.cached!==true&&data.results.length){
    try{
     const verified=await read(path);
     if(!valid(token)||revision!==searchRevision)return;
     if(!Array.isArray(verified.results))throw Error(tr('lidarr.message.identitiesUnavailable','Identités indisponibles'));
     renderResults(verified.results.slice(0,30));
     el('lidarr-search-status').textContent=verified.results.length+tr('lidarr.message.artistsFound',' artiste(s) trouvés.');
    }catch{
     if(valid(token)&&revision===searchRevision)el('lidarr-search-status').textContent=tr('interface.feedback.deezerPartial',"Résultats Deezer disponibles · vérification des identités incomplète.");
    }
   }else{
    el('lidarr-search-status').textContent=data.results.length+tr('lidarr.message.artistsFound',' artiste(s) trouvés.');
   }
  }catch(error){
   if(valid(token)&&revision===searchRevision)el('lidarr-search-status').textContent=error.message;
  }finally{
   if(valid(token)&&revision===searchRevision)el('lidarr-search-button').disabled=false;
  }
 }
 function selectArtist(item){
  if(!isAuthenticated()||busy||!configured||item.alreadyAdded||el('lidarr-confirm-dialog').open||!/^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$/i.test(item.foreignArtistId||''))return;
  intentRevision++;verifiedRevision=-1;
  selected={artistName:item.artistName,foreignArtistId:item.foreignArtistId};
  preview=null;resetOptions();
  el('lidarr-confirm-artist').textContent=item.artistName;
  el('lidarr-confirm-status').textContent='';
  el('lidarr-confirm-button').disabled=true;
  el('lidarr-confirm-dialog').showModal();
  void loadLidarrOptions();
 }
 function intent(){
  if(!selected||!optionsReady)throw Error(tr('lidarr.message.selectTheProfilesAndTheLidarrFolder','Sélectionne les profils et le dossier Lidarr.'));
  const id=name=>Number(el('lidarr-'+name+'-profile').value);
  const fields={qualityProfileId:id('quality'),metadataProfileId:id('metadata'),rootFolderId:id('root')};
  if(Object.values(fields).some(value=>!Number.isSafeInteger(value)||value<=0))throw Error(tr('lidarr.message.selectEveryLidarrOption','Tous les choix Lidarr sont obligatoires.'));
  return {...selected,...fields};
 }
 async function verify(){
  if(!isAuthenticated()||busy)return;
  const token=generation, revision=intentRevision;let body;
  try{body=intent();}catch(error){el('lidarr-confirm-status').textContent=error.message;return;}
  preview=null;verifiedRevision=-1;
  el('lidarr-confirm-button').disabled=true;
  busy=true;el('lidarr-confirm-verify').disabled=true;
  el('lidarr-confirm-status').textContent=tr('interface.feedback.checkIdentity',"Vérification de l’identité et des options…");
  try{
   const result=await post('/api/lidarr/artists/validate',body);
   if(!valid(token)||revision!==intentRevision||!el('lidarr-confirm-dialog').open)return;
   if(result.valid!==true||result.foreignArtistId!==body.foreignArtistId||result.artistName!==body.artistName||result.monitorWholeArtist!==true||result.searchForMissingAlbums!==false)throw Error(tr('lidarr.message.inconsistentLidarrConfirmation','Confirmation Lidarr incohérente.'));
   preview=body;verifiedRevision=revision;
   el('lidarr-confirm-status').textContent=tr('lidarr.artistConfirmed',"Artiste entier confirmé · dossier {folder} · aucune recherche immédiate.",{folder:result.rootFolderPath});
   el('lidarr-confirm-button').disabled=false;
  }catch(error){
   if(valid(token)&&revision===intentRevision&&el('lidarr-confirm-dialog').open){preview=null;verifiedRevision=-1;el('lidarr-confirm-button').disabled=true;el('lidarr-confirm-status').textContent=error.message;}
  }finally{
   if(valid(token)){busy=false;el('lidarr-confirm-verify').disabled=false;}
  }
 }
 async function createArtist(){
  if(!isAuthenticated()||busy||!preview||verifiedRevision!==intentRevision||!el('lidarr-confirm-dialog').open)return;
  let next;try{next=intent();}catch(error){el('lidarr-confirm-status').textContent=error.message;return;}
  if(JSON.stringify(next)!==JSON.stringify(preview)){preview=null;el('lidarr-confirm-button').disabled=true;el('lidarr-confirm-status').textContent=tr('interface.feedback.changed',"Choix modifiés : relance la vérification.");return;}
  const token=generation;busy=true;submitting=true;preview=null;verifiedRevision=-1;
  el('lidarr-confirm-cancel').disabled=true;
  el('lidarr-confirm-button').disabled=true;
  el('lidarr-confirm-verify').disabled=true;
  el('lidarr-confirm-status').textContent=tr('interface.feedback.wholeArtist',"Ajout de l’artiste entier…");
  try{
   const result=await post('/api/lidarr/artists',{...next,confirmed:true});
   if(!valid(token))return;
   if(result.added!==true||result.foreignArtistId!==next.foreignArtistId)throw Error(tr('lidarr.message.additionUnconfirmedCheckLidarr','Ajout incertain : vérifie Lidarr.'));
   closePreview();
   invalidate();
   el('lidarr-search-status').textContent=next.artistName+tr('lidarr.message.addedToLidarrWithoutAnImmediateSearch',' ajouté à Lidarr, sans recherche immédiate.');
  }catch(error){
   if(valid(token))el('lidarr-confirm-status').textContent=error.message+tr('lidarr.message.checkLidarrBeforeRetrying',' Vérifie Lidarr avant toute nouvelle tentative.');
  }finally{
   if(valid(token)){busy=false;submitting=false;el('lidarr-confirm-cancel').disabled=false;el('lidarr-confirm-verify').disabled=false;}
  }
 }
 for(const name of ['quality','metadata','root'])el('lidarr-'+name+'-profile').addEventListener('change',()=>{
  intentRevision++;verifiedRevision=-1;preview=null;el('lidarr-confirm-button').disabled=true;
  el('lidarr-confirm-status').textContent=tr('interface.feedback.reviewChoices',"Vérifie les choix avant de confirmer.");
 });
 el('lidarr-confirm-dialog').addEventListener('close',()=>{
  intentRevision++;verifiedRevision=-1;
  selected=null;preview=null;optionsReady=false;optionsRevision++;
  el('lidarr-confirm-button').disabled=true;
 });
 el('lidarr-confirm-dialog').addEventListener('cancel',event=>{if(submitting)event.preventDefault();});
 el('lidarr-confirm-cancel').addEventListener('click',()=>{if(!submitting)el('lidarr-confirm-dialog').close();});
 el('lidarr-confirm-verify').addEventListener('click',verify);
 el('lidarr-confirm-button').addEventListener('click',createArtist);
 el('lidarr-search-form').addEventListener('submit',search);
 el('lidarr-test').addEventListener('click',()=>saveSettings(false));
 el('lidarr-save').addEventListener('click',()=>saveSettings(true));
 function previewDiscoveryArtist(item){
  if(!item||typeof item.artistName!=='string'||typeof item.foreignArtistId!=='string'||
    !/^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i.test(item.foreignArtistId))return;
  selectArtist(item);
 }
 return {clearLidarrPrivateData,loadLidarrSettingsStatus,loadLidarrOptions,previewDiscoveryArtist};
}
