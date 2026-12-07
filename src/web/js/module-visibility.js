// UI-only presentation preferences. Never change integration state, API routes or Gateway scopes.
export const MODULE_VISIBILITY_KEY = 'arrmanager.module-visibility.v1';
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
export function pageHasVisibleModules(modules, hidden) {
 return modules.some(module=>!hidden.has(module.id));
}
export function hiddenPageRedirect(hash, groups, hidden) {
 const name=String(hash||'').replace(/^#/,'');
 const page=Object.hasOwn(MODULE_PAGES,name)||['parametres','integrations','options','modules','console','compte'].includes(name)?name:'dashboard';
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
   const slug=normalizeModuleName(stable||title);
   const count=(duplicate.get(slug)||0)+1;duplicate.set(slug,count);
   const legacySlug=normalizeModuleName(title);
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

export function mountModuleVisibility() {
 const doc=document;
 const target=doc.getElementById('module-visibility-options');
 const status=doc.getElementById('module-visibility-status');
 if(!target||!status)return;
 const groups=discoverModuleGroups(doc);
 const allModules=groups.flatMap(group=>group.modules);
 const allowed=allModules.map(module=>module.id);
 const legacyAliases=visibilityAliases(groups);
 let store=null;
 try{store=window.localStorage;}catch{}
 let saved=null;
 try{saved=JSON.parse(store?.getItem(MODULE_VISIBILITY_KEY)||'null');}catch{}
 let hidden=new Set(normalizedHiddenModules(saved,allowed,legacyAliases));
 function redirectHiddenPage() {
  const redirect=hiddenPageRedirect(window.location.hash,groups,hidden);
  if(redirect)window.location.hash=redirect;
 }
 function apply(){
  for(const module of allModules)module.node.classList.toggle('vision-module-hidden',hidden.has(module.id));
  for(const group of groups){
   group.link.hidden=!pageHasVisibleModules(group.modules,hidden);
  }
  redirectHiddenPage();
 }
 function persist(){
  try{
   if(!store)throw Error('Storage unavailable');
   store.setItem(MODULE_VISIBILITY_KEY,JSON.stringify({hidden:[...hidden]}));
   status.textContent='Préférences enregistrées dans ce navigateur.';
  }catch{status.textContent='Affichage appliqué, mais sauvegarde locale indisponible.';}
  apply();render();
 }
 function checkbox(label,checked,onChange){
  const wrapper=doc.createElement('label');
  wrapper.className='vision-module-choice';
  const input=doc.createElement('input');
  input.type='checkbox';input.checked=checked;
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
   const title=checkbox(group.label,group.modules.every(m=>!hidden.has(m.id)),visible=>{
    for(const module of group.modules){if(visible)hidden.delete(module.id);else hidden.add(module.id);}
    persist();
   });
   title.wrapper.classList.add('vision-module-group-title');
   title.input.indeterminate=group.modules.some(m=>hidden.has(m.id)) &&
    group.modules.some(m=>!hidden.has(m.id));
   section.append(title.wrapper);
   for(const module of group.modules){
    const row=checkbox(module.label,!hidden.has(module.id),visible=>{
     if(visible)hidden.delete(module.id);else hidden.add(module.id);
     persist();
    });
    row.wrapper.classList.add('vision-module-item');
    section.append(row.wrapper);
   }
   target.append(section);
  }
 }
 doc.getElementById('module-visibility-all').addEventListener('click',()=>{hidden.clear();persist();});
 doc.getElementById('module-visibility-none').addEventListener('click',()=>{
  hidden=new Set(allowed);persist();
 });
 window.addEventListener('hashchange',redirectHiddenPage);
 // Another tab can change this UI-only preference while this page is open.
 window.addEventListener('storage',event=>{
  if(event.storageArea!==store || (event.key!==MODULE_VISIBILITY_KEY && event.key!==null))return;
  let next=null;
  try{next=JSON.parse(event.newValue||'null');}catch{}
  hidden=new Set(normalizedHiddenModules(next,allowed,legacyAliases));
  apply();render();
  status.textContent='Préférences de visibilité synchronisées depuis un autre onglet.';
 });
 apply();render();
}
