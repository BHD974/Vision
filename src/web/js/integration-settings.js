import { apiFetch } from '../api.js';
import {translate as tr,currentLocale} from './i18n.js';
import {nasSnapshot} from './storage-sources.js';

export function createIntegrationSettings(state, authHeaders, setDashboardService){
const nas=['dsm','unraid','truenas'].map(id=>bindNasSettings(id,()=>state().adminAuthenticated));
nas.push(bindNasMonitoring(()=>state().adminAuthenticated));
let generation=0;
const revisions=new Map();
const begin=name=>{const revision=(revisions.get(name)||0)+1;revisions.set(name,revision);return [generation,revision];};
const current=(name,[g,revision])=>state().adminAuthenticated&&g===generation&&revisions.get(name)===revision;
function clearIntegrationSettings(){
 generation++;revisions.clear();nas.forEach(clear=>clear());
 for(const name of ['radarr','sonarr','prowlarr']){
  for(const suffix of ['url','api'])document.getElementById(name+'-'+suffix).value='';
  for(const suffix of ['test','save'])document.getElementById(name+'-'+suffix).disabled=false;
 }
 for(const id of ['settings-feedback','sonarr-feedback','prowlarr-feedback','special-hotfolder-feedback'])document.getElementById(id).textContent='';
 document.getElementById('special-prowlarr-client-id').replaceChildren();
 document.getElementById('special-hotfolder-save').disabled=false;
}
const settingsFeedback=document.getElementById('settings-feedback');
async function radarrSettingsRequest(path){
 if(!state().adminAuthenticated||document.getElementById('radarr-save').disabled)return;
 const url=document.getElementById('radarr-url').value.trim();
 const api_key=document.getElementById('radarr-api').value.trim();
 if(!state().adminAuthenticated||!url||!api_key){settingsFeedback.textContent=tr('integrationSettings.required',"Connecte-toi puis renseigne l’adresse et la clé API.");return;}
 const controls=[document.getElementById('radarr-test'),document.getElementById('radarr-save')];
 const ticket=begin('radarr');
 document.getElementById('radarr-api').value='';
 controls.forEach(b=>b.disabled=true);settingsFeedback.textContent=tr('integrationSettings.connecting',"Connexion en cours…");
 try{
  const res=await apiFetch(path,{method:'POST',headers:{'Content-Type':'application/json',...authHeaders()},credentials:'same-origin',body:JSON.stringify({url,api_key}),cache:'no-store'});
  const data=await res.json();if(!res.ok)throw Error(data.error||tr('integrationSettings.unexpected',"Erreur"));
  if(!current('radarr',ticket))return;
  settingsFeedback.textContent=data.saved?tr('integrationSettings.saved',"Configuration enregistrée et chiffrée."):tr('integrationSettings.radarrConnected',"Connexion à Radarr réussie !");
  document.getElementById('radarr-api').value='';
 }catch(e){if(current('radarr',ticket))settingsFeedback.textContent=e.message||tr('integrationSettings.connectionFailed',"Connexion impossible");}
 finally{if(current('radarr',ticket))controls.forEach(b=>b.disabled=false);}
}
async function loadRadarrSettingsStatus(){
 if(document.getElementById('radarr-save').disabled)return;
 const ticket=begin('radarr');
 if(!state().adminAuthenticated){settingsFeedback.textContent=tr('integrationSettings.signIn',"Connecte-toi dans Compte.");return;}
 try{
  const res=await apiFetch('/api/settings/radarr',{headers:authHeaders(),credentials:'same-origin',cache:'no-store'});
  const data=await res.json();
  if(!res.ok)throw Error(data.error||tr('integrationSettings.accessDenied',"Accès refusé"));
  if(!current('radarr',ticket))return;
  setDashboardService('radarr',data.configured?(state().radarrLoaded?tr('integrationSettings.libraryLoaded',"Bibliothèque chargée"):tr('integrationSettings.configuredPending',"Configuré · lecture en attente")):tr('integrationSettings.unconfigured',"Non configuré"));
  if(data.configured){
   document.getElementById('radarr-url').value=data.url||'';
   settingsFeedback.textContent=tr('integrationSettings.radarrConfigured',"Radarr configuré. La clé API est enregistrée côté serveur et ne sera pas affichée.");
  }else{settingsFeedback.textContent=tr('integrationSettings.radarrUnconfigured',"Radarr non configuré. Renseigne son adresse et sa clé API.");}
 }catch(e){if(!current('radarr',ticket))return;settingsFeedback.textContent=e.message||tr('integrationSettings.loadFailed',"Impossible de consulter la configuration");setDashboardService('radarr',tr('integrationSettings.statusUnavailable',"Statut indisponible"));}
}

const sonarrFeedback=document.getElementById('sonarr-feedback');
async function sonarrSettingsRequest(path){
 if(!state().adminAuthenticated||document.getElementById('sonarr-save').disabled)return;
 const url=document.getElementById('sonarr-url').value.trim();
 const api_key=document.getElementById('sonarr-api').value.trim();
 if(!state().adminAuthenticated||!url||!api_key){sonarrFeedback.textContent=tr('integrationSettings.required',"Connecte-toi puis renseigne l’adresse et la clé API.");return;}
 const controls=[document.getElementById('sonarr-test'),document.getElementById('sonarr-save')];
 const ticket=begin('sonarr');
 document.getElementById('sonarr-api').value='';
 controls.forEach(b=>b.disabled=true);sonarrFeedback.textContent=tr('integrationSettings.connecting',"Connexion en cours…");
 try{
  const res=await apiFetch(path,{method:'POST',headers:{'Content-Type':'application/json',...authHeaders()},credentials:'same-origin',body:JSON.stringify({url,api_key}),cache:'no-store'});
  const data=await res.json();if(!res.ok)throw Error(data.error||tr('integrationSettings.unexpected',"Erreur"));
  if(!current('sonarr',ticket))return;
  sonarrFeedback.textContent=data.saved?tr('integrationSettings.sonarrSaved',"Sonarr enregistré et chiffré."):tr('integrationSettings.sonarrConnected',"Connexion à Sonarr réussie !");
 }catch(e){if(current('sonarr',ticket))sonarrFeedback.textContent=e.message||tr('integrationSettings.connectionFailed',"Connexion impossible");}
 finally{if(current('sonarr',ticket))controls.forEach(b=>b.disabled=false);}
}
async function loadSonarrSettingsStatus(){
 if(document.getElementById('sonarr-save').disabled)return;
 const ticket=begin('sonarr');
 if(!state().adminAuthenticated){sonarrFeedback.textContent=tr('integrationSettings.signIn',"Connecte-toi dans Compte.");return;}
 try{
  const res=await apiFetch('/api/settings/sonarr',{headers:authHeaders(),credentials:'same-origin',cache:'no-store'});
  const data=await res.json();if(!res.ok)throw Error(data.error||tr('integrationSettings.accessDenied',"Accès refusé"));
  if(!current('sonarr',ticket))return;
  setDashboardService('sonarr',data.configured?(state().sonarrLoaded?tr('integrationSettings.libraryLoaded',"Bibliothèque chargée"):tr('integrationSettings.configuredPending',"Configuré · lecture en attente")):tr('integrationSettings.unconfigured',"Non configuré"));
  document.getElementById('sonarr-url').value=data.url||'';
  sonarrFeedback.textContent=data.configured?tr('integrationSettings.sonarrConfigured',"Sonarr configuré. Clé API conservée côté serveur."):tr('integrationSettings.sonarrUnconfigured',"Sonarr non configuré.");
 }catch(e){if(!current('sonarr',ticket))return;sonarrFeedback.textContent=e.message||tr('integrationSettings.sonarrLoadFailed',"Impossible de consulter Sonarr");setDashboardService('sonarr',tr('integrationSettings.statusUnavailable',"Statut indisponible"));}
}
async function loadSpecialHotfolderSettings(){
 if(document.getElementById('special-hotfolder-save').disabled)return;
 const ticket=begin('special');
 const feedback=document.getElementById('special-hotfolder-feedback');
 if(!state().adminAuthenticated){feedback.textContent=tr('integrationSettings.signIn',"Connecte-toi dans Compte.");return;}
 const select=document.getElementById('special-prowlarr-client-id');
 try{
  const [settings,clients]=await Promise.all(['/api/settings/special-hotfolder','/api/settings/special-hotfolder/clients'].map(url=>apiFetch(url,{headers:authHeaders(),credentials:'same-origin',cache:'no-store'}).then(async res=>{const data=await res.json();if(!res.ok)throw Error(data.error||tr('integrationSettings.readFailed',"Lecture impossible"));return data;})));
  if(!current('special',ticket))return;
  select.replaceChildren(new Option(tr('integration.clientDisabled','Désactivé — choisir un client'),''));
  for(const item of clients.clients||[]){const option=new Option(item.name+' — '+(item.implementation||item.protocol||'Client')+(item.enabled?'':tr('integrationSettings.inactiveClient',' — inactif')),String(item.id));option.disabled=!item.enabled||item.protocol!=='torrent';select.add(option);}
  select.value=settings.enabled?String(settings.downloadClientId):'';
  if(settings.enabled&&!select.value)feedback.textContent=tr('integrationSettings.clientMissing',"Client enregistré indisponible. Choisis un client actif.");
  else feedback.textContent=settings.enabled?tr('integrationSettings.clientSaved',"Client enregistré. Import Sonarr manuel."):tr('integrationSettings.chooseClient',"Choisis le client puis enregistre.");
 }catch(err){if(current('special',ticket))feedback.textContent=err.message||tr('integrationSettings.readFailed',"Lecture impossible");}
}
async function saveSpecialHotfolderSettings(){
 const feedback=document.getElementById('special-hotfolder-feedback');
 const button=document.getElementById('special-hotfolder-save');
 if(!state().adminAuthenticated||button.disabled)return;
 const ticket=begin('special');
 feedback.style.color='';
 const id=Number(document.getElementById('special-prowlarr-client-id').value);
 button.disabled=true;
 try{
  const response=await apiFetch('/api/settings/special-hotfolder',{method:'POST',credentials:'same-origin',headers:{...authHeaders(),'Content-Type':'application/json'},body:JSON.stringify({enabled:id>0,downloadClientId:id})});
  const data=await response.json();if(!response.ok)throw Error(data.error||tr('integrationSettings.saveFailed',"Enregistrement impossible"));
  if(!current('special',ticket))return;
  feedback.textContent=id>0?tr('integrationSettings.clientActivated',"✓ Client actif et enregistré"):tr('integrationSettings.specialDisabled',"Circuit spécial désactivé.");
  feedback.style.color=id>0?'#39b978':'';
 }catch(err){if(current('special',ticket))feedback.textContent=err.message||tr('integrationSettings.saveFailed',"Enregistrement impossible");}
 finally{if(current('special',ticket))button.disabled=false;}
}
document.getElementById('special-hotfolder-save').addEventListener('click',saveSpecialHotfolderSettings);
document.getElementById('sonarr-test').addEventListener('click',()=>sonarrSettingsRequest('/api/settings/sonarr/test'));
document.getElementById('sonarr-save').addEventListener('click',()=>sonarrSettingsRequest('/api/settings/sonarr'));
document.getElementById('radarr-test').addEventListener('click',()=>radarrSettingsRequest('/api/settings/radarr/test'));
document.getElementById('radarr-save').addEventListener('click',()=>radarrSettingsRequest('/api/settings/radarr'));

const prowlarrFeedback=document.getElementById('prowlarr-feedback');
async function prowlarrSettingsRequest(path){
 if(!state().adminAuthenticated||document.getElementById('prowlarr-save').disabled)return;
 const url=document.getElementById('prowlarr-url').value.trim();
 const api_key=document.getElementById('prowlarr-api').value.trim();
 if(!state().adminAuthenticated||!url||!api_key){prowlarrFeedback.textContent=tr('integrationSettings.required',"Connecte-toi puis renseigne l’adresse et la clé API.");return;}
 const controls=[document.getElementById('prowlarr-test'),document.getElementById('prowlarr-save')];
 const ticket=begin('prowlarr');
 document.getElementById('prowlarr-api').value='';
 controls.forEach(b=>b.disabled=true);prowlarrFeedback.textContent=tr('integrationSettings.connecting',"Connexion en cours…");
 try{
  const res=await apiFetch(path,{method:'POST',headers:{'Content-Type':'application/json',...authHeaders()},credentials:'same-origin',body:JSON.stringify({url,api_key}),cache:'no-store'});
  const data=await res.json();if(!res.ok)throw Error(data.error||tr('integrationSettings.unexpected',"Erreur"));
  if(!current('prowlarr',ticket))return;
  prowlarrFeedback.textContent=data.saved?tr('integrationSettings.prowlarrSaved',"Prowlarr enregistré et chiffré."):tr('integrationSettings.prowlarrConnected',"Connexion à Prowlarr réussie !");
  if(data.saved)await loadSpecialHotfolderSettings();
 }catch(e){if(current('prowlarr',ticket))prowlarrFeedback.textContent=e.message||tr('integrationSettings.connectionFailed',"Connexion impossible");}
 finally{if(current('prowlarr',ticket))controls.forEach(b=>b.disabled=false);}
}
async function loadProwlarrSettingsStatus(){
 if(document.getElementById('prowlarr-save').disabled)return;
 const ticket=begin('prowlarr');
 if(!state().adminAuthenticated){prowlarrFeedback.textContent=tr('integrationSettings.signIn',"Connecte-toi dans Compte.");return;}
 try{
  const res=await apiFetch('/api/settings/prowlarr',{headers:authHeaders(),credentials:'same-origin',cache:'no-store'});
  const data=await res.json();if(!res.ok)throw Error(data.error||tr('integrationSettings.accessDenied',"Accès refusé"));
  if(!current('prowlarr',ticket))return;
  setDashboardService('prowlarr',data.configured?tr('integrationSettings.prowlarrPending',"Configuré · connexion non testée"):tr('integrationSettings.unconfigured',"Non configuré"));
  document.getElementById('prowlarr-url').value=data.url||'';
  prowlarrFeedback.textContent=data.configured?tr('integrationSettings.prowlarrConfigured',"Prowlarr configuré. Clé API conservée côté serveur."):tr('integrationSettings.prowlarrUnconfigured',"Prowlarr non configuré.");
 }catch(e){if(!current('prowlarr',ticket))return;prowlarrFeedback.textContent=e.message||tr('integrationSettings.prowlarrLoadFailed',"Impossible de consulter Prowlarr");setDashboardService('prowlarr',tr('integrationSettings.statusUnavailable',"Statut indisponible"));}
}
document.getElementById('prowlarr-test').addEventListener('click',()=>prowlarrSettingsRequest('/api/settings/prowlarr/test'));
document.getElementById('prowlarr-save').addEventListener('click',()=>prowlarrSettingsRequest('/api/settings/prowlarr'));


return { clearIntegrationSettings, loadRadarrSettingsStatus, loadSonarrSettingsStatus, loadProwlarrSettingsStatus, loadSpecialHotfolderSettings };
}

