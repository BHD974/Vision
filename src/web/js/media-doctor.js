import { apiFetch } from '../api.js';
import { renderHistory, safePoster, shouldLoadPoster, notePosterFailure } from './dom.js';
import { createQuvenImprovable } from './quven-improvable.js';
import { createMediaRetention } from './media-retention.js';


import {translate as tr,currentLocale} from './i18n.js';
const WATCH_PAGE_SIZE=50, WATCH_MAX_PAGES=40, WATCH_MAX_DETAILS=500;
const watchId=value=>/^[1-9][0-9]*$/.test(String(value??''))?String(value):null;

/** Describes an unobserved Plex movie, never a proof of global non-viewing. */
export function plexWatchObservation(item){
 if(!item||item.type!=='movie')return null;
 const id=watchId(item.id);
 if(!id)return null;
 const views=Number.isSafeInteger(item.viewCount)&&item.viewCount>=0?item.viewCount:null;
 if(views!==null&&views>0)return null;
 const versions=Array.isArray(item.media)?item.media:[];
 const parts=versions.length===1&&Array.isArray(versions[0].parts)?versions[0].parts:[];
 const size=parts.length===1&&Number.isSafeInteger(parts[0].size)&&parts[0].size>0?
  parts[0].size:null;
 return {id,title:typeof item.title==='string'&&item.title.trim()?item.title:tr('doctor.runtime.0',"Film non identifié"),
  kind:views===0?'zero_declared':'unknown_counter',size};
}
function plexWatchRow(item){
 const row=document.createElement('div'),frame=document.createElement('div'),
  body=document.createElement('div'),name=document.createElement('strong'),
  detail=document.createElement('small');
 row.className='history-row';frame.className='history-poster';body.className='history-body';
 const poster=safePoster('/api/plex/poster/'+item.id);
 if(poster&&shouldLoadPoster(poster)){const img=document.createElement('img');img.src=poster;img.alt='';
  img.loading='lazy';img.referrerPolicy='no-referrer';
  img.addEventListener('error',()=>{notePosterFailure(poster);img.remove();},{once:true});
  frame.append(img);}
 name.textContent=item.title;
 detail.textContent=(item.kind==='zero_declared'?tr('doctor.runtime.1',"Compteur Plex : 0 lecture"):tr('doctor.runtime.2',"Compteur Plex non renseigné"))+
  (item.size===null?tr('doctor.runtime.3'," · taille inconnue"):tr('doctor.dynamic.sizeReported',' · taille déclarée : {size} Go',{size:(item.size/1e9).toLocaleString(currentLocale(),{maximumFractionDigits:2})}));
 body.append(name,detail);row.append(frame,body);return row;
}

