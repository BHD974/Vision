import { apiFetch } from '../api.js';
import {translate as tr} from './i18n.js';

export function settingsTabForHash(hash,authGate=false){return authGate||hash==='#compte'?'compte':hash==='#options'?'options':hash==='#modules'?'modules':hash==='#console'?'console':hash==='#jarvis'?'jarvis':hash==='#notifications'?'notifications':hash==='#languages'?'languages':'integrations';}
export function shouldRefreshSettings(hash,authGate=false){
 return !authGate&&['#parametres','#integrations'].includes(hash);
}
export function shouldReturnToDashboard(path,hash,authenticated){
 return authenticated&&hash==='#compte'&&['/api/account/login','/api/account/register'].includes(path);
}
export function isPageVisible(page,name,selected){
 const settings=['parametres','integrations','compte','options','modules','console','languages','notifications','jarvis'].includes(name);
 if(page==='parametres')return settings;
 if(['integrations','compte','options','modules','console','languages','notifications','jarvis'].includes(page))return settings&&page===selected;
 return page===name;
}

export function createAccount({onAuthenticated,onUnauthenticated}){

const pageNames={dashboard:'Tableau de bord',bibliotheque:'Films',series:'Séries',libraries:'Bibliothèques',storage:'Stockage',doctor:'Media Doctor',downloads:'Téléchargements',demandes:'Demandes',discovery:'Suggestions',approbations:'Approbations',musique:'Musique',monitoring:'Monitoring',historique:'Historique',parametres:'Paramètres',integrations:'Paramètres',compte:'Paramètres',options:'Paramètres',modules:'Paramètres',console:'Paramètres',languages:'Paramètres',notifications:'Paramètres',jarvis:'Paramètres'};
let translate=null;
const pageKeys={dashboard:'nav.dashboard',bibliotheque:'nav.movies',series:'nav.series',libraries:'nav.libraries',storage:'nav.storage',downloads:'nav.downloads',demandes:'nav.requests',discovery:'nav.discovery',approbations:'nav.approvals',musique:'nav.music',historique:'nav.history'};
function updatePageTitle(){
 const name=document.body.classList.contains('auth-gate')?'compte':(Object.hasOwn(pageNames,location.hash.slice(1))?location.hash.slice(1):'dashboard');
 const settings=['parametres','integrations','compte','options','modules','console','languages','notifications','jarvis'].includes(name);
 const title=translate&&(settings||pageKeys[name])?translate(settings?'settings.title':pageKeys[name]):pageNames[name];document.getElementById('page-title').textContent=title;document.title='ARR Manager — '+title;
}
document.addEventListener('vision:language',event=>{translate=event.detail;updatePageTitle();});
function showPage(){
 const name=document.body.classList.contains('auth-gate')?'compte':(Object.hasOwn(pageNames,location.hash.slice(1))?location.hash.slice(1):'dashboard');
 const settings=['parametres','integrations','compte','options','modules','console','languages','notifications','jarvis'].includes(name);
 const selected=settingsTabForHash(location.hash,document.body.classList.contains('auth-gate'));
 document.querySelectorAll('[data-page]').forEach(el=>el.hidden=!isPageVisible(el.dataset.page,name,selected));
 document.querySelectorAll('.nav').forEach(el=>{const active=el.getAttribute('href')==='#'+(settings?'parametres':name);el.classList.toggle('active',active);if(active)el.setAttribute('aria-current','page');else el.removeAttribute('aria-current');});
 for(const tab of ['integrations','compte','options','modules','console','languages','notifications','jarvis']){
  const link=document.getElementById('settings-tab-'+tab);
  const active=settings&&selected===tab;
  link.classList.toggle('active',active);
  if(active)link.setAttribute('aria-current','page');else link.removeAttribute('aria-current');
 }
 const heading=document.getElementById('page-heading');heading.hidden=name==='dashboard';updatePageTitle();
}
window.addEventListener('hashchange',showPage);showPage();
let adminAuthenticated=false;
let resetMode=false;
let sessionCheckRunning=false;
async function verifyDashboardSession(){
 if(!adminAuthenticated||sessionCheckRunning)return;
 sessionCheckRunning=true;
 try{const res=await apiFetch('/api/account/status',{credentials:'same-origin',cache:'no-store'});if(!res.ok)throw Error('Session indisponible');const data=await res.json();if(adminAuthenticated&&data.authenticated!==true){adminAuthenticated=false;document.body.classList.add('auth-gate');location.replace(location.pathname+location.search+'#compte');location.reload();}}catch(e){if(adminAuthenticated){adminAuthenticated=false;document.body.classList.add('auth-gate');location.replace(location.pathname+location.search+'#compte');location.reload();}}finally{sessionCheckRunning=false;}
}
setInterval(verifyDashboardSession,30000);
document.addEventListener('visibilitychange',()=>{if(!document.hidden)verifyDashboardSession();});
window.addEventListener('pageshow',verifyDashboardSession);

async function accountRefresh(){
 try{
  const res=await apiFetch('/api/account/status',{credentials:'same-origin',cache:'no-store'});
  if(!res.ok)throw Error('Session indisponible');
  const data=await res.json();if(data.configured===false)document.dispatchEvent(new CustomEvent('vision:initial-setup'));const wasAuthenticated=adminAuthenticated;adminAuthenticated=data.authenticated===true;
  document.body.classList.toggle('auth-gate',!adminAuthenticated);
  if(!adminAuthenticated)onUnauthenticated();
  if(!adminAuthenticated&&wasAuthenticated){location.replace(location.pathname+location.search+'#compte');location.reload();return;}
  showPage();
  document.getElementById('account-register').hidden=!!data.configured;
  document.getElementById('account-login').hidden=!data.configured||adminAuthenticated||resetMode;
  document.getElementById('account-reset').hidden=!data.configured||adminAuthenticated||!resetMode;
  document.getElementById('account-logged').hidden=!adminAuthenticated;
  document.getElementById('account-welcome').textContent=adminAuthenticated?tr('account.connected','Connecté : '+data.username,{name:data.username}):'';
  document.getElementById('account-status').textContent=!data.configured?tr('account.setup','Crée ton compte avec la clé Vision de Portainer.'):adminAuthenticated?tr('account.active','Session administrateur active.'):tr('account.prompt','Connecte-toi avec ton compte administrateur.');
  if(!data.configured && location.hash!=='#compte')location.hash='compte';
  if(adminAuthenticated&&!wasAuthenticated)onAuthenticated();
 }catch(e){adminAuthenticated=false;onUnauthenticated();document.body.classList.add('auth-gate');showPage();document.getElementById('account-status').textContent=tr('account.unavailable','Serveur de connexion indisponible.');}
}
async function accountPost(path,body){
 const res=await apiFetch(path,{method:'POST',credentials:'same-origin',headers:{'Content-Type':'application/json'},body:JSON.stringify(body),cache:'no-store'});
 const data=await res.json();if(!res.ok)throw Error(data.error||'Erreur');await accountRefresh();
 if(shouldReturnToDashboard(path,location.hash,adminAuthenticated))location.hash='dashboard';
}
document.getElementById('account-register').addEventListener('submit',async e=>{
 e.preventDefault();try{await accountPost('/api/account/register',{username:document.getElementById('admin-new-name').value,password:document.getElementById('admin-new-password').value,setup_key:document.getElementById('admin-setup-key').value});document.getElementById('admin-setup-key').value='';document.getElementById('admin-new-password').value='';}catch(err){document.getElementById('account-status').textContent=err.message;}
});
document.getElementById('account-login').addEventListener('submit',async e=>{
 e.preventDefault();try{await accountPost('/api/account/login',{username:document.getElementById('admin-name').value,password:document.getElementById('admin-password').value,remember:document.getElementById('admin-remember').checked});document.getElementById('admin-password').value='';}catch(err){document.getElementById('account-status').textContent=err.message;}
});
document.getElementById('admin-reset-toggle').addEventListener('click',()=>{resetMode=true;accountRefresh();});
document.getElementById('admin-reset-cancel').addEventListener('click',()=>{resetMode=false;accountRefresh();});
document.getElementById('account-reset').addEventListener('submit',async e=>{
 e.preventDefault();
 const key=document.getElementById('admin-reset-key');
 const password=document.getElementById('admin-reset-password');
 const confirm=document.getElementById('admin-reset-confirm');
 if(password.value!==confirm.value){document.getElementById('account-status').textContent=tr('account.mismatch','Les deux mots de passe ne correspondent pas.');return;}
 try{
  await accountPost('/api/account/reset',{setup_key:key.value,new_password:password.value});
  key.value='';password.value='';confirm.value='';
  resetMode=false;await accountRefresh();
  document.getElementById('account-status').textContent=tr('account.resetDone','Mot de passe réinitialisé. Reconnecte-toi.');
 }catch(err){document.getElementById('account-status').textContent=err.message;}
});
document.getElementById('account-password-form').addEventListener('submit',async e=>{
 e.preventDefault();
 const current=document.getElementById('admin-current-password');
 const next=document.getElementById('admin-updated-password');
 const confirm=document.getElementById('admin-confirm-password');
 if(next.value!==confirm.value){document.getElementById('account-status').textContent=tr('account.mismatch','Les deux nouveaux mots de passe ne correspondent pas.');return;}
 try{
  await accountPost('/api/account/password',{current_password:current.value,new_password:next.value});
  current.value='';next.value='';confirm.value='';
  document.getElementById('account-status').textContent=tr('account.changeDone','Mot de passe modifié. Reconnecte-toi avec le nouveau mot de passe.');
 }catch(err){document.getElementById('account-status').textContent=err.message;}
});
document.getElementById('admin-logout').addEventListener('click',async()=>{try{await accountPost('/api/account/logout',{});}catch(err){document.getElementById('account-status').textContent=err.message;}});
return {isAuthenticated:()=>adminAuthenticated,start:accountRefresh};
}
