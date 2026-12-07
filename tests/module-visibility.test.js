const {test}=require('node:test');
const assert=require('node:assert/strict');
const {MODULE_PAGES,normalizedHiddenModules,pageHasVisibleModules,normalizeModuleName,MODULE_VISIBILITY_KEY,discoverModuleGroups}=require('../src/web/js/module-visibility.js');

test('default behavior reveals every module',()=>{
 assert.deepEqual(normalizedHiddenModules(null,['monitoring:plex']),[]);
 assert.deepEqual(normalizedHiddenModules({},['monitoring:plex']),[]);
 assert.equal(pageHasVisibleModules([{id:'monitoring:plex'}],new Set()),true);
 assert.equal(MODULE_VISIBILITY_KEY,'arrmanager.module-visibility.v1');
});
test('unknown or duplicate visibility settings cannot hide newly added modules',()=>{
 assert.deepEqual(normalizedHiddenModules({hidden:['monitoring:plex','monitoring:plex','obsolete',null]},['monitoring:plex','monitoring:quven']),['monitoring:plex']);
});
test('navigation hides only when all modules within its group are hidden',()=>{
 const modules=[{id:'historique:plex'},{id:'historique:quven'}];
 assert.equal(pageHasVisibleModules(modules,new Set(['historique:plex'])),true);
 assert.equal(pageHasVisibleModules(modules,new Set(['historique:plex','historique:quven'])),false);
});
test('settings cannot be hidden and module IDs normalize consistently',()=>{
 assert.equal(Object.hasOwn(MODULE_PAGES,'parametres'),false);
 assert.equal(normalizeModuleName('Statistiques de visionnage'),'statistiques-de-visionnage');
 assert.equal(normalizeModuleName('Épisodes & Séries'),'episodes-series');
});

test('stable DOM IDs take precedence over localized module headings',()=>{
 const makeNode=(id,title)=>({tagName:'SECTION',id,dataset:{},classList:{contains:()=>false},
  querySelector:()=>({textContent:title})});
 const nodes=[makeNode('recent-unified','Ajouts récents unifiés')];
 const root={children:nodes};
 const link={hidden:false};
 const doc={querySelector(selector){
  if(selector==='aside .links a.nav[href="#monitoring"]')return link;
  if(selector.includes('[data-page="monitoring"]'))return root;
  return null;
 },querySelectorAll:()=>[]};
 const group=discoverModuleGroups(doc).find(group=>group.page==='monitoring');
 assert.equal(group.modules[0].id,'monitoring:recent-unified');
 assert.equal(group.modules[0].label,'Ajouts récents unifiés');
 nodes[0].querySelector=()=>({textContent:'Latest additions'});
 assert.equal(discoverModuleGroups(doc).find(group=>group.page==='monitoring').modules[0].id,'monitoring:recent-unified');
});

test('legacy title-based module preferences survive adoption of stable DOM IDs',()=>{
 const makeNode=(id,title)=>({tagName:'SECTION',id,dataset:{},classList:{contains:()=>false},
  querySelector:()=>({textContent:title})});
 const nodes=[makeNode('recent-unified','Ajouts récents unifiés'),
  makeNode('second-unified','Ajouts récents unifiés')];
 const root={children:nodes};
 const doc={querySelector(selector){
  if(selector==='aside .links a.nav[href="#monitoring"]')return {hidden:false};
  if(selector.includes('[data-page="monitoring"]'))return root;
  return null;
 },querySelectorAll:()=>[]};
 const modules=discoverModuleGroups(doc).find(group=>group.page==='monitoring').modules;
 const aliases=new Map(modules.map(m=>[m.legacyId,m.id]));
 const ids=modules.map(m=>m.id);
 assert.deepEqual(normalizedHiddenModules(
  {hidden:['monitoring:ajouts-recents-unifies','monitoring:ajouts-recents-unifies-2']},
  ids,aliases),ids);
 assert.deepEqual(normalizedHiddenModules(
  {hidden:['monitoring:ajouts-recents-unifies','monitoring:recent-unified']},
  ids,aliases),['monitoring:recent-unified']);
 assert.deepEqual(normalizedHiddenModules({hidden:['monitoring:unknown']},ids,aliases),[]);
});

