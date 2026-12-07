const {test}=require('node:test');
const assert=require('node:assert/strict');
test('storage UI distinguishes missing, zero and partial sizes',async()=>{
 const {storageSize,storageLibraryRows}=await import('../src/web/js/storage.js');
 assert.equal(storageSize(null),'Indisponible');
 assert.equal(storageSize(0),'0 octets');
 assert.equal(storageSize(-1),'Indisponible');
 const rows=storageLibraryRows({libraries:{'/media/Films':{fileCount:2,knownBytes:100,completeBytes:null},
  '/media/Séries':{fileCount:1,knownBytes:30,completeBytes:30}}});
 assert.equal(rows[0].name,'Films');
 assert.equal(rows[0].bytes,null);
 assert.equal(rows[0].subtotal,100);
 assert.equal(rows[1].bytes,30);
});
test('Vision objectives are observational, not authorization to transcode',async()=>{
 const {storageVisionRows}=await import('../src/web/js/storage.js');
 const result=storageVisionRows({largest:[
  {id:9,title:'Film',size:1000,codec:'h265',av1Review:true}
 ]},[{id:9,hasFile:true,quality:'WEB-1080p',videoCodec:'H265'}],()=>[['2160p'],['AV1']]);
 assert.equal(result.length,1);
 assert.equal(result[0].vision,'Objectifs non atteints');
 assert.equal(result[0].approved,false);
 assert.equal(result[0].savings,null);
 const unknown=storageVisionRows({largest:[{id:8,size:200}]},[],()=>null);
 assert.equal(unknown[0].vision,'Objectifs indisponibles');
});
test('AV1 review candidates never invent savings',async()=>{
 const {storageReviewRows}=await import('../src/web/js/storage.js');
 const rows=storageReviewRows({largest:[{id:1,title:'Film',size:500,codec:'h265',av1Review:true,savingsBytes:999},null,
  {id:2,size:0,codec:'av1'}]});
 assert.equal(rows.length,1);
 assert.equal(rows[0].review,true);
 assert.equal(rows[0].savings,null);
});

test('missing storage catalogue is not a real zero-size inventory',async()=>{
 const {storageReported}=await import('../src/web/js/storage.js');
 assert.equal(storageReported(null),false);
 assert.equal(storageReported(undefined),false);
 assert.equal(storageReported([]),false);
 assert.equal(storageReported({completeBytes:0}),true);
});

test('storage exposes Sonarr panels without an invented NAS card',async()=>{
 const {readFileSync}=require('node:fs');
 const html=readFileSync('src/dashboard.html','utf8');
 const js=readFileSync('src/web/js/storage.js','utf8');
 assert.match(html,/id="storage-sonarr-libraries"/);
 assert.match(html,/id="storage-sonarr-breakdown"/);
 assert.match(html,/id="storage-sonarr-largest"/);
 assert.doesNotMatch(html,/Contrôles et limites/);
 assert.doesNotMatch(js,/NAS · Disque physique/);
 assert.match(js,/\/api\/sonarr\/storage/);
});

test('home download summary is removed without stale DOM accesses',()=>{
 const {readFileSync}=require('node:fs');
 const html=readFileSync('src/dashboard.html','utf8');
 const downloads=readFileSync('src/web/js/downloads.js','utf8');
 assert.doesNotMatch(html,/Résumé des téléchargements/);
 assert.doesNotMatch(downloads,/dash-download-summary/);
 assert.match(downloads,/location\.hash==='#downloads'/);
});

test('storage page explains competing Sonarr scans rather than showing a generic source failure',()=>{
 const js=require('node:fs').readFileSync('src/web/js/storage.js','utf8');
 assert.match(js,/Analyse Sonarr déjà en cours/);
 assert.match(js,/sonarrScanBusy/);
 assert.match(js,/Relance l’analyse après la fin du scan/);
});

test('storage localization changes display formatting without granting media actions',async()=>{
 const {createI18n,activateI18n}=await import('../src/web/js/i18n.js');
 const {storageSize,storageVisionRows}=await import('../src/web/js/storage.js');
 const fr=require('../src/i18n/fr.json');
 const en=require('../src/i18n/en.json');
 const engine=createI18n({fr,en},'en');
 activateI18n(engine);
 try{
  assert.equal(storageSize(0),'0 bytes');
  assert.equal(storageSize(1000000000),'1 GB');
  const items=storageVisionRows({largest:[{id:7,title:'Film',size:500,codec:'h265'}]},[],()=>null);
  assert.equal(items[0].vision,'Objectives unavailable');
  assert.equal(items[0].approved,false);
  assert.equal(items[0].savings,null);
  engine.setLanguage('fr');
  assert.equal(storageSize(0),'0 octets');
  assert.equal(storageSize(1000000000),'1 Go');
 }finally{activateI18n(null);}
});
