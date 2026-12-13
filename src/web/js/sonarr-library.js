import {setTranslatedLabel,translate as tr,currentLocale} from './i18n.js';
import { apiFetch } from '../api.js';
import { rootGroups, rootMatches, renderRootTabs, setRefreshLoading } from './dom.js';
import { openReleasePanel } from './release-panel.js';
import { createSonarrSearch } from './sonarr-search.js';
import { createSeasonSearch } from './season-search.js';
import { sonarrInventory, sonarrInventoryLabel, sonarrEpisodeAssessment, effectiveSonarrGroups, sonarrQualitySummary, sonarrScoreLabel } from './sonarr-analysis.js';

export function createSonarrLibrary(isAuthenticated,sonarrObjectiveState,sonarrObjectiveEditor,renderDashboard,setDashboardService){
let generation=0;
let sonarrSeries=[],sonarrRoots=[],selectedRoot=null,seriesPage=0,sonarrLoaded=false,sonarrLoading=false;
const SERIES_PAGE_SIZE=48;
const fileSize=bytes=>tr('library.sonarr.gib',"{size} Gio",{size:(bytes/1073741824).toLocaleString(currentLocale(),{minimumFractionDigits:2,maximumFractionDigits:2})});
const localizedText=new WeakMap();
function bindText(element,render){
 localizedText.set(element,render);
 element.dataset.sonarrLabel='';
 element.textContent=render();
}
const seriesResults=document.getElementById('series-results');
const seriesSummary=document.getElementById('series-summary');
const seriesDetails=document.getElementById('series-details');
let selectedSonarrSeriesId=null,sonarrDetailRequest=0;
// Discovery only: Prowlarr candidates are not verified matches or grab actions.
const {showSpecialProwlarrCandidates,showSonarrEpisodeReleases}=createSonarrSearch((id,request)=>request===sonarrDetailRequest&&selectedSonarrSeriesId===id);
async function showSonarrEpisodes(item){
 const id=Number(item.id);
 if(!isAuthenticated()||!Number.isSafeInteger(id)||id<=0)return;
 const request=++sonarrDetailRequest;
 selectedSonarrSeriesId=id;
 seriesDetails.hidden=false;
 seriesDetails.replaceChildren();
 const heading=document.createElement('h3');heading.textContent=item.title||tr('storage.runtime.series',"Série");
 const status=document.createElement('p');status.className='muted';status.textContent=tr("library.feedback.loadingEpisodes","Chargement des épisodes…");
 seriesDetails.append(heading,status);
 seriesDetails.scrollIntoView({behavior:'smooth',block:'start'});
 try{
  const response=await apiFetch('/api/sonarr/series/'+encodeURIComponent(id)+'/episodes',{credentials:'same-origin',cache:'no-store'});
  const data=await response.json();
  if(!response.ok)throw Error(data.error||'Épisodes indisponibles');
  if(request!==sonarrDetailRequest||selectedSonarrSeriesId!==id)return;
  const episodes=Array.isArray(data.episodes)?data.episodes:[];
  const seasons=new Map();
  for(const ep of episodes){
   const season=Number(ep.seasonNumber);
   if(!Number.isInteger(season)||season<0)continue;
   if(!seasons.has(season))seasons.set(season,[]);
   seasons.get(season).push(ep);
  }
  const settings=sonarrObjectiveState;
  try{const res=await apiFetch('/api/sonarr/objectives',{credentials:'same-origin',cache:'no-store'});if(!res.ok)throw Error('Objectifs Sonarr indisponibles');const value=await res.json();if(request===sonarrDetailRequest&&!settings.busy)settings.value=value;}catch{if(request===sonarrDetailRequest&&!settings.busy)settings.value=null;}
  if(request!==sonarrDetailRequest||selectedSonarrSeriesId!==id)return;
  seriesDetails.append(sonarrObjectiveEditor(tr('library.presentation.globalObjectives',"Objectifs globaux Sonarr"),{scope:'global'},'global',{},null,null,settings));
  if(item.rootFolderPath)seriesDetails.append(sonarrObjectiveEditor(tr('library.presentation.libraryObjectives',"Objectifs bibliothèque"),{scope:'library',root:item.rootFolderPath},'library:'+item.rootFolderPath,{rootFolderPath:item.rootFolderPath},null,null,settings));
  seriesDetails.append(sonarrObjectiveEditor(tr('library.presentation.seriesObjectives',"Objectifs série"),{scope:'series',series_id:id},'series:'+id,item,null,null,settings));
  const inventory=sonarrInventory(data);
  const seriesScore=document.createElement('p');seriesDetails.append(seriesScore);
  const seasonScore=document.createElement('p');
  const scoreUpdates=[];
  settings.onChange=()=>{if(request!==sonarrDetailRequest||!seriesScore.isConnected)return;const summary=sonarrQualitySummary(episodes,inventory,settings.value,item);seriesScore.textContent=sonarrScoreLabel(summary)+' · '+tr("library.sonarr.unscored","Épisodes présents sans note : {count}",{count:summary.unscored});for(const update of scoreUpdates)update();};
  settings.onChange();
  bindText(status,()=>tr('downloads.episodesSuffix',' · {count} épisodes',{count:episodes.length}).replace(/^\s*·\s*/,'')+' · '+sonarrInventoryLabel(inventory.summary(episodes))+' · '+tr('common.readOnly','Lecture seule'));
  if(!seasons.size){const empty=document.createElement('p');empty.textContent=tr("library.feedback.noEpisodes","Aucun épisode trouvé.");seriesDetails.append(empty);return;}
  const picker=document.createElement('select');picker.setAttribute('aria-label',tr('library.presentation.chooseSeason',"Choisir une saison"));
  const listing=document.createElement('div');listing.className='library-grid';
  const seasonSummary=document.createElement('p');seasonSummary.className='muted';
  for(const number of [...seasons.keys()].sort((a,b)=>a-b)){
   const option=document.createElement('option');option.value=String(number);bindText(option,()=>number===0?tr("sonarr-library.display.specials","Épisodes spéciaux"):tr("library.sonarr.seasonNumber","Saison {number}",{number}));picker.append(option);
  }
  const {packSearch,packStatus,packResults,prowlarrSeasonSearch,prowlarrSeasonStatus,prowlarrSeasonResults,seasonSearch,seasonSearchStatus,seasonSearchResults}=createSeasonSearch({id,item,request,picker,seasons,inventory,settings,isCurrent:(id,request)=>request===sonarrDetailRequest&&selectedSonarrSeriesId===id,showSonarrEpisodeReleases});
  function renderSeason(){
   listing.replaceChildren();scoreUpdates.length=0;
   const selected=Number(picker.value);
   const selectedEpisodes=[...(seasons.get(selected)||[])].sort((a,b)=>Number(a.episodeNumber||0)-Number(b.episodeNumber||0));
   seasonSummary.textContent=sonarrInventoryLabel(inventory.summary(selectedEpisodes));
   scoreUpdates.push(()=>{const v=sonarrQualitySummary(selectedEpisodes,inventory,settings.value,item);seasonScore.textContent=sonarrScoreLabel(v)+' · '+tr("library.sonarr.seasonScores","Épisodes notés : {scored} · sans note : {unscored}",{scored:v.scored,unscored:v.unscored});});
   listing.append(sonarrObjectiveEditor(tr('library.presentation.seasonObjectives',"Objectifs saison"),{scope:'season',series_id:id,season_number:selected},'season:'+id+':'+selected,item,selected,null,settings));
   for(const ep of selectedEpisodes){
    const card=document.createElement('article');card.className='library-card';
    const title=document.createElement('strong');
    bindText(title,()=>tr('library.presentation.episodeNumber',"Épisode {number}",{number:ep.episodeNumber??'?'})+' · '+(ep.title||tr('library.presentation.untitled',"Sans titre")));
    const state=document.createElement('small');bindText(state,()=>({present:tr("sonarr-library.display.present","Disponible dans Sonarr"),missing:tr("sonarr-library.display.missing","Manquant · suivi et diffusé"),future:tr("series.upcoming","À venir"),unmonitored:tr("sonarr-library.display.unmonitored","Non suivi · fichier absent"),unknown:tr("sonarr-library.display.unknown","État indéterminé")})[inventory.state(ep)]);
    card.append(title,state);
    if(Number.isSafeInteger(ep.id)&&ep.id>0)card.append(sonarrObjectiveEditor(tr('library.presentation.episodeObjectives',"Objectifs épisode"),{scope:'episode',series_id:id,episode_id:ep.id},'episode:'+id+':'+ep.id,item,selected,ep.id,settings));
    const file=ep.hasFile===true?inventory.files.get(ep.episodeFileId):null;
    const score=document.createElement('small');card.append(score);
    scoreUpdates.push(()=>{const a=sonarrEpisodeAssessment(ep,file,effectiveSonarrGroups(settings.value,item,selected,ep.id));score.textContent=ep.hasFile===true?sonarrScoreLabel(a.vision):tr("library.sonarr.noFileScore","Vision Score : sans fichier");});
    if(file){
     const technical=document.createElement('small');const m=file.mediaInfo||{};
     const languages=Array.isArray(file.languages)?file.languages.map(l=>l?.name).filter(Boolean).join(', '):'';
     bindText(technical,()=>[file.quality,m.videoCodec,m.resolution,m.videoDynamicRangeType||m.videoDynamicRange,m.audioCodec,languages,Number.isFinite(file.size)?fileSize(file.size):null,(inventory.refs.get(file.id)||0)>1?tr('library.sonarr.sharedFile',"Fichier partagé par {count} épisodes",{count:inventory.refs.get(file.id)}):null].filter(Boolean).join(' · ')||tr('library.sonarr.metadataMissing',"Métadonnées non renseignées"));
     card.append(technical);
    }else if(ep.hasFile===true){const note=document.createElement('small');note.textContent=tr("library.feedback.fileMetadata","Métadonnées du fichier indisponibles");card.append(note);}
    const sonarrSearch=document.createElement('button');sonarrSearch.type='button';
    setTranslatedLabel(sonarrSearch,"library.feedback.searchSonarr","Chercher les releases Sonarr");
    sonarrSearch.addEventListener('click',()=>{
     const sonarrCandidates=openReleasePanel('Sonarr · '+(item.title||tr('storage.runtime.series',"Série"))+' · '+tr('library.presentation.episodeNumber',"Épisode {number}",{number:ep.episodeNumber??'?'})+' · '+(ep.title||''));
     sonarrSearch.disabled=true;
     showSonarrEpisodeReleases(id,ep,sonarrCandidates,request,{inventory,settings,item}).finally(()=>{
      if(sonarrSearch.isConnected)sonarrSearch.disabled=false;
     });
    });
    card.append(sonarrSearch);
    if(selected>0){
     const search=document.createElement('button');search.type='button';setTranslatedLabel(search,"library.feedback.searchEpisode","Chercher cet épisode sur Prowlarr (lecture seule)");
     search.addEventListener('click',async()=>{
      const candidates=openReleasePanel('Prowlarr · '+(item.title||tr('storage.runtime.series',"Série"))+' · '+tr('library.presentation.episodeNumber',"Épisode {number}",{number:ep.episodeNumber??'?'})+' · '+(ep.title||''));
      search.disabled=true;candidates.replaceChildren();
      const progress=document.createElement('p');progress.className='muted';progress.textContent=tr("library.feedback.searchingProwlarr","Recherche Prowlarr en cours…");candidates.append(progress);
      try{
       const response=await apiFetch('/api/prowlarr/series/'+encodeURIComponent(id)+'/episodes/'+encodeURIComponent(ep.id)+'/releases',{credentials:'same-origin',cache:'no-store'});
       const data=await response.json();if(!response.ok)throw Error(data.error||'Recherche Prowlarr indisponible');
       if(request!==sonarrDetailRequest||selectedSonarrSeriesId!==id)return;
       if(!Array.isArray(data.releases))throw Error('Format des résultats Prowlarr inattendu');
       bindText(progress,()=>tr('library.sonarr.episodeCandidates',"Pistes avec marqueur d’épisode : {count}",{count:data.releases.length})+(Number.isFinite(data.total)?tr('library.sonarr.totalResults'," · Résultats Prowlarr : {total}",{total:data.total}):'')+(data.truncated?tr('library.sonarr.limited'," · Liste limitée"):'')+' · '+tr('library.sonarr.unverified',"Non vérifiées, aucun téléchargement"));
       for(const release of data.releases){
        const result=document.createElement('article');result.className='library-card';
        const title=document.createElement('strong');title.textContent=release.title||tr('library.presentation.untitledRelease',"Release sans titre");
        const details=document.createElement('small');details.textContent=[release.indexer||'Indexeur inconnu',Number.isFinite(release.size)?fileSize(release.size):null,release.seeders==null?null:release.seeders+' seeders'].filter(Boolean).join(' · ');
        const note=document.createElement('small');note.textContent=tr("library.feedback.unverifiedProwlarr","Piste Prowlarr non vérifiée · Lecture seule");
        result.append(title,details,note);candidates.append(result);
       }
      }catch(err){if(request===sonarrDetailRequest&&selectedSonarrSeriesId===id)progress.textContent=err.message||'Recherche impossible';}
      finally{if(search.isConnected)search.disabled=false;}
     });
     card.append(search);
    }
    if(selected===0){
     const search=document.createElement('button');search.type='button';setTranslatedLabel(search,"library.feedback.searchProwlarr","Chercher sur Prowlarr (films et séries)");
     search.addEventListener('click',()=>{
      const candidates=openReleasePanel('Prowlarr · '+(item.title||tr('storage.runtime.series',"Série"))+' · '+tr('library.presentation.episodeNumber',"Épisode {number}",{number:ep.episodeNumber??'?'})+' · '+(ep.title||''));
      search.disabled=true;
      showSpecialProwlarrCandidates(id,ep,candidates,request).finally(()=>{if(search.isConnected)search.disabled=false;});
     });
     card.append(search);
    }
    listing.append(card);
   }
   settings.onChange();
  }
  picker.addEventListener('change',renderSeason);
  seriesDetails.append(picker,seasonSummary,seasonScore,packSearch,packStatus,packResults,prowlarrSeasonSearch,prowlarrSeasonStatus,prowlarrSeasonResults,seasonSearch,seasonSearchStatus,seasonSearchResults,listing);renderSeason();
 }catch(err){
  if(request===sonarrDetailRequest&&selectedSonarrSeriesId===id)status.textContent=err.message||'Erreur de chargement';
 }
}
function renderSonarrSeries(){
 const term=document.getElementById('series-search').value.trim().toLocaleLowerCase();
 const groups=rootGroups(sonarrRoots,sonarrSeries);
 if(!groups.some(g=>g.key===selectedRoot))selectedRoot=null;
 renderRootTabs(document.getElementById('series-root-tabs'),groups,selectedRoot,key=>{
  selectedRoot=key;seriesPage=0;selectedSonarrSeriesId=null;++sonarrDetailRequest;
  seriesDetails.hidden=true;seriesDetails.replaceChildren();renderSonarrSeries();
 });
 const scoped=selectedRoot===null?sonarrSeries:sonarrSeries.filter(s=>rootMatches(s,selectedRoot,groups));
 const matching=term?scoped.filter(s=>String(s.title||'').toLocaleLowerCase().includes(term)):scoped;
 const pages=Math.max(1,Math.ceil(matching.length/SERIES_PAGE_SIZE));
 seriesPage=Math.min(seriesPage,pages-1);
 seriesSummary.textContent=tr("library.sonarr.pageSummary","Séries · {count} / {total} · Page {page} / {pages} · Lecture seule",{count:matching.length,total:scoped.length,page:seriesPage+1,pages});
 seriesResults.replaceChildren();
 if(!matching.length){seriesResults.textContent=tr("library.feedback.noSeries","Aucune série à afficher.");return;}
 for(const item of matching.slice(seriesPage*SERIES_PAGE_SIZE,(seriesPage+1)*SERIES_PAGE_SIZE)){
  const card=document.createElement('article');card.className='library-card';
  if(item.poster){const img=document.createElement('img');img.src=item.poster;img.alt=tr('library.presentation.poster',"Affiche de {title}",{title:item.title||tr('storage.runtime.series',"Série")});img.loading='lazy';img.referrerPolicy='no-referrer';card.append(img);}
  const title=document.createElement('strong');title.textContent=item.title||tr('library.presentation.untitledSeries',"Série sans titre");card.append(title);
  const details=document.createElement('small');
  details.textContent=[item.year||null,item.seasonCount==null?null:tr('library.presentation.seasonsCount',"Saisons : {count}",{count:item.seasonCount}),item.status||null].filter(Boolean).join(' · ');
  const open=document.createElement('button');open.type='button';setTranslatedLabel(open,"library.feedback.viewSeasons","Voir les saisons et épisodes");open.addEventListener('click',()=>showSonarrEpisodes(item));
  card.append(details,open);seriesResults.append(card);
 }
 const nav=document.createElement('div');nav.className='library-pages';
 for(const [label,delta,disabled] of [[tr('common.previous','Précédent'),-1,seriesPage===0],[tr('common.next','Suivant'),1,seriesPage>=pages-1]]){
  const button=document.createElement('button');button.type='button';button.textContent=label;button.disabled=disabled;
  button.addEventListener('click',()=>{seriesPage+=delta;renderSonarrSeries();});nav.append(button);
 }
 seriesResults.append(nav);
}
function clearSonarrLibrary(){
 generation++;sonarrDetailRequest++;selectedSonarrSeriesId=null;
 sonarrLoaded=false;sonarrLoading=false;sonarrSeries=[];sonarrRoots=[];selectedRoot=null;seriesPage=0;
 seriesResults.replaceChildren();seriesSummary.textContent='';seriesDetails.replaceChildren();seriesDetails.hidden=true;
 document.getElementById('series-root-tabs').replaceChildren();
 setRefreshLoading(document.getElementById('series-refresh'),false);
}
async function loadSonarrSeries(){
 if(sonarrLoading||!isAuthenticated())return;
 const g=generation,current=()=>isAuthenticated()&&g===generation;
 sonarrLoading=true;const refresh=document.getElementById('series-refresh');setRefreshLoading(refresh,true);
 seriesSummary.textContent=tr('common.loading','Chargement…');
 try{
  const response=await apiFetch('/api/sonarr/series',{credentials:'same-origin',cache:'no-store',signal:AbortSignal.timeout(60000)});
  const data=await response.json();if(!current())return;if(!response.ok)throw Error(data.error||'Sonarr inaccessible');
  sonarrRoots=Array.isArray(data.roots)?data.roots:[];sonarrSeries=Array.isArray(data.series)?data.series:[];sonarrLoaded=true;renderSonarrSeries();renderDashboard();setDashboardService('sonarr','Bibliothèque chargée');
 }catch(err){if(!current())return;if(sonarrLoaded){seriesSummary.textContent=tr("library.feedback.cachedSonarr","Sonarr indisponible · affichage des dernières données chargées.");}
 else {sonarrLoaded=false;sonarrSeries=[];sonarrRoots=[];selectedRoot=null;document.getElementById('series-root-tabs').replaceChildren();seriesSummary.textContent=err.message||'Impossible de charger Sonarr';seriesResults.replaceChildren();}
 setDashboardService('sonarr','Lecture indisponible');renderDashboard();}
 finally{if(current()){sonarrLoading=false;setRefreshLoading(refresh,false);}}
}
document.addEventListener('vision:language',()=>{
 if(!isAuthenticated())return;
 if(sonarrLoaded)renderSonarrSeries();
 for(const element of document.querySelectorAll('[data-sonarr-label]')){
  const render=localizedText.get(element);
  if(render)element.textContent=render();
 }
 sonarrObjectiveState.onChange?.();
});
document.getElementById('series-refresh').addEventListener('click',loadSonarrSeries);
document.getElementById('series-search').addEventListener('input',()=>{if(sonarrLoaded){seriesPage=0;renderSonarrSeries();}});

return {clearSonarrLibrary,loadSonarrSeries,readSonarrLibrary:()=>({sonarrLoaded,sonarrSeries})};
}
