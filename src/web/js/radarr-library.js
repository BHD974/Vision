import {setTranslatedLabel,translate as tr} from './i18n.js';
import { apiFetch } from '../api.js';
import { rootGroups, rootMatches, renderRootTabs, setRefreshLoading } from './dom.js';
import { movieCodecCategory } from './quality.js';

export function createRadarrLibrary(isAuthenticated, assessMovie, refreshLibraryGoalRoots, showMovieDetails, renderDashboard, setDashboardService){
const button=document.getElementById('vision-load');
const results=document.getElementById('radarr-results');
const librarySummary=document.getElementById('library-summary');
let generation=0;
let radarrLoaded=false,radarrLoading=false,libraryMovies=[],libraryRoots=[],libraryPage=0,selectedRoot=null;

// Quality objectives are per-installation, never hard-coded to an individual's release names.
for(let i=0;i<5;i++)document.getElementById('dash-codec-link-'+i).addEventListener('click',()=>{openQualityFilter('all');document.getElementById('library-codec').value=String(i);renderLibrary();});
document.getElementById('library-codec').addEventListener('change',()=>{libraryPage=0;renderLibrary();});
function openQualityFilter(filter){
 selectedRoot=null;
 dashboardMissingOnly=false;
 document.getElementById('library-presence').value='present';
 document.getElementById('library-upgrade').value=filter;
 document.getElementById('library-search').value='';
 for(const id of ['library-quality','library-hdr','library-imax','library-codec'])document.getElementById(id).value='all';
 document.getElementById('library-options').hidden=false;
 libraryPage=0;renderLibrary();
}
document.getElementById('dash-upgrade-link').addEventListener('click',()=>openQualityFilter('upgrade'));
document.getElementById('dash-unknown-link').addEventListener('click',()=>openQualityFilter('unknown'));
document.getElementById('library-upgrade').addEventListener('change',()=>{libraryPage=0;renderLibrary();});

const pageSize=48;
let dashboardMissingOnly=false;
document.getElementById('dash-missing-link').addEventListener('click',()=>{selectedRoot=null;dashboardMissingOnly=true;document.getElementById('library-presence').value='missing';document.getElementById('library-search').value='';for(const id of ['library-quality','library-hdr','library-imax','library-codec'])document.getElementById(id).value='all';document.getElementById('library-upgrade').value='all';document.getElementById('library-options').hidden=false;libraryPage=0;renderLibrary();});
document.getElementById('library-presence').addEventListener('change',()=>{dashboardMissingOnly=false;renderLibrary();});
function renderLibrary(){
 refreshLibraryGoalRoots();
 const term=document.getElementById('library-search').value.trim().toLocaleLowerCase('fr');
 const presence=document.getElementById('library-presence').value;
 const quality=document.getElementById('library-quality').value;
 const hdr=document.getElementById('library-hdr').value;
 const imax=document.getElementById('library-imax').value;
 const upgrade=document.getElementById('library-upgrade').value;
 const codec=document.getElementById('library-codec').value;
 const groups=rootGroups(libraryRoots,libraryMovies);
 if(!groups.some(g=>g.key===selectedRoot))selectedRoot=null;
 renderRootTabs(document.getElementById('movie-root-tabs'),groups,selectedRoot,key=>{selectedRoot=key;libraryPage=0;renderLibrary();});
 const scoped=selectedRoot===null?libraryMovies:libraryMovies.filter(m=>rootMatches(m,selectedRoot,groups));
 const filtered=scoped.filter(m=>{
  const title=String(m.title||'').toLocaleLowerCase('fr');
  const q=String(m.quality||'').toLowerCase();
  const range=String(m.videoDynamicRange||'').toLowerCase();
  return (codec==='all'||(m.hasFile&&String(movieCodecCategory(m))===codec))&&(!dashboardMissingOnly||m.monitored===true)&&(!term||title.includes(term))&&(presence==='all'||!!m.hasFile===(presence==='present'))&&
   (quality==='all'||(m.hasFile&&q.includes(quality)))&&(hdr==='all'||(m.hasFile&&(hdr==='dolby'?range.includes('dolby'):hdr==='hdr10'?range.includes('hdr10+'):range==='sdr')))&&
   (imax==='all'||String(m.edition||'').toLowerCase().includes('imax'))&&(upgrade==='all'||assessMovie(m).status===upgrade);
 });
 const pages=Math.max(1,Math.ceil(filtered.length/pageSize));libraryPage=Math.min(libraryPage,pages-1);
 librarySummary.textContent=tr("library.radarr.pageSummary","Films · {count} / {total} · Page {page} / {pages}",{count:filtered.length,total:scoped.length,page:libraryPage+1,pages});
 results.replaceChildren();
 if(!filtered.length){results.textContent=tr("library.feedback.noMovies","Aucun film ne correspond aux filtres.");return;}
 const grid=document.createElement('div');grid.className='library-grid';
 for(const movie of filtered.slice(libraryPage*pageSize,(libraryPage+1)*pageSize)){
  const card=document.createElement('article');card.className='library-card';
  if(movie.poster){const poster=document.createElement('img');poster.src=movie.poster;poster.alt=tr('library.presentation.poster',"Affiche de {title}",{title:movie.title||tr('discovery.dynamic.movie',"Film")});poster.loading='lazy';poster.referrerPolicy='no-referrer';card.append(poster);}
  const title=document.createElement('strong');title.textContent=(movie.title||tr('library.presentation.untitled',"Sans titre"))+' ('+(movie.year||'—')+')';
  const info=document.createElement('small');info.textContent=(movie.hasFile?(movie.quality||tr("radarr-library.display.quality","Qualité inconnue")):tr("radarr-library.display.missing","Aucun fichier · Manquant"))+(movie.hasFile?tr("radarr-library.display.present"," · Présent"):'')+(movie.videoDynamicRange?' · '+movie.videoDynamicRange:'');
  const assessment=assessMovie(movie);
  if(assessment.status==='upgrade')info.textContent+=tr("library.radarr.upgrade"," · À améliorer : {details}",{details:assessment.missing.join(' ; ')});
  else if(assessment.status==='unknown')info.textContent+=tr("library.radarr.verify"," · À vérifier : {details}",{details:assessment.unknown.join(' ; ')});
  else if(assessment.status==='satisfied')info.textContent+=tr("library.radarr.satisfied"," · Objectifs atteints");
  const details=document.createElement('button');details.type='button';setTranslatedLabel(details,"library.feedback.detailsUpgrade","Détails et mise à niveau");details.onclick=()=>showMovieDetails(movie);
  card.append(title,info,details);grid.append(card);
 }
 results.append(grid);
 const nav=document.createElement('div');nav.className='library-pages';
 const prev=document.createElement('button');setTranslatedLabel(prev,"common.previous","Précédent");prev.disabled=libraryPage===0;prev.onclick=()=>{libraryPage--;renderLibrary();};
 const next=document.createElement('button');setTranslatedLabel(next,"common.next","Suivant");next.disabled=libraryPage>=pages-1;next.onclick=()=>{libraryPage++;renderLibrary();};
 const label=document.createElement('span');label.textContent=(libraryPage+1)+' / '+pages;
 nav.append(prev,label,next);results.append(nav);
}
for(const id of ['library-search','library-presence','library-quality','library-hdr','library-imax']){
 document.getElementById(id).addEventListener(id==='library-search'?'input':'change',()=>{libraryPage=0;renderLibrary();});
}
document.getElementById('library-options-toggle').addEventListener('click',()=>{
 const el=document.getElementById('library-options');el.hidden=!el.hidden;
});
function clearRadarrLibrary(){
 generation++;radarrLoaded=false;radarrLoading=false;libraryMovies=[];libraryRoots=[];libraryPage=0;selectedRoot=null;dashboardMissingOnly=false;
 results.replaceChildren();librarySummary.textContent='';
 document.getElementById('movie-root-tabs').replaceChildren();setRefreshLoading(button,false);
}
async function loadRadarrMovies(){
 if(radarrLoading)return;
 if(!isAuthenticated()){results.textContent=tr("integrationSettings.signIn","Connecte-toi dans Compte.");location.hash='compte';return;}
 const g=generation,current=()=>isAuthenticated()&&g===generation;
 radarrLoading=true;setRefreshLoading(button,true);
 if(!radarrLoaded)results.textContent=tr("library.feedback.loadingLibrary","Chargement de la bibliothèque…");
 else librarySummary.textContent=tr("library.feedback.refreshingRadarr","Actualisation Radarr en cours · données précédentes conservées.");
 try{
  const response=await apiFetch('/api/radarr/movies',{credentials:'same-origin',cache:'no-store',signal:AbortSignal.timeout(60000)});
  const data=await response.json();
  if(!current())return;
  if(!response.ok)throw new Error(data.error||'Erreur de connexion');
  libraryRoots=Array.isArray(data.roots)?data.roots.filter(v=>typeof v==='string'&&v):[];libraryMovies=Array.isArray(data.movies)?data.movies:[];radarrLoaded=true;renderLibrary();renderDashboard();setDashboardService('radarr','Bibliothèque chargée');
 }catch(e){if(!current())return;if(radarrLoaded){librarySummary.textContent=tr("library.feedback.cachedRadarr","Radarr indisponible · affichage des dernières données chargées.");}
 else {radarrLoaded=false;libraryMovies=[];libraryRoots=[];selectedRoot=null;document.getElementById('movie-root-tabs').replaceChildren();results.textContent=e.message||'Erreur de chargement';}
 setDashboardService('radarr','Lecture indisponible');renderDashboard();}
 finally{if(current()){radarrLoading=false;setRefreshLoading(button,false);}}
}
button.addEventListener('click',loadRadarrMovies);


return {clearRadarrLibrary,renderLibrary,loadRadarrMovies,readRadarrLibrary:()=>({radarrLoaded,libraryMovies,libraryRoots})};
}
