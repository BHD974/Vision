import { apiFetch } from '../api.js';
import {translate as tr} from './i18n.js';

export function createIntegrationSettings(state, authHeaders, setDashboardService){
let generation=0;
const revisions=new Map();
const begin=name=>{const revision=(revisions.get(name)||0)+1;revisions.set(name,revision);return [generation,revision];};
const current=(name,[g,revision])=>state().adminAuthenticated&&g===generation&&revisions.get(name)===revision;
function clearIntegrationSettings(){
 generation++;revisions.clear();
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
