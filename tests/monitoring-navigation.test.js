const {test}=require('node:test');
const assert=require('node:assert/strict');
const fs=require('node:fs');

const {discoverModuleGroups,visibilityAliases,normalizedHiddenModules,hiddenPageRedirect}=require('../src/web/js/module-visibility.js');

test('archive navigation uses separate filters and rejects unrelated routes',async()=>{
 const {archivePageActive,archiveSourceForPage}=await import('../src/web/js/monitoring.js');
 assert.equal(archivePageActive('#monitoring'),true);
 assert.equal(archivePageActive('#historique'),true);
 assert.equal(archivePageActive('#dashboard'),false);
 assert.equal(archivePageActive('#historique?other'),false);
 assert.equal(archiveSourceForPage('#historique','plex','quven'),'quven');
 assert.equal(archiveSourceForPage('#monitoring','plex','quven'),'plex');
});

function sectionPanels(html){
 const tags=/<\/?section\b[^>]*>|<h3(?:\s[^>]*)?>[^<]*<\/h3>/g;
 const panels=[],stack=[];let page=null,tag;
 while((tag=tags.exec(html))){
  const value=tag[0];
  if(value.startsWith('</section')){
   const popped=stack.pop();
   if(popped?.page)page=stack.findLast(x=>x.page)?.page??null;
   continue;
  }
  if(value.startsWith('<h3')){
   const panel=stack.findLast(x=>x.panel);
   if(panel)panel.title=value.replace(/<[^>]*>/g,'');
   continue;
  }
  const route=value.match(/data-page="(monitoring|historique)"/);
  const isPanel=/class="panel(?:\s|")/.test(value);
  const entry={page:route?.[1]??null,panel:isPanel,title:null};
  stack.push(entry);
  if(entry.page)page=entry.page;
  if(isPanel)panels.push({entry,page});
 }
 return panels.map(({entry,page})=>({page,title:entry.title})).filter(x=>x.title);
}
test('four archive panels belong to History and are absent from Monitoring',()=>{
 const html=fs.readFileSync('src/dashboard.html','utf8');
 const panels=sectionPanels(html);
 const relocated=['Ajouts récents unifiés','Historique de visionnage unifié','Graphiques historiques','Activité récente'];
 for(const label of relocated){
  const found=panels.filter(p=>p.title===label);
  assert.equal(found.length,1,label);
  assert.equal(found[0].page,'historique',label);
 }
 assert.match(html,/<header class="history-toolbar">.*?<select id="historique-source">/);
 assert.equal((html.match(/id="historique-source"/g)||[]).length,1);
});
function node(title,stable){
 return {tagName:'SECTION',id:'',dataset:{visionModule:stable},
  classList:{contains:()=>false},querySelector:()=>({textContent:title})};
}
test('migrated local preferences remain hidden and reversible after F5',()=>{
 const historical=[
  node('Ajouts récents unifiés','unified-recent'),
  node('Historique de visionnage unifié','unified-history'),
  node('Graphiques historiques','historical-charts'),
  node('Activité récente','recent-activity')
 ];
 const live=[node('Lectures en cours','active-playback'),node('Statistiques & Graphiques','analytics-charts')];
 const doc={querySelector(selector){
  for(const [page,nodes] of [['historique',historical],['monitoring',live]]){
   if(selector==='aside .links a.nav[href="#'+page+'"]')return {hidden:false};
   if(selector.includes('[data-page="'+page+'"]'))return {children:nodes};
  }
  return null;
 },querySelectorAll:()=>[]};
 const groups=discoverModuleGroups(doc),aliases=visibilityAliases(groups);
 const expected=groups.find(g=>g.page==='historique').modules.map(m=>m.id);
 const old=['monitoring:ajouts-recents-unifies','monitoring:unified-history',
  'monitoring:graphiques-historiques','monitoring:recent-activity'];
 const allowed=groups.flatMap(g=>g.modules.map(m=>m.id));
 assert.deepEqual(normalizedHiddenModules({hidden:old},allowed,aliases),expected);
 const legacy=['monitoring:unified-recent','monitoring:historique-de-visionnage-unifie',
  'monitoring:historical-charts','monitoring:activite-recente'];
 assert.deepEqual(normalizedHiddenModules({hidden:legacy},allowed,aliases),expected);
 assert.deepEqual(normalizedHiddenModules({hidden:['monitoring:analytics-charts']},allowed,aliases),['monitoring:analytics-charts']);
 const hidden=new Set(expected);
 assert.equal(hiddenPageRedirect('#historique',groups,hidden),'#parametres');
 assert.equal(hiddenPageRedirect('#monitoring',groups,hidden),null);
 assert.deepEqual(normalizedHiddenModules({hidden:[]},allowed,aliases),[]);
 assert.deepEqual(normalizedHiddenModules({hidden:[...old,'obsolete',null,...old]},allowed,aliases),expected);
});