const byId=id=>document.getElementById(id);
const localized=(fr,en,es,it,de)=>({fr,en,es,it,de}[currentLocale().split('-')[0]]||en);
const conflict=()=>localized('Écart entre profil et dimensions','Profile and dimensions differ','Perfil y dimensiones distintos','Profilo e dimensioni diversi','Profil und Abmessungen weichen ab');
function technicalText(data){
 if(!data||typeof data!=='object')return '';
 const frame=data.width&&data.height?data.width+' × '+data.height:null;
 const profile=data.profileHeight?data.profileHeight+'p':null;
 const depth=data.bitDepth?data.bitDepth+' bit':null;
 const rate=data.bitrate?number(data.bitrate)+' bit/s':null;
 const channels=data.audioChannels?data.audioChannels+' ch':null;
 const subtitles=localized('Sous-titres','Subtitles','Subtítulos','Sottotitoli','Untertitel');
 const audio=data.audioLanguages?'Audio '+data.audioLanguages:null;
 const subs=data.subtitles?subtitles+' '+data.subtitles:null;
 const limit=localized('Métadonnées, intégrité non vérifiée','Metadata, integrity unverified','Metadatos, integridad sin verificar','Metadati, integrità non verificata','Metadaten, Integrität ungeprüft');
 const parts=[profile,frame,data.videoCodec,depth,rate,data.dynamicRange,data.audioCodec,channels,audio,subs,limit];
 return ' · '+parts.filter(value=>typeof value==='string'&&value).join(' · ');
}
function coverageText(data){
 if(!Number.isSafeInteger(data?.inspected)||data.inspected<1)return '';
 const counts=[
  [localized('Dimensions','Dimensions','Dimensiones','Dimensioni','Abmessungen'),data.dimensions],
  [localized('Débit','Bitrate','Tasa de bits','Bitrate','Bitrate'),data.bitrate],
  ['Audio',data.audioCodec],
  [localized('Sous-titres','Subtitles','Subtítulos','Sottotitoli','Untertitel'),data.subtitles]
 ];
 return ' · '+counts.map(([name,count])=>name+' '+number(count)+'/'+number(data.inspected)).join(' · ');
}
const labels={
 resolution_conflict:'',
 monitored_missing:tr('doctor.runtime.4',"Film surveillé sans fichier"),zero_size:tr('doctor.runtime.5',"Taille déclarée : 0 octet"),
 unknown_size:tr('doctor.runtime.6',"Taille non renseignée"),unknown_codec:tr('doctor.runtime.7',"Codec inconnu"),
 unknown_resolution:tr('doctor.runtime.8',"Résolution inconnue"),invalid_identity:tr('doctor.runtime.9',"Identifiant invalide"),
 duplicate_identity:tr('doctor.runtime.10',"Identifiant en double"),foreign_series_file:tr('doctor.runtime.11',"Fichier d’une autre série")
};
const severityLabels={warning:'Avertissement',information:'Information'};
const kindKeys={monitored_missing:4,zero_size:5,unknown_size:6,unknown_codec:7,
 unknown_resolution:8,invalid_identity:9,duplicate_identity:10,foreign_series_file:11};
