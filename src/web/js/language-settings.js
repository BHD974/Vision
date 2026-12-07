import {apiFetch} from '../api.js';
import {createI18n,supportedLanguages,normalizeLanguage,activateI18n} from './i18n.js';

const names={fr:'Français',en:'English',it:'Italiano',de:'Deutsch',es:'Español'};
function readCachedLanguage(){try{return normalizeLanguage(localStorage.getItem('vision.language')||'en');}catch{return 'en';}}
const endpoint='/api/settings/interface/languages';
export function mountLanguageSettings(){
 const application=document.getElementById('language-application');
 const notifications=document.getElementById('language-notifications');
 const save=document.getElementById('language-save');
 const status=document.getElementById('language-status');
 const catalogs={};
 const engine=createI18n(catalogs,readCachedLanguage());
 const defaults={application:'en',notifications:'application'};
 let preferencesLoaded=false;
 document.addEventListener('vision:initial-setup',()=>{
  if(preferencesLoaded)return;
  engine.setLanguage(defaults.application);
  try{localStorage.setItem('vision.language',defaults.application);}catch{}
  void ready.then(ok=>{if(ok)render();});
 });
 const ready=Promise.all(supportedLanguages.map(async language=>{
  const response=await apiFetch('/web/i18n/'+language,{cache:'no-store'});
  if(!response.ok)throw Error('catalog');
  catalogs[language]=await response.json();
 })).then(()=>true).catch(()=>false);
 function option(value,label){const node=document.createElement('option');node.value=value;node.textContent=label;return node;}
 const follow=option('application','Suivre la langue de l’application');
 notifications.append(follow);
 for(const language of supportedLanguages){
  application.append(option(language,names[language]));
  notifications.append(option(language,names[language]));
 }
 function render(){
  activateI18n(engine);
  document.documentElement.lang=engine.language;
  document.querySelectorAll('[data-i18n]').forEach(node=>{const label=engine.t(node.dataset.i18n);
   if(node.dataset.refreshIcon==='true'){node.title=label;node.setAttribute('aria-label',label);}
   else if(!node.children.length && !node.id?.startsWith('dash-service-') && !node.id?.startsWith('vision-analytics-status'))node.textContent=label;});
  for(const attribute of ['placeholder','aria-label','title']){
   const marker='data-i18n-'+attribute;
   document.querySelectorAll('['+marker+']').forEach(node=>{
    node.setAttribute(attribute,engine.t(node.getAttribute(marker)));
   });
  }
  follow.textContent=engine.t('languages.followApplication');
  document.dispatchEvent(new CustomEvent('vision:language',{detail:engine.t}));
 }
 void ready.then(ok=>{if(ok)render();});
 function apply(value){
  application.value=normalizeLanguage(value?.application);
  notifications.value=value?.notifications==='application'?'application':normalizeLanguage(value?.notifications);
  engine.setLanguage(application.value);
  try{localStorage.setItem('vision.language',engine.language);}catch{}
  render();
 }
 function enabled(value){application.disabled=!value;notifications.disabled=!value;save.disabled=!value;}
 async function load(){
  enabled(false);
  try{
   if(!await ready)throw Error('catalog');
   const response=await apiFetch(endpoint,{cache:'no-store'});
   if(!response.ok)throw Error('preferences');
   let value=await response.json();
   if(value===null){
    const initialized=await apiFetch(endpoint,{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({value:defaults,initialize:true})});
    if(!initialized.ok)throw Error('preferences');
    value=await initialized.json();
   }
   preferencesLoaded=true;
   apply(value);
   enabled(true);
  }catch{status.textContent=engine.t('common.error');}
 }
 save.addEventListener('click',async()=>{
  enabled(false);
  try{
   const response=await apiFetch(endpoint,{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({value:{application:application.value,notifications:notifications.value}})});
   if(!response.ok)throw Error('preferences');
   apply(await response.json());
   status.textContent='';
  }catch{status.textContent=engine.t('common.error');}
  finally{enabled(true);}
 });
 return {load};
}
