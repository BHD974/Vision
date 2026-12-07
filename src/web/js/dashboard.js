import { apiFetch } from '../api.js';
import { fileName, historyRow, renderHistory } from './dom.js';
import { translate as tr, currentLocale } from './i18n.js';

export function createDashboard(readState, assessMovie, movieCodecCategory) {
let activityRows=[], activityExpanded=false, activityRequest=0;
const activityList=document.getElementById('dash-activity-list');
const activityToggle=document.getElementById('dash-activity-more');
const activityButton=document.getElementById('dash-activity-refresh');
const activityStatus=document.getElementById('dash-activity-status');
const eventKeys={grabbed:'grabbed',downloadFolderImported:'imported',downloadFailed:'failed',downloadIgnored:'ignored',movieFileDeleted:'deleted',episodeFileDeleted:'deleted',movieFileRenamed:'renamed',episodeFileRenamed:'renamed'};
function drawActivity(){
 if(!readState().adminAuthenticated)return;
 const {libraryMovies,sonarrSeries}=readState();
 const movies=new Map((libraryMovies||[]).map(m=>[m.id,m]));
 const series=new Map((sonarrSeries||[]).map(m=>[m.id,m]));
 renderHistory(activityList,activityToggle,activityRows,activityExpanded,r=>{
  const media=r.source==='Radarr'?movies.get(r.movieId):r.source==='Sonarr'?series.get(r.seriesId):null;
  const date=new Date(r.date||'');
  const detail=r.source+' · '+(eventKeys[r.eventType]?tr('activity.'+eventKeys[r.eventType],r.eventType):String(r.eventType??tr('activity.unspecified','Événement non renseigné')))+' · '+
   (Number.isFinite(date.getTime())?date.toLocaleString(currentLocale()):tr('activity.unknownDate','Date inconnue'));
  const name=fileName(r.title)||tr('activity.unknownFilename','Nom de fichier non renseigné');
  const title=media?.title||r.mediaTitle;
  return historyRow(title||name,detail,media?.poster||r.poster,title?name:'');
 });
}
function clearDashboardActivity(){
 ++activityRequest;activityRows=[];activityExpanded=false;
 activityList.replaceChildren();activityToggle.hidden=true;activityButton.disabled=false;
 activityStatus.textContent='';
}
async function loadDashboardActivity(){
 if(!readState().adminAuthenticated||activityButton.disabled)return;
 const request=++activityRequest;
 const active=()=>request===activityRequest&&readState().adminAuthenticated;
 activityButton.disabled=true;activityStatus.textContent=tr('activity.loading','Chargement…');
 try{
  const response=await apiFetch('/api/dashboard/activity',{credentials:'same-origin',cache:'no-store'});
  if(!response.ok)throw Error(tr('activity.unavailable','Historique indisponible'));
  const data=await response.json();if(!active())return;
  if(!Array.isArray(data?.sources))throw Error(tr('activity.invalidResponse','Historique : réponse invalide'));
  const sources=data.sources.filter(s=>s&&['Radarr','Sonarr'].includes(s.source));
  if(!sources.length)throw Error(tr('activity.noSources','Historique : aucune source exploitable'));
  activityRows=sources.flatMap(s=>Array.isArray(s.items)?s.items.filter(r=>r&&typeof r==='object'&&!Array.isArray(r)).map(r=>({...r,source:s.source})):[])
   .sort((a,b)=>(Date.parse(b.date)||0)-(Date.parse(a.date)||0));
  activityExpanded=false;drawActivity();
  activityStatus.textContent=sources.map(s=>s.source+' : '+(s.status==='ok'?tr('activity.loaded','historique chargé'):s.status==='unconfigured'?tr('activity.unconfigured','non configuré'):tr('activity.unreachable','indisponible'))).join(' · ')+(activityRows.length?'':' · '+tr('activity.none','Aucun événement affichable.'));
 }catch(e){if(active()){activityStatus.textContent=e.message||tr('activity.unavailable','Historique indisponible');}}
 finally{if(active())activityButton.disabled=false;}
}
activityButton.addEventListener('click',loadDashboardActivity);
activityToggle.addEventListener('click',()=>{activityExpanded=!activityExpanded;drawActivity();});
function renderDashboard(){
 drawActivity();
 const {radarrLoaded,sonarrLoaded,libraryMovies,sonarrSeries,movieObjectivesLoaded,qualityObjectives,qualityObjectivesLoaded,movieObjectives}=readState();
 const put=(id,value)=>{document.getElementById('dash-'+id).textContent=value;};
 const fmt=n=>n.toLocaleString(currentLocale());
 if(!radarrLoaded){for(const id of ['films','missing','storage','upgrade','unknown',...Array.from({length:8},(_,i)=>'quality-'+i),...Array.from({length:5},(_,i)=>'codec-'+i)])put(id,'—');for(let i=0;i<5;i++)document.getElementById('dash-bar-'+i).style.width='0%';}
 if(!sonarrLoaded)for(const id of ['series','episodes','episodes-missing','specials-missing'])put(id,'—');
 if(radarrLoaded){
  const files=libraryMovies.filter(m=>m.hasFile);
  put('films',fmt(files.length));put('missing',fmt(libraryMovies.filter(m=>m.hasFile===false&&m.monitored===true).length));
  const sizes=files.map(m=>m.size).filter(n=>typeof n==='number'&&n>=0);
  put('storage',sizes.length===files.length?(sizes.reduce((a,b)=>a+b,0)/1e12).toLocaleString(currentLocale(),{maximumFractionDigits:2})+' To':'—');
  const quality=[0,0,0,0,0,0,0,0];
  for(const m of files){
   const q=String(m.quality||'').toLowerCase();
   quality[q.includes('2160')?0:q.includes('1080')?1:q.includes('720')?2:3]++;
   const range=[m.videoDynamicRange,m.videoDynamicRangeType].filter(Boolean).join(' ').toLowerCase();
   if(/dolby|dovi|\bdv\b/.test(range))quality[4]++;
   if(/hdr10\+|hdr10plus/.test(range))quality[5]++;
   if(/hdr10(?!\+|plus)/.test(range))quality[6]++;
   if(/\bsdr\b/.test(range))quality[7]++;
  }
  quality.forEach((n,i)=>put('quality-'+i,fmt(n)));
  const matches=movieObjectivesLoaded?files.map(assessMovie):[];
  put('upgrade',movieObjectivesLoaded&&(qualityObjectives.length||Object.keys(movieObjectives).length)?fmt(matches.filter(a=>a.status==='upgrade').length):'—');
  put('unknown',movieObjectivesLoaded&&(qualityObjectives.length||Object.keys(movieObjectives).length)?fmt(matches.filter(a=>a.status==='unknown').length):'—');
  document.getElementById('dash-quality-info').textContent=!qualityObjectivesLoaded?tr('dashboard.objectivesPending','Objectifs en attente.'):!(qualityObjectives.length||Object.keys(movieObjectives).length)?tr('dashboard.configureCriteria','Configure tes critères dans Intégrations → Radarr.'):tr('dashboard.comparison','Comparaison sur '+fmt(files.length)+' films présents, sans téléchargement automatique.',{count:fmt(files.length)});
  const counts=[0,0,0,0,0];
  for(const m of files)counts[movieCodecCategory(m)]++;
  counts.forEach((n,i)=>{put('codec-'+i,fmt(n));document.getElementById('dash-bar-'+i).style.width=(files.length?n/files.length*100:0)+'%';});
 }
 if(sonarrLoaded){
  put('series',fmt(sonarrSeries.length));
  let present=0,missing=0,specials=0,complete=true;
  for(const series of sonarrSeries){if(!Array.isArray(series.seasons)){complete=false;continue;}for(const season of series.seasons){const st=season.statistics;if(!st||!Number.isFinite(st.episodeFileCount)||!Number.isFinite(st.episodeCount)){complete=false;continue;}present+=st.episodeFileCount;const n=Math.max(0,st.episodeCount-st.episodeFileCount);if(season.seasonNumber===0)specials+=n;else missing+=n;}}
  // Sonarr counts files, not necessarily individual episodes (multi-episode files).
  put('episodes',complete?fmt(present):'—');put('episodes-missing',complete?fmt(missing):'—');put('specials-missing',complete?fmt(specials):'—');
 }
 put('feedback',radarrLoaded&&sonarrLoaded?tr('dashboard.dataBoth','Données Radarr et Sonarr chargées.'):radarrLoaded?tr('dashboard.dataRadarr','Radarr chargé · Sonarr en attente.'):sonarrLoaded?tr('dashboard.dataSonarr','Sonarr chargé · Radarr en attente.'):tr('dashboard.dataPending','Radarr et Sonarr en attente…'));
}

document.addEventListener('vision:language',()=>{
 if(!readState().adminAuthenticated)return;
 renderDashboard();
});
return {loadDashboardActivity,renderDashboard,clearDashboardActivity};
}
