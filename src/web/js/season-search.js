import {setTranslatedLabel,translate as tr} from './i18n.js';
import { apiFetch } from '../api.js';
import { openReleasePanel } from './release-panel.js';
import { sonarrSeasonProjection, sonarrScoreLabel } from './sonarr-analysis.js';

export function createSeasonSearch({id,item,request,picker,seasons,inventory,settings,isCurrent,showSonarrEpisodeReleases}){
  function appendProjection(card,season,release){
   const v=sonarrSeasonProjection(seasons.get(season)||[],inventory,settings.value,item,release);
   const projection=document.createElement('small');
   projection.textContent=tr('season-search.projectedScore',"Projection si tous les épisodes étaient couverts : {score} · {count} épisode(s) · {unconfigured} sans objectifs évaluables",{score:sonarrScoreLabel(v),count:v.episodes,unconfigured:v.unconfigured});card.append(projection);
   const current=document.createElement('small');current.textContent=tr('season-search.existingFiles',"Fichiers présents : {score} · Périmètre différent, aucun gain ni économie certifiés",{score:sonarrScoreLabel(v.current)});card.append(current);
  }
  const prowlarrSeasonSearch=document.createElement('button');prowlarrSeasonSearch.type='button';setTranslatedLabel(prowlarrSeasonSearch,'sonarr.analysis.find',"Chercher la saison sur Prowlarr (lecture seule)");
  let prowlarrSeasonStatus=document.createElement('p');prowlarrSeasonStatus.className='muted';
  let prowlarrSeasonResults=document.createElement('div');prowlarrSeasonResults.className='library-grid';
  let prowlarrSeasonToken=0;
  prowlarrSeasonSearch.addEventListener('click',async()=>{
   if(prowlarrSeasonSearch.disabled||!prowlarrSeasonSearch.isConnected||!isCurrent(id,request))return;
   const token=++prowlarrSeasonToken;
   const season=Number(picker.value);
   prowlarrSeasonStatus=document.createElement('p');prowlarrSeasonStatus.className='muted';
   prowlarrSeasonResults=document.createElement('div');prowlarrSeasonResults.className='library-grid';
   const seasonPanel=openReleasePanel('Prowlarr · '+(item.title||'Série')+' · Saison '+season);
   seasonPanel.append(prowlarrSeasonStatus,prowlarrSeasonResults);
   prowlarrSeasonSearch.disabled=true;prowlarrSeasonStatus.textContent=tr('library.feedback.searchingProwlarr',"Recherche Prowlarr en cours…");prowlarrSeasonResults.replaceChildren();
   try{
    const response=await apiFetch('/api/prowlarr/series/'+encodeURIComponent(id)+'/seasons/'+encodeURIComponent(season)+'/releases',{credentials:'same-origin',cache:'no-store'});
    const data=await response.json();if(!response.ok)throw Error(data.error||'Recherche Prowlarr indisponible');
    if(token!==prowlarrSeasonToken||!isCurrent(id,request)||!seasonPanel.isConnected)return;
    if(!Array.isArray(data.releases))throw Error('Format des résultats Prowlarr inattendu');
    prowlarrSeasonStatus.textContent=tr('sonarr.seasonSearch.candidates',"Pistes avec marqueur de saison : {count}",{count:data.releases.length})
     +(Number.isFinite(data.total)?tr('library.sonarr.totalResults'," · Résultats Prowlarr : {total}",{total:data.total}):'')
     +(data.truncated?tr('sonarr.seasonSearch.limited'," · liste limitée"):'')+tr('sonarr.seasonSearch.unverified'," · Non vérifiées, aucun téléchargement");
    for(const release of data.releases){
     const card=document.createElement('article');card.className='library-card';
     const title=document.createElement('strong');title.textContent=release.title||tr('library.presentation.untitledRelease',"Release sans titre");
     const details=document.createElement('small');details.textContent=[release.indexer||'Indexeur inconnu',Number.isFinite(release.size)?(release.size/1073741824).toFixed(2)+' Gio':null,release.seeders==null?null:release.seeders+' seeders'].filter(Boolean).join(' · ');
     const warning=document.createElement('small');warning.textContent=
      (release.releaseKind==='possible_season_pack'?tr('sonarr.analysis.possiblePack',"Pack de saison potentiel"):release.releaseKind==='episode'?tr('sonarr.analysis.singleEpisode',"Épisode individuel"):'Piste Prowlarr')+' · Non vérifié · Aucun téléchargement possible';
     card.append(title,details,warning);
     if(release.releaseKind==='possible_season_pack')appendProjection(card,season,release);
     prowlarrSeasonResults.append(card);
    }
   }catch(err){if(token===prowlarrSeasonToken&&isCurrent(id,request))prowlarrSeasonStatus.textContent=err.message||'Recherche impossible';}
   finally{if(token===prowlarrSeasonToken&&isCurrent(id,request))prowlarrSeasonSearch.disabled=false;}
  });
  picker.addEventListener('change',()=>{prowlarrSeasonToken++;prowlarrSeasonSearch.disabled=false;prowlarrSeasonResults.replaceChildren();prowlarrSeasonStatus.textContent='';});
  const packSearch=document.createElement('button');packSearch.type='button';setTranslatedLabel(packSearch,'sonarr.analysis.findPacks',"Rechercher les releases de saison Sonarr (lecture seule)");
  let packStatus=document.createElement('p');packStatus.className='muted';
  let packResults=document.createElement('div');packResults.className='library-grid';
  let packSearchToken=0;
  packSearch.addEventListener('click',async()=>{
   if(packSearch.disabled||!packSearch.isConnected||!isCurrent(id,request))return;
   const token=++packSearchToken;
   const season=Number(picker.value);
   packStatus=document.createElement('p');packStatus.className='muted';
   packResults=document.createElement('div');packResults.className='library-grid';
   const seasonPanel=openReleasePanel('Sonarr · '+(item.title||'Série')+' · Saison '+season);
   seasonPanel.append(packStatus,packResults);
   packSearch.disabled=true;packStatus.textContent=tr('sonarr.analysis.searching',"Recherche de saison Sonarr en cours…");packResults.replaceChildren();
   try{
    const response=await apiFetch('/api/sonarr/series/'+encodeURIComponent(id)+'/seasons/'+encodeURIComponent(season)+'/releases',{credentials:'same-origin',cache:'no-store'});
    const data=await response.json();if(!response.ok)throw Error(data.error||'Recherche de saison indisponible');
    if(token!==packSearchToken||!isCurrent(id,request)||!seasonPanel.isConnected)return;
    if(!Array.isArray(data.releases))throw Error('Format des résultats Sonarr inattendu');
    packStatus.textContent=tr('sonarr.seasonSearch.releases',"Releases avec marqueur de saison : {count}",{count:data.releases.length})
     +(Number.isFinite(data.total)?tr('sonarr.seasonSearch.totalSonarr'," · Résultats Sonarr : {total}",{total:data.total}):'')
     +(data.truncated?tr('sonarr.seasonSearch.limited'," · liste limitée"):'')+tr('sonarr.seasonSearch.unconfirmed'," · Non certifiées, aucun téléchargement");
    for(const release of data.releases){
     const card=document.createElement('article');card.className='library-card';
     const title=document.createElement('strong');title.textContent=release.title||tr('library.presentation.untitledRelease',"Release sans titre");
     const details=document.createElement('small');details.textContent=[release.indexer||'Indexeur inconnu',release.quality||null,Number.isFinite(release.size)?(release.size/1073741824).toFixed(2)+' Gio':null,release.seeders==null?null:release.seeders+' seeders'].filter(Boolean).join(' · ');
     const note=document.createElement('small');setTranslatedLabel(note,'library.search.unverifiedPack',"Résultat de recherche de saison non vérifié comme pack · Sélection indisponible");
     card.append(title,details,note);
     appendProjection(card,season,release);
     packResults.append(card);
    }
   }catch(err){if(token===packSearchToken&&isCurrent(id,request))packStatus.textContent=err.message||'Recherche impossible';}
   finally{if(token===packSearchToken&&isCurrent(id,request))packSearch.disabled=false;}
  });
  picker.addEventListener('change',()=>{packSearchToken++;packSearch.disabled=false;packResults.replaceChildren();packStatus.textContent='';});
  const seasonSearch=document.createElement('button');seasonSearch.type='button';setTranslatedLabel(seasonSearch,'sonarr.analysis.findEpisodes',"Rechercher les releases de toute la saison (lecture seule)");
  let seasonSearchStatus=document.createElement('p');seasonSearchStatus.className='muted';
  let seasonSearchResults=document.createElement('div');seasonSearchResults.className='library-grid';
  let seasonSearchToken=0;
  async function searchWholeSeason(){
   if(seasonSearch.disabled||!seasonSearch.isConnected||!isCurrent(id,request))return;
   const season=Number(picker.value);
   const selectedEpisodes=(seasons.get(season)||[]).filter(ep=>Number.isSafeInteger(Number(ep.id))&&Number(ep.id)>0);
   const token=++seasonSearchToken;
   seasonSearchStatus=document.createElement('p');seasonSearchStatus.className='muted';
   seasonSearchResults=document.createElement('div');seasonSearchResults.className='library-grid';
   const scanPanel=openReleasePanel('Sonarr · '+(item.title||'Série')+' · Scan saison '+season);
   scanPanel.append(seasonSearchStatus,seasonSearchResults);
   seasonSearchResults.replaceChildren();
   if(!selectedEpisodes.length){seasonSearchStatus.textContent=tr('library.search.noValidEpisode',"Aucun épisode valide dans cette saison.");return;}
   seasonSearch.disabled=true;
   seasonSearchStatus.textContent=tr('sonarr.seasonSearch.searchingEpisodes',"Recherche de {count} épisodes (aucun téléchargement)…",{count:selectedEpisodes.length});
   let next=0,completed=0,failures=0,found=0;
   const worker=async()=>{
    while(next<selectedEpisodes.length){
     if(token!==seasonSearchToken||!isCurrent(id,request)||!scanPanel.isConnected)return;
     const ep=selectedEpisodes[next++];
     try{
      const response=await apiFetch('/api/sonarr/series/'+encodeURIComponent(id)+'/episodes/'+encodeURIComponent(ep.id)+'/releases',{credentials:'same-origin',cache:'no-store'});
      const data=await response.json();if(!response.ok)throw Error(data.error||'Erreur Sonarr');if(!Array.isArray(data.releases))throw Error('Format des releases Sonarr inattendu');
      if(token!==seasonSearchToken||!isCurrent(id,request)||!scanPanel.isConnected)return;
      const releases=Array.isArray(data.releases)?data.releases:[];found+=releases.length;
      const summary=document.createElement('article');summary.className='library-card';
      const label=document.createElement('strong');label.textContent=tr('library.presentation.episodeNumber',"Épisode {number}",{number:ep.episodeNumber})+' · '+(ep.title||tr('library.presentation.untitled',"Sans titre"));
      const detail=document.createElement('small');detail.textContent=releases.length+' release(s)'
     +(data.truncated?' · liste limitée par Sonarr':'');
      summary.append(label,detail);
      if(releases.length){
       const inspect=document.createElement('button');inspect.type='button';setTranslatedLabel(inspect,'sonarr.analysis.inspect',"Voir les releases et choisir manuellement");
       inspect.addEventListener('click',async()=>{
        if(token!==seasonSearchToken||!isCurrent(id,request)||!scanPanel.isConnected)return;
        const candidates=openReleasePanel('Sonarr · '+(item.title||'Série')+' · Épisode '+ep.episodeNumber);
        inspect.disabled=true;
        try{await showSonarrEpisodeReleases(id,ep,candidates,request,{inventory,settings,item});}
        finally{if(inspect.isConnected)inspect.disabled=false;}
       });
       summary.append(inspect);
      }
      seasonSearchResults.append(summary);
     }catch(err){
      if(token!==seasonSearchToken||!isCurrent(id,request)||!scanPanel.isConnected)return;
      failures++;const summary=document.createElement('p');summary.className='muted';summary.textContent=tr('library.presentation.episodeNumber',"Épisode {number}",{number:ep.episodeNumber})+' : '+(err.message||'Recherche indisponible');seasonSearchResults.append(summary);
     }
     completed++;seasonSearchStatus.textContent=tr('sonarr.seasonSearch.progress',"{done}/{total} épisodes · {found} releases · {failed} erreur(s) · aucun téléchargement",{done:completed,total:selectedEpisodes.length,found,failed:failures});
    }
   };
   try{await Promise.all(Array.from({length:Math.min(3,selectedEpisodes.length)},()=>worker()));}
   finally{if(token===seasonSearchToken&&isCurrent(id,request))seasonSearch.disabled=false;}
  }
  seasonSearch.addEventListener('click',searchWholeSeason);
  picker.addEventListener('change',()=>{seasonSearchToken++;seasonSearch.disabled=false;seasonSearchResults.replaceChildren();seasonSearchStatus.textContent='';});
return {packSearch,packStatus,packResults,prowlarrSeasonSearch,prowlarrSeasonStatus,prowlarrSeasonResults,seasonSearch,seasonSearchStatus,seasonSearchResults};
}
