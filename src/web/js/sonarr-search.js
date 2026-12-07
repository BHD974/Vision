import {setTranslatedLabel,translate as tr} from './i18n.js';
import { apiFetch } from '../api.js';
import { validProwlarrIdentity, prowlarrVerification, validGrabIdentity, confirmedRelease } from './release-identity.js';
import { effectiveSonarrGroups, sonarrReleaseComparison, sonarrScoreLabel, sonarrReleaseRecommendation } from './sonarr-analysis.js';
import { describeVisionComparison } from './quality.js';

export function createSonarrSearch(isCurrent){
async function showSpecialProwlarrCandidates(seriesId,episode,container,detailRequest){
 const episodeId=Number(episode.id);
 if(!isCurrent(seriesId,detailRequest)||!container.isConnected||!Number.isSafeInteger(episodeId)||episodeId<=0)return;
 container.replaceChildren();
 const status=document.createElement('p');status.className='muted';status.textContent=tr('library.feedback.searchingProwlarr',"Recherche Prowlarr en cours…");container.append(status);
 try{
  const response=await apiFetch('/api/prowlarr/series/'+encodeURIComponent(seriesId)+'/specials/'+encodeURIComponent(episodeId)+'/releases',{credentials:'same-origin',cache:'no-store'});
  const data=await response.json();if(!response.ok)throw Error(data.error||'Recherche Prowlarr indisponible');
  if(!isCurrent(seriesId,detailRequest)||!container.isConnected)return;
  const candidates=Array.isArray(data.releases)?data.releases:[];
  status.textContent=tr('sonarr.search.prowlarrSummary',"{count} release(s) Prowlarr · Pistes classées par indices · Envoi au client Prowlarr sélectionné · Import Sonarr manuel.",{count:candidates.length})
   +(data.deadlineReached?' · '+tr('sonarr.search.deadline',"Délai global atteint : résultats partiels"):'')
   +(data.failedQueries?' · '+tr('sonarr.search.failedQueries',"{count} recherche(s) échouée(s)",{count:data.failedQueries}):'');
  if(!candidates.length)return;
  const list=document.createElement('div');list.className='library-grid';
  for(const release of candidates){
   const card=document.createElement('article');card.className='library-card';
   const title=document.createElement('strong');title.textContent=release.title||tr('library.presentation.untitledRelease',"Release sans titre");
   const meta=document.createElement('small');
   meta.textContent=[release.indexer||'Indexeur inconnu',Number.isFinite(release.size)?(release.size/1073741824).toFixed(2)+' Gio':null,release.seeders==null?null:release.seeders+' seeders',release.protocol||null].filter(Boolean).join(' · ');
   const clues=Array.isArray(release.matchClues)?release.matchClues:[];
   const labels=[];
   if(clues.includes('episode_title'))labels.push(tr('sonarr-search.display.episodeTitleFound',"Titre de l’épisode repéré"));
   if(clues.includes('series_title'))labels.push(tr('sonarr-search.display.seriesTitleFound',"Titre de la série repéré"));
   if(clues.includes('alternate_series_title'))labels.push(tr('sonarr-search.display.alternateSeriesTitleFound',"Titre alternatif de la série repéré"));
   if(clues.includes('special_episode_number'))labels.push(tr('sonarr-search.display.s00e0xNumberingFound',"Numérotation S00E / 0x repérée"));
   const evidence=document.createElement('small');
   const rank=Number(release.clueRank)||0;
   const category=rank===3?tr('sonarr-search.display.possibleMatchByEpisodeTitle',"Piste : titre de l’épisode"):rank===2?tr('sonarr-search.display.possibleMatchBySeriesAndSpecialNumber',"Piste : série et numéro spécial"):rank===1?tr('sonarr-search.display.possibleMatchBySeriesTitle',"Piste : titre de la série"):tr('sonarr-search.display.noTitleOrSeriesClues',"Piste : sans indice de titre ou série");
   evidence.textContent=category+' · '+(labels.length?tr('sonarr-search.display.clues',"Indices : ")+labels.join(' · '):tr('sonarr-search.display.noTitleCluesFound',"Aucun indice de titre détecté"));
   const warning=document.createElement('small');
   setTranslatedLabel(warning,'library.search.manualMatch',"Sélection manuelle : le téléchargement ne prouve pas l’association à cet épisode. Import Sonarr à effectuer toi-même.");
   card.append(title,meta,evidence,warning);
   if(validProwlarrIdentity(release) && release.protocol==='torrent'){
    const send=document.createElement('button');send.type='button';setTranslatedLabel(send,'interface.feedback.download',"Télécharger");
    const feedback=document.createElement('small');
    send.addEventListener('click',async()=>{
     if(send.disabled||!isCurrent(seriesId,detailRequest)||!card.isConnected)return;
     if(!window.confirm(tr('sonarr-search.confirmProwlarr',"Envoyer ce torrent au client Prowlarr sélectionné ?\n\n{title}\n\nL’import dans Sonarr restera manuel.",{title:release.title})))return;
     if(send.disabled||!isCurrent(seriesId,detailRequest)||!card.isConnected)return;
     send.disabled=true;let sent=false;feedback.textContent=tr('library.search.sendingProwlarr',"Vérification du client et envoi Prowlarr…");
     try{
      const response=await apiFetch('/api/prowlarr/series/'+encodeURIComponent(seriesId)+'/specials/'+encodeURIComponent(episodeId)+'/grab',{
       method:'POST',credentials:'same-origin',headers:{'Content-Type':'application/json'},
       body:JSON.stringify(prowlarrVerification(release))
      });
      const result=await response.json();if(!response.ok)throw Error(result.error||tr('library.search.prowlarrRejected',"Envoi Prowlarr refusé"));
      if(!isCurrent(seriesId,detailRequest)||!card.isConnected)return;
      feedback.textContent=tr('library.search.prowlarrSent',"Envoyé au client Prowlarr sélectionné. Import Sonarr manuel après téléchargement.");
      setTranslatedLabel(send,'interface.feedback.sent',"Envoyé");sent=true;
     }catch(err){if(isCurrent(seriesId,detailRequest)&&card.isConnected)feedback.textContent=(err.message||tr('sonarr-search.display.unableToSend',"Envoi impossible"))+tr('sonarr-search.display.CheckProwlarrHistoryBeforeRetrying'," · Vérifie l’historique Prowlarr avant de réessayer.");}
     finally{if(isCurrent(seriesId,detailRequest)&&send.isConnected&&!sent)send.disabled=false;}
    });
    card.append(send,feedback);
   }


   list.append(card);
  }
  container.append(list);
 }catch(err){
  if(isCurrent(seriesId,detailRequest)&&container.isConnected)status.textContent=err.message||'Recherche impossible';
 }
}
async function showSonarrEpisodeReleases(seriesId,episode,container,detailRequest,context=null){
 const episodeId=Number(episode.id);
 if(!isCurrent(seriesId,detailRequest)||!container.isConnected||!Number.isSafeInteger(episodeId)||episodeId<=0)return;
 container.hidden=false;
 container.replaceChildren();
 const status=document.createElement('p');status.className='muted';status.textContent=tr('interface.feedback.searchSonarr',"Recherche Sonarr en cours…");
 container.append(status);
 try{
  const response=await apiFetch('/api/sonarr/series/'+encodeURIComponent(seriesId)+'/episodes/'+encodeURIComponent(episodeId)+'/releases',{credentials:'same-origin',cache:'no-store'});
  const data=await response.json();
  if(!response.ok)throw Error(data.error||'Recherche Sonarr indisponible');
  if(!isCurrent(seriesId,detailRequest)||!container.isConnected)return;
  const releases=Array.isArray(data.releases)?data.releases:[];
  status.textContent=tr('sonarr-search.releaseCount',"{count} release(s) Sonarr · Sélection manuelle uniquement",{count:releases.length});
  if(!releases.length)return;
  const list=document.createElement('div');list.className='library-grid';
  for(const release of releases){
   const card=document.createElement('article');card.className='library-card';
   const name=document.createElement('strong');name.textContent=release.title||tr('library.presentation.untitledRelease',"Release sans titre");
   const quality=typeof release.quality==='string'?release.quality:(release.quality?.quality?.name||release.quality?.name||'Qualité inconnue');
   const meta=document.createElement('small');
   const size=Number(release.size);
   meta.textContent=[quality,release.indexer||null,Number.isFinite(size)&&size>0?(size/1073741824).toFixed(2)+' Gio':null,release.seeders==null?null:release.seeders+' seeders',release.protocol||null].filter(Boolean).join(' · ');
   const state=document.createElement('small');
   const reasons=Array.isArray(release.rejections)?release.rejections.filter(Boolean):[];
   state.textContent=release.rejected?tr('sonarr-search.display.reportedAsRejectedBySonarr',"Signalée comme rejetée par Sonarr")+(reasons.length?' : '+reasons.join(' · '):''):tr('sonarr-search.display.sonarrResultNoAutomaticAction',"Résultat Sonarr · Aucune action automatique");
   card.append(name,meta,state);
   if(context){
    const file=context.inventory.files.get(episode.episodeFileId);
    const groups=effectiveSonarrGroups(context.settings.value,context.item,episode.seasonNumber,episode.id);
    const v=sonarrReleaseComparison(episode,file,groups,release,(context.inventory.refs.get(file?.id)||0)>1);
    if(v){
     const score=document.createElement('small');score.textContent=tr('sonarr.release.estimate',"Release estimée : {score}",{score:sonarrScoreLabel(v.candidate)})+(v.current?' · '+tr('sonarr.release.current',"Actuel : {score}",{score:sonarrScoreLabel(v.current)}):' · '+tr('sonarr.release.noScore',"Aucun score actuel"));card.append(score);
     const details=document.createElement('small');details.textContent=[describeVisionComparison(v.comparison),v.shared?tr('sonarr-search.display.sharedFileSavingsNotCalculated',"Fichier partagé : économie non calculée"):null,tr('sonarr-search.display.unverifiedCriteria',"Critères non vérifiés : ")+(v.candidate.unverified.join(', ')||tr('sonarr-search.display.noneIndicatedByTheName',"aucun selon le nom"))].filter(Boolean).join(' · ');card.append(details);
     const recommendation=sonarrReleaseRecommendation(episode,release,v);
     if(recommendation){const note=document.createElement('strong');note.textContent=tr('sonarr-search.verifyRecommendation',"Vision · {recommendation} (à vérifier)",{recommendation});card.append(note);}
    }
   }
   const {guid,indexerId}=release;
   const isZeroSeedTorrent=String(release.protocol||'').toLowerCase()==='torrent'&&Number(release.seeders)===0&&release.seeders!=null;
   if(release.grabAvailable===true&&validGrabIdentity(guid,indexerId)&&!isZeroSeedTorrent){
    const grab=document.createElement('button');grab.type='button';setTranslatedLabel(grab,'library.search.selectRelease',"Sélectionner cette release");
    const feedback=document.createElement('small');
    grab.addEventListener('click',async()=>{
     if(grab.disabled||!isCurrent(seriesId,detailRequest)||!card.isConnected)return;
     if(!window.confirm('Envoyer cette release à Sonarr ?\n\n'+(release.title||tr('sonarr-search.display.selectedRelease',"Release sélectionnée"))))return;
     if(grab.disabled||!isCurrent(seriesId,detailRequest)||!card.isConnected)return;
     grab.disabled=true;feedback.textContent=tr('library.search.sendingSonarr',"Envoi à Sonarr…");
     try{
      const response=await apiFetch('/api/sonarr/series/'+encodeURIComponent(seriesId)+'/episodes/'+encodeURIComponent(episodeId)+'/grab',{
       method:'POST',credentials:'same-origin',headers:{'Content-Type':'application/json'},
       body:JSON.stringify(confirmedRelease(guid,indexerId,release.title,release.indexer))
      });
      const result=await response.json();
      if(!response.ok)throw Error(result.error||tr('sonarr-search.display.sonarrRefusedTheSubmission',"Envoi à Sonarr refusé"));
      if(!isCurrent(seriesId,detailRequest)||!card.isConnected)return;
      feedback.textContent=tr('library.search.sentSonarr',"Release transmise à Sonarr");setTranslatedLabel(grab,'interface.feedback.sentSonarr',"Envoyée à Sonarr");
     }catch(err){
      if(isCurrent(seriesId,detailRequest)&&card.isConnected){
       feedback.textContent=err.message||tr('sonarr-search.display.unableToSend',"Envoi impossible");grab.disabled=false;
      }
     }
    });
    card.append(grab,feedback);
   }else{
    const unavailable=document.createElement('small');
    unavailable.textContent=isZeroSeedTorrent?tr('sonarr-search.display.torrentHasNoSeedersSelectionUnavailable',"Torrent sans seeder · Sélection indisponible"):!validGrabIdentity(guid,indexerId)?tr('sonarr-search.display.missingSonarrIdentifiersSelectionUnavailable',"Identifiants Sonarr absents · Sélection indisponible"):tr('sonarr-search.display.ambiguousReleaseOrNoExplicitMatchTo',"Release ambiguë ou non associée explicitement à cet épisode spécial · Sélection indisponible");
    card.append(unavailable);
   }
   list.append(card);
  }
  container.append(list);
 }catch(err){
  if(isCurrent(seriesId,detailRequest)&&container.isConnected)
   status.textContent=err.message||'Recherche Sonarr impossible';
 }
}
return {showSpecialProwlarrCandidates,showSonarrEpisodeReleases};
}