const kindText=kind=>kind==='resolution_conflict'?conflict():tr('doctor.runtime.'+kindKeys[kind],labels[kind]);
const severityText=level=>tr('doctor.runtime.'+(level==='warning'?12:13),severityLabels[level]);
const number=n=>Number.isSafeInteger(n)&&n>=0?n.toLocaleString(currentLocale()):'—';
export function doctorRows(payload,source) {
 if(!payload || !Array.isArray(payload.findings))return [];
 return payload.findings.filter(f=>f && typeof f==='object' && Object.hasOwn(labels,f.kind) &&
  Object.hasOwn(severityLabels,f.severity))
  .map(f=>({source,kind:f.kind,severity:f.severity,
   title:typeof f.title==='string'&&f.title.trim()?f.title:
    'Média '+(Number.isSafeInteger(f.mediaId)&&f.mediaId>0?f.mediaId:tr('doctor.runtime.14',"non identifié")),
   detail:kindText(f.kind)+technicalText(f.technical)}));
}
const sourceNames={radarr:'Radarr',sonarr:'Sonarr'};
export function doctorTotals(results) {
 const sums={warning:0,information:0,byKind:{},limited:false,incomplete:false};
 for(const source of Object.keys(sourceNames)){
  const payload=results?.[source];
  if(!doctorSummary(payload))continue;
  for(const severity of ['warning','information']){
   const count=payload.bySeverity?.[severity];
   if(Number.isSafeInteger(count)&&count>=0)sums[severity]+=count;
  }
  for(const kind of Object.keys(labels)){
   const count=payload.byKind?.[kind];
   if(Number.isSafeInteger(count)&&count>=0)sums.byKind[kind]=(sums.byKind[kind]||0)+count;
  }
  sums.limited ||= doctorSummary(payload).limited;
  sums.incomplete ||= doctorSummary(payload).incomplete;
 }
 return sums;
}
function findingRow(item){
 const row=document.createElement('div'),body=document.createElement('div'),
  title=document.createElement('strong'),detail=document.createElement('small');
 row.className='doctor-row doctor-'+item.severity;
 body.className='history-body';title.textContent=item.title;
 detail.textContent=sourceNames[item.source]+' · '+severityText(item.severity)+' · '+item.detail;
 body.append(title,detail);row.append(body);return row;
}
function breakdownRow(label,count){
 const line=document.createElement('div'),title=document.createElement('span'),value=document.createElement('strong');
 line.className='dash-line';title.textContent=label;value.textContent=number(count);
 line.append(title,value);return line;
}
export function doctorSeriesCoverage(payload) {
 const scanned=payload?.seriesScanned,total=payload?.seriesTotal;
 return Number.isSafeInteger(scanned)&&Number.isSafeInteger(total)&&
  scanned>=0&&total>=0&&scanned<=total?{scanned,total}:null;
}
export function doctorSummary(payload) {
 if(!payload || !Number.isSafeInteger(payload.totalFindings) ||
  payload.totalFindings<0 || !Number.isSafeInteger(payload.scanned) || payload.scanned<0)return null;
 const shown=Array.isArray(payload.findings)?payload.findings.length:0;
 return {scanned:payload.scanned,total:payload.totalFindings,shown,
  incomplete:payload.incomplete===true,limited:payload.totalFindings>shown};
}
export function doctorEmptyFilter(results,source,severity,kind,errors={}) {
 const selected=source==='all'?['radarr','sonarr']:[source];
 const available=selected.filter(name=>doctorSummary(results?.[name]));
 const failed=selected.some(name=>errors?.[name]);
 if(!available.length)return failed?tr('doctor.runtime.15',"Sources indisponibles · aucun résultat exploitable."):
  tr('doctor.runtime.16',"Aucune analyse effectuée.");
 const incomplete=failed||available.length!==selected.length||
  available.some(name=>doctorSummary(results[name]).incomplete);
 const limited=available.some(name=>doctorSummary(results[name]).limited);
 // Aggregate severity and kind counts are independent; their intersection is
 // only known from displayed findings, not from either full histogram.
 const counts=available.map(name=>{
  const payload=results[name];
  if(kind!=='all'&&severity!=='all')return null;
  if(kind!=='all')return payload.byKind?.[kind];
  if(severity!=='all')return payload.bySeverity?.[severity];
  return payload.totalFindings;
 });
 const unknown=counts.some(count=>!Number.isSafeInteger(count)||count<0);
 const total=counts.reduce((sum,count)=>sum+(Number.isSafeInteger(count)&&count>=0?count:0),0);
 if(incomplete||limited||unknown)return tr('doctor.runtime.17',"Aucun détail disponible pour ce filtre · analyse limitée ou partielle.");
 if(total>0)return tr('doctor.runtime.18',"Des observations existent pour ce filtre, mais aucun détail n’est disponible.");
 return tr('doctor.runtime.19',"Aucune anomalie dans ce filtre.");
}
async function read(path) {
 const response=await apiFetch(path,{credentials:'same-origin',cache:'no-store'});
 const data=await response.json().catch(()=>({}));
 if(!response.ok)throw Error(data.error||tr('doctor.runtime.20',"Source indisponible"));
 return data;
}
export function createDoctor(isAuthenticated) {
 const {clearQuvenImprovable}=createQuvenImprovable(isAuthenticated);
 const {clear:clearRetention,load:loadRetention}=createMediaRetention(isAuthenticated,read);
 let generation=0,busy=false,results={radarr:null,sonarr:null},errors={};
 let expanded=false,watchRevision=0,watchBusy=false,watchExpanded=false,watchRows=[];
 const watchButton=byId('doctor-watch-refresh'),watchStatus=byId('doctor-watch-status');
 const watchSummary=byId('doctor-watch-summary'),watchList=byId('doctor-watch-list'),
  watchMore=byId('doctor-watch-more');
 function drawWatch(){
  renderHistory(watchList,watchMore,watchRows,watchExpanded,plexWatchRow);
  if(!watchRows.length){watchList.textContent=tr('doctor.runtime.21',"Aucun film à examiner dans les pages analysées.");}
 }
 function resetWatch(){
  ++watchRevision;watchBusy=false;watchExpanded=false;watchRows=[];
  watchButton.disabled=false;watchStatus.textContent=tr('doctor.runtime.22',"Examen facultatif, lancé uniquement sur demande.");
  watchSummary.textContent='';watchList.replaceChildren();watchMore.hidden=true;
 }
 async function scanWatch(){
  if(!isAuthenticated()||watchBusy||location.hash!=='#doctor')return;
  const revision=++watchRevision;watchBusy=true;watchButton.disabled=true;
  watchExpanded=false;watchRows=[];watchSummary.textContent='';
  watchList.replaceChildren();watchMore.hidden=true;
  const current=()=>revision===watchRevision&&isAuthenticated()&&location.hash==='#doctor';
  let scanned=0,unknown=0,zero=0,pages=0,incomplete=false;
  const seen=new Set();
  try{
   const overview=await read('/api/plex/overview');
   if(!current())return;
   if(overview.configured!==true||!Array.isArray(overview.libraries))throw Error(tr('doctor.runtime.23',"Bibliothèques Plex indisponibles"));
   const movies=overview.libraries.filter(x=>x.type==='movie'&&watchId(x.id));
   if(!movies.length){watchStatus.textContent=tr('doctor.runtime.24',"Aucune bibliothèque de films Plex disponible.");return;}
   for(const library of movies){
    let offset=0;
    while(true){
     if(!current())return;
     if(pages>=WATCH_MAX_PAGES){incomplete=true;break;}
     watchStatus.textContent=tr('doctor.dynamic.watchProgress','Lecture Plex · {count} films parcourus…',{count:scanned});
     const page=await read('/api/plex/libraries/'+library.id+'/'+offset);
     if(!current())return;
     if(!Array.isArray(page.items)||page.items.length>WATCH_PAGE_SIZE||page.offset!==offset)
      throw Error(tr('doctor.runtime.25',"Pagination Plex incohérente"));
     pages++;
     for(const item of page.items){
      scanned++;
      const id=watchId(item.id);
      if(!id||seen.has(id)){incomplete=true;continue;}
      seen.add(id);
      const observation=plexWatchObservation(item);
      if(!observation)continue;
      if(observation.kind==='unknown_counter')unknown++;else zero++;
      if(watchRows.length<WATCH_MAX_DETAILS)watchRows.push(observation);
     }
     if(page.nextOffset==null){
      if(Number.isSafeInteger(page.total)&&offset+page.items.length<page.total)
       incomplete=true;
      if(!Number.isSafeInteger(page.total))incomplete=true;
      break;
     }
     if(!Number.isSafeInteger(page.nextOffset)||page.nextOffset!==offset+WATCH_PAGE_SIZE)
      throw Error(tr('doctor.runtime.25',"Pagination Plex incohérente"));
     offset=page.nextOffset;
    }
    if(incomplete&&pages>=WATCH_MAX_PAGES)break;
   }
   if(!current())return;
   watchSummary.textContent=tr('doctor.dynamic.watchTotals','{zero} compteur(s) à 0 · {unknown} compteur(s) absents · {scanned} films examinés',{zero,unknown,scanned})+
    (incomplete?tr('doctor.dynamic.coverageIncomplete',' · couverture incomplète'):tr('doctor.dynamic.librariesScanned',' · bibliothèques parcourues'))+
    (zero+unknown>WATCH_MAX_DETAILS?tr('doctor.dynamic.detailsLimited',' · détails limités à {count}',{count:WATCH_MAX_DETAILS}):'');
   watchStatus.textContent=tr('doctor.runtime.26',"Observations Plex uniquement. Une absence de lecture déclarée ne prouve pas qu’un film n’a jamais été regardé. Aucune suppression ni estimation de stockage récupérable.");
   drawWatch();
  }catch(error){
   if(current()){
    watchStatus.textContent=tr('doctor.dynamic.watchFailure','Examen partiel ou indisponible : {message}. Aucun résultat ne peut être considéré comme exhaustif.',{message:error.message});
    watchSummary.textContent=tr('doctor.dynamic.watchInterrupted','{count} films parcourus avant interruption · couverture incomplète',{count:scanned});
    drawWatch();
   }
  }finally{
   if(revision===watchRevision){watchBusy=false;watchButton.disabled=false;}
  }
 }
 watchButton.addEventListener('click',scanWatch);
 watchMore.addEventListener('click',()=>{if(!isAuthenticated())return;watchExpanded=!watchExpanded;drawWatch();});
 const status=byId('doctor-status'),button=byId('doctor-refresh');
 const sources=byId('doctor-source'),severity=byId('doctor-severity'),kind=byId('doctor-kind');
 const summary=byId('doctor-summary'),list=byId('doctor-findings'),more=byId('doctor-more'),overview=byId('doctor-overview');
 function draw(){
  summary.replaceChildren();
  for(const source of ['radarr','sonarr']){
   const payload=results[source],info=doctorSummary(payload);
   const card=document.createElement('div'),name=document.createElement('strong'),
    details=document.createElement('span');
   card.className='dash-service';name.textContent=source==='radarr'?'Radarr':'Sonarr';
   const coverage=source==='sonarr'?doctorSeriesCoverage(payload):null;
   details.textContent=info?
    tr('doctor.dynamic.doctorCounts','{total} observation(s) · {scanned} entrée(s) analysée(s)',{total:number(info.total),scanned:number(info.scanned)})+
     (coverage?tr('doctor.dynamic.seriesScanned',' · {done}/{total} séries parcourues',{done:number(coverage.scanned),total:number(coverage.total)}):'')+
     tr('doctor.dynamic.warnings',' · {count} avertissement(s)',{count:number(payload.bySeverity?.warning??0)})+
     tr('doctor.dynamic.infos',' · {count} information(s)',{count:number(payload.bySeverity?.information??0)})+
     (info.incomplete?tr('doctor.dynamic.partial',' · analyse partielle'):'')+(info.limited?tr('doctor.dynamic.limited',' · détails limités'):''):
    errors[source]?'Indisponible · '+errors[source]:tr('doctor.runtime.33',"Non analysé");
   if(info)details.textContent+=coverageText(payload.technicalCoverage);
   card.append(name,details);summary.append(card);
  }
  overview.replaceChildren();
  const hasResult=Object.values(results).some(payload=>doctorSummary(payload));
  if(hasResult){
   const totals=doctorTotals(results);
   const heading=document.createElement('strong');
   heading.textContent=tr('doctor.dynamic.summary','Bilan des observations · {warnings} avertissement(s) · {infos} information(s)',{warnings:number(totals.warning),infos:number(totals.information)});
   overview.append(heading);
   for(const kindName of Object.keys(labels)){
    if(totals.byKind[kindName]>0)overview.append(breakdownRow(kindText(kindName),totals.byKind[kindName]));
   }
   if(totals.limited||totals.incomplete){
    const note=document.createElement('small');
    note.textContent=totals.incomplete?tr('doctor.runtime.27',"Analyse partielle : seuls les éléments inspectés sont comptés."):
     tr('doctor.runtime.28',"Le récapitulatif porte sur toutes les entrées analysées, même au-delà des 500 détails par service.");
    overview.append(note);
   }
  }
  const rows=['radarr','sonarr'].flatMap(source=>doctorRows(results[source],source))
   .filter(r=>(sources.value==='all'||r.source===sources.value) &&
    (severity.value==='all'||r.severity===severity.value) &&
    (kind.value==='all'||r.kind===kind.value))
   .sort((a,b)=>(a.severity==='warning'?0:1)-(b.severity==='warning'?0:1))
   .map(findingRow);
  renderHistory(list,more,rows,expanded);
  if(!rows.length){
   list.textContent=doctorEmptyFilter(results,sources.value,severity.value,kind.value,errors);
  }
 }
 function updateKinds(){
  const selected=kind.value;
  const found=new Set(['radarr','sonarr'].flatMap(source=>[
   ...Object.keys(results[source]?.byKind||{}),
   ...doctorRows(results[source],source).map(x=>x.kind)]));
  kind.replaceChildren();
  for(const value of ['all',...Object.keys(labels).filter(x=>found.has(x))]){
   const option=document.createElement('option');option.value=value;
   option.textContent=value==='all'?tr('doctor.runtime.29',"Toutes les catégories"):kindText(value);
   kind.append(option);
  }
  kind.value=found.has(selected)?selected:'all';
 }
 function clearDoctor(){
  clearQuvenImprovable();
  clearRetention();
  resetWatch();
  generation++;busy=false;results={radarr:null,sonarr:null};errors={};expanded=false;
  button.disabled=false;status.textContent=tr('doctor.runtime.30',"Cliquez sur Analyser pour lancer un diagnostic.");
  sources.value='all';severity.value='all';kind.value='all';updateKinds();summary.replaceChildren();overview.replaceChildren();list.replaceChildren();more.hidden=true;
 }
 async function analyzeDoctor(){
  if(busy||!isAuthenticated()||location.hash!=='#doctor')return;
  void loadRetention();
  const ticket=++generation;busy=true;button.disabled=true;
  results={radarr:null,sonarr:null};errors={};expanded=false;updateKinds();draw();
  const requests=[
   ['radarr','/api/radarr/movies'],
   ['sonarr','/api/sonarr/storage']
  ];
  for(const [source,path] of requests){
   if(ticket!==generation||!isAuthenticated())return;
   status.textContent=tr('media-doctor.analysis',"Analyse en cours · {service}…",{service:source==='radarr'?'Radarr':'Sonarr'});
   try{
    const response=await read(path);
    if(ticket!==generation||!isAuthenticated())return;
    const payload=response.diagnostics;
    if(!doctorSummary(payload))throw Error(tr('doctor.runtime.31',"Diagnostic non disponible"));
    results[source]=payload;
   }catch(e){if(ticket===generation)errors[source]=tr('doctor.runtime.32',"Diagnostic indisponible");}
   if(ticket!==generation||!isAuthenticated())return;
   updateKinds();draw();
  }
  busy=false;button.disabled=false;
  const failed=Object.keys(errors).length;
  const partial=Object.values(results).some(r=>r?.incomplete===true);
  const limited=Object.values(results).some(r=>doctorSummary(r)?.limited);
  status.textContent=(failed||partial?tr('doctor.dynamic.partialDone','Diagnostic partiel · {count} source(s) indisponible(s).',{count:failed}):
   tr('doctor.dynamic.complete','Diagnostic terminé · observations déclarées, sans contrôle physique des fichiers.'))+
   (limited?tr('doctor.dynamic.limitWarning',' Les filtres concernent les 500 détails prioritaires par service ; les totaux portent sur les entrées effectivement analysées.'):'');
 }
 document.addEventListener?.('vision:language',()=>{if(isAuthenticated()&&location.hash==='#doctor'){updateKinds();draw();if(watchRows.length)drawWatch();}});
 button.addEventListener('click',analyzeDoctor);
 for(const select of [sources,severity,kind])select.addEventListener('change',()=>{expanded=false;draw();});
 more.addEventListener('click',()=>{expanded=!expanded;draw();});
 return {clearDoctor,analyzeDoctor};
}