/** Bind only the fixed administrator endpoints. No stored secrets are read back. */
export function bindNasSettings(id,authenticated){
 if(!['dsm','unraid','truenas'].includes(id))throw new Error('Unsupported NAS');
 const field=name=>document.getElementById('nas-'+id+'-'+name);
 const dialog=field('title-dialog');
 if(!dialog)return ()=>{};
 const url=field('url'),user=id!=='unraid'?field('user'):null,secret=field('secret');
 const test=field('test'),save=field('save'),feedback=field('feedback');
 const controls=[url,secret,test,save,...(user?[user]:[])];
 const busy=value=>controls.forEach(control=>{control.disabled=value;});
 let pending=null;
 function clear(){
  pending?.abort();pending=null;busy(false);
  url.value=secret.value=feedback.textContent='';
  if(user)user.value='';
 }
 const failed=()=>tr('nas.failed','Résultat non confirmé. Vérifiez la configuration.');
 async function request(action){
  if(pending||!authenticated()||!dialog.open)return;
  const write=action!=='status';
  const address=url.value.trim();
  if(write&&(!address||!secret.value||user&&!user.value.trim()||!url.checkValidity())){
   feedback.textContent=tr('nas.required','Complétez les champs de connexion.');return;
  }
  const ticket=new AbortController();pending=ticket;
  const current=()=>ticket===pending&&authenticated()&&dialog.open;
  const options={cache:'no-store',credentials:'same-origin',signal:ticket.signal};
  if(write){
   const body=id==='dsm'?{url:address,username:user.value,password:secret.value}:{url:address,apiKey:secret.value};
   if(id==='truenas')body.username=user.value.trim();
   Object.assign(options,{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify(body)});
   secret.value='';
  }
  busy(true);feedback.textContent='…';
  try{
   const response=await apiFetch('/api/settings/nas/'+id+(action==='test'?'/test':''),options);
   if(!response.ok)throw Error();
   const data=await response.json();
   if(!current())return;
   if(!write){
    if(typeof data?.configured!=='boolean')throw Error();
    url.value=data.configured&&typeof data.url==='string'?data.url:'';
    feedback.textContent=data.configured?tr('nas.configured','Configuré · connexion non vérifiée'):tr('integrationSettings.unconfigured','Non configuré');
   }else if(data?.state==='measured'&&(action==='test'||data.saved===true)){
    feedback.textContent=action==='test'?tr('nas.tested','Capacité lue · test sans enregistrement'):tr('nas.saved','Capacité lue · connexion enregistrée');
   }else feedback.textContent=failed();
  }catch{if(current())feedback.textContent=failed();}
  finally{if(pending===ticket){pending=null;busy(false);}}
 }
 document.querySelector('[aria-controls="'+dialog.id+'"]')?.addEventListener('click',()=>{clear();void request('status');});
 dialog.addEventListener('close',clear);
 globalThis.addEventListener?.('pagehide',clear);
 test.addEventListener('click',()=>request('test'));
 save.addEventListener('click',()=>request('save'));
 return clear;
}

