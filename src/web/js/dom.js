import {translate,currentLocale} from './i18n.js';
const POSTER_HOSTS = new Set(['image.tmdb.org', 'artworks.thetvdb.com', 'cdn-images.dzcdn.net']);
export const HISTORY_VISIBLE = 10;
// Avoid repeated 404 storms for the same missing Plex thumbnail during this page session.
const failedPlexPosters = new Set();
const artworkObservations={nativeLoads:0,nativeErrors:0,fallbackTriggers:0,fallbackLoads:0,fallbackErrors:0,fallbackUnavailable:0};
const artworkStorageKey='vision.artwork.render.v1';
try{
 const saved=JSON.parse(globalThis.sessionStorage?.getItem(artworkStorageKey)||'null');
 if(saved&&Number.isFinite(saved.at)&&Date.now()-saved.at>=0&&Date.now()-saved.at<3600000)
  for(const key of Object.keys(artworkObservations))
   if(Number.isSafeInteger(saved[key])&&saved[key]>=0)artworkObservations[key]=saved[key];
}catch{ /* Storage is optional. */ }
function observeArtwork(key){
 artworkObservations[key]++;
 try{globalThis.sessionStorage?.setItem(artworkStorageKey,JSON.stringify({...artworkObservations,at:Date.now()}));}
 catch{ /* Storage must not interrupt rendering. */ }
}
export function artworkRenderDiagnostics(){return {...artworkObservations};}
export function shouldLoadPoster(url) {
 return typeof url==='string' && !failedPlexPosters.has(url);
}
export function notePosterFailure(url) {
 if(typeof url!=='string'||!/^\/api\/plex\/poster\/[1-9][0-9]*$/.test(url))return;
 if(failedPlexPosters.size>=256)failedPlexPosters.clear();
 failedPlexPosters.add(url);
}


export function fileName(value) {
 return typeof value === 'string' ? value.split(/[\\/]/).filter(Boolean).pop() || '' : '';
}

/** Only catalogue-verified TMDb identities can be used for Seerr artwork lookup. */
export function seerrArtworkPath(type,tmdbId) {
 const kind=type==='movie'?'movie':type==='show'?'tv':null;
 return kind&&Number.isSafeInteger(tmdbId)&&tmdbId>0?
  '/api/seerr/media/'+kind+'/'+tmdbId:null;
}
export function tmdbArtwork(posterPath) {
 return typeof posterPath==='string'&&/^\/[A-Za-z0-9._-]{1,200}$/.test(posterPath)?
  safePoster('https://image.tmdb.org/t/p/w342'+posterPath):null;
}
export function safePoster(value) {
 if (typeof value==='string' && (/^\/api\/plex\/poster\/[1-9][0-9]*$/.test(value)||/^\/api\/jellyfin\/poster\/[a-fA-F0-9]{32}$/.test(value))) return value;
 try {
  const url = new URL(value);
  return url.protocol === 'https:' && POSTER_HOSTS.has(url.hostname) &&
   !url.username && !url.password && !url.port &&
   (url.hostname!=='cdn-images.dzcdn.net' || url.pathname.startsWith('/images/') && !url.search && !url.hash) ? url.href : null;
 } catch { return null; }
}

export function historyRow(title, detail, poster, subtitle = '', fallback = null) {
 const row = document.createElement('div');
 row.className = 'history-row';
 const frame = document.createElement('div');
 frame.className = 'history-poster';
 const url = safePoster(poster);
 let fallbackPending=false;
 const loadFallback = async () => {
  if(typeof fallback!=='function'||fallbackPending)return;
  fallbackPending=true;
  observeArtwork('fallbackTriggers');
  try {
   const replacement=safePoster(await fallback());
   // Rows removed by a refresh or logout must not receive late artwork.
   if(!row.isConnected)return;
   if(!replacement||replacement===url||!shouldLoadPoster(replacement)){observeArtwork('fallbackUnavailable');return;}
   const image=document.createElement('img');
   image.alt='';image.loading='eager';image.referrerPolicy='no-referrer';
   image.addEventListener('load',()=>{observeArtwork('fallbackLoads');},{once:true});
   image.addEventListener('error',()=>{observeArtwork('fallbackErrors');image.remove();},{once:true});
   image.src=replacement;frame.append(image);
  }catch{observeArtwork('fallbackErrors');}
  finally{fallbackPending=false;}
 };
 if (url && shouldLoadPoster(url)) {
  const img = document.createElement('img');
  img.alt = ''; img.loading = typeof fallback==='function'?'eager':'lazy'; img.referrerPolicy = 'no-referrer';
  img.addEventListener('load',()=>{observeArtwork('nativeLoads');},{once:true});
  img.addEventListener('error', () => {
   observeArtwork('nativeErrors');
   notePosterFailure(url);img.remove();
   if(row.isConnected)void loadFallback();
  }, {once:true});
  img.src = url; frame.append(img);
 }else if(typeof fallback==='function')queueMicrotask(()=>{
  if(row.isConnected)void loadFallback();
 });
 const body = document.createElement('div');
 body.className = 'history-body';
 const name = document.createElement('strong');
 name.textContent = title;
 body.append(name);
 if (subtitle) {
  const sub = document.createElement('span');
  sub.textContent = subtitle; body.append(sub);
 }
 const meta = document.createElement('small');
 meta.textContent = detail;
 body.append(meta); row.append(frame, body);
 return row;
}

