import {translate as tr} from './i18n.js';
import {apiFetch} from '../api.js';
export function createJellyfin(isAuthenticated,service='jellyfin'){
 const name=service==='whisparr'?'Whisparr':'Jellyfin';
 const el=id=>document.getElementById(service+'-'+id);
 let generation=0,busy=false;
 async function loadJellyfinSettingsStatus(){
  if(!isAuthenticated())return;
  const g=generation;
  try{
   const response=await apiFetch(('/api/settings/'+service),{cache:'no-store'});
   if(!response.ok)throw Error(tr("integration.feedback.configUnavailable","Configuration de {service} indisponible",{service:name}));
   const data=await response.json();
   if(g!==generation||!isAuthenticated())return;
   el('url').value=data.url||'';
   el('feedback').textContent=data.configured?tr("integration.feedback.keyConfigured","{service} configuré. Clé conservée côté serveur.",{service:name}):tr("integration.feedback.unconfigured","{service} non configuré.",{service:name});
  }catch(error){if(g===generation&&isAuthenticated())el('feedback').textContent=error.message;}
 }
 async function submit(save){
  if(busy||!isAuthenticated())return;
  const url=el('url').value.trim(),api_key=el('api').value.trim();
  if(!url||!api_key){el('feedback').textContent=tr("integration.feedback.apiRequired","Renseigne l’adresse et la clé API de {service}.",{service:name});return;}
  const g=generation;busy=true;el('test').disabled=el('save').disabled=true;el('api').value='';
  try{
   const response=await apiFetch(('/api/settings/'+service)+(save?'':'/test'),{method:'POST',
    headers:{'Content-Type':'application/json'},cache:'no-store',body:JSON.stringify({url,api_key})});
   if(!response.ok){const data=await response.json().catch(()=>({}));throw Error(data.error||tr("integration.feedback.connectionRefused","Connexion à {service} refusée",{service:name}));}
   if(g===generation&&isAuthenticated()){
    el('feedback').textContent=save?tr("integrationSettings.saved","Configuration enregistrée et chiffrée."):tr("integration.feedback.connected","Connexion à {service} réussie.",{service:name});
    if(save)window.dispatchEvent(new Event('vision-integration-changed'));
   }
  }catch(error){if(g===generation&&isAuthenticated())el('feedback').textContent=error.message;}
  finally{if(g===generation){busy=false;el('test').disabled=el('save').disabled=false;}}
 }
 el('test').addEventListener('click',()=>submit(false));
 el('save').addEventListener('click',()=>submit(true));
 function clearJellyfinPrivateData(){
  ++generation;busy=false;
  el('url').value='';el('api').value='';el('feedback').textContent='';
  el('test').disabled=el('save').disabled=false;
 }
 return {loadJellyfinSettingsStatus,clearJellyfinPrivateData};
}
