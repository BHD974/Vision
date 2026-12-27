import {apiFetch} from '../api.js';
import {translate as tr} from './i18n.js';

// UI-only presentation preferences. Never change integration state, API routes or Gateway scopes.
export const MODULE_VISIBILITY_KEY = 'arrmanager.module-visibility.v1';
const MODULE_PAGE_KEYS=Object.freeze({
 dashboard:'nav.dashboard',monitoring:'nav.monitoring',historique:'nav.history',
 libraries:'nav.libraries',discovery:'nav.discovery',approbations:'nav.approvals',
 demandes:'nav.requests',musique:'nav.music',downloads:'nav.downloads',
 doctor:'nav.doctor',storage:'nav.storage',bibliotheque:'nav.movies',series:'nav.series'
});
export const MODULE_PAGES = Object.freeze({
 dashboard:'Vision',monitoring:'Monitoring',historique:'Historique',
 libraries:'Bibliothèques',discovery:'Suggestions',approbations:'Approbations',
 demandes:'Demandes',musique:'Musique',downloads:'Téléchargements',
 doctor:'Media Doctor',storage:'Stockage',bibliotheque:'Films',series:'Séries'
});

export function normalizedHiddenModules(value, allowedIds, legacyAliases=new Map()) {
 const allowed=new Set(allowedIds);
 if(!value || !Array.isArray(value.hidden))return [];
 return [...new Set(value.hidden.filter(id=>typeof id==='string')
  .map(id=>allowed.has(id)?id:legacyAliases.get(id))
  .filter(id=>allowed.has(id)))];
}
// Restore browser-only preferences after moving archive panels into History.
const MOVED_MODULE_IDS=Object.freeze({
 'historique:unified-recent':['monitoring:ajouts-recents-unifies','monitoring:unified-recent'],
 'historique:unified-history':['monitoring:unified-history','monitoring:historique-de-visionnage-unifie'],
 'historique:historical-charts':['monitoring:graphiques-historiques','monitoring:historical-charts'],
 'historique:recent-activity':['monitoring:recent-activity','monitoring:activite-recente']
});
/** Maps previously saved presentation identities to currently available modules. */
export function visibilityAliases(groups){
 const modules=groups.flatMap(group=>group.modules);
 const aliases=new Map(modules.filter(m=>m.legacyId!==m.id).map(m=>[m.legacyId,m.id]));
 const current=new Set(modules.map(m=>m.id));
 for(const [target,previous] of Object.entries(MOVED_MODULE_IDS))
  if(current.has(target))for(const old of previous)aliases.set(old,target);
 return aliases;
}
// A hidden presentation module does not alter the integration, API or MCP permissions.
export function moduleAvailable(module, configured) {
 const explicit=module.node?.dataset?.integration;
 if(!explicit)return true;
 return explicit.split(',').some(name=>configured[name]!==false);
}
export function effectiveHiddenModules(modules,hidden,configured){
 return new Set(modules.filter(m=>hidden.has(m.id)||!moduleAvailable(m,configured)).map(m=>m.id));
}
export function pageHasVisibleModules(modules, hidden) {
 return modules.some(module=>!hidden.has(module.id));
}
export function hiddenPageRedirect(hash, groups, hidden) {
 const name=String(hash||'').replace(/^#/,'');
 const page=Object.hasOwn(MODULE_PAGES,name)||['parametres','integrations','options','modules','console','compte','languages'].includes(name)?name:'dashboard';
 const group=groups.find(entry=>entry.page===page);
 return group&&!pageHasVisibleModules(group.modules,hidden)?'#parametres':null;
}
export function normalizeModuleName(name) {
 return String(name||'module').normalize('NFKD').replace(/[\u0300-\u036f]/g,'')
  .toLowerCase().replace(/[^a-z0-9]+/g,'-').replace(/^-|-$/g,'')||'module';
}
export function discoverModuleGroups(doc) {
 return Object.entries(MODULE_PAGES).map(([page,label])=>{
  const link=doc.querySelector('aside .links a.nav[href="#'+page+'"]');
  const root=doc.querySelector('.dash-content[data-page="'+page+'"],.content[data-page="'+page+'"]');
  let nodes=root?Array.from(root.children).filter(el=>['SECTION','DIV','ARTICLE'].includes(el.tagName)):[];
  if(!nodes.length)nodes=Array.from(doc.querySelectorAll('[data-page="'+page+'"]'))
   .filter(el=>el.matches('.panel'));
  if(!nodes.length && root)nodes=[root];
  const duplicate=new Map(),legacyDuplicate=new Map();
  const modules=nodes.map((node,index)=>{
   const title=node.querySelector('h3')?.textContent?.trim() ||
    (node.classList.contains('cosmic-kpis')?'Indicateurs clés':label+' — module '+(index+1));
   const stable=typeof node.dataset.visionModule==='string'&&node.dataset.visionModule.trim() ||
    typeof node.id==='string'&&node.id.trim();
   const originalTitle=node.dataset.visionOriginalTitle||title;
   node.dataset.visionOriginalTitle=originalTitle;
   const slug=normalizeModuleName(stable||originalTitle);
   const count=(duplicate.get(slug)||0)+1;duplicate.set(slug,count);
   const legacySlug=normalizeModuleName(originalTitle);
   const legacyCount=(legacyDuplicate.get(legacySlug)||0)+1;
   legacyDuplicate.set(legacySlug,legacyCount);
   return {
    id:page+':'+slug+(count>1?'-'+count:''),
    legacyId:page+':'+legacySlug+(legacyCount>1?'-'+legacyCount:''),
    label:title,node
   };
  });
  return {page,label,link,modules};
 }).filter(group=>group.link && group.modules.length);
}
/** Read-only UI inventory; hiding a module never disables its backend or API. */
export function localModuleVisibilityReport(doc,store=null) {
 const groups=discoverModuleGroups(doc);
 const ids=groups.flatMap(group=>group.modules.map(module=>module.id));
 const duplicateIds=ids.length-new Set(ids).size;
 const stableIds=groups.flatMap(group=>group.modules).filter(module=>
  module.node.dataset?.visionModule?.trim()||module.node.id?.trim()).length;
 let saved=null,storageAvailable=true;
 try{if(!store)storageAvailable=false;else saved=JSON.parse(store.getItem(MODULE_VISIBILITY_KEY)||'null');}
 catch{storageAvailable=false;}
 const aliases=visibilityAliases(groups);
 const hidden=new Set(normalizedHiddenModules(saved,ids,aliases));
 const allHidden=ids.length>0&&hidden.size===ids.length;
 const checks=[
  {check:'Identifiants modules uniques',status:ids.length&&duplicateIds===0?'PASS':'FAIL',
   explanation:'Inventaire local des identifiants visibles par interface, sans liste de titres.'},
  {check:'Préférences locales',status:storageAvailable?'PASS':'SKIP',
   explanation:'Préférences de présentation uniquement ; aucune intégration ou API désactivée.'},
  {check:'Retour paramètres',status:allHidden&&groups.some(group=>group.page==='dashboard')
   &&hiddenPageRedirect('',groups,hidden)!=='#parametres'?'FAIL':'PASS',
   explanation:'Le masquage intégral redirige vers les paramètres.'}
 ];
 return {schemaVersion:1,mode:'local-observation',readOnly:true,scope:'current_browser_session',
  pages:groups.length,modules:ids.length,stableIds,duplicateIds,
  hiddenModules:hidden.size,visibleModules:ids.length-hidden.size,allHidden,
  checks};
}

export function serverInterfacePreference(section,key,status,normalize,update,render){
 const url='/api/settings/interface/'+section;
 let ready=false,busy=false;
 const write=async(value,initialize=false)=>{
  const response=await apiFetch(url,{
   method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({value,initialize})
  });
  if(!response.ok)throw Error('Preference unavailable');
  return response.json();
 };
 function accept(value){
  const normalized=normalize(value);
  update(normalized);
  // Maintain the browser mirror for diagnostics and upgrade migration.
  if(value!==null)try{localStorage.setItem(key,JSON.stringify(normalized));}catch{}
 }
 return {
  editable:()=>ready&&!busy,
  async load(){
   if(busy)return;
   busy=true;render();
   try{
    const response=await apiFetch(url,{cache:'no-store'});
    if(!response.ok)throw Error('Preference unavailable');
    let value=await response.json();
    if(value===null){
     let legacy=null;
     try{legacy=JSON.parse(localStorage.getItem(key)||'null');}catch{}
     if(legacy&&typeof legacy==='object')value=await write(normalize(legacy),true);
    }
    accept(value);ready=true;
    status.textContent=tr('preferences.loaded','Préférences chargées depuis le serveur.');
   }catch{ready=false;status.textContent=tr('preferences.loadFailed','Impossible de charger les préférences du serveur.');}
   finally{busy=false;render();}
  },
  async save(value){
   if(!ready||busy)return;
   busy=true;render();
   try{
    accept(await write(value));
    status.textContent=tr('preferences.saved','Préférences enregistrées sur le serveur.');
   }catch{status.textContent=tr('preferences.saveFailed','Échec de la sauvegarde. Réessaie.');}
   finally{busy=false;render();}
  }
 };
}

export function mountModuleVisibility() {
 const doc=document;
 const target=doc.getElementById('module-visibility-options');
 const status=doc.getElementById('module-visibility-status');
 if(!target||!status)return;
 const groups=discoverModuleGroups(doc);
 const allModules=groups.flatMap(group=>group.modules);
 const allowed=allModules.map(module=>module.id);
 const legacyAliases=visibilityAliases(groups);
 let hidden=new Set(),configured={};
 let availabilityGeneration=0;
 const normalize=value=>({hidden:normalizedHiddenModules(value,allowed,legacyAliases)});
 const preference=serverInterfacePreference('modules',MODULE_VISIBILITY_KEY,status,normalize,
  value=>{hidden=new Set(value.hidden);},refresh);
 const showAll=doc.getElementById('module-visibility-all');
 const hideAll=doc.getElementById('module-visibility-none');
 function redirectHiddenPage() {
  const redirect=hiddenPageRedirect(window.location.hash,groups,effectiveHiddenModules(allModules,hidden,configured));
  if(redirect)window.location.hash=redirect;
 }
 function apply(){
  const effective=effectiveHiddenModules(allModules,hidden,configured);
  for(const module of allModules)module.node.classList.toggle('vision-module-hidden',effective.has(module.id));
  for(const group of groups){
   group.link.hidden=!pageHasVisibleModules(group.modules,effective);
  }
  redirectHiddenPage();
 }
 async function refreshIntegrationAvailability(){
  const request=++availabilityGeneration;
  const read=async url=>{
   try{
    const response=await apiFetch(url,{cache:'no-store'});
    return response.ok?await response.json():null;
   }catch{return null;}
  };
  const [overview,portainer,downloadStation]=await Promise.all([
   read('/api/dashboard/integrations'),
   read('/api/settings/portainer'),
   read('/api/settings/download-station')
  ]);
  if(request!==availabilityGeneration)return;
  // Missing or failed status is unknown, not "unconfigured".
  const next=Object.fromEntries((overview?.services||[])
   .filter(s=>s&&typeof s.name==='string'&&typeof s.status==='string')
   .map(s=>[s.name,s.status!=='unconfigured']));
  if(typeof portainer?.configured==='boolean')next.portainer=portainer.configured;
  if(typeof downloadStation?.configured==='boolean')next.downloadStation=downloadStation.configured;
  configured=next;
  apply();
 }
 function refresh(){
  showAll.disabled=hideAll.disabled=!preference.editable();
  apply();render();
 }
 function setVisibility(modules,visible){
  const next=new Set(hidden);
  for(const id of modules){if(visible)next.delete(id);else next.add(id);}
  void preference.save({hidden:[...next]});
 }
 function checkbox(label,checked,onChange){
  const wrapper=doc.createElement('label');
  wrapper.className='vision-module-choice';
  const input=doc.createElement('input');
  input.type='checkbox';input.checked=checked;input.disabled=!preference.editable();
  input.addEventListener('change',()=>onChange(input.checked));
  const span=doc.createElement('span');span.textContent=label;
  wrapper.append(input,span);
  return {wrapper,input};
 }
 function render(){
  target.replaceChildren();
  for(const group of groups){
   const section=doc.createElement('section');
   section.className='vision-module-group';
   const title=checkbox(tr(MODULE_PAGE_KEYS[group.page],group.label),group.modules.every(m=>!hidden.has(m.id)),visible=>setVisibility(group.modules.map(module=>module.id),visible));
   title.wrapper.classList.add('vision-module-group-title');
   title.input.indeterminate=group.modules.some(m=>hidden.has(m.id)) &&
    group.modules.some(m=>!hidden.has(m.id));
   section.append(title.wrapper);
   for(const module of group.modules){
    const row=checkbox(module.label,!hidden.has(module.id),visible=>setVisibility([module.id],visible));
    row.input.role='switch';
    row.wrapper.classList.add('vision-module-item');
    section.append(row.wrapper);
   }
   target.append(section);
  }
 }
 showAll.addEventListener('click',()=>void preference.save({hidden:[]}));
 hideAll.addEventListener('click',()=>void preference.save({hidden:allowed}));
 document.addEventListener('vision:language',render);
 window.addEventListener('hashchange',redirectHiddenPage);
 window.addEventListener('focus',refreshIntegrationAvailability);
 window.addEventListener('vision-integration-changed',refreshIntegrationAvailability);
 document.getElementById('dash-integrations-refresh')?.addEventListener('click',refreshIntegrationAvailability);
 refresh();
 void refreshIntegrationAvailability();
 return preference.load;
}