export function renderHistory(list, toggle, rows, expanded, createRow = row => row) {
 list.replaceChildren(...rows.slice(0, expanded ? rows.length : HISTORY_VISIBLE).map(createRow));
 toggle.hidden = rows.length <= HISTORY_VISIBLE;
 toggle.textContent = expanded ? translate('common.less','Voir moins') : translate('common.seeMore','Voir plus');
 toggle.setAttribute('aria-expanded', String(expanded));
}

const LIBRARY_ICONS = {
 movie:['🎬','films'], show:['📺','series'], artist:['♫','music'], photo:['🌐','docs'],
 movies:['🎬','films'], tvshows:['📺','series'], music:['♫','music'],
 documentaries:['🌐','docs'], performances:['🎭','shows'],
 audiobooks:['🎧','audio'], books:['📚','books'],
 diagnostics:['🛡','docs'], storage:['💾','other']
};
export function libraryIcon(kind) {
 return Object.hasOwn(LIBRARY_ICONS, kind) ? LIBRARY_ICONS[kind] : ['▦','other'];
}
export function libraryRow(title, detail, kind) {
 const row = historyRow(title, detail, null);
 row.classList.add('library-summary-row');
 const frame = row.firstElementChild;
 const [symbol, color] = libraryIcon(kind);
 frame.className = 'library-symbol library-symbol-' + color;
 frame.textContent = symbol;
 frame.setAttribute('aria-hidden','true');
 return row;
}
export function playbackPercent(count, total) {
 return Number.isFinite(count) && count >= 0 && Number.isFinite(total) && total > 0 && count <= total
  ? Math.round(count / total * 100) + ' %' : '—';
}

export function rootKey(path) {
 if (typeof path !== 'string' || !path.trim()) return null;
 const windows = path.includes('\\') || /^[a-z]:/i.test(path);
 const normalized = path.replace(/\\/g,'/').replace(/\/+$/,'') || '/';
 return windows ? normalized.toLowerCase() : normalized;
}
export function rootGroups(roots, items) {
 const groups = new Map();
 for (const root of Array.isArray(roots) ? roots : []) {
  const key = rootKey(root);
  if (key && !groups.has(key)) groups.set(key,{key,label:fileName(root)||root,count:0});
 }
 let unknown = 0;
 for (const item of items) {
  const group = groups.get(rootKey(item.rootFolderPath));
  if (group) group.count++; else unknown++;
 }
 const entries = [...groups.values()];
 for (const entry of entries) {
  if (entries.some(other=>other!==entry && other.label===entry.label)) entry.label=entry.key;
 }
 return [{key:null,label:translate('common.everything','Tout'),count:items.length},...entries,
  ...(unknown ? [{key:'',label:translate('libraries.unclassified','Non classés'),count:unknown}] : [])];
}
export function rootMatches(item, selected, groups) {
 if (selected === null) return true;
 const key = rootKey(item.rootFolderPath);
 return selected === '' ? !groups.some(group=>group.key && group.key===key) : key===selected;
}
export function renderRootTabs(target, groups, selected, change) {
 target.replaceChildren();
 for (const group of groups) {
  const button = document.createElement('button');
  button.type='button'; button.textContent=group.label+' ('+group.count.toLocaleString(currentLocale())+')';
  button.setAttribute('aria-pressed',String(group.key===selected));
  button.addEventListener('click',()=>change(group.key));
  target.append(button);
 }
}

/** Common read-only session projection. Missing provider fields remain null. */
export function monitoringSession(source, item) {
 if (!item || !['plex','quven','jellyfin'].includes(source)) return null;
 const plex = source === 'plex' || source === 'jellyfin';
 const number = n => Number.isFinite(n) && n >= 0 ? n : null;
 const duration = number(item.durationSeconds);
 const position = number(item.positionSeconds);
 const raw = plex ? number(item.progress) : duration > 0 && position !== null ? position / duration * 100 : null;
 const quvenModes={DirectPlay:'direct_play',DirectStream:'direct_stream',Transcode:'transcode'};
 const mode = plex ? (['direct_play','direct_stream','transcode'].includes(item.mode) ? item.mode : 'unknown') :
  Object.hasOwn(quvenModes,item.playbackMethod)?quvenModes[item.playbackMethod]:
  item.playbackMethod == null && item.isTranscoding === true ? 'transcode' :
  item.playbackMethod == null && item.isTranscoding === false ? 'direct_or_stream' : 'unknown';
 return {source,title:item.title || translate('common.unknownMedia','Média inconnu'),series:plex ? item.series || null : item.seriesTitle || null,
  user:plex ? item.user || null : item.viewer?.name || null,player:plex ? (typeof item.player==='string' && /[?\uFFFD]/u.test(item.player) ? item.playerProduct || item.player : item.player || null) : item.device?.name || item.device?.platform || null,
  state:plex ? item.state || null : null,mode,progress:raw === null ? null : Math.min(100,raw),
  poster:safePoster(plex && Number.isSafeInteger(item.posterId) && item.posterId > 0 ? '/api/plex/poster/'+item.posterId : item.posterUrl),
  musicArtwork:plex?{type:item.type,artist:item.artist,album:item.album}:null,
  bandwidthKbps:plex ? number(item.bandwidthKbps) : number(item.bitrateKbps)};
}

