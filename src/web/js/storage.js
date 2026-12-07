import { apiFetch } from '../api.js';
import { storageSources,scanQuvenStorage } from './storage-sources.js';
import { formatTdarrMetric } from './tdarr.js';
import { fileName } from './dom.js';
import { qualityAssessment } from './quality.js';

const el=id=>document.getElementById(id);
const knownNumber=value=>Number.isSafeInteger(value)&&value>=0;
export const storageReported=payload=>payload!==null&&typeof payload==='object'&&!Array.isArray(payload);
export function storageSize(value) {
 if(!knownNumber(value))return 'Indisponible';
 const unit=value>=1e12?1e12:value>=1e9?1e9:value>=1e6?1e6:1;
 const name=unit===1e12?'To':unit===1e9?'Go':unit===1e6?'Mo':'octets';
 return (value/unit).toLocaleString('fr-FR',{maximumFractionDigits:unit===1?0:2})+' '+name;
}
export function storageLibraryRows(storage) {
 if(!storage||typeof storage.libraries!=='object'||!storage.libraries)return [];
 return Object.entries(storage.libraries).filter(([,v])=>v&&typeof v==='object')
  .map(([root,value])=>({name:fileName(root)||root,
   files:knownNumber(value.fileCount)?value.fileCount:null,
   bytes:knownNumber(value.completeBytes)?value.completeBytes:null,
   subtotal:knownNumber(value.knownBytes)?value.knownBytes:null}))
  .sort((a,b)=>(b.subtotal??-1)-(a.subtotal??-1)||a.name.localeCompare(b.name,'fr'));
}
/** Vision's actual objectives prevent treating large files as approved transcodes. */
export function storageVisionRows(storage,movies,objectives) {
 const indexed=new Map((Array.isArray(movies)?movies:[])
  .filter(m=>Number.isSafeInteger(m?.id)&&m.id>0).map(m=>[m.id,m]));
 const eligible=storageReviewRows(storage);
 return eligible.map(item=>{
  const source=indexed.get(item.id);
  const groups=source&&typeof objectives==='function'?objectives(source):null;
  if(!Array.isArray(groups))return {...item,vision:'Objectifs indisponibles',approved:false};
  const check=qualityAssessment(source,groups,true);
  return {...item,vision:check.status==='satisfied'?'Objectifs atteints':
   check.status==='upgrade'?'Objectifs non atteints':
   check.status==='unknown'?'Objectifs à vérifier':'Objectifs non configurés',approved:false};
 });
}
export function storageReviewRows(storage) {
 return (Array.isArray(storage?.largest)?storage.largest:[])
  .filter(v=>v&&knownNumber(v.size)&&v.size>0&&knownNumber(v.id)&&v.id>0)
  .slice(0,20).map(v=>({id:v.id,title:typeof v.title==='string'&&v.title.trim()?v.title:'Fichier '+v.id,
   bytes:v.size,codec:v.codec||'unknown',resolution:v.resolution||'inconnue',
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
 if(!response.ok)throw Error(data.error||'Source indisponible');
 return data;
}
function renderBreakdown(storage,targetId='storage-breakdown') {
 const target=el(targetId);target.replaceChildren();
 for(const [title,counts] of [['Codec',storage?.codecs],['Résolution',storage?.resolutions]]){
  if(!counts||typeof counts!=='object')continue;
  for(const [name,count] of Object.entries(counts)){
   if(knownNumber(count))target.append(row(title+' · '+name,count.toLocaleString('fr-FR')+' fichier(s)'));
  }
 }
 if(!target.childElementCount)target.textContent='Répartition indisponible.';
}
function renderStorage(radarr,sonarr,quven,tdarr,errors,objectives){
 const summary=storageSources(radarr,quven,tdarr),s=radarr?.storage;
 const availableRadarr=storageReported(radarr)&&storageReported(s);
 const cards=el('storage-source-cards');cards.replaceChildren();
 const logical=summary.sources.radarr;
 card(cards,'Radarr · Catalogue',!availableRadarr?'Indisponible · Radarr inaccessible':logical.complete?
  storageSize(logical.completeBytes)+' · total logique complet':
  storageSize(logical.knownBytes)+' · sous-total connu, inventaire incomplet');
 const sonarrStorage=sonarr?.storage;
 const sonarrReady=storageReported(sonarr)&&storageReported(sonarrStorage);
 card(cards,'Sonarr · Catalogue',!sonarrReady?'Indisponible · Sonarr inaccessible':
  knownNumber(sonarrStorage.completeBytes)?storageSize(sonarrStorage.completeBytes)+' · total logique complet':
  storageSize(sonarrStorage.knownBytes)+' · sous-total connu, inventaire incomplet');
 card(cards,'Quven · Serveur',storageSize(summary.sources.quven.reportedBytes)+
  ' · '+(summary.sources.quven.reportedFiles??'—')+' fichier(s) déclarés');
 const metrics=Array.isArray(tdarr)?tdarr:Array.isArray(tdarr?.metrics)?tdarr.metrics:null;
 const metric=metrics?.find(m=>m?.id==='totals.spaceSaved')||null;
 card(cards,'Tdarr · Historique',formatTdarrMetric(metric)+' · économies passées, non prévisionnelles');
 const libraries=el('storage-libraries');libraries.replaceChildren();
 for(const item of storageLibraryRows(s))libraries.append(row(
  item.name+' · '+(item.files??'?')+' fichier(s)',
  item.bytes!==null?storageSize(item.bytes):storageSize(item.subtotal)+' · partiel'));
 if(!libraries.childElementCount)libraries.textContent='Bibliothèques indisponibles.';
 renderBreakdown(s);
 const sonarrLibraries=el('storage-sonarr-libraries');sonarrLibraries.replaceChildren();
 for(const item of storageLibraryRows(sonarrStorage))sonarrLibraries.append(row(
  item.name+' · '+(item.files??'?')+' fichier(s)',
  item.bytes!==null?storageSize(item.bytes):storageSize(item.subtotal)+' · partiel'));
 if(!sonarrLibraries.childElementCount)sonarrLibraries.textContent='Bibliothèques indisponibles.';
 renderBreakdown(sonarrStorage,'storage-sonarr-breakdown');
 const sonarrLargest=el('storage-sonarr-largest');sonarrLargest.replaceChildren();
 for(const item of storageReviewRows(sonarrStorage))card(sonarrLargest,item.title,
  storageSize(item.bytes)+' · '+item.codec+' · '+item.resolution+
  (item.review?' · AV1 à étudier':'')+' · examen manuel uniquement');
 if(!sonarrLargest.childElementCount)sonarrLargest.textContent='Aucun fichier volumineux disponible.';
 const largest=el('storage-largest');largest.replaceChildren();
 for(const item of storageVisionRows(s,radarr?.movies,objectives))card(largest,item.title,
  storageSize(item.bytes)+' · '+item.codec+' · '+item.resolution+
  (item.review?' · AV1 à étudier':'')+' · '+item.vision+' · gain futur indéterminable');
 if(!largest.childElementCount)largest.textContent='Aucun fichier volumineux disponible.';
 return summary;
}
export function createStorage(isAuthenticated,objectives){
 let generation=0,loading=false;
 function clearStorage(){
  generation++;loading=false;
  for(const id of ['storage-source-cards','storage-libraries','storage-breakdown','storage-largest','storage-sonarr-libraries','storage-sonarr-breakdown','storage-sonarr-largest'])el(id).replaceChildren();
  el('storage-status').textContent='Connexion requise.';
  el('storage-refresh').disabled=false;
 }
 async function loadStorage(){
  if(!isAuthenticated()||loading||location.hash!=='#storage')return;
  const ticket=++generation;loading=true;
  el('storage-refresh').disabled=true;el('storage-status').textContent='Analyse en lecture seule…';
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
   el('storage-status').textContent='Analyse en lecture seule · '+finished+'/4 sources traitées.';
  }
  el('storage-status').textContent='Analyse des inventaires Quven…';
  let review=null,inventoryFailure=null;
  try{review=await scanQuvenStorage(read,()=>ticket===generation&&isAuthenticated()&&location.hash==='#storage');}
  catch(error){inventoryFailure=error;errors.push('Inventaire Quven');}
  if(ticket!==generation||!isAuthenticated())return;
  const cards=el('storage-source-cards');
  if(review){
   const inventoryLabel=review.state==='empty'?'Aucun média':
    review.state==='permission'?'Accès refusé':
    review.state==='unavailable'?'Indisponible':
    review.partial?'Couverture partielle':'Inventaire complet';
   const detail=review.state==='permission'||review.state==='unavailable'?
    inventoryLabel+' · '+review.errors+' échec(s) · vérifier les autorisations et le diagnostic Quven':
    review.count+' médias · '+review.pages+' pages · '+review.unknown+' tailles inconnues · '+
    storageSize(review.knownBytes)+' logiques · '+inventoryLabel+' · non additionné aux autres sources';
   card(cards,'Quven · Inventaire inspecté',detail);
   for(const item of review.largest)card(cards,'Quven · '+item.title,storageSize(item.bytes)+' · '+(item.type==='show'?'Série':'Film')+' · '+(item.addedAt?'Ajout : '+new Date(item.addedAt).toLocaleDateString('fr-FR'):'Date inconnue')+' · examen manuel');
   if(review.partial||review.state==='permission'||review.state==='unavailable')
    errors.push('Inventaire Quven '+review.state);
  }else if(!inventoryFailure){
   errors.push('Inventaire Quven interrompu');
   card(cards,'Quven · Inventaire','Analyse interrompue · relancer depuis cet onglet');
  }else card(cards,'Quven · Inventaire',inventoryFailure?.message==='Bibliothèques Quven indisponibles'?
   'Bibliothèques indisponibles · vérifier les autorisations Quven':
   'Indisponible · échec de récupération des bibliothèques');
  loading=false;el('storage-refresh').disabled=false;
  const sonarr=sources[1];
  const detail=knownNumber(sonarr?.seriesScanned)&&knownNumber(sonarr?.seriesTotal)?
   ' · Sonarr : '+sonarr.seriesScanned+'/'+sonarr.seriesTotal+' séries analysées.':'';
  el('storage-status').textContent=(sonarrScanBusy?
   'Analyse Sonarr déjà en cours · résultats Sonarr momentanément indisponibles. Relance l’analyse après la fin du scan.':
   errors.length||sonarr?.complete===false?
   'Analyse partielle · '+errors.length+' source(s) indisponible(s).':
   'Sources consultées · données déclarées, sans addition inter-services.')+detail;
 }
 el('storage-refresh').addEventListener('click',loadStorage);
 return {loadStorage,clearStorage};
}
