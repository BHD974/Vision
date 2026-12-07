import { apiFetch } from '../api.js';
import { validProwlarrIdentity, prowlarrVerification, validGrabIdentity, confirmedRelease } from './release-identity.js';
import { effectiveSonarrGroups, sonarrReleaseComparison, sonarrScoreLabel, sonarrReleaseRecommendation } from './sonarr-analysis.js';
import { describeVisionComparison } from './quality.js';

export function createSonarrSearch(isCurrent){
async function showSpecialProwlarrCandidates(seriesId,episode,container,detailRequest){
 const episodeId=Number(episode.id);
 if(!isCurrent(seriesId,detailRequest)||!container.isConnected||!Number.isSafeInteger(episodeId)||episodeId<=0)return;
 container.replaceChildren();
 const status=document.createElement('p');status.className='muted';status.textContent='Recherche Prowlarr en cours…';container.append(status);
 try{
  const response=await apiFetch('/api/prowlarr/series/'+encodeURIComponent(seriesId)+'/specials/'+encodeURIComponent(episodeId)+'/releases',{credentials:'same-origin',cache:'no-store'});
  const data=await response.json();if(!response.ok)throw Error(data.error||'Recherche Prowlarr indisponible');
  if(!isCurrent(seriesId,detailRequest)||!container.isConnected)return;
  const candidates=Array.isArray(data.releases)?data.releases:[];
  status.textContent=candidates.length+' release(s) Prowlarr · Pistes classées par indices · Envoi au client Prowlarr sélectionné · Import Sonarr manuel.'+(data.deadlineReached?' · Délai global atteint : résultats partiels':'')+(data.failedQueries?' · '+data.failedQueries+' recherche(s) échouée(s)':'');
  if(!candidates.length)return;
  const list=document.createElement('div');list.className='library-grid';
  for(const release of candidates){
   const card=document.createElement('article');card.className='library-card';
   const title=document.createElement('strong');title.textContent=release.title||'Release sans titre';
   const meta=document.createElement('small');
   meta.textContent=[release.indexer||'Indexeur inconnu',Number.isFinite(release.size)?(release.size/1073741824).toFixed(2)+' Gio':null,release.seeders==null?null:release.seeders+' seeders',release.protocol||null].filter(Boolean).join(' · ');
   const clues=Array.isArray(release.matchClues)?release.matchClues:[];
   const labels=[];
   if(clues.includes('episode_title'))labels.push('Titre de l’épisode repéré');
   if(clues.includes('series_title'))labels.push('Titre de la série repéré');
   if(clues.includes('alternate_series_title'))labels.push('Titre alternatif de la série repéré');
   if(clues.includes('special_episode_number'))labels.push('Numérotation S00E / 0x repérée');
   const evidence=document.createElement('small');
   const rank=Number(release.clueRank)||0;
   const category=rank===3?'Piste : titre de l’épisode':rank===2?'Piste : série et numéro spécial':rank===1?'Piste : titre de la série':'Piste : sans indice de titre ou série';
   evidence.textContent=category+' · '+(labels.length?'Indices : '+labels.join(' · '):'Aucun indice de titre détecté');
   const warning=document.createElement('small');
   warning.textContent='Sélection manuelle : le téléchargement ne prouve pas l’association à cet épisode. Import Sonarr à effectuer toi-même.';
   card.append(title,meta,evidence,warning);
   if(validProwlarrIdentity(release) && release.protocol==='torrent'){
    const send=document.createElement('button');send.type='button';send.textContent='Télécharger';
    const feedback=document.createElement('small');
    send.addEventListener('click',async()=>{
     if(send.disabled||!isCurrent(seriesId,detailRequest)||!card.isConnected)return;
     if(!window.confirm('Envoyer ce torrent au client Prowlarr sélectionné ?\n\n'+release.title+'\n\nL’import dans Sonarr restera manuel.'))return;
     if(send.disabled||!isCurrent(seriesId,detailRequest)||!card.isConnected)return;
     send.disabled=true;let sent=false;feedback.textContent='Vérification du client et envoi Prowlarr…';
     try{
      const response=await apiFetch('/api/prowlarr/series/'+encodeURIComponent(seriesId)+'/specials/'+encodeURIComponent(episodeId)+'/grab',{
       method:'POST',credentials:'same-origin',headers:{'Content-Type':'application/json'},
       body:JSON.stringify(prowlarrVerification(release))
      });
      const result=await response.json();if(!response.ok)throw Error(result.error||'Envoi Prowlarr refusé');
      if(!isCurrent(seriesId,detailRequest)||!card.isConnected)return;
      feedback.textContent='Envoyé au client Prowlarr sélectionné. Import Sonarr manuel après téléchargement.';
      send.textContent='Envoyé';sent=true;
     }catch(err){if(isCurrent(seriesId,detailRequest)&&card.isConnected)feedback.textContent=(err.message||'Envoi impossible')+' · Vérifie l’historique Prowlarr avant de réessayer.';}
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
 const status=document.createElement('p');status.className='muted';status.textContent='Recherche Sonarr en cours…';
 container.append(status);
 try{
  const response=await apiFetch('/api/sonarr/series/'+encodeURIComponent(seriesId)+'/episodes/'+encodeURIComponent(episodeId)+'/releases',{credentials:'same-origin',cache:'no-store'});
  const data=await response.json();
  if(!response.ok)throw Error(data.error||'Recherche Sonarr indisponible');
  if(!isCurrent(seriesId,detailRequest)||!container.isConnected)return;
  const releases=Array.isArray(data.releases)?data.releases:[];
  status.textContent=releases.length+' release(s) Sonarr · Sélection manuelle uniquement';
  if(!releases.length)return;
  const list=document.createElement('div');list.className='library-grid';
  for(const release of releases){
   const card=document.createElement('article');card.className='library-card';
   const name=document.createElement('strong');name.textContent=release.title||'Release sans titre';
   const quality=typeof release.quality==='string'?release.quality:(release.quality?.quality?.name||release.quality?.name||'Qualité inconnue');
   const meta=document.createElement('small');
   const size=Number(release.size);
   meta.textContent=[quality,release.indexer||null,Number.isFinite(size)&&size>0?(size/1073741824).toFixed(2)+' Gio':null,release.seeders==null?null:release.seeders+' seeders',release.protocol||null].filter(Boolean).join(' · ');
   const state=document.createElement('small');
   const reasons=Array.isArray(release.rejections)?release.rejections.filter(Boolean):[];
   state.textContent=release.rejected?'Signalée comme rejetée par Sonarr'+(reasons.length?' : '+reasons.join(' · '):''):'Résultat Sonarr · Aucune action automatique';
   card.append(name,meta,state);
   if(context){
    const file=context.inventory.files.get(episode.episodeFileId);
    const groups=effectiveSonarrGroups(context.settings.value,context.item,episode.seasonNumber,episode.id);
    const v=sonarrReleaseComparison(episode,file,groups,release,(context.inventory.refs.get(file?.id)||0)>1);
    if(v){
     const score=document.createElement('small');score.textContent='Release estimée : '+sonarrScoreLabel(v.candidate)+(v.current?' · Actuel : '+sonarrScoreLabel(v.current):' · Aucun score actuel');card.append(score);
     const details=document.createElement('small');details.textContent=[describeVisionComparison(v.comparison),v.shared?'Fichier partagé : économie non calculée':null,'Critères non vérifiés : '+(v.candidate.unverified.join(', ')||'aucun selon le nom')].filter(Boolean).join(' · ');card.append(details);
     const recommendation=sonarrReleaseRecommendation(episode,release,v);
     if(recommendation){const note=document.createElement('strong');note.textContent='Vision · '+recommendation+' (à vérifier)';card.append(note);}
    }
   }
   const {guid,indexerId}=release;
   const isZeroSeedTorrent=String(release.protocol||'').toLowerCase()==='torrent'&&Number(release.seeders)===0&&release.seeders!=null;
   if(release.grabAvailable===true&&validGrabIdentity(guid,indexerId)&&!isZeroSeedTorrent){
    const grab=document.createElement('button');grab.type='button';grab.textContent='Sélectionner cette release';
    const feedback=document.createElement('small');
    grab.addEventListener('click',async()=>{
     if(grab.disabled||!isCurrent(seriesId,detailRequest)||!card.isConnected)return;
     if(!window.confirm('Envoyer cette release à Sonarr ?\n\n'+(release.title||'Release sélectionnée')))return;
     if(grab.disabled||!isCurrent(seriesId,detailRequest)||!card.isConnected)return;
     grab.disabled=true;feedback.textContent='Envoi à Sonarr…';
     try{
      const response=await apiFetch('/api/sonarr/series/'+encodeURIComponent(seriesId)+'/episodes/'+encodeURIComponent(episodeId)+'/grab',{
       method:'POST',credentials:'same-origin',headers:{'Content-Type':'application/json'},
       body:JSON.stringify(confirmedRelease(guid,indexerId,release.title,release.indexer))
      });
      const result=await response.json();
      if(!response.ok)throw Error(result.error||'Envoi à Sonarr refusé');
      if(!isCurrent(seriesId,detailRequest)||!card.isConnected)return;
      feedback.textContent='Release transmise à Sonarr';grab.textContent='Envoyée à Sonarr';
     }catch(err){
      if(isCurrent(seriesId,detailRequest)&&card.isConnected){
       feedback.textContent=err.message||'Envoi impossible';grab.disabled=false;
      }
     }
    });
    card.append(grab,feedback);
   }else{
    const unavailable=document.createElement('small');
    unavailable.textContent=isZeroSeedTorrent?'Torrent sans seeder · Sélection indisponible':!validGrabIdentity(guid,indexerId)?'Identifiants Sonarr absents · Sélection indisponible':'Release ambiguë ou non associée explicitement à cet épisode spécial · Sélection indisponible';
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