test('History owns the recent activity refresh task',()=>{
 const entry=require('node:fs').readFileSync('src/web/entry.js','utf8');
 assert.match(entry,/historique:\{plexHistory:[^\n]*activity:loadDashboardActivity/);
 assert.doesNotMatch(entry,/monitoring:\{activity:loadDashboardActivity/);
});

test('live Monitoring does not poll hidden History archives',()=>{
 const js=fs.readFileSync('src/web/js/monitoring.js','utf8');
 assert.match(js,/timer=setInterval\(\(\)=>\{if\(document.hidden\)return;load\(\);\},30000\)/);
 assert.match(js,/monitoring-source'\)\.addEventListener\('change',\(\)=>\{render\(\);loadHistory\(\);\}\)/);
});

test('Monitoring prevents overlapping periodic refreshes without caching live data',()=>{
 const js=fs.readFileSync('src/web/js/monitoring.js','utf8');
 assert.match(js,/if\(overviewBusy\)return;\s*overviewBusy=true/);
 assert.match(js,/finally\{if\(epoch===overviewEpoch\)overviewBusy=false;\}/);
 assert.match(js,/if\(monitoringBusy\)return;\s*monitoringBusy=true/);
 assert.match(js,/finally\{if\(epoch===monitoringEpoch\)monitoringBusy=false;\}/);
 assert.match(js,/const active=\(\)=>request===generation&&isAuthenticated\(\)&&location.hash==='#monitoring'/);
 assert.match(js,/if\(!active\(\)\)return;\s*rows=\[\.\.\.rows.filter\(x=>x.source!==source\),\.\.\.items\];\s*states\[source\]=state;render\(\)/);
 assert.match(js,/signal:AbortSignal.timeout\(15000\)/);
 assert.match(js,/overviewBusy=false;monitoringBusy=false;\s*\+\+generation/);
 assert.match(js,/cache:'no-store'/);
});

test('previous navigation cannot unlock a newer monitoring request',()=>{
 const js=fs.readFileSync('src/web/js/monitoring.js','utf8');
 assert.match(js,/const request=\+\+overviewGeneration,epoch=overviewEpoch/);
 assert.match(js,/const request=\+\+generation,epoch=monitoringEpoch/);
 assert.match(js,/\+\+overviewEpoch;\+\+monitoringEpoch/);
});
test('artwork cache bounds eviction without discarding all unrelated entries',()=>{
 const js=fs.readFileSync('src/web/js/monitoring.js','utf8');
 assert.match(js,/artworkCache\.delete\(path\)/);
 assert.match(js,/artworkCache\.delete\(artworkCache\.keys\(\)\.next\(\)\.value\)/);
 assert.doesNotMatch(js,/if\(artworkCache\.size>=128\)artworkCache\.clear\(\)/);
});

test('History renders initial rows before coverage and artwork settle',()=>{
 const js=fs.readFileSync('src/web/js/monitoring.js','utf8');
 const archive=js.slice(js.indexOf('async function loadHistory()'),js.indexOf('function renderArchiveRankings('));
 assert.match(archive,/if\(page==='#historique'\)drawArchive\(null\)/);
 assert.match(archive,/const coverageRequest=/);
 assert.match(archive,/const \[coverage\]=await Promise\.all\(\[coverageRequest,\.\.\.pending\.values\(\)\]\)/);
 assert.match(archive,/drawArchive\(coverage\)/);
 assert.match(archive,/const active=\(\)=>request===historyGeneration&&archiveActive\(\)&&location\.hash===page/);
});

test('Monitoring analytics retain same-selection data during refresh but reset on filter changes',()=>{
 const js=fs.readFileSync('src/web/js/monitoring.js','utf8');
 assert.match(js,/const selectionChanged=source!==analyticsSelection\?\.source\|\|days!==analyticsSelection\?\.days/);
 assert.match(js,/if\(selectionChanged\)\{\s*analyticsItems=\[\];analyticsAvailable=\[\];renderAnalytics\(\)/);
 assert.match(js,/\+\+analyticsGeneration;analyticsItems=\[\];analyticsAvailable=\[\];analyticsSelection=null/);
});

test('Monitoring analytics and graphs have bounded upstream reads',()=>{
 const js=fs.readFileSync('src/web/js/monitoring.js','utf8');
 assert.match(js,/apiFetch\(url,\{cache:'no-store',signal:AbortSignal\.timeout\(15000\)\}\)/);
 assert.match(js,/apiFetch\('\/api\/monitoring\/samples\?hours='\+hours,\{cache:'no-store',signal:AbortSignal\.timeout\(15000\)\}\)/);
 assert.match(js,/apiFetch\('\/api\/monitoring\/analytics\?source='[\s\S]*?\{cache:'no-store',signal:AbortSignal\.timeout\(15000\)\}\)/);
 assert.match(js,/apiFetch\('\/api\/monitoring\/samples\?hours='\+encodeURIComponent\(el\('monitoring-period'\)\.value\),\{cache:'no-store',signal:AbortSignal\.timeout\(15000\)\}\)/);
});

test('Monitoring preserves previous selection stats on refresh failure and rejects stale samples',()=>{
 const js=fs.readFileSync('src/web/js/monitoring.js','utf8');
 assert.match(js,/if\(selectionChanged\)\{analyticsItems=\[\];analyticsAvailable=\[\];renderAnalyticsRankings/);
 assert.match(js,/analyticsSelection\?\.source===source&&analyticsSelection\?\.days===days/);
 assert.match(js,/!selectionChanged\?' · '\+tr\('downloads\.stale'/);
});

test('Monitoring analytics success and failure both reject stale filter responses',()=>{
 const js=fs.readFileSync('src/web/js/monitoring.js','utf8');
 const block=js.slice(js.indexOf('async function loadAnalytics()'),js.indexOf('function render(){'));
 assert.match(block,/const active=\(\)=>request===analyticsGeneration&&analyticsSelection\?\.source===source&&analyticsSelection\?\.days===days/);
 assert.equal((block.match(/if\(!active\(\)\)return;/g)||[]).length,3);
 assert.doesNotMatch(block,/if\(request!==analyticsGeneration\|\|!isAuthenticated\(\)/);
});

test('monitoring clears old technical plots when changing analytics selection',()=>{
 const js=fs.readFileSync('src/web/js/monitoring.js','utf8');
 assert.match(js,/if\(selectionChanged\)for\(const name of \['plex','quven'\]\)for\(const metric of \['sessions','transcodes','bandwidthMbps'\]\)/);
});
