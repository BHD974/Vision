import { apiFetch } from '../api.js';
import { mountRecovery } from './recovery.js';
import { storageSources,scanQuvenStorage,nasSnapshot,readDsmCapacity,readUnraidCapacity,readTrueNasCapacity,nasCapabilities } from './storage-sources.js';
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
function snapshotPanel(isAuthenticated){
 const anchor=el('storage-source-cards');
 if(!anchor?.before)return ()=>{};
 const t=(fr,en,es,it,de)=>({fr,en,es,it,de}[currentLocale().split('-')[0]]||en);
 const node=(tag,text)=>Object.assign(document.createElement(tag),{textContent:text});
 const panel=document.createElement('details');
 const title=node('summary',t('NAS · aperçu local','NAS · local preview','NAS · vista local','NAS · anteprima locale','NAS · lokale Vorschau'));
 const about=node('p',t('Réponse JSON expurgée uniquement. Aucune connexion au NAS.','Redacted JSON only. No NAS connection.','Solo JSON depurado. Sin conexión al NAS.','Solo JSON anonimizzato. Nessun accesso al NAS.','Nur bereinigtes JSON. Keine NAS-Verbindung.'));
 const capabilityList=document.createElement('div');
 const capabilityLabels={
  manualRead:t('Lecture ponctuelle disponible','Manual read available','Lectura manual disponible','Lettura manuale disponibile','Manuelle Abfrage verfügbar'),
  previewOnly:t('Aperçu JSON uniquement','JSON preview only','Solo vista JSON','Solo anteprima JSON','Nur JSON-Vorschau'),
  unsupported:t('Non pris en charge','Not supported','No compatible','Non supportato','Nicht unterstützt')
 };
 capabilityList.append(node('p',t('Capacités de Vision, connexion et permissions non vérifiées.','Vision capabilities, connection and permissions unverified.',
  'Capacidades de Vision, conexión y permisos no verificados.','Funzioni di Vision, connessione e permessi non verificati.','Vision-Funktionen, Verbindung und Berechtigungen ungeprüft.')));
 for(const row of nasCapabilities()){
  capabilityList.append(node('p',row.platform+' · '+capabilityLabels[row.mode]));
 }
 capabilityList.append(node('p',t('SMART et télémétrie des disques : indisponibles.','SMART and disk telemetry: unavailable.',
  'SMART y telemetría de discos: no disponibles.','SMART e telemetria dischi: non disponibili.','SMART und Laufwerkstelemetrie: nicht verfügbar.')));
 const source=document.createElement('select');
 source.setAttribute('aria-label',t('Format de la réponse','Response format','Formato de respuesta','Formato della risposta','Antwortformat'));
 for(const [code,label] of [['dsm','DSM · File Station list_share'],['truenas','TrueNAS · pool.query'],['unraid','Unraid · GraphQL array']]){
  const option=node('option',label);option.value=code;source.append(option);
 }
 const input=document.createElement('textarea');
 input.setAttribute('aria-label','JSON');input.spellcheck=false;input.autocomplete='off';
 const show=node('button',t('Examiner','Review','Revisar','Esamina','Prüfen'));
 const clear=node('button',t('Effacer','Clear','Borrar','Cancella','Löschen'));
 show.type=clear.type='button';
 const output=document.createElement('div');
 output.setAttribute('aria-live','polite');
 function reset(){input.value='';output.replaceChildren();}
 function close(){reset();panel.open=false;clearLive();live.open=false;clearUnraid();unraid.open=false;clearPools();pools.open=false;}
 clear.addEventListener('click',reset);
 source.addEventListener('change',reset);
 input.addEventListener('input',()=>output.replaceChildren());
 panel.addEventListener('toggle',()=>{if(!panel.open)reset();});
 show.addEventListener('click',()=>{
  if(!isAuthenticated()||location.hash!=='#storage'){close();return;}
  const report=nasSnapshot(source.value,input.value);
  reset();
  render(report,output);
 });
 function render(report,output,stamp){
  if(!report.items.length){
   output.append(node('p',t('Mesures indisponibles','Measurements unavailable','Medidas no disponibles','Misure non disponibili','Messwerte nicht verfügbar')));
   return;
  }
  const supplied=t('Lignes fournies, date inconnue','Supplied rows, date unknown','Filas recibidas, fecha desconocida','Righe fornite, data ignota','Gelieferte Zeilen, Datum unbekannt');
  const partial=t('Couverture partielle','Partial coverage','Cobertura parcial','Copertura parziale','Teilweise erfasst');
  output.append(node('p',(stamp||supplied)+(report.coverage==='partial'?' · '+partial:'')));
  const free=t('Libre','Free','Libre','Libero','Frei');
  const yes=t('Oui','Yes','Sí','Sì','Ja'),no=t('Non','No','No','No','Nein');
  const labels={healthy:t('Bon état','Healthy','Estado correcto','Integro','Gesund'),warning:t('Avertissement','Warning','Aviso','Avviso','Warnung'),
   readOnlyVolume:t('Volume en lecture seule','Read-only volume','Volumen de solo lectura','Volume in sola lettura','Schreibgeschütztes Volume')};
  for(const item of report.items){
   const parts=['#'+item.ordinal];
   const quantity=n=>n.toLocaleString(currentLocale())+' '+item.unit;
   parts.push(free+' / Total · '+(item.total===null?'—':quantity(item.free)+' / '+quantity(item.total)));
   for(const [field,label] of Object.entries(labels)){
    if(Object.hasOwn(item,field))parts.push(label+' · '+(item[field]===null?'—':item[field]?yes:no));
   }
   output.append(node('p',parts.join(' · ')));
  }
 }
 const storedButton=()=>{
  const button=node('button',tr('nas.read','Lire avec la connexion enregistrée'));
  button.type='button';return button;
 };
 const savedDsm=storedButton(),savedUnraid=storedButton();
 const missing=()=>tr('nas.missing','Configurez la connexion dans Paramètres → Intégrations.');
 const live=document.createElement('details');
 const heading=node('summary','DSM · File Station');
 const account=node('p',t('Utiliser le compte Download Station pour cette lecture uniquement.','Use the Download Station account for this read only.',
  'Usar la cuenta Download Station solo para esta lectura.','Usa l’account Download Station solo per questa lettura.','Download Station-Konto nur für diese Abfrage nutzen.'));
 const note=node('p',t('Plusieurs partages peuvent désigner le même volume. Ne pas additionner.','Shares can reference the same volume. Do not add them up.',
  'Varios recursos pueden compartir volumen. No sumar.','Più condivisioni possono usare lo stesso volume. Non sommare.','Freigaben können dasselbe Volume nutzen. Nicht addieren.'));
 const run=node('button',t('Lire les capacités DSM','Read DSM capacities','Consultar capacidad DSM','Leggi capacità DSM','DSM-Kapazitäten lesen'));
 run.type='button';
 const result=document.createElement('div');
 result.setAttribute('aria-live','polite');
 const messages={
  busy:t('Lecture DSM déjà en cours','DSM read already in progress','Lectura DSM en curso','Lettura DSM già in corso','DSM-Abfrage läuft bereits'),
  unavailable:t('Lecture DSM impossible','DSM read failed','Error de lectura DSM','Lettura DSM fallita','DSM-Abfrage fehlgeschlagen'),
  unknown:t('Mesures inconnues','Unknown measurements','Medidas desconocidas','Misure sconosciute','Messwerte unbekannt'),
  denied:t('Accès refusé ou connexion à vérifier','Access denied or check sign-in','Acceso denegado o revisar acceso','Accesso negato o da verificare','Zugriff verweigert oder Anmeldung prüfen'),
  unsupported:t('API incompatible ou absente','Incompatible or missing API','API incompatible o ausente','API incompatibile o assente','API fehlt oder ist inkompatibel'),
  notConfigured:t('Download Station non configuré','Download Station not configured','Download Station sin configurar','Download Station non configurata','Download Station nicht konfiguriert'),
  changed:t('Configuration modifiée, résultat écarté','Settings changed, result discarded','Configuración modificada, resultado descartado','Configurazione cambiata, risultato scartato','Einstellungen geändert, Ergebnis verworfen'),
  logoutFailed:t('Fermeture de session DSM non confirmée','DSM logout unconfirmed','Cierre DSM sin confirmar','Disconnessione DSM non confermata','DSM-Abmeldung nicht bestätigt')
 };
 let pending=null;
 function clearLive(){
  pending?.abort();pending=null;run.disabled=savedDsm.disabled=false;result.replaceChildren();
 }
 live.addEventListener('toggle',()=>{if(!live.open)clearLive();});
 async function readDsm(stored){
  if(pending||!live.open||!isAuthenticated()||location.hash!=='#storage')return;
  const ticket=new AbortController();
  pending=ticket;run.disabled=savedDsm.disabled=true;
  result.textContent=t('Lecture…','Reading…','Leyendo…','Lettura…','Lesen…');
  const report=await readDsmCapacity(ticket.signal,stored).catch(()=>({state:'unavailable'}));
  if(pending!==ticket)return;
  pending=null;run.disabled=savedDsm.disabled=false;result.replaceChildren();
  if(!live.open||!isAuthenticated()||location.hash!=='#storage')return;
  if(report.state!=='measured'){result.textContent=stored&&report.state==='notConfigured'?missing():messages[report.state];return;}
  render(report,result,'DSM · '+new Date(report.observedAt*1000).toLocaleString(currentLocale()));
 }
 run.addEventListener('click',()=>readDsm(false));
 savedDsm.addEventListener('click',()=>readDsm(true));
 live.append(heading,savedDsm,note,account,run,result);
 const unraid=document.createElement('details');
 const unraidUrl=document.createElement('input'),unraidKey=document.createElement('input');
 const urlLabel=node('label',t('Adresse Unraid','Unraid address','Dirección Unraid','Indirizzo Unraid','Unraid-Adresse'));
 const keyLabel=node('label',t('Clé API en lecture seule','Read-only API key','Clave API de lectura','Chiave API di lettura','Nur-Lese-API-Schlüssel'));
 unraidUrl.type='url';unraidKey.type='password';
 unraidUrl.autocomplete=unraidKey.autocomplete='off';
 urlLabel.append(unraidUrl);keyLabel.append(unraidKey);
 const unraidNote=node('p',t('Adresse de confiance (HTTPS recommandé), clé limitée à la lecture. Clé non conservée.',
  'Trusted address (HTTPS recommended), read-only key. Key not retained.',
  'Dirección de confianza (HTTPS recomendado), clave de solo lectura. Clave no guardada.',
  'Indirizzo attendibile (HTTPS consigliato), chiave di sola lettura. Chiave non salvata.',
  'Vertrauenswürdige Adresse (HTTPS empfohlen), Nur-Lese-Schlüssel. Schlüssel wird nicht gespeichert.'));
 const unraidRun=node('button',t('Autoriser cette lecture','Authorize this read','Autorizar esta lectura','Autorizza questa lettura','Diese Abfrage erlauben'));
 unraidRun.type='button';
 const unraidResult=document.createElement('div');unraidResult.setAttribute('aria-live','polite');
 let unraidPending=null;
 function clearUnraid(){
  unraidPending?.abort();unraidPending=null;unraidRun.disabled=savedUnraid.disabled=false;
  unraidUrl.value=unraidKey.value='';unraidResult.replaceChildren();
 }
 unraid.addEventListener('toggle',()=>{if(!unraid.open)clearUnraid();});
 async function readUnraid(stored){
  if(unraidPending||!unraid.open||!isAuthenticated()||location.hash!=='#storage')return;
  const url=unraidUrl.value.trim(),key=unraidKey.value;
  unraidKey.value='';unraidResult.replaceChildren();
  if(!stored&&(!url||!key)){unraidResult.textContent=messages.unknown;return;}
  const ticket=new AbortController();unraidPending=ticket;unraidRun.disabled=savedUnraid.disabled=true;
  const report=await readUnraidCapacity(url,key,ticket.signal,stored).catch(()=>({state:'unavailable'}));
  if(unraidPending!==ticket)return;
  unraidPending=null;unraidRun.disabled=savedUnraid.disabled=false;
  if(!unraid.open||!isAuthenticated()||location.hash!=='#storage')return;
  if(report.state!=='measured'){
   if(report.state==='notConfigured'){unraidResult.textContent=missing();return;}
   unraidResult.textContent=report.state==='unavailable'?t('Lecture Unraid impossible','Unraid read failed','Error de lectura Unraid','Lettura Unraid fallita','Unraid-Abfrage fehlgeschlagen'):messages[report.state];
   return;
  }
  render(report,unraidResult,'Unraid · '+new Date(report.observedAt*1000).toLocaleString(currentLocale()));
 }
 unraidRun.addEventListener('click',()=>readUnraid(false));
 savedUnraid.addEventListener('click',()=>readUnraid(true));
 const manual=document.createElement('details');
 manual.append(node('summary',tr('nas.manual','Lecture ponctuelle')),unraidNote,urlLabel,keyLabel,unraidRun);
 manual.addEventListener('toggle',()=>{if(!manual.open)unraidUrl.value=unraidKey.value='';});
 unraid.append(node('summary','Unraid · GraphQL'),savedUnraid,manual,unraidResult);
 const pools=document.createElement('details'),readPools=storedButton(),poolResult=document.createElement('div');
 poolResult.setAttribute('aria-live','polite');
 pools.append(node('summary','TrueNAS · WSS'),readPools,poolResult);
 let poolTicket=null;
 function clearPools(){
  poolTicket?.abort();poolTicket=null;readPools.disabled=false;poolResult.replaceChildren();
 }
 pools.addEventListener('toggle',()=>{if(!pools.open)clearPools();});
 readPools.addEventListener('click',async()=>{
  if(poolTicket||!pools.open||!isAuthenticated()||location.hash!=='#storage')return;
  const ticket=new AbortController();poolTicket=ticket;readPools.disabled=true;poolResult.replaceChildren();
  const report=await readTrueNasCapacity(ticket.signal).catch(()=>({state:'unavailable'}));
  if(poolTicket!==ticket)return;
  poolTicket=null;readPools.disabled=false;
  if(!pools.open||!isAuthenticated()||location.hash!=='#storage')return;
  if(report.state==='measured')render(report,poolResult,'TrueNAS · '+new Date(report.observedAt*1000).toLocaleString(currentLocale()));
  else if(report.state==='notConfigured')poolResult.textContent=missing();
  else poolResult.textContent=report.state==='unavailable'?tr('nas.failed','Résultat non confirmé.'):messages[report.state];
 });
 panel.append(title,about,capabilityList,source,input,show,clear,output);anchor.before(panel,live,unraid,pools);
 globalThis.addEventListener?.('pagehide',close);
 globalThis.addEventListener?.('hashchange',close);
 return ()=>{
  globalThis.removeEventListener?.('pagehide',close);
  globalThis.removeEventListener?.('hashchange',close);
  close();panel.remove();live.remove();unraid.remove();pools.remove();
 };
}