/** Projects a local monitoring report without displaying raw provider fields. */
export function nasMonitoringSummary(source,slot){
 const label=source==='dsm'?'Synology DSM':source==='truenas'?'TrueNAS':'Unraid';
 const state=slot?.state;
 const messages={
  disabled:tr('nas.monitor.disabled','Désactivé'),
  connectionChanged:tr('nas.monitor.changed','Connexion modifiée · réactivation requise'),
  scheduled:tr('nas.monitor.scheduled','Planifié · relevé en attente')
 };
 if(state!=='scheduled'||slot.enabled!==true)return label+' · '+(messages[state]??tr('nas.monitor.unavailable','Indisponible'));
 const report=slot.report;
 if(!report)return label+' · '+messages.scheduled;
 const observed=report.observedAt;
 if(report.state!=='measured'||!Number.isSafeInteger(observed)||observed<=0||!Number.isFinite(new Date(observed*1000).getTime())){
  const status=report.state==='busy'?tr('nas.monitor.busy','Lecture occupée · prochain passage planifié'):tr('nas.monitor.unavailable','Indisponible');
  return label+' · '+status;
 }
 const snapshot=nasSnapshot(source,JSON.stringify(source==='dsm'?{success:true,data:report.data}:source==='truenas'?{result:report.data}:{data:report.data}));
 if(!snapshot.items.length)return label+' · '+tr('nas.monitor.unavailable','Indisponible');
 const sizes=snapshot.items.map(row=>row.free.toLocaleString(currentLocale())+' / '+row.total.toLocaleString(currentLocale())+' '+row.unit);
 const coverage=snapshot.coverage==='partial'?' · '+tr('nas.monitor.partial','Couverture partielle'):'';
 return label+' · '+tr('nas.monitor.last','Dernier relevé')+' '+new Date(observed*1000).toLocaleString(currentLocale())+' · '+sizes.join(' ; ')+coverage;
}