test('hidden default dashboard and direct links redirect to accessible settings',()=>{
 const {hiddenPageRedirect}=require('../src/web/js/module-visibility.js');
 const groups=[{page:'dashboard',modules:[{id:'dashboard:a'}]},
  {page:'monitoring',modules:[{id:'monitoring:a'},{id:'monitoring:b'}]}];
 const hidden=new Set(['dashboard:a','monitoring:a']);
 assert.equal(hiddenPageRedirect('',groups,hidden),'#parametres');
 assert.equal(hiddenPageRedirect('#unknown',groups,hidden),'#parametres');
 assert.equal(hiddenPageRedirect('#modules',groups,hidden),null);
 assert.equal(hiddenPageRedirect('#dashboard',groups,hidden),'#parametres');
 assert.equal(hiddenPageRedirect('#monitoring',groups,hidden),null);
 hidden.add('monitoring:b');
 assert.equal(hiddenPageRedirect('#monitoring',groups,hidden),'#parametres');
 assert.equal(hiddenPageRedirect('#parametres',groups,hidden),null);
 assert.equal(hiddenPageRedirect('',groups,new Set()),null);
});

test('stable dataset module identity retains old heading preference as alias',()=>{
 const makeNode=(stable,title)=>({tagName:'SECTION',id:'',dataset:{visionModule:stable},
  classList:{contains:()=>false},querySelector:()=>({textContent:title})});
 const nodes=[makeNode('active-playback','Lectures en cours')];
 const doc={querySelector(selector){
  if(selector==='aside .links a.nav[href="#monitoring"]')return {hidden:false};
  if(selector.includes('[data-page="monitoring"]'))return {children:nodes};
  return null;
 },querySelectorAll:()=>[]};
 const modules=discoverModuleGroups(doc).find(group=>group.page==='monitoring').modules;
 assert.equal(modules[0].id,'monitoring:active-playback');
 assert.equal(modules[0].legacyId,'monitoring:lectures-en-cours');
 const aliases=new Map(modules.map(module=>[module.legacyId,module.id]));
 assert.deepEqual(normalizedHiddenModules({hidden:['monitoring:lectures-en-cours']},
  modules.map(module=>module.id),aliases),['monitoring:active-playback']);
});

test('dashboard marks primary visibility modules with stable identifiers',()=>{
 const html=require('node:fs').readFileSync('src/dashboard.html','utf8');
 for(const identity of ['active-playback','unified-history','recent-activity','media-suggestions','artist-suggestions','content-audit']){
  assert.ok(html.includes('data-vision-module="'+identity+'"'),identity);
 }
 assert.equal((html.match(/data-vision-module="active-playback"/g)||[]).length,1);
});

test('local module report contains only aggregate UI counts and never titles or secrets',()=>{
 const {localModuleVisibilityReport}=require('../src/web/js/module-visibility.js');
 const node={tagName:'SECTION',id:'',dataset:{visionModule:'secret-module'},classList:{contains:()=>false},
  querySelector:()=>({textContent:'PRIVATE TITLE'})};
 const doc={querySelector(selector){
  if(selector==='aside .links a.nav[href="#monitoring"]')return {hidden:false};
  if(selector.includes('[data-page="monitoring"]'))return {children:[node]};
  return null;
 },querySelectorAll:()=>[]};
 const store={getItem(){return JSON.stringify({hidden:['monitoring:secret-module'],token:'PRIVATE TOKEN'});}};
 const result=localModuleVisibilityReport(doc,store);
 assert.equal(result.modules,1);
 assert.equal(result.stableIds,1);
 assert.equal(result.hiddenModules,1);
 assert.equal(result.allHidden,true);
 assert.equal(result.checks[0].status,'PASS');
 assert.equal(result.checks[2].status,'PASS');
 assert.ok(!JSON.stringify(result).includes('PRIVATE'));
 const dashboardNode={...node,dataset:{visionModule:'dashboard-secret'}};
 const dashboardDoc={querySelector(selector){
  if(selector==='aside .links a.nav[href="#dashboard"]')return {hidden:false};
  if(selector.includes('[data-page="dashboard"]'))return {children:[dashboardNode]};
  return null;
 },querySelectorAll:()=>[]};
 const dashboard=localModuleVisibilityReport(dashboardDoc,{
  getItem(){return JSON.stringify({hidden:['dashboard:dashboard-secret']});}
 });
 assert.equal(dashboard.checks[2].status,'PASS');
 assert.equal(dashboard.allHidden,true);
 const unavailable=localModuleVisibilityReport(doc,{getItem(){throw Error('SECRET');}});
 assert.equal(unavailable.checks[1].status,'SKIP');
 assert.ok(!JSON.stringify(unavailable).includes('SECRET'));
});
