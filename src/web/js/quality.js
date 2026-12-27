const normalizeQualityText=value=>String(value||'').toLowerCase().normalize('NFKD').replace(/\p{M}+/gu,'').replace(/[^\p{L}\p{N}+]+/gu,' ').trim().replace(/\s+/g,' ');
const qualityAliases=[['2160p','4k','uhd'],['1080p','fhd'],['720p'],['dv','dovi','dolby vision'],['hdr10+','hdr10plus'],['av1','av01'],['h264','x264','avc'],['h265','x265','hevc']];
function qualityTermFound(text,term){
 const needle=normalizeQualityText(term);
 if(!needle)return false;
 const aliases=qualityAliases.find(group=>group.includes(needle))||[needle];
 return aliases.some(alias=>(' '+text+' ').includes(' '+alias+' '));
}
function qualityGroupType(group){
 const known={resolution:['2160p','1080p','720p','480p','4k','uhd','fhd'],dynamic:['dv','dovi','dolby vision','hdr10+','hdr10plus','hdr10','hdr','sdr','hlg'],codec:['av1','av01','h264','x264','avc','h265','x265','hevc','vp9','mpeg2','vc1']};
 for(const [kind,terms] of Object.entries(known))if(group.every(term=>terms.includes(normalizeQualityText(term))))return kind;
 return 'custom';
}
function technicalEvidence(movie,kind){
 const values=kind==='resolution'?[movie.quality]:kind==='codec'?[movie.videoCodec]:kind==='dynamic'?[movie.videoDynamicRange,movie.videoDynamicRangeType]:[];
 const normalized=normalizeQualityText(values.filter(v=>typeof v==='string').join(' ').replace(/DolbyVision/gi,' Dolby Vision ').replace(/HDR10Plus/gi,' HDR10+ ').replace(/(HDR10\+?|HLG|SDR)/gi,' $1 '));
 const vocabulary=kind==='resolution'?['2160p','1080p','720p','480p']:kind==='codec'?['AV1','H264','H265','VP9','MPEG2','VC1']:['DV','HDR10+','HDR10','HDR','SDR','HLG'];
 return vocabulary.some(t=>qualityTermFound(normalized,t))?normalized:null;
}
function qualityAssessment(movie,groups,loaded){
 if(!movie.hasFile||!loaded||!groups.length)return {status:'unconfigured',missing:[],unknown:[]};
 const filename=String(movie.relativePath||'').split(/[\\/]/).pop();
 const searchable=normalizeQualityText([filename,movie.quality,movie.edition,movie.videoDynamicRange,movie.videoDynamicRangeType,movie.videoCodec].filter(v=>typeof v==='string').join(' '));
 const missing=[],unknown=[],recognized=[];
 for(const group of groups){
  const kind=qualityGroupType(group);
  const evidence=kind==='custom'?null:technicalEvidence(movie,kind);
  if(group.some(term=>qualityTermFound(evidence??searchable,term))){recognized.push(group.join(' | '));continue;}
  (evidence!==null?missing:unknown).push(group.join(' | '));
 }
 return {status:missing.length?'upgrade':unknown.length?'unknown':'satisfied',missing,unknown,vision:{...visionScore(groups,recognized.length,unknown.length),recognized}};
}
function visionScore(groups,matched,unknown){
 if(!groups.length)return null;
 return {score:Math.round(100*matched/groups.length),maximum:Math.round(100*(matched+unknown)/groups.length),matched,total:groups.length,unknown};
}
function contradictoryClaims(text){
 const multiple=terms=>terms.filter(term=>qualityTermFound(text,term)).length>1;
 return multiple(['2160p','1080p','720p','480p'])||multiple(['av1','h264','h265','vp9','mpeg2','vc1'])||
  (qualityTermFound(text,'sdr')&&['hdr','hdr10','hdr10+','dv','hlg'].some(term=>qualityTermFound(text,term)));
}
function editionRisk(movie,release){
 if(!movie.hasFile||!Object.hasOwn(movie,'edition'))return false;
 const title=normalizeQualityText(release.title);
 const current=normalizeQualityText(movie.edition);
 const editions=[['directors cut','director s cut'],['extended','extended edition','extended cut'],['imax'],['theatrical','theatrical edition','theatrical cut']];
 const hints=editions.filter(names=>names.some(term=>qualityTermFound(title,term)));
 if(!current)return hints.length>0;
 return hints.length!==1||!hints[0].includes(current);
}
/** Prevents uncertain candidates from becoming upgrade suggestions. */
export function uncertainRelease(release,candidate){
 if(release.source==='prowlarr'||candidate?.contradictory||release.grabAvailable===false)return true;
 if(release.rejections!=null&&(!Array.isArray(release.rejections)||release.rejections.length))return true;
 return String(release.protocol||'').toLowerCase()==='torrent'&&(!Number.isFinite(release.seeders)||release.seeders<=0);
}
function releaseVisionScore(release,groups){
 const searchable=normalizeQualityText([release.title,release.quality].filter(v=>typeof v==='string').join(' '));
 if(groups.length&&contradictoryClaims(searchable)){
  return {...visionScore(groups,0,groups.length),recognized:[],unverified:groups.map(g=>g.join(' | ')),contradictory:true};
 }
 const matched=groups.filter(g=>g.some(t=>qualityTermFound(searchable,t))).length;
 const score=visionScore(groups,matched,groups.length-matched);
 if(!score)return null;
 return {...score,recognized:groups.filter(g=>g.some(t=>qualityTermFound(searchable,t))).map(g=>g.join(' | ')),unverified:groups.filter(g=>!g.some(t=>qualityTermFound(searchable,t))).map(g=>g.join(' | '))};
}
function compareVisionRelease(movie,release,current,candidate){
 const sizeKnown=movie.hasFile&&Number.isFinite(movie.size)&&movie.size>0&&Number.isFinite(release.size)&&release.size>0;
 const details={};
 if(editionRisk(movie,release))details.editionRisk=true;
 if(candidate?.contradictory)details.contradictory=true;
 if(current?.recognized&&candidate?.recognized){
  details.gained=candidate.recognized.filter(g=>!current.recognized.includes(g));
  details.notRetained=current.recognized.filter(g=>!candidate.recognized.includes(g));
 }
 return {...details,delta:current&&candidate?candidate.score-current.score:null,bytes:sizeKnown?release.size-movie.size:null,percent:sizeKnown?Math.round(100*(release.size-movie.size)/movie.size):null};
}
function visionRecommendation(release,current,candidate,comparison,eligible){
 if(!eligible||release.rejected!==false||!candidate||!current||comparison.delta===null)return null;
 if(comparison.editionRisk||uncertainRelease(release,candidate))return null;
 // Storage recommendations must not lose a previously recognized objective.
 const preserves=current.recognized.every(g=>candidate.recognized.includes(g));
 const improves=preserves&&candidate.score>current.maximum;
 const saves=preserves&&comparison.bytes!==null&&comparison.bytes<0;
 if(improves&&saves)return 'Conformité et économie de stockage';
 if(improves)return 'Meilleure conformité estimée';
 if(saves&&candidate.score>=current.maximum)return 'Économie de stockage à conformité comparable';
 return null;
}
function describeVisionComparison(c,locale=globalThis.document?.documentElement?.lang||'fr'){
 const t=(fr,en,es,it,de)=>({fr,en,es,it,de}[locale.split('-')[0]]||en);
 const parts=[];
 if(c.editionRisk)parts.push(t('Édition différente ou non vérifiée','Edition differs or is unverified','Edición distinta o sin verificar','Edizione diversa o non verificata','Fassung abweichend oder ungeprüft'));
 if(c.contradictory)parts.push(t('Indications contradictoires dans les métadonnées','Conflicting metadata','Metadatos contradictorios','Metadati contraddittori','Widersprüchliche Metadaten'));
 if(c.gained?.length)parts.push(t('Critères supplémentaires annoncés','Additional claimed matches','Criterios adicionales anunciados','Criteri aggiuntivi dichiarati','Zusätzlich angegebene Kriterien')+' · '+c.gained.join(', '));
 if(c.notRetained?.length)parts.push(t('Critères actuels non retrouvés','Current criteria not found','Criterios actuales no encontrados','Criteri attuali non trovati','Aktuelle Kriterien nicht gefunden')+' · '+c.notRetained.join(', '));
 if(c.delta!==null)parts.push('Écart de score estimé : '+(c.delta>0?'+':'')+c.delta+' points');
 if(c.bytes!==null)parts.push('Écart de taille estimé : '+(c.bytes>0?'+':'')+(c.bytes/1073741824).toFixed(2)+' Gio ('+(c.percent>0?'+':'')+c.percent+' %)');
 return parts.join(' · ');
}
function combineMovieGroups(global,override){
 if(!override)return global;
 if(!override.additive)return override.groups;
 if(!global)return null;
 const seen=new Set();
 return [...global,...override.groups].filter(g=>{const key=JSON.stringify([...new Set(g.map(normalizeQualityText))].sort());if(seen.has(key))return false;seen.add(key);return true;});
}

export { normalizeQualityText, qualityTermFound, qualityGroupType, technicalEvidence, qualityAssessment, visionScore, releaseVisionScore, compareVisionRelease, visionRecommendation, describeVisionComparison, combineMovieGroups };

export function parseQualityObjectives(raw){
 return raw.split(/\r?\n/).map(line=>line.split('|').map(v=>v.trim()).filter(Boolean)).filter(group=>group.length>0);
}

export function movieCodecCategory(m){const c=String(m.videoCodec||'').toLowerCase().replace(/[^a-z0-9]/g,'');return !c||c==='unknown'?4:/av01|av1/.test(c)?0:/h264|x264|avc/.test(c)?1:/h265|x265|hevc/.test(c)?2:3;}
