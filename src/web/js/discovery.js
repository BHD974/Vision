import {translate as tr,currentLocale} from './i18n.js';
import { apiFetch } from '../api.js';
import { safeMusicArt } from './lidarr.js';

const MUSIC_ID = /^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$/i;

export function createDiscovery(isAuthenticated, previewMedia, previewArtist) {
 const el = id => document.getElementById(id);
 let generation = 0, mediaRevision = 0, musicRevision = 0, previewRevision = 0;
 let mediaItems = [], mediaFilter = 'all', selectedMedia = null;
 let lastMusicItems=[],lastMediaSummary=null,lastMusicSummary=null;
 const submitted = new Set();
 const previewDialog=el('discovery-preview-dialog');
 const valid = token => isAuthenticated() && generation === token;
 const text = (tag, value, className) => {
  const node = document.createElement(tag);
  node.textContent = String(value ?? '');
  if (className) node.className = className;
  return node;
 };
 async function read(path) {
  const response = await apiFetch(path, {credentials:'same-origin',cache:'no-store'});
  const data = await response.json().catch(() => ({}));
  if (!response.ok) throw Error(data.error || tr('discovery.dynamic.unavailable',"Suggestions indisponibles"));
  return data;
 }
 function art(path, preview = false) {
  if (typeof path !== 'string' || !/^\/[A-Za-z0-9._-]+$/.test(path)) {
   return text('div',tr('discovery.dynamic.artMissing',"Visuel indisponible"),'discovery-art discovery-art-placeholder');
  }
  const image = document.createElement('img');
  image.className = 'discovery-art';
  image.style.aspectRatio = '2 / 3';
  image.style.height = 'auto';
  image.style.objectFit = 'contain';
  if (preview) { image.style.maxWidth = '240px'; image.style.maxHeight = '360px'; }
  image.alt = tr('discovery.dynamic.poster',"Affiche");image.loading = 'lazy';
  image.referrerPolicy = 'no-referrer';
  image.src = 'https://image.tmdb.org/t/p/w342' + path;
  image.addEventListener('error',()=>{
   image.replaceWith(text('div',tr('discovery.dynamic.artMissing',"Visuel indisponible"),'discovery-art discovery-art-placeholder'));
  },{once:true});
  return image;
 }
 function musicArt(item) {
  const artwork = safeMusicArt(item.imageUrl);
  if (!artwork) return text('div','♫','discovery-art discovery-art-placeholder');
  const image = document.createElement('img');
  image.className='discovery-art';image.alt='';image.loading='lazy';
  image.referrerPolicy='no-referrer';image.src=artwork;
  image.addEventListener('error',()=>{
   image.replaceWith(text('div','♫','discovery-art discovery-art-placeholder'));
  },{once:true});
  return image;
 }
 function showMediaPreview(item){
  if(!isAuthenticated()||previewDialog.open)return;
  ++previewRevision;
  el('discovery-preview-verify').disabled=false;
  selectedMedia=item;
  el('discovery-preview-title').textContent=item.title||tr('discovery.dynamic.untitled',"Média sans titre");
  el('discovery-preview-details').textContent=
   (item.discoveryCategory==='anime'?tr('discovery.dynamic.animeFull',"Anime · série complète"):item.mediaType==='tv'?tr('discovery.dynamic.tvFull',"Série complète"):tr('discovery.dynamic.movie',"Film"))+
   (typeof item.date==='string'?' · '+item.date.slice(0,4):'');
  el('discovery-preview-overview').textContent=
   typeof item.overview==='string'&&item.overview.trim()?item.overview:tr('discovery.dynamic.noOverview',"Résumé indisponible.");
  el('discovery-preview-art').replaceChildren(art(item.posterPath, true));
  el('discovery-preview-status').textContent=tr('discovery.dynamic.verifyAvailability',"Disponibilité et demandes existantes à vérifier auprès de Seerr.");
  previewDialog.showModal();
 }
 el('discovery-preview-close').addEventListener('click',()=>previewDialog.close());
 previewDialog.addEventListener('close',()=>{if(!previewDialog.open){++previewRevision;selectedMedia=null;}});
 el('discovery-preview-verify').addEventListener('click',async()=>{
  if(!isAuthenticated()||!previewDialog.open||!selectedMedia)return;
  const item=selectedMedia,token=generation,revision=++previewRevision,button=el('discovery-preview-verify');
  button.disabled=true;
  const active=()=>valid(token)&&revision===previewRevision&&location.hash==='#discovery'&&previewDialog.open&&selectedMedia===item;
  try{
   const verified=await previewMedia(item,el('discovery-preview-status'),active);
   if(active()&&verified===true)previewDialog.close();
  }catch(error){
   if(active())el('discovery-preview-status').textContent=tr('discovery.dynamic.seerrFailed','Validation Seerr impossible : {message}',{message:error.message});
  }finally{if(valid(token)&&revision===previewRevision)button.disabled=false;}
 });
  function card(item, music) {
  const box=text('article','','discovery-card');
  box.append(music ? musicArt(item) : art(item.posterPath));
  const body=text('div','','discovery-details');
  body.append(text('h4',music ? item.artistName : item.title));
  if (music) {
   body.append(text('p',tr('discovery.dynamic.similarArtist',"Artiste similaire selon Deezer · identité MusicBrainz vérifiée")));
   if(typeof item.discoverySeedName==='string'&&item.discoverySeedName.trim())
    body.append(text('small',tr('discovery.dynamic.seed','En lien avec {name} dans Lidarr',{name:item.discoverySeedName})));
   if(item.artworkSource==='deezer')body.append(text('small',tr('discovery.dynamic.artDeezer',"Illustration : Deezer")));
   if(Number.isSafeInteger(item.fanCount)&&item.fanCount>0)
    body.append(text('p',tr('discovery.dynamic.fans','{count} fans Deezer',{count:new Intl.NumberFormat(currentLocale()).format(item.fanCount)})));
  } else {
   const kind=item.discoveryCategory==='anime'?tr('discovery.dynamic.animeEntire',"Anime · série entière"):item.mediaType==='tv'?tr('discovery.dynamic.tvEntire',"Série entière"):tr('discovery.dynamic.movie',"Film");
   const year=typeof item.date==='string'?item.date.slice(0,4):'';
   body.append(text('p',kind+(year?' · '+year:'')));
   body.append(text('p',item.reason==='observed_people_overlap'
    ? tr('discovery.dynamic.peopleOverlap',"Acteur ou réalisateur commun avec une lecture observée sur le serveur")
    : item.reason==='observed_collection'
    ? tr('discovery.dynamic.collectionOverlap',"Autre film d’une collection liée à une lecture observée sur le serveur")
    : item.reason==='observed_media_similarity'
    ? tr('discovery.dynamic.mediaSimilarity',"Contenu similaire à une lecture observée sur le serveur")
    : item.reason==='observed_genre_overlap'
    ? tr('discovery.dynamic.genreOverlap',"Genre commun à plusieurs titres visionnés sur le serveur")
    : item.reason==='server_format_signal'
    ? tr('discovery.dynamic.formatSignal',"Tendance Seerr · signal de format issu des lectures")
    : tr('discovery.dynamic.trend',"Tendance Seerr")));
  }
  const action=text('button',tr('discovery.dynamic.examine',"Examiner la suggestion"));
  action.type='button';
  action.addEventListener('click',()=>{
   if(!music){showMediaPreview(item);return;}
   Promise.resolve(previewArtist(item)).catch(()=>{
    el('discovery-music-status').textContent=tr('discovery.dynamic.artistFailed',"Impossible de vérifier cet artiste.");
   });
  });
  body.append(action);box.append(body);
  return box;
 }
 function formatMediaSummary(data,related){
  const warning=data.catalogCoverage?.radarr!==true||data.catalogCoverage?.sonarr!==true||data.catalogCoverage?.requests!==true
   ?tr('discovery.dynamic.partialCatalog',' · catalogue partiellement indisponible'):'';
  return tr('discovery.dynamic.mediaSummary','{count} suggestion(s) · {related} liée(s) aux lectures du serveur · profil individuel non établi',{count:mediaItems.length,related})
   +(Number.isSafeInteger(data.pagesRead)?tr('discovery.dynamic.pagesRead',' · {count} page(s) consultée(s)',{count:data.pagesRead}):'')+warning;
 }
 function formatMusicSummary(data,count){return tr('discovery.dynamic.musicSummary','{count} artiste(s) similaire(s) · références issues du catalogue Lidarr',{count})
  +(data.catalogCoverage!==true?tr('discovery.dynamic.lidarrUnchecked',' · catalogue Lidarr non vérifié'):'');}
 function renderMusic(){const target=el('discovery-music-results');target.replaceChildren();
  for(const item of lastMusicItems)target.append(card(item,true));
  if(!lastMusicItems.length)target.append(text('p',tr('discovery.dynamic.musicEmpty','Aucun artiste similaire identifié.'),'muted'));
 }
 function renderMedia(){
  const target=el('discovery-media-results');
  target.replaceChildren();
  const items=mediaItems.filter(item=>mediaFilter==='all'||(mediaFilter==='tv'?item.mediaType==='tv'&&item.discoveryCategory!=='anime':mediaFilter==='anime'?item.discoveryCategory==='anime':item.mediaType===mediaFilter));
  for(const item of items)target.append(card(item,false));
  if(!items.length)target.append(text('p',tr('discovery.dynamic.emptyCategory',"Aucune suggestion pour cette catégorie."),'muted'));
  for(const kind of ['all','movie','tv','anime']){
   const button=el('discovery-filter-'+kind);
   button.classList.toggle('discovery-filter-active',kind===mediaFilter);
   button.setAttribute('aria-pressed',String(kind===mediaFilter));
  }
 }
 function filterMedia(kind){
  if(!['all','movie','tv','anime'].includes(kind))return;
  mediaFilter=kind;renderMedia();
 }
 function clearDiscovery() {
  if(previewDialog.open)previewDialog.close();
  selectedMedia=null;
  generation++;mediaRevision++;musicRevision++;previewRevision++;
  mediaItems=[];lastMusicItems=[];lastMediaSummary=null;lastMusicSummary=null;mediaFilter='all';submitted.clear();
  for(const id of ['discovery-media-results','discovery-music-results'])el(id)?.replaceChildren();
  for(const id of ['discovery-media-status','discovery-media-action-status','discovery-music-status']){
   if(el(id))el(id).textContent=tr('discovery.dynamic.notLoaded',"Suggestions non chargées.");
  }
  for(const kind of ['all','movie','tv','anime']){
   const button=el('discovery-filter-'+kind);
   button.classList.toggle('discovery-filter-active',kind==='all');
   button.setAttribute('aria-pressed',String(kind==='all'));
  }
 }
 async function loadMedia(preserve = false) {
  if(!isAuthenticated())return;
  const token=generation,revision=++mediaRevision;
  const pageActive=()=>location.hash==='#discovery';
  if(!preserve)el('discovery-media-action-status').textContent='';
  el('discovery-media-status').textContent=tr('discovery.dynamic.analyzing',"Analyse des lectures et des tendances Seerr…");
  if(!preserve){mediaItems=[];el('discovery-media-results').replaceChildren();}
  try{
   const data=await read('/api/seerr/discovery');
   if(!valid(token)||!pageActive()||revision!==mediaRevision)return;
   if(!Array.isArray(data.results))throw Error(tr('discovery.dynamic.invalid',"Réponse Suggestions invalide"));
   mediaItems=data.results.filter(item=>item&&['movie','tv'].includes(item.mediaType)
    && Number.isSafeInteger(item.id)&&item.id>0&&!submitted.has(item.mediaType+':'+item.id)).slice(0,40);
   renderMedia();
   const related=mediaItems.filter(item=>['observed_media_similarity','observed_collection','observed_genre_overlap','observed_people_overlap'].includes(item.reason)).length;
   lastMediaSummary={data,related};
   el('discovery-media-status').textContent=formatMediaSummary(data,related);
  }catch(error){if(valid(token)&&pageActive()&&revision===mediaRevision)el('discovery-media-status').textContent=error.message;}
 }
 async function loadMusic() {
  if(!isAuthenticated())return;
  const token=generation,revision=++musicRevision;
  const pageActive=()=>location.hash==='#discovery';
  el('discovery-music-status').textContent=tr('discovery.dynamic.musicSearching',"Recherche d’artistes similaires…");
  el('discovery-music-results').replaceChildren();
  try{
   const data=await read('/api/deezer/discovery');
   if(!valid(token)||!pageActive()||revision!==musicRevision)return;
   if(!Array.isArray(data.results))throw Error(tr('discovery.dynamic.musicInvalid',"Résultats musicaux invalides"));
   const results=data.results.filter(item=>item&&typeof item.artistName==='string'
    && typeof item.foreignArtistId==='string'&&MUSIC_ID.test(item.foreignArtistId)).slice(0,30);
   lastMusicItems=results;
   renderMusic();
   lastMusicSummary={data,count:results.length};
   el('discovery-music-status').textContent=formatMusicSummary(data,results.length);
  }catch(error){if(valid(token)&&pageActive()&&revision===musicRevision)el('discovery-music-status').textContent=error.message;}
 }
 function onMediaSubmitted(intent){
  if(!isAuthenticated()||!['movie','tv'].includes(intent?.mediaType)
   ||!Number.isSafeInteger(intent.mediaId)||intent.mediaId<=0)return;
  const key=intent.mediaType+':'+intent.mediaId;
  submitted.add(key);
  mediaItems=mediaItems.filter(item=>item.mediaType+':'+item.id!==key);
  if(location.hash==='#discovery'){
   renderMedia();
   el('discovery-media-action-status').textContent=tr('discovery.dynamic.submitted',"Demande enregistrée. Suggestion retirée.");
   void loadMedia(true);
  }
 }
 function loadDiscovery(){
  if(!isAuthenticated())return;
  if(location.hash!=='#discovery')return;
  return Promise.all([loadMedia(),loadMusic()]);
 }
 document.addEventListener('vision:language',()=>{
  if(!isAuthenticated()||location.hash!=='#discovery')return;
  if(lastMediaSummary)renderMedia();
  if(lastMusicSummary){renderMusic();el('discovery-music-status').textContent=formatMusicSummary(lastMusicSummary.data,lastMusicSummary.count);}
  if(lastMediaSummary)el('discovery-media-status').textContent=formatMediaSummary(lastMediaSummary.data,lastMediaSummary.related);
  if(selectedMedia&&previewDialog.open){
   el('discovery-preview-details').textContent=(selectedMedia.discoveryCategory==='anime'?tr('discovery.dynamic.animeFull','Anime · série complète'):selectedMedia.mediaType==='tv'?tr('discovery.dynamic.tvFull','Série complète'):tr('discovery.dynamic.movie','Film'))+(typeof selectedMedia.date==='string'?' · '+selectedMedia.date.slice(0,4):'');
  }
 });
 for(const kind of ['all','movie','tv','anime']){
  el('discovery-filter-'+kind).addEventListener('click',()=>filterMedia(kind));
 }
 return {loadDiscovery,clearDiscovery,onMediaSubmitted};
}
