import { apiFetch } from '../api.js';
import { storageSources,scanQuvenStorage } from './storage-sources.js';
import { formatTdarrMetric } from './tdarr.js';
import { fileName } from './dom.js';
import { qualityAssessment } from './quality.js';
import {translate as tr,currentLocale} from './i18n.js';

const el=id=>document.getElementById(id);
const units={fr:['To','Go','Mo'],en:['TB','GB','MB'],it:['TB','GB','MB'],de:['TB','GB','MB'],es:['TB','GB','MB']};
const knownNumber=value=>Number.isSafeInteger(value)&&value>=0;
export const storageReported=payload=>payload!==null&&typeof payload==='object'&&!Array.isArray(payload);
export function storageSize(value) {
 if(!knownNumber(value))return tr('storage.runtime.unavailable',"Indisponible");
 const unit=value>=1e12?1e12:value>=1e9?1e9:value>=1e6?1e6:1;
 const labels=units[currentLocale()]??units.fr;
 const name=unit===1e12?labels[0]:unit===1e9?labels[1]:unit===1e6?labels[2]:tr('storage.runtime.octets','octets');
 return (value/unit).toLocaleString(currentLocale(),{maximumFractionDigits:unit===1?0:2})+' '+name;
}
export function storageLibraryRows(storage) {
 if(!storage||typeof storage.libraries!=='object'||!storage.libraries)return [];
 return Object.entries(storage.libraries).filter(([,v])=>v&&typeof v==='object')
  .map(([root,value])=>({name:fileName(root)||root,
   files:knownNumber(value.fileCount)?value.fileCount:null,
   bytes:knownNumber(value.completeBytes)?value.completeBytes:null,
   subtotal:knownNumber(value.knownBytes)?value.knownBytes:null}))
  .sort((a,b)=>(b.subtotal??-1)-(a.subtotal??-1)||a.name.localeCompare(b.name,currentLocale()));
}
/** Vision's actual objectives prevent treating large files as approved transcodes. */
export function storageVisionRows(storage,movies,objectives) {
 const indexed=new Map((Array.isArray(movies)?movies:[])
  .filter(m=>Number.isSafeInteger(m?.id)&&m.id>0).map(m=>[m.id,m]));
 const eligible=storageReviewRows(storage);
 return eligible.map(item=>{
  const source=indexed.get(item.id);
  const groups=source&&typeof objectives==='function'?objectives(source):null;
  if(!Array.isArray(groups))return {...item,vision:tr('storage.runtime.objectivesUnavailable',"Objectifs indisponibles"),approved:false};
  const check=qualityAssessment(source,groups,true);
  return {...item,vision:check.status==='satisfied'?tr('storage.runtime.objectivesMet',"Objectifs atteints"):
   check.status==='upgrade'?tr('storage.runtime.objectivesUnmet',"Objectifs non atteints"):
   check.status==='unknown'?tr('storage.runtime.objectivesReview',"Objectifs à vérifier"):tr('storage.runtime.objectivesUnset',"Objectifs non configurés"),approved:false};
 });
}
export function storageReviewRows(storage) {
 return (Array.isArray(storage?.largest)?storage.largest:[])
  .filter(v=>v&&knownNumber(v.size)&&v.size>0&&knownNumber(v.id)&&v.id>0)
  .slice(0,20).map(v=>({id:v.id,title:typeof v.title==='string'&&v.title.trim()?v.title:tr('storage.runtime.file','Fichier {id}',{id:v.id}),
   bytes:v.size,codec:v.codec||'unknown',resolution:v.resolution||tr('storage.runtime.unknownResolution','inconnue'),
   review:v.av1Review===true,savings:null}));
}
function row(label,value){
 const item=document.createElement('div'),name=document.createElement('span'),amount=document.createElement('strong');
 item.className='dash-line';name.textContent=label;amount.textContent=value;item.append(name,amount);return item;
}
function card(container,title,details){
 const item=document.createElement('div'),name=document.createElement('strong'),description=document.createElement('span');
 item.className='dash-service';name.textContent=title;description.textContent=details;
 item.append(name,description);container.append(item);
}
async function read(path){
 const response=await apiFetch(path,{credentials:'same-origin',cache:'no-store'});
 const data=await response.json().catch(()=>({}));
 if(!response.ok)throw Error(data.error||tr('storage.runtime.sourceUnavailable',"Source indisponible"));
 return data;
}
function renderBreakdown(storage,targetId='storage-breakdown') {
 const target=el(targetId);target.replaceChildren();
 for(const [title,counts] of [['Codec',storage?.codecs],[tr('storage.runtime.resolution',"Résolution"),storage?.resolutions]]){
  if(!counts||typeof counts!=='object')continue;
  for(const [name,count] of Object.entries(counts)){
   if(knownNumber(count))target.append(row(title+' · '+name,tr('storage.runtime.files','{count} fichier(s)',{count:count.toLocaleString(currentLocale())})));
  }
 }
 if(!target.childElementCount)target.textContent=tr('storage.runtime.breakdownUnavailable',"Répartition indisponible.");
}
function renderStorage(radarr,sonarr,quven,tdarr,errors,objectives){
 const summary=storageSources(radarr,quven,tdarr),s=radarr?.storage;
 const availableRadarr=storageReported(radarr)&&storageReported(s);
 const cards=el('storage-source-cards');cards.replaceChildren();
 const logical=summary.sources.radarr;
 card(cards,'Radarr · '+tr('storage.runtime.catalog','Catalogue'),!availableRadarr?tr('storage.runtime.inaccessible','Indisponible · Radarr inaccessible',{service:'Radarr'}):logical.complete?
  storageSize(logical.completeBytes)+tr('storage.runtime.completeLogical'," · total logique complet"):
  storageSize(logical.knownBytes)+tr('storage.runtime.partialLogical'," · sous-total connu, inventaire incomplet"));
 const sonarrStorage=sonarr?.storage;
 const sonarrReady=storageReported(sonarr)&&storageReported(sonarrStorage);
 card(cards,'Sonarr · '+tr('storage.runtime.catalog','Catalogue'),!sonarrReady?tr('storage.runtime.inaccessible','Indisponible · Sonarr inaccessible',{service:'Sonarr'}):
  knownNumber(sonarrStorage.completeBytes)?storageSize(sonarrStorage.completeBytes)+tr('storage.runtime.completeLogical'," · total logique complet"):
  storageSize(sonarrStorage.knownBytes)+tr('storage.runtime.partialLogical'," · sous-total connu, inventaire incomplet"));
 card(cards,'Quven · '+tr('storage.runtime.server','Serveur'),storageSize(summary.sources.quven.reportedBytes)+
  ' · '+tr('storage.runtime.declaredFiles','{count} fichier(s) déclarés',{count:summary.sources.quven.reportedFiles??'—'}));
 const metrics=Array.isArray(tdarr)?tdarr:Array.isArray(tdarr?.metrics)?tdarr.metrics:null;
 const metric=metrics?.find(m=>m?.id==='totals.spaceSaved')||null;
 card(cards,'Tdarr · '+tr('storage.runtime.history','Historique'),formatTdarrMetric(metric)+tr('storage.runtime.pastSavings'," · économies passées, non prévisionnelles"));
 const libraries=el('storage-libraries');libraries.replaceChildren();
 for(const item of storageLibraryRows(s))libraries.append(row(
  item.name+' · '+tr('storage.runtime.files','{count} fichier(s)',{count:item.files??'?'}),
  item.bytes!==null?storageSize(item.bytes):storageSize(item.subtotal)+tr('storage.runtime.partial'," · partiel")));
 if(!libraries.childElementCount)libraries.textContent=tr('storage.runtime.librariesUnavailable',"Bibliothèques indisponibles.");
 renderBreakdown(s);
 const sonarrLibraries=el('storage-sonarr-libraries');sonarrLibraries.replaceChildren();
 for(const item of storageLibraryRows(sonarrStorage))sonarrLibraries.append(row(
  item.name+' · '+tr('storage.runtime.files','{count} fichier(s)',{count:item.files??'?'}),
  item.bytes!==null?storageSize(item.bytes):storageSize(item.subtotal)+tr('storage.runtime.partial'," · partiel")));
 if(!sonarrLibraries.childElementCount)sonarrLibraries.textContent=tr('storage.runtime.librariesUnavailable',"Bibliothèques indisponibles.");
 renderBreakdown(sonarrStorage,'storage-sonarr-breakdown');
 const sonarrLargest=el('storage-sonarr-largest');sonarrLargest.replaceChildren();
 for(const item of storageReviewRows(sonarrStorage))card(sonarrLargest,item.title,
  storageSize(item.bytes)+' · '+item.codec+' · '+item.resolution+
  (item.review?tr('storage.runtime.av1Review'," · AV1 à étudier"):'')+tr('storage.runtime.manualOnly'," · examen manuel uniquement"));
 if(!sonarrLargest.childElementCount)sonarrLargest.textContent=tr('storage.runtime.noLargeFiles',"Aucun fichier volumineux disponible.");
 const largest=el('storage-largest');largest.replaceChildren();
 for(const item of storageVisionRows(s,radarr?.movies,objectives))card(largest,item.title,
  storageSize(item.bytes)+' · '+item.codec+' · '+item.resolution+
  (item.review?tr('storage.runtime.av1Review'," · AV1 à étudier"):'')+' · '+item.vision+tr('storage.runtime.futureUnknown'," · gain futur indéterminable"));
 if(!largest.childElementCount)largest.textContent=tr('storage.runtime.noLargeFiles',"Aucun fichier volumineux disponible.");
 return summary;
}
export function createStorage(isAuthenticated,objectives){
 let generation=0,loading=false,lastResult=null;
 function clearStorage(){
  generation++;loading=false;lastResult=null;
  for(const id of ['storage-source-cards','storage-libraries','storage-breakdown','storage-largest','storage-sonarr-libraries','storage-sonarr-breakdown','storage-sonarr-largest'])el(id).replaceChildren();
  el('storage-status').textContent=tr('storage.runtime.signIn',"Connexion requise.");
  el('storage-refresh').disabled=false;
 }
 async function loadStorage(){
  if(!isAuthenticated()||loading||location.hash!=='#storage')return;
  const ticket=++generation;loading=true;lastResult=null;
  el('storage-refresh').disabled=true;el('storage-status').textContent=tr('storage.runtime.readonlyScan',"Analyse en lecture seule…");
  const names=['/api/radarr/movies','/api/sonarr/storage','/api/quven/statistics','/api/tdarr/statistics'];
  const sources=[null,null,null,null],errors=[];
  let sonarrScanBusy=false;
  let finished=0;
  for(const i of [0,2,3,1]){
   if(ticket!==generation||!isAuthenticated())return;
   try{sources[i]=await read(names[i]);}catch(error){
    errors.push(names[i]);
    if(i===1&&typeof error.message==='string'&&error.message.includes('Analyse Sonarr déjà en cours'))
     sonarrScanBusy=true;
   }
   if(ticket!==generation||!isAuthenticated())return;
   finished++;
   renderStorage(...sources,errors,objectives);
   el('storage-status').textContent=tr('storage.runtime.readonlyProgress','Analyse en lecture seule · {count}/4 sources traitées.',{count:finished});
  }
  el('storage-status').textContent=tr('storage.runtime.quvenScanning',"Analyse des inventaires Quven…");
  let review=null,inventoryFailure=null;
  try{review=await scanQuvenStorage(read,()=>ticket===generation&&isAuthenticated()&&location.hash==='#storage');}
  catch(error){inventoryFailure=error;errors.push('Inventaire Quven');}
  if(ticket!==generation||!isAuthenticated())return;
  if(review&&(review.partial||review.state==='permission'||review.state==='unavailable'))errors.push('Inventaire Quven '+review.state);
  else if(!review&&!inventoryFailure)errors.push('Inventaire Quven interrompu');
  lastResult={sources,errors,review,inventoryFailure,sonarrScanBusy};
  drawResult();loading=false;el('storage-refresh').disabled=false;
 }
 function drawResult(){
  if(!lastResult)return;
  const {sources,errors,review,inventoryFailure,sonarrScanBusy}=lastResult;
  renderStorage(...sources,errors,objectives);
  const cards=el('storage-source-cards');
  if(review){
   const inventoryLabel=review.state==='empty'?tr('storage.runtime.emptyMedia',"Aucun média"):
    review.state==='permission'?tr('storage.runtime.denied',"Accès refusé"):
    review.state==='unavailable'?tr('storage.runtime.unavailable',"Indisponible"):
    review.partial?tr('storage.runtime.partialCoverage',"Couverture partielle"):tr('storage.runtime.fullInventory',"Inventaire complet");
   const detail=review.state==='permission'||review.state==='unavailable'?
    tr('storage.runtime.quvenFailure','{label} · {count} échec(s) · vérifier les autorisations et le diagnostic Quven',{label:inventoryLabel,count:review.errors}):
    tr('storage.runtime.quvenSummary','{count} médias · {pages} pages · {unknown} tailles inconnues · {size} logiques · {label} · non additionné aux autres sources',{count:review.count,pages:review.pages,unknown:review.unknown,size:storageSize(review.knownBytes),label:inventoryLabel});
   card(cards,tr('storage.runtime.inspected',"Quven · Inventaire inspecté"),detail);
   for(const item of review.largest)card(cards,'Quven · '+item.title,storageSize(item.bytes)+' · '+(item.type==='show'?tr('storage.runtime.series','Série'):tr('storage.runtime.movie','Film'))+' · '+(item.addedAt?tr('storage.runtime.addedDate','Ajout : {date}',{date:new Date(item.addedAt).toLocaleDateString(currentLocale())}):tr('storage.runtime.unknownDate',"Date inconnue"))+tr('storage.runtime.reviewOnly'," · examen manuel"));

  }else if(!inventoryFailure){

   card(cards,tr('storage.runtime.inventory',"Quven · Inventaire"),tr('storage.runtime.scanInterrupted',"Analyse interrompue · relancer depuis cet onglet"));
  }else card(cards,tr('storage.runtime.inventory',"Quven · Inventaire"),inventoryFailure?.message==='Bibliothèques Quven indisponibles'?
   tr('storage.runtime.libraryDenied',"Bibliothèques indisponibles · vérifier les autorisations Quven"):
   tr('storage.runtime.libraryFetchError',"Indisponible · échec de récupération des bibliothèques"));

  const sonarr=sources[1];
  const detail=knownNumber(sonarr?.seriesScanned)&&knownNumber(sonarr?.seriesTotal)?
   tr('storage.runtime.seriesScanned',' · Sonarr : {done}/{total} séries analysées.',{done:sonarr.seriesScanned,total:sonarr.seriesTotal}):'';
  el('storage-status').textContent=(sonarrScanBusy?
   tr('storage.runtime.sonarrBusy',"Analyse Sonarr déjà en cours · résultats Sonarr momentanément indisponibles. Relance l’analyse après la fin du scan."):
   errors.length||sonarr?.complete===false?
   tr('storage.runtime.partialResult','Analyse partielle · {count} source(s) indisponible(s).',{count:errors.length}):
   tr('storage.runtime.sourceDone',"Sources consultées · données déclarées, sans addition inter-services."))+detail;
 }
 document.addEventListener?.('vision:language',()=>{if(isAuthenticated()&&!loading&&location.hash==='#storage')drawResult();});
 el('storage-refresh').addEventListener('click',loadStorage);
 return {loadStorage,clearStorage};
}
