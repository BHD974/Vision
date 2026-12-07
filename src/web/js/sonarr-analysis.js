import {translate as tr,currentLocale} from './i18n.js';
import { combineMovieGroups, normalizeQualityText, qualityAssessment, visionScore, releaseVisionScore, compareVisionRelease, visionRecommendation } from './quality.js';

function sonarrReleaseComparison(episode,file,groups,release,shared){
 if(!Array.isArray(groups)||!groups.length)return null;
 const current=sonarrEpisodeAssessment(episode,file,groups).vision;
 const quality=typeof release.quality==='string'?release.quality:release.quality?.quality?.name||release.quality?.name;
 const candidate=releaseVisionScore({...release,quality},groups);
 const comparison=compareVisionRelease({hasFile:episode.hasFile===true&&!shared,size:file?.size},release,current,candidate);
 return {current,candidate,comparison,shared};
}
function sonarrSeasonProjection(episodes,inventory,settings,series,release){
 let matched=0,total=0,unknown=0,unconfigured=0;
 const quality=typeof release.quality==='string'?release.quality:release.quality?.quality?.name||release.quality?.name;
 for(const ep of episodes){
  const groups=effectiveSonarrGroups(settings,series,ep.seasonNumber,ep.id);
  if(!groups?.length){unconfigured++;continue;}
  const v=releaseVisionScore({...release,quality},groups);
  matched+=v.matched;total+=v.total;unknown+=v.unknown;
 }
 return {score:total?Math.round(100*matched/total):null,maximum:total?Math.round(100*(matched+unknown)/total):null,unconfigured,episodes:episodes.length,current:sonarrQualitySummary(episodes,inventory,settings,series),coverageVerified:false};
}
function sonarrReleaseRecommendation(episode,release,v){
 if(!v||v.shared||release.grabAvailable!==true||release.rejected!==false)return null;
 if(Array.isArray(release.rejections)&&release.rejections.length)return null;
 if(typeof release.guid!=='string'||!release.guid.trim()||!Number.isSafeInteger(release.indexerId)||release.indexerId<=0)return null;
 if(String(release.protocol||'').toLowerCase()==='torrent'&&(!Number.isFinite(release.seeders)||release.seeders<=0))return null;
 if(episode.hasFile===false){
  const aired=Date.parse(episode.airDateUtc||'');
  if(episode.monitored!==true||!Number.isFinite(aired)||aired>Date.now())return null;
  return v.candidate&&v.candidate.total>0&&v.candidate.matched===v.candidate.total?tr('sonarr.analysis.met',"Épisode manquant · Tous les objectifs estimés satisfaits"):null;
 }
 if(episode.hasFile!==true)return null;
 return visionRecommendation(release,v.current,v.candidate,v.comparison,true);
}
function effectiveSonarrGroups(settings,series,seasonNumber=null,episodeId=null){
 if(!settings||!Array.isArray(settings.groups)||!settings.profiles)return null;
 const profiles=settings.profiles;
 const lookup=key=>Object.hasOwn(profiles,key)?profiles[key]:undefined;
 let groups=settings.groups;
 const root=series.rootFolderPath;
 if(root)groups=combineMovieGroups(groups,lookup('library:'+root));
 else if(Object.keys(profiles).some(k=>k.startsWith('library:')))groups=null;
 groups=combineMovieGroups(groups,lookup('series:'+series.id));
 if(seasonNumber!==null)groups=combineMovieGroups(groups,lookup('season:'+series.id+':'+seasonNumber));
 if(episodeId!==null)groups=combineMovieGroups(groups,lookup('episode:'+series.id+':'+episodeId));
 return groups;
}
function sonarrInventory(data,now=Date.now()){
 const episodes=Array.isArray(data.episodes)?data.episodes:[];
 const available=data.episodeFilesAvailable===true&&Array.isArray(data.episodeFiles);
 const files=new Map();
 if(available)for(const f of data.episodeFiles){if(Number.isSafeInteger(f.id)&&f.id>0)files.set(f.id,f);}
 const refs=new Map();
 for(const ep of episodes)if(ep.hasFile===true&&files.has(ep.episodeFileId))refs.set(ep.episodeFileId,(refs.get(ep.episodeFileId)||0)+1);
 function state(ep){
  if(ep.hasFile===true)return 'present';
  if(ep.hasFile!==false)return 'unknown';
  const air=typeof ep.airDateUtc==='string'?Date.parse(ep.airDateUtc):NaN;
  if(Number.isFinite(air)&&air>now)return 'future';
  if(ep.monitored===false)return 'unmonitored';
  return ep.monitored===true&&Number.isFinite(air)?'missing':'unknown';
 }
 function summary(list){
  const counts={present:0,missing:0,future:0,unmonitored:0,unknown:0};
  const ids=new Set();let unresolved=0;
  for(const ep of list){const st=state(ep);counts[st]++;if(st==='present'){if(files.has(ep.episodeFileId))ids.add(ep.episodeFileId);else unresolved++;}}
  let bytes=0,unknownSizes=0;
  for(const id of ids){const size=files.get(id).size;if(Number.isFinite(size)&&size>=0)bytes+=size;else unknownSizes++;}
  return {...counts,fileCount:available?ids.size:null,bytes:available?bytes:null,partial:!available||unresolved>0||unknownSizes>0};
 }
 return {available,files,refs,state,summary};
}
function sonarrInventoryLabel(s){
 return tr('sonarr.analysis.inventory',"{present} disponible(s) · {missing} manquant(s) suivis et diffusés · {future} à venir · {unmonitored} non suivi(s) sans fichier · {unknown} indéterminé(s)",s)+(s.fileCount===null?tr('sonarr.analysis.filesUnavailable'," · Inventaire fichiers indisponible"):tr('sonarr.analysis.files'," · {count} fichier(s) associé(s) · {size} Gio",{count:s.fileCount,size:(s.bytes/1073741824).toLocaleString(currentLocale(),{minimumFractionDigits:2,maximumFractionDigits:2})})+(s.partial?tr('sonarr.analysis.partial'," (partiel)"):''));
}
function sonarrEpisodeAssessment(ep,file,groups){
 if(ep.hasFile!==true)return {status:'absent',vision:null};
 if(groups===null)return {status:'unknown',vision:null};
 if(!groups.length)return {status:'unconfigured',vision:null};
 if(!file)return {status:'unknown',vision:{...visionScore(groups,0,groups.length),recognized:[]}};
 const m=file.mediaInfo||{};
 const audio=normalizeQualityText(String(m.audioCodec||'').replace(/EAC3/gi,' EAC3 ').replace(/AC-3/gi,' AC3 '));
 const languageNames=Array.isArray(file.languages)?file.languages.map(l=>normalizeQualityText(l?.name)).filter(n=>n&&n!=='unknown'&&n!=='inconnu'):[];
 const trackLanguages=String(m.audioLanguages||'').split(/[/,;|]+/).map(normalizeQualityText).filter(Boolean);
 const audioAliases=[['aac'],['ac3','dolby digital'],['eac3','e ac3','dolby digital plus'],['dts'],['truehd'],['flac'],['opus'],['mp3']];
 const langAliases=[['french','francais','fra','fre','fr'],['english','anglais','eng','en'],['japanese','japonais','jpn','ja'],['italian','italien','ita','it']];
 const exact=(value,aliases)=>aliases.some(a=>value===a);
 const matched=[],missing=[],unknown=[];
 const resolution=String(m.resolution||'');
 const dimensions=resolution.match(/^([0-9]+)\s*[x×]\s*([0-9]+)$/i);
 const resolved=dimensions?({3840:'2160p',4096:'2160p',1920:'1080p',1280:'720p',720:'480p'})[dimensions[1]]:resolution;
 const media={hasFile:true,quality:resolved||file.quality,videoCodec:m.videoCodec,videoDynamicRange:m.videoDynamicRange,videoDynamicRangeType:m.videoDynamicRangeType};
 for(const group of groups){
  const label=group.join(' | ');
  const outcomes=group.map(term=>{
   const t=normalizeQualityText(term);
   const ac=audioAliases.find(a=>a.includes(t));
   if(ac)return exact(audio,ac)?'match':'unknown';
   const lang=langAliases.find(a=>a.includes(t));
   if(lang)return [...trackLanguages,...languageNames].some(n=>exact(n,lang))?'match':'unknown';
   if(t==='multi')return new Set(langAliases.filter(a=>trackLanguages.some(n=>exact(n,a))).map(a=>a[0])).size>=2?'match':'unknown';
   if(['vf','vff','vfq','vo','vostfr'].includes(t))return 'unknown';
   const a=qualityAssessment(media,[[term]],true);
   return a.vision?.matched?'match':a.missing.length?'missing':'unknown';
  });
  (outcomes.includes('match')?matched:outcomes.every(o=>o==='missing')?missing:unknown).push(label);
 }
 return {status:missing.length?'upgrade':unknown.length?'unknown':'satisfied',missing,unknown,vision:{...visionScore(groups,matched.length,unknown.length),recognized:matched}};
}
function sonarrQualitySummary(episodes,inventory,settings,series){
 let matched=0,total=0,unknown=0,scored=0,unscored=0;
 for(const ep of episodes){
  if(ep.hasFile!==true)continue;
  const a=sonarrEpisodeAssessment(ep,inventory.files.get(ep.episodeFileId),effectiveSonarrGroups(settings,series,ep.seasonNumber,ep.id));
  if(!a.vision){unscored++;continue;}
  matched+=a.vision.matched;total+=a.vision.total;unknown+=a.vision.unknown;scored++;
 }
 return {score:total?Math.round(100*matched/total):null,maximum:total?Math.round(100*(matched+unknown)/total):null,scored,unscored,total,unknown};
}
function sonarrScoreLabel(v){
 return !v||v.score===null?tr('sonarr.analysis.scoreUnavailable',"Vision Score indisponible"):'Vision Score : '+v.score+' %'+(v.maximum!==v.score?tr('sonarr.analysis.maximum'," (jusqu’à {maximum} % selon critères non vérifiés)",{maximum:v.maximum}):'');
}

export { sonarrReleaseComparison, sonarrSeasonProjection, sonarrReleaseRecommendation, effectiveSonarrGroups, sonarrInventory, sonarrInventoryLabel, sonarrEpisodeAssessment, sonarrQualitySummary, sonarrScoreLabel };