/** Binds explicit monitoring consent and local status to the integration dialog lifecycle. */
export function bindNasMonitoring(authenticated){
 const field=name=>document.getElementById('nas-monitor-'+name);
 const dialog=field('title-dialog');
 if(!dialog)return ()=>{};
 const dsm=field('dsm'),unraid=field('unraid'),truenas=field('truenas'),interval=field('interval');
 const alerts=field('alerts'),threshold=field('threshold');
 const save=field('save'),refresh=field('refresh'),feedback=field('feedback');
 const summaries=[field('dsm-status'),field('unraid-status'),field('truenas-status')];
 const controls=[dsm,unraid,truenas,interval,alerts,threshold,save];
 let pending=null,loaded=false,previous=null;
 function reset(){
  dsm.checked=unraid.checked=truenas.checked=alerts.checked=false;interval.value='15';threshold.value='10';previous=null;
  loaded=false;controls.forEach(control=>control.disabled=true);
  summaries.forEach(node=>node.textContent='');
 }
 function clear(){
  pending?.abort();pending=null;reset();refresh.disabled=false;feedback.textContent='';
 }
 async function request(write){
  if(pending||!authenticated()||!dialog.open||write&&!loaded)return;
  const minutes=Number(interval.value);
  const percent=Number(threshold.value);
  const input={dsm:dsm.checked,unraid:unraid.checked,truenas:truenas.checked,intervalSeconds:minutes*60,alerts:{enabled:alerts.checked,thresholdPercent:percent}};
  if(write&&(!Number.isSafeInteger(minutes)||minutes<5||minutes>1440)){
   feedback.textContent=tr('nas.monitor.invalid','Intervalle de 5 à 1440 minutes requis.');return;
  }
  if(write&&(!Number.isSafeInteger(percent)||percent<1||percent>99)){
   feedback.textContent=tr('nas.monitor.thresholdInvalid','Seuil de 1 à 99 % requis.');return;
  }
  if(write&&((input.dsm&&!previous.dsm)||(input.unraid&&!previous.unraid)||
    (input.truenas&&!previous.truenas))&&!globalThis.confirm(tr('nas.monitor.confirm','Autoriser les lectures NAS automatiques avec les connexions enregistrées ?')))return;
  if(write&&input.alerts.enabled&&!previous.alerts.enabled&&!globalThis.confirm(tr('nas.monitor.alertConfirm','Autoriser les alertes de capacité via Sentinel et Gotify ?')))return;
  const ticket=new AbortController();pending=ticket;
  const current=()=>pending===ticket&&authenticated()&&dialog.open;
  controls.forEach(control=>control.disabled=true);refresh.disabled=true;feedback.textContent='…';
  const options={cache:'no-store',credentials:'same-origin',signal:ticket.signal};
  if(write)Object.assign(options,{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify(input)});
  try{
   const response=await apiFetch('/api/settings/nas/monitoring',options);
   if(!response.ok)throw Error();
   const data=await response.json();
   if(!current())return;
   if(!Number.isSafeInteger(data?.intervalSeconds)||data.intervalSeconds<300||data.intervalSeconds>86400||
     data.intervalSeconds%60!==0||typeof data.dsm?.enabled!=='boolean'||typeof data.unraid?.enabled!=='boolean'||
     typeof data.truenas?.enabled!=='boolean'||
     typeof data.alerts?.enabled!=='boolean'||!Number.isSafeInteger(data.alerts.thresholdPercent)||
     data.alerts.thresholdPercent<1||data.alerts.thresholdPercent>99)throw Error();
   loaded=true;dsm.checked=data.dsm.enabled;unraid.checked=data.unraid.enabled;truenas.checked=data.truenas.enabled;
   alerts.checked=data.alerts.enabled;threshold.value=String(data.alerts.thresholdPercent);
   previous={dsm:data.dsm.enabled,unraid:data.unraid.enabled,truenas:data.truenas.enabled,alerts:data.alerts};
   interval.value=String(data.intervalSeconds/60);
   summaries[0].textContent=nasMonitoringSummary('dsm',data.dsm);
   summaries[2].textContent=nasMonitoringSummary('truenas',data.truenas);
   summaries[1].textContent=nasMonitoringSummary('unraid',data.unraid);
   feedback.textContent=write?tr('nas.monitor.saved','Planification enregistrée.'):tr('nas.monitor.local','État local · aucune lecture NAS déclenchée.');
  }catch{
   if(current()){reset();feedback.textContent=tr('nas.monitor.failed','État non confirmé. Actualisez avant de modifier.');}
  }finally{
   if(pending===ticket){pending=null;controls.forEach(control=>control.disabled=!loaded);refresh.disabled=false;}
  }
 }
 clear();
 document.querySelector('[aria-controls="'+dialog.id+'"]')?.addEventListener('click',()=>{clear();void request(false);});
 dialog.addEventListener('close',clear);
 globalThis.addEventListener?.('pagehide',clear);
 refresh.addEventListener('click',()=>request(false));
 save.addEventListener('click',()=>request(true));
 return clear;
}