export function createStorage(isAuthenticated,objectives){
 let generation=0,loading=false,lastResult=null,closePreview=null;
 function refreshPreview(){
  closePreview?.();
  const closeNas=snapshotPanel(isAuthenticated);
  const closeRecovery=mountRecovery(el('storage-source-cards'),isAuthenticated);
  closePreview=()=>{closeNas();closeRecovery();};
 }
 function clearStorage(){
  closePreview?.();closePreview=null;
  generation++;loading=false;lastResult=null;
  for(const id of ['storage-source-cards','storage-libraries','storage-breakdown','storage-largest','storage-sonarr-libraries','storage-sonarr-breakdown','storage-sonarr-largest'])el(id).replaceChildren();
  el('storage-status').textContent=tr('storage.runtime.signIn',"Connexion requise.");
  el('storage-refresh').disabled=false;
 }
 async function loadStorage(){
  if(!isAuthenticated()||loading||location.hash!=='#storage')return;
  if(!closePreview)refreshPreview();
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
   for(const item of review.largest)card(cards,'Quven · '+item.title,storageSize(item.bytes)+' · '+(item.type==='show'?tr('storage.runtime.series','Série'):tr('storage.runtime.movie','Film'))
    +' · '+(item.addedAt?tr('storage.runtime.addedDate','Ajout : {date}',{date:new Date(item.addedAt).toLocaleDateString(currentLocale())}):tr('storage.runtime.unknownDate',"Date inconnue"))+tr('storage.runtime.reviewOnly'," · examen manuel"));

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
 document.addEventListener?.('vision:language',()=>{if(isAuthenticated()&&!loading&&location.hash==='#storage'){refreshPreview();drawResult();}});
 el('storage-refresh').addEventListener('click',loadStorage);
 return {loadStorage,clearStorage};
}
