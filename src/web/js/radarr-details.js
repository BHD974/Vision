import {setTranslatedLabel,translate as tr,currentLocale} from './i18n.js';
import { apiFetch } from '../api.js';
import { releaseVisionScore, compareVisionRelease, visionRecommendation, describeVisionComparison } from './quality.js';
import { validGrabIdentity, confirmedRelease } from './release-identity.js';

export function createRadarrDetails(openReleasePanel, effectiveMovieGroups, assessMovie, movieObjectivesEditor,isAuthenticated=()=>true){
let activeMovieDetails=0;
function clearMovieDetails(){
 activeMovieDetails++;
 const panel=document.getElementById('movie-details');panel.hidden=true;panel.replaceChildren();
}
function showMovieDetails(movie){
 if(!isAuthenticated())return;
 const requestOwner=++activeMovieDetails;
 const panel=document.getElementById('movie-details');panel.hidden=false;panel.replaceChildren();
 let closed=false;
 let searchSequence=0;
 const isCurrent=()=>isAuthenticated()&&!closed&&activeMovieDetails===requestOwner;
 const close=document.createElement('button');close.type='button';close.className='close-details';setTranslatedLabel(close,'common.close',"Fermer");close.onclick=()=>{closed=true;activeMovieDetails++;panel.hidden=true;panel.replaceChildren();};
 const title=document.createElement('h3');title.textContent=(movie.title||tr("storage.runtime.movie","Film"))+' ('+(movie.year||'—')+')';
 const description=document.createElement('p');description.textContent=movie.overview||'Aucun synopsis disponible.';
 const meta=document.createElement('p');meta.textContent=[movie.hasFile?(movie.quality||tr("radarr.release.unknownQuality","Qualité inconnue")):tr("radarr.release.noFile","Film manquant"),movie.videoDynamicRange,movie.runtime?movie.runtime+' min':null,Array.isArray(movie.genres)?movie.genres.join(', '):null].filter(Boolean).join(' · ');
 const search=document.createElement('button');search.type='button';setTranslatedLabel(search,'interface.feedback.upgrade',"Mettre à niveau — rechercher les versions");
 const feedback=document.createElement('div');feedback.className='release-results';
 search.onclick=async()=>{
  if(!isCurrent()||search.disabled)return;
  const searchId=++searchSequence;
  search.disabled=true;
  const resultsPanel=openReleasePanel('Radarr · '+(movie.title||tr("storage.runtime.movie","Film"))+' ('+(movie.year||'—')+')');
  resultsPanel.append(feedback);
  feedback.textContent=tr('interface.feedback.interactiveRadarr',"Recherche interactive dans Radarr…");
  try{
   const response=await apiFetch('/api/radarr/movies/'+encodeURIComponent(movie.id)+'/releases',{credentials:'same-origin',cache:'no-store'});
   const data=await response.json();if(!isCurrent()||searchId!==searchSequence||!resultsPanel.isConnected)return;if(!response.ok)throw Error(data.error||'Recherche impossible');
   if(!Array.isArray(data.releases))throw Error('Format des résultats Radarr inattendu');
   if(!isCurrent()||searchId!==searchSequence||!resultsPanel.isConnected)return;
   feedback.replaceChildren();
   const heading=document.createElement('p');heading.textContent=tr('radarr.release.summary',"Radarr : {count}{limit} · Aucun téléchargement sans confirmation",{count:data.total??data.count??data.releases.length,limit:data.truncated?tr('radarr.release.limited'," (liste limitée)"):''});feedback.append(heading);
   if(!data.releases.length){const empty=document.createElement('p');empty.textContent=tr('interface.feedback.noIndexerReleases',"Aucune version trouvée par les indexeurs.");feedback.append(empty);}
   const controls=document.createElement('div');controls.className='release-controls';
   const sortLabel=document.createElement('label');sortLabel.textContent=tr('interface.feedback.sort',"Trier par ");
   const sort=document.createElement('select');
   for(const [value,label] of [['vision','Vision Score'],['score','Score de format'],['size-desc',tr("storage.sizeDescending","Taille décroissante")],['size-asc','Taille croissante'],['seeders','Seeders'],['name',tr("common.name","Nom")]]){
    const option=document.createElement('option');option.value=value;option.textContent=label;sort.append(option);
   }
   sortLabel.append(sort);controls.append(sortLabel);
   const titleFilterLabel=document.createElement('label');titleFilterLabel.textContent=tr('interface.feedback.filterNames',"Filtrer les noms ");
   const titleFilter=document.createElement('input');titleFilter.type='search';titleFilter.placeholder='VFF, MULTi, DV, IMAX…';titleFilter.setAttribute('aria-label',tr("interface.feedback.filterNames","Filtrer les releases par nom"));
   titleFilterLabel.append(titleFilter);controls.append(titleFilterLabel);
   const group=(name)=>{const field=document.createElement('fieldset');const legend=document.createElement('legend');legend.textContent=name;field.append(legend);controls.append(field);return field;};
   const videoGroup=group('Résolution et version');
   const resolutionChecks={};
   for(const [value,label] of [['720p','720p'],['1080p','1080p'],['2160p','2160p / 4K']]){
    const wrap=document.createElement('label');
    const check=document.createElement('input');check.type='checkbox';
    wrap.append(check,document.createTextNode(' '+label));videoGroup.append(wrap);
    resolutionChecks[value]=check;
   }
   // IMAX is a video-version characteristic, not a special edition.
   const imaxLabel=document.createElement('label');
   const imaxFilter=document.createElement('input');imaxFilter.type='checkbox';
   imaxLabel.append(imaxFilter,document.createTextNode(' IMAX'));videoGroup.append(imaxLabel);
   const hdrGroup=group('HDR et plage dynamique');
   const hdrDvLabel=document.createElement('label');
   const hdrDv=document.createElement('input');hdrDv.type='checkbox';
   hdrDvLabel.append(hdrDv,document.createTextNode(' Dolby Vision'));hdrGroup.append(hdrDvLabel);
   const hdrPlusLabel=document.createElement('label');
   const hdrPlus=document.createElement('input');hdrPlus.type='checkbox';
   hdrPlusLabel.append(hdrPlus,document.createTextNode(' HDR10+'));hdrGroup.append(hdrPlusLabel);
   const hdr10Label=document.createElement('label');
   const hdr10=document.createElement('input');hdr10.type='checkbox';
   hdr10Label.append(hdr10,document.createTextNode(' HDR10'));hdrGroup.append(hdr10Label);
   const sdrLabel=document.createElement('label');
   const sdr=document.createElement('input');sdr.type='checkbox';
   sdrLabel.append(sdr,document.createTextNode(' SDR'));hdrGroup.append(sdrLabel);
   const languageGroup=group('Langues (selon le nom de la release)');
   const languageChecks={};
   for(const [key,label] of [['multi','MULTi'],['vf','VF (toutes variantes)'],['vff','VFF'],['vfq','VFQ'],['vo','VO']]){
    const wrap=document.createElement('label');
    const check=document.createElement('input');check.type='checkbox';
    wrap.append(check,document.createTextNode(' '+label));languageGroup.append(wrap);
    languageChecks[key]=check;
   }
   const editionLabel=document.createElement('label');editionLabel.textContent=tr('interface.feedback.editionFilter',"Édition recherchée (facultatif) ");
   const editionFilter=document.createElement('input');editionFilter.type='search';
   editionFilter.placeholder='Pizza Hut, Director’s Cut…';
   editionFilter.setAttribute('aria-label',tr("interface.feedback.editionFilter","Saisir une édition précise, sans sélection automatique"));
   editionLabel.append(editionFilter);controls.append(editionLabel);
   const hideLabel=document.createElement('label');
   const hideRejected=document.createElement('input');hideRejected.type='checkbox';
   hideLabel.append(hideRejected,document.createTextNode(' Masquer les versions rejetées'));controls.append(hideLabel);
   const seedsLabel=document.createElement('label');
   const hideUnseeded=document.createElement('input');hideUnseeded.type='checkbox';hideUnseeded.checked=true;
   seedsLabel.append(hideUnseeded,document.createTextNode(' Masquer les torrents sans seeders'));controls.append(seedsLabel);
   const resetFilters=document.createElement('button');
   resetFilters.type='button';setTranslatedLabel(resetFilters,'interface.feedback.resetFilters',"Réinitialiser les filtres");
   resetFilters.setAttribute('aria-label',tr("interface.feedback.resetFilters","Effacer les critères de recherche des releases"));
   controls.append(resetFilters);
   feedback.append(controls);
   const selection=document.createElement('div');selection.className='release-selection';selection.hidden=true;
   const releaseSummary=document.createElement('p');releaseSummary.setAttribute('aria-live','polite');
   const activeFilters=document.createElement('p');activeFilters.setAttribute('aria-live','polite');
   const listing=document.createElement('div');feedback.append(activeFilters,releaseSummary,selection,listing);
   function drawReleases(){
    const goals=effectiveMovieGroups(movie)||[];
    const scores=new Map(data.releases.map(r=>[r,releaseVisionScore(r,goals)]));
    const currentVision=assessMovie(movie).vision;
    const comparisons=new Map(data.releases.map(r=>[r,compareVisionRelease(movie,r,currentVision,scores.get(r))]));
    listing.replaceChildren();selection.hidden=true;selection.replaceChildren();
    const needle=titleFilter.value.trim().toLocaleLowerCase('fr');
    const isUnseededTorrent=r=>String(r.protocol||'').toLowerCase()==='torrent'&&r.seeders!=null&&Number(r.seeders)===0;
    const matchesHdr=r=>{
     if(!hdrDv.checked&&!hdrPlus.checked&&!hdr10.checked&&!sdr.checked)return true;
     const title=String(r.title||'');
     const dv=/(?:^|[^a-z0-9])(?:dovi|dolby[ ._-]?vision|dv)(?=$|[^a-z0-9])/i.test(title);
     const hdr10plus=/(?:^|[^a-z0-9])(?:hdr[ ._-]?10\+|hdr10plus|hdr10p)(?=$|[^a-z0-9])/i.test(title);
     const hdr10base=/(?:^|[^a-z0-9])(?:hdr[ ._-]?10|hdr)(?=$|[^a-z0-9])/i.test(title)&&!hdr10plus;
     const sdrExplicit=/(?:^|[^a-z0-9])sdr(?=$|[^a-z0-9])/i.test(title);
     return (hdrDv.checked&&dv)||(hdrPlus.checked&&hdr10plus)||(hdr10.checked&&hdr10base)||(sdr.checked&&sdrExplicit);
    };
    const matchesResolution=r=>{
     const selected=Object.entries(resolutionChecks).filter(([,check])=>check.checked).map(([value])=>value);
     if(!selected.length)return true;
     const source=[r.quality,r.title].map(v=>String(v||'')).join(' ');
     return selected.some(value=>value==='2160p'
      ?/(?:^|[^a-z0-9])(?:2160p|4k|uhd)(?=$|[^a-z0-9])/i.test(source)
      :new RegExp('(?:^|[^a-z0-9])'+value+'(?=$|[^a-z0-9])','i').test(source));
    };
    const matchesLanguage=r=>{
     const selected=Object.entries(languageChecks).filter(([,check])=>check.checked).map(([key])=>key);
     if(!selected.length)return true;
     const title=String(r.title||'');
     const hasTag=tag=>new RegExp('(?:^|[^a-z0-9])'+tag+'(?=$|[^a-z0-9])','i').test(title);
     // MULTi usually includes French and original audio, but does not establish VFF vs VFQ.
     // These are title-label heuristics, not assertions about actual audio streams.
     return selected.some(key=>{
      if(key==='vf')return ['vf','vff','vfq','multi'].some(hasTag);
      if(key==='vo')return hasTag('vo')||hasTag('multi');
      return hasTag(key);
     });
    };
    const releases=[...data.releases].filter(r=>(!hideRejected.checked||!r.rejected)&&(!hideUnseeded.checked||!isUnseededTorrent(r))&&(!needle||String(r.title||'').toLocaleLowerCase('fr').includes(needle))&&matchesResolution(r)&&matchesHdr(r)&&matchesLanguage(r)&&(!imaxFilter.checked||/(?:^|[^a-z0-9])imax(?=$|[^a-z0-9])/i.test(String(r.title||'')))&&(!editionFilter.value.trim()||editionFilter.value.trim().toLocaleLowerCase('fr').split(/\s+/).every(word=>String(r.title||'').toLocaleLowerCase('fr').includes(word))));
    const chosen=(checks,labels)=>Object.entries(checks).filter(([,check])=>check.checked).map(([key])=>labels[key]||key);
    const parts=[];
    const resolutions=chosen(resolutionChecks,{'720p':'720p','1080p':'1080p','2160p':'4K'});
    if(resolutions.length)parts.push(tr("storage.runtime.resolution","Résolution")+' : '+resolutions.join(' OU '));
    const hdr=[hdrDv.checked?'Dolby Vision':null,hdrPlus.checked?'HDR10+':null,hdr10.checked?'HDR10':null,sdr.checked?'SDR':null].filter(Boolean);
    if(hdr.length)parts.push('Vidéo : '+hdr.join(' OU '));
    const languages=chosen(languageChecks,{multi:'MULTi',vf:'VF',vff:'VFF',vfq:'VFQ',vo:'VO'});
    if(languages.length)parts.push(tr("interface.labels.language","Langue")+' : '+languages.join(' OU '));
    if(imaxFilter.checked)parts.push('Version : IMAX');
    if(editionFilter.value.trim())parts.push(tr("notification.movie.edition","Édition")+' : '+editionFilter.value.trim());
    if(needle)parts.push(tr("common.name","Nom")+' : '+titleFilter.value.trim());
    activeFilters.textContent=parts.length?tr('radarr.filters.active','Active filters — {filters} (AND between categories)',{filters:parts.join(' · ')}):tr('radarr.filters.none','No active search filters');
    const canGrab=r=>r.source!=='prowlarr'&&r.grabAvailable===true&&validGrabIdentity(r.guid,r.indexerId)&&!isUnseededTorrent(r);
    const recommendations=new Map(releases.map(r=>[r,visionRecommendation(r,currentVision,scores.get(r),comparisons.get(r),canGrab(r))]));
    const eligible=releases.filter(canGrab).length;
    const rejected=releases.filter(r=>r.source!=='prowlarr'&&r.rejected===true).length;
    const prowlarrOnly=releases.filter(r=>r.source==='prowlarr').length;
    const unavailable=releases.length-eligible-prowlarrOnly;
    const unseeded=data.releases.filter(isUnseededTorrent).length;
    releaseSummary.textContent=tr('radarr.releases.displayed','{shown} of {total} displayed · {eligible} downloadable via Radarr',{shown:releases.length,total:data.releases.length,eligible})+(rejected?tr('radarr.releases.rejected',' · {count} rejected by Radarr rules (manual selection possible)',{count:rejected}):'')+(prowlarrOnly?tr('radarr.releases.prowlarr',' · {count} Prowlarr results (view only)',{count:prowlarrOnly}):'')+(unavailable?tr('radarr.releases.unavailable',' · {count} other unavailable results',{count:unavailable}):'')+(hideUnseeded.checked&&unseeded?tr('radarr.releases.unseeded',' · {count} unseeded torrents hidden',{count:unseeded}):'');
    releases.sort((a,b)=>{
     if(sort.value==='vision')return (scores.get(b)?.score??-1)-(scores.get(a)?.score??-1)||(b.customFormatScore||0)-(a.customFormatScore||0);
     if(sort.value==='size-desc')return (b.size||0)-(a.size||0);
     if(sort.value==='size-asc')return (a.size||0)-(b.size||0);
     if(sort.value==='seeders')return (b.seeders||0)-(a.seeders||0);
     if(sort.value==='name')return String(a.title||'').localeCompare(String(b.title||''));
     return (b.customFormatScore||0)-(a.customFormatScore||0);
    });
    if(!releases.length){
     const empty=document.createElement('p');
     empty.textContent=data.releases.length
      ?tr("interface.feedback.noMatchingRelease","Aucune release ne correspond aux filtres sélectionnés. Essaie de retirer un critère ou de réinitialiser les filtres.")
      :tr("interface.feedback.noIndexerReleases","Aucune release renvoyée par Radarr pour ce film.");
     empty.setAttribute('role','status');
     listing.append(empty);
     if(data.releases.length){
      const clear=document.createElement('button');
      clear.type='button';setTranslatedLabel(clear,'interface.feedback.resetFilters',"Réinitialiser les filtres");
      clear.onclick=()=>resetFilters.click();
      listing.append(clear);
     }
    }
    for(const release of releases){
     const item=document.createElement('div');item.className='release-item'+(release.rejected?' rejected':'');
     const name=document.createElement('strong');name.textContent=(release.title||'Version sans titre')+' · ['+(Array.isArray(release.sources)?release.sources.join(' + '):'Radarr')+']';
     const size=Number.isFinite(release.size)?tr('radarr.release.sizeGiB','{size} Gio',{size:(release.size/1073741824).toLocaleString(currentLocale(),{minimumFractionDigits:2,maximumFractionDigits:2})}):tr("predictive.runtime.6","Taille inconnue");
     const languages=Array.isArray(release.languages)?release.languages.map(l=>typeof l==='string'?l:(l&&l.name)||'').filter(Boolean).join(', '):'';
     const sub=document.createElement('small');sub.textContent=[
      release.quality,size,release.indexer,release.protocol?String(release.protocol).toUpperCase():null,
      languages?tr('settings.languages','Langues')+' : '+languages:null,
      release.seeders!=null?release.seeders+' seeders':null,
      release.peers!=null?release.peers+' peers':null,
      scores.get(release)?'Vision '+scores.get(release).score+' % ('+scores.get(release).unknown+' non vérifié(s))':null,
      release.customFormatScore!=null?'Score Radarr '+release.customFormatScore:null,
      release.rejected?'Rejetée : '+(Array.isArray(release.rejections)?release.rejections:[]).join(', '):''
     ].filter(Boolean).join(' · ');
     const impact=document.createElement('small');impact.textContent=describeVisionComparison(comparisons.get(release));
     const recommendation=document.createElement('small');recommendation.textContent=recommendations.get(release)?'Vision suggère : '+recommendations.get(release):'';recommendation.hidden=!recommendations.get(release);
     const choose=document.createElement('button');choose.type='button';setTranslatedLabel(choose,'interface.feedback.inspectRelease',"Examiner cette version");
     choose.onclick=()=>{
      selection.hidden=false;selection.replaceChildren();
      const selected=document.createElement('strong');selected.textContent=release.title||'Version sans titre';
      const notice=document.createElement('p');notice.textContent=tr('interface.feedback.reviewRadarr',"Vérifie la version choisie avant de confirmer son envoi à Radarr.");
      const comparison=document.createElement('p');comparison.textContent=tr('radarr.release.compare',"Version actuelle : {current} | Version choisie : {selected} | Score : {score}",{current:movie.hasFile?(movie.quality||tr('radarr.release.unknownQuality',"Qualité inconnue"))+(movie.videoDynamicRange?' · '+movie.videoDynamicRange:''):tr('radarr.release.noFile',"Aucun fichier"),selected:(release.quality||tr('radarr.release.unknownQuality',"Qualité inconnue"))+(Number.isFinite(release.size)?' · '+tr('radarr.release.sizeGiB',"{size} Gio",{size:(release.size/1073741824).toLocaleString(currentLocale(),{minimumFractionDigits:2,maximumFractionDigits:2})}):''),score:release.customFormatScore??tr('common.unknown','Inconnu')});
      const vision=document.createElement('p');const currentScore=assessMovie(movie).vision;const candidate=scores.get(release);vision.textContent=candidate?'Vision : '+(currentScore?currentScore.score+' % actuellement → ':'')+candidate.score+' % estimés · '+candidate.unknown+' critère(s) non vérifié(s)':'Vision : aucun objectif disponible';
      const details=document.createElement('p');details.textContent=candidate?'Critères reconnus : '+(candidate.recognized.join(' · ')||'aucun')+' | Non vérifiés : '+(candidate.unverified.join(' · ')||'aucun'):'';
      const storage=document.createElement('p');storage.textContent=describeVisionComparison(comparisons.get(release))||'Comparaison indisponible';
      selection.append(selected,comparison,vision,details,storage,notice);
      if(canGrab(release)){
       const confirm=document.createElement('button');confirm.type='button';setTranslatedLabel(confirm,'interface.feedback.confirmRadarr',"Confirmer le téléchargement dans Radarr");
       confirm.onclick=async()=>{
        if(!isCurrent()||searchId!==searchSequence||!resultsPanel.isConnected||confirm.disabled||!selection.contains(confirm))return;
        if(!window.confirm(tr('interface.feedback.confirmRadarr',"Confirmer le téléchargement dans Radarr")+' ?\n\n'+(release.title||'')))return;
        if(!isCurrent()||searchId!==searchSequence||!resultsPanel.isConnected||confirm.disabled||!selection.contains(confirm))return;
        confirm.disabled=true;notice.textContent=tr('interface.feedback.sendingRadarr',"Envoi de la version sélectionnée à Radarr…");
        try{
         const response=await apiFetch('/api/radarr/movies/'+encodeURIComponent(movie.id)+'/grab',{
          method:'POST',credentials:'same-origin',headers:{'Content-Type':'application/json'},
          body:JSON.stringify(confirmedRelease(release.guid,release.indexerId,release.title,release.indexer))
         });
         const data=await response.json();if(!response.ok)throw Error(data.error||'Envoi refusé');
         notice.textContent=tr('interface.feedback.sentRadarr',"Version envoyée à Radarr. Suis son téléchargement dans Radarr ou ton client habituel.");
        }catch(err){notice.textContent=err.message;confirm.disabled=false;}
       };
       selection.append(confirm);
      }else{notice.textContent=tr('interface.feedback.unavailableRelease',"Sélection indisponible : release ambiguë, associée à un autre film, identifiant inexploitable ou torrent sans seeders. Relance la recherche si nécessaire.");}
      selection.scrollIntoView({behavior:'smooth',block:'nearest'});
     };
     item.append(name,sub,impact,recommendation,choose);listing.append(item);
    }
    if(!releases.length){listing.textContent=tr('interface.feedback.noMatchingRelease',"Aucune version avec ces critères.");}
   }
   resetFilters.onclick=()=>{
    titleFilter.value='';editionFilter.value='';imaxFilter.checked=false;
    [hdrDv,hdrPlus,hdr10,sdr].forEach(check=>check.checked=false);
    Object.values(languageChecks).forEach(check=>check.checked=false);
    Object.values(resolutionChecks).forEach(check=>check.checked=false);
    hideRejected.checked=false;hideUnseeded.checked=true;sort.value='vision';
    drawReleases();
   };
   sort.onchange=drawReleases;imaxFilter.onchange=drawReleases;editionFilter.oninput=drawReleases;Object.values(languageChecks).forEach(check=>check.onchange=drawReleases);hdrDv.onchange=drawReleases;hdrPlus.onchange=drawReleases;hdr10.onchange=drawReleases;sdr.onchange=drawReleases;Object.values(resolutionChecks).forEach(check=>check.onchange=drawReleases);hideRejected.onchange=drawReleases;hideUnseeded.onchange=drawReleases;titleFilter.oninput=drawReleases;drawReleases();
  }catch(err){if(isCurrent()&&searchId===searchSequence&&resultsPanel.isConnected)feedback.textContent=err.message;}
  finally{if(isCurrent()&&searchId===searchSequence)search.disabled=false;}
 };
 panel.append(close,title,meta,description,movieObjectivesEditor(movie,isCurrent),search);panel.scrollIntoView({behavior:'smooth',block:'start'});
}

return {showMovieDetails,clearMovieDetails};
}