export function monitoringHistory(source,item){
 const plex=source==='plex';
 const time=plex?(Number.isFinite(item.viewedAt)&&item.viewedAt>0?item.viewedAt*1000:NaN):Date.parse(item.endedUtc);
 return {source,title:item.title||translate('common.unknownMedia','Média inconnu'),subtitle:plex?item.series||'':item.subtitle||'',
  time:Number.isFinite(time)&&Number.isFinite(new Date(time).getTime())?time:null,
  user:plex?item.accountName||item.user||null:item.viewer?.name||null,
  player:plex?null:item.device?.name||item.device?.platform||null,
  mode:plex?null:({DirectPlay:'direct_play',DirectStream:'direct_stream',Transcode:'transcode'})[item.playbackMethod]||null,
  bitrateKbps:plex?null:Number.isFinite(item.bitrateKbps)&&item.bitrateKbps>=0?item.bitrateKbps:null,
  completion:plex?null:item.watchedToEnd===true?translate('history.completed','Terminé'):item.watchedToEnd===false?translate('history.incomplete','Non terminé'):null,
  poster:safePoster(plex&&Number.isSafeInteger(item.posterId)&&item.posterId>0?'/api/plex/poster/'+item.posterId:item.posterUrl),
  musicArtwork:plex?{type:item.type,artist:item.artist,album:item.album}:null};
}

const REFRESH_BUTTON_IDS=[
 'quven-overview-refresh','plex-overview-refresh','monitoring-refresh','monitoring-history-refresh',
 'dash-activity-refresh','tdarr-refresh','plex-stats-refresh','plex-sessions-refresh',
 'quven-sessions-refresh','quven-history-refresh','plex-history-refresh','vision-load',
 'series-refresh','downloads-refresh','intelligence-refresh'
];
export function setRefreshLoading(button,loading) {
 if(!button)return;
 button.disabled=Boolean(loading);
 if(loading)button.setAttribute('aria-busy','true');
 else button.removeAttribute('aria-busy');
}
export function enhanceRefreshButtons() {
 for(const id of REFRESH_BUTTON_IDS){
  const button=document.getElementById(id);
  if(!button||button.dataset.refreshIcon==='true')continue;
  const label=button.textContent.trim()||'Actualiser';
  const svg=document.createElementNS('http://www.w3.org/2000/svg','svg');
  const path=document.createElementNS('http://www.w3.org/2000/svg','path');
  path.setAttribute('d','M20 11a8 8 0 0 0-14-5L4 8m0-5v5h5M4 13a8 8 0 0 0 14 5l2-2m0 5v-5h-5');
  svg.setAttribute('viewBox','0 0 24 24');
  svg.setAttribute('aria-hidden','true');
  svg.append(path);
  button.replaceChildren(svg);
  button.classList.add('refresh-icon-button');
  button.setAttribute('aria-label',label);
  button.title=label;
  button.dataset.refreshIcon='true';
 }
}

export function playbackRing(label,count,total,kind){
 const card=document.createElement('div');card.className='dash-service playback-ring-card';
 const title=document.createElement('strong');title.textContent=label;
 const ring=document.createElementNS('http://www.w3.org/2000/svg','svg');
 ring.setAttribute('viewBox','0 0 100 100');ring.setAttribute('aria-hidden','true');
 const circle=className=>{
  const node=document.createElementNS('http://www.w3.org/2000/svg','circle');
  node.setAttribute('cx','50');node.setAttribute('cy','50');node.setAttribute('r','40');
  node.setAttribute('pathLength','100');node.setAttribute('class',className);return node;
 };
 const percent=playbackPercent(count,total);
 ring.append(circle('playback-ring-track'));
 if(percent!=='—'){
  const arc=circle('playback-ring-arc ring-'+kind);
  arc.setAttribute('stroke-dasharray',String(count/total*100)+' 100');
  ring.append(arc);
 }
 const value=document.createElement('span');value.className='playback-ring-value';value.textContent=percent;
 const face=document.createElement('div');face.className='playback-ring-face';face.append(ring,value);
 card.append(face,title);return card;
}
export function playbackRings(observations){
 const modes={direct_play:'Direct Play',direct_stream:'Direct Stream',transcode:translate('monitoring.transcode','Transcodage'),unknown:translate('monitoring.unknownMode','Mode inconnu')};
 return Object.entries(modes).map(([key,label])=>playbackRing(label,observations?.modes?.[key]??0,observations?.playing_samples,key));
}
