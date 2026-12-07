import {translate as tr} from './i18n.js';
import {apiFetch} from '../api.js';

export function createDeezer(isAuthenticated){
 const el=id=>document.getElementById(id);
 const status=el('deezer-settings-status'),enabled=el('deezer-enabled');
 const buttons=[el('deezer-test'),el('deezer-save')];
 let generation=0,revision=0,busy=false;
 const current=(token,request)=>isAuthenticated()&&generation===token&&revision===request;
 async function read(path,settings={}){
  const res=await apiFetch(path,{credentials:'same-origin',cache:'no-store',...settings});
  const data=await res.json().catch(()=>({}));
  if(!res.ok)throw Error(data.error||tr("deezer.feedback.unavailable","Deezer indisponible"));
  return data;
 }
 function clearDeezerPrivateData(){
  generation++;revision++;busy=false;
  enabled.checked=true;status.textContent=tr("integration.deezerUnchecked","Connexion Deezer non vérifiée.");
  buttons.forEach(button=>button.disabled=false);
 }
 async function loadDeezerSettingsStatus(){
  if(!isAuthenticated())return;
  const token=generation,request=++revision;
  try{
   const data=await read('/api/settings/deezer');
   if(!current(token,request))return;
   enabled.checked=data.enabled===true;
   status.textContent=enabled.checked
    ? tr("deezer.feedback.enabled","Deezer activé · aucune clé API requise.")
    : tr("deezer.feedback.disabled","Deezer désactivé · recherche Lidarr/MusicBrainz conservée.");
  }catch(error){if(current(token,request))status.textContent=error.message;}
 }
 async function submit(save){
  if(!isAuthenticated()||busy)return;
  const token=generation,request=++revision;
  busy=true;buttons.forEach(button=>button.disabled=true);
  status.textContent=save?'Enregistrement Deezer…':'Test de connexion Deezer…';
  try{
   const result=await read('/api/settings/deezer'+(save?'':'/test'),{
    method:'POST',headers:{'Content-Type':'application/json'},
    body:save?JSON.stringify({enabled:enabled.checked}):'{}'
   });
   if(!current(token,request))return;
   status.textContent=save&&result.saved
    ? (result.enabled?tr("deezer.feedback.enabledSaved","Deezer activé et enregistré."):tr("deezer.feedback.disabledSaved","Deezer désactivé et enregistré."))
    : result.connected?tr("integration.feedback.connected","Connexion à {service} réussie.",{service:'Deezer'}):tr("deezer.feedback.unexpected","Réponse Deezer inattendue.");
  }catch(error){if(current(token,request))status.textContent=error.message;}
  finally{if(current(token,request)){busy=false;buttons.forEach(button=>button.disabled=false);}}
 }
 el('deezer-test').addEventListener('click',()=>submit(false));
 el('deezer-save').addEventListener('click',()=>submit(true));
 return {clearDeezerPrivateData,loadDeezerSettingsStatus};
}
