const {test}=require('node:test');
const assert=require('node:assert/strict');
const {queueProgress,downloadRows,mediaPoster,downloadSummary,downloadPoster}=require('../src/web/js/downloads.js');
test('queue progress rejects missing and invalid metrics',()=>{
 assert.equal(queueProgress({size:100,sizeleft:25}),75);
 for(const item of [{size:0,sizeleft:0},{size:10,sizeleft:11},{size:10},{size:10,sizeleft:-1}])assert.equal(queueProgress(item),null);
});
test('verified correlation groups episodes but ambiguous rows remain independent',()=>{
 const data={sonarr:{items:[{id:1,seriesId:4},{id:2,seriesId:4},{id:3,seriesId:5}]},rdt:{items:[{torrentId:'a',providerProgressPercent:100,manualImportOnly:true}]},correlations:[{source:'sonarr',queueId:1,state:'matched',torrentId:'a'},{source:'sonarr',queueId:2,state:'matched',torrentId:'a'},{source:'sonarr',queueId:3,state:'ambiguous',torrentId:'a'}]};
 const rows=downloadRows(data,'active');
 assert.equal(rows.length,2);
 const transfer=rows.find(row=>row.source==='rdt');
 assert.equal(transfer.linked.length,2);
 assert.match(transfer.detail,/import manuel/);
 assert.match(transfer.detail,/fin locale non confirmée/);
});
test('poster uses exact service identity and trusted URL',()=>{
 const poster='https://image.tmdb.org/t/p/w500/a.jpg';
 const catalog={libraryMovies:[{id:4,poster}],sonarrSeries:[{id:4,poster:'https://evil.example/a'}]};
 assert.equal(mediaPoster({source:'radarr',mediaId:4},catalog),poster);
 assert.equal(mediaPoster({source:'sonarr',mediaId:4},catalog),null);
 assert.equal(mediaPoster({source:'radarr',mediaId:5},catalog),null);
});

test('download center navigation and every required DOM element exist exactly once',()=>{
 const html=require('node:fs').readFileSync(require('node:path').join(__dirname,'../src/dashboard.html'),'utf8');
 assert.equal(html.split('data-page="downloads"').length,2);
 assert.equal(html.split('href="#downloads"').length,2);
 assert.equal(html.split('class="nav" href="#downloads"').length,2);
 assert.doesNotMatch(html,/<h3>Résumé des téléchargements<\/h3>/);
 assert.equal(html.split('id="dash-download-summary"').length,1);
 for(const id of ['status','source','view','search','refresh','sources','items','prev','page','next'])assert.equal(html.split('id="downloads-'+id+'"').length,2,id);
});

test('completed local transfer remains separate from provider progress and history identity',()=>{
 const data={rdt:{state:'ok',items:[{torrentId:'a',completed:true,providerProgressPercent:0}]},
 history:[{source:'radarr',items:[{id:2,movieId:7}]}],
 historyCorrelations:[{source:'radarr',queueId:2,state:'matched',torrentId:'a'}]};
 const row=downloadRows(data,'active')[0];
 assert.equal(row.progress,100);
 assert.equal(row.providerProgress,0);
 assert.deepEqual(row.posterAssociations,[{source:'radarr',mediaId:7}]);
 assert.equal(downloadSummary(data).finished,1);
 assert.equal(downloadSummary(data).providerSpeed,null);
 assert.equal(downloadSummary(data).partial,true);
});

test('download artwork requires one verified identity, including persisted associations',()=>{
 const poster='https://image.tmdb.org/t/p/w500/a.jpg';
 const catalog={libraryMovies:[{id:7,poster}],sonarrSeries:[{id:7,poster}]};
 const link={source:'radarr',mediaId:7};
 assert.equal(downloadPoster({source:'rdt',posterAssociations:[link,link]},catalog),poster);
 assert.equal(downloadPoster({source:'rdt',linked:[link],posterAssociations:[{source:'sonarr',mediaId:7}]},catalog),null);
 assert.equal(downloadPoster({source:'rdt',title:'Same title'},catalog),null);
});

test('qBittorrent shares the download list and merges only unique exact ARR matches',()=>{
 const hash='ab'.repeat(20);
 const torrent={hash,name:'Torrent',state:'downloading',progress:0.25,dlspeed:512,upspeed:64,ratio:0.5};
 const data={qbittorrent:{state:'ok',items:[torrent]},rdt:{items:[{torrentId:'rdt-a'}]},
  sonarr:{items:[{id:1,seriesId:8,downloadId:hash.toUpperCase()},{id:2,seriesId:9,downloadId:'other'}]}};
 const rows=downloadRows(data,'active');
 assert.deepEqual(rows.map(row=>row.source),['sonarr','rdt','qbittorrent']);
 const transfer=rows.at(-1);
 assert.equal(transfer.linked[0].mediaId,8);
 assert.equal(transfer.progress,25);
 assert.equal(transfer.uploadSpeed,64);
 assert.equal(transfer.ratio,0.5);
 data.qbittorrent.items.push({...torrent});
 assert.equal(downloadRows(data,'active').filter(row=>row.source==='sonarr').length,2);
});

test('shared hashes across native clients never select an ARR transfer or poster',()=>{
 const hash='ab'.repeat(20),poster='https://image.tmdb.org/t/p/w500/a.jpg';
 const data={
  radarr:{availability:'ok',items:[]},sonarr:{availability:'ok',items:[{id:1,seriesId:8,downloadId:hash}]},
  rdt:{state:'ok',items:[{torrentId:'a',hash,completed:true}]},
  qbittorrent:{state:'ok',items:[{hash:hash.toUpperCase(),state:'downloading',progress:0.5}]},
  correlations:[{source:'sonarr',queueId:1,state:'matched',torrentId:'a'}],
  posterAssociations:[{torrentId:'a',source:'sonarr',mediaId:8}]
 };
 const rows=downloadRows(data,'active');
 assert.deepEqual(rows.map(row=>row.source),['sonarr','rdt','qbittorrent']);
 const catalog={sonarrSeries:[{id:8,poster}]};
 assert.equal(downloadPoster(rows[0],catalog),poster);
 for(const row of rows.slice(1)){
  assert.equal(row.identityAmbiguous,true);
  assert.equal(row.linked.length,0);
  assert.equal(downloadPoster(row,catalog),null);
 }
 const summary=downloadSummary(data);
 assert.equal(summary.finished,1);
 assert.equal(summary.active,1);
 assert.equal(summary.partial,true);
 data.qbittorrent.items=[];
 assert.equal(downloadRows(data,'active').length,1);
 assert.equal(downloadPoster(downloadRows(data,'active')[0],catalog),poster);
 assert.equal(downloadSummary(data).partial,false);
});

test('Transmission and Download Station share the existing transfer list',()=>{
 const hash='ab'.repeat(20);
 const data={
  transmission:{items:[{hash,name:'Torrent',state:'downloading',progress:0.25,dlspeed:512}]},
  sonarr:{items:[{id:1,seriesId:8,downloadId:hash}]},
  downloadStation:{items:[{title:'Lien',size:'100',status:'downloading',additional:{transfer:{size_downloaded:'50',speed_download:'12'}}}]}
 };
 const rows=downloadRows(data,'active');
 assert.deepEqual(rows.map(row=>row.source),['transmission','downloadStation']);
 assert.equal(rows[0].linked[0].mediaId,8);
 assert.equal(rows[1].progress,50);
 assert.equal(rows[1].speed,12);
});

test('historical download associations retain per-source identities and reject duplicate events',()=>{
 const data={rdt:{items:[{torrentId:'a'},{torrentId:'b'}]},history:[
  {source:'radarr',items:[{id:2,movieId:7},{id:2,movieId:999}]},
  {source:'sonarr',items:[{id:2,seriesId:8},{id:3,seriesId:9}]}],
 historyCorrelations:[
  {source:'radarr',queueId:2,state:'matched',torrentId:'a'},
  {source:'sonarr',queueId:2,state:'matched',torrentId:'a'},
  {source:'sonarr',queueId:3,state:'matched',torrentId:'b'},
  {source:'radarr',queueId:777,state:'matched',torrentId:'a'},
  {source:'radarr',queueId:2,state:'ambiguous',torrentId:'b'}]};
 const rows=downloadRows(data,'active');
 assert.deepEqual(rows[0].posterAssociations,[{source:'sonarr',mediaId:8}]);
 assert.deepEqual(rows[1].posterAssociations,[{source:'sonarr',mediaId:9}]);
});

test('downloads retain last successful snapshot on refresh failure and cache row transformations',()=>{
 const js=require('node:fs').readFileSync('src/web/js/downloads.js','utf8');
 assert.match(js,/data=snapshot;activeRows=downloadRows\(data,'active'\);historyRows=downloadRows\(data,'history'\)/);
 assert.match(js,/const rows=\(view==='history'\?historyRows:activeRows\)\.filter/);
 assert.match(js,/if\(!data\)render\(\)/);
 assert.doesNotMatch(js,/catch\{[\s\S]*?data=null;el\('status'\)/);
});

test('downloads skip text building when search is empty and retain linked-source filtering',()=>{
 const js=require('node:fs').readFileSync('src/web/js/downloads.js','utf8');
 assert.match(js,/!query\|\|searchText\.get\(row\)\.includes\(query\)/);
 assert.match(js,/searchText\.set\(row,downloadSearchText\(row\)\)/);
 assert.match(js,/row\.linked\?\.some\(x=>x\.source===source\)/);
 const rows=downloadRows({sonarr:{items:[{id:2,seriesId:8,title:'Épisode spécial'}]},rdt:{items:[{torrentId:'torrent'}]},correlations:[{source:'sonarr',queueId:2,state:'matched',torrentId:'torrent'}]},'active');
 assert.equal(rows.filter(row=>row.source==='sonarr'||row.linked?.some(item=>item.source==='sonarr')).length,1);
});

test('download-center read-only refresh has a timeout but direct-link submission is unchanged',()=>{
 const js=require('node:fs').readFileSync('src/web/js/downloads.js','utf8');
 assert.match(js,/apiFetch\('\/api\/downloads\/center',\{cache:'no-store',signal:AbortSignal\.timeout\(20000\)\}\)/);
 assert.match(js,/apiFetch\('\/api\/downloads\/direct',\{method:'POST'/);
});

test('download poster fallback never allocates a throwaway array',()=>{
 const js=require('node:fs').readFileSync('src/web/js/downloads.js','utf8');
 assert.match(js,/const poster=downloadPoster\(row,catalog\)/);
 assert.match(js,/if\(poster\)\{const img=document\.createElement\('img'\)/);
 assert.match(js,/if\(!poster\)card\.append\(fallback\(\)\)/);
});

test('download search text is prepared once per successful snapshot and discarded on logout',()=>{
 const js=require('node:fs').readFileSync('src/web/js/downloads.js','utf8');
 assert.match(js,/searchText=new WeakMap\(\);for\(const row of \[\.\.\.activeRows,\.\.\.historyRows\]\)searchText\.set\(row,downloadSearchText\(row\)\)/);
 assert.match(js,/searchText\.get\(row\)\.includes\(query\)/);
 assert.match(js,/data=null;activeRows=\[\];historyRows=\[\];searchText=new WeakMap\(\)/);
});

test('downloads invalidate stale reads after navigation without erasing the last snapshot',()=>{
 const js=require('node:fs').readFileSync('src/web/js/downloads.js','utf8');
 assert.match(js,/if\(!isAuthenticated\(\)\|\|location\.hash!=='#downloads'\)return/);
 assert.equal((js.match(/if\(request!==generation\|\|!isAuthenticated\(\)\|\|location\.hash!=='#downloads'\)return/g)||[]).length,2);
 assert.match(js,/function loadDownloadsIfVisible\(\)\{if\(location\.hash==='#downloads'\)load\(\);else\{generation\+\+;busy=false/);
 assert.match(js,/Données précédentes conservées/);
});

test('successful direct download queues a refresh when a read is already running',()=>{
 const js=require('node:fs').readFileSync('src/web/js/downloads.js','utf8');
 assert.match(js,/if\(busy\)\{if\(afterMutation===true\)refreshQueued=true;return;\}/);
 assert.match(js,/if\(refreshQueued\)\{refreshQueued=false;void load\(\);\}/);
 assert.match(js,/void load\(true\)/);
 assert.match(js,/generation\+\+;directGeneration\+\+;refreshQueued=false/);
});

require('./station-control.test.mjs');

test('ARR rows without a verified RDT correlation remain visible',()=>{
 const hash='ab'.repeat(20);
 const data={
  radarr:{availability:'ok',items:[]},
  sonarr:{availability:'ok',items:[{id:1,seriesId:8,downloadId:hash}]},
  rdt:{state:'ok',items:[{torrentId:'a',hash}]},
  correlations:[{source:'sonarr',queueId:1,state:'ambiguous',torrentId:null}]
 };
 let rows=downloadRows(data,'active');
 assert.deepEqual(rows.map(row=>row.source),['sonarr','rdt']);
 assert.equal(rows[1].linked.length,0);
 data.correlations=[{source:'sonarr',queueId:1,state:'matched',torrentId:'a'}];
 rows=downloadRows(data,'active');
 assert.equal(rows.length,1);
 assert.equal(rows[0].linked[0].mediaId,8);
});
test('malformed poster association keys cannot bind missing native transfer IDs',()=>{
 const data={rdt:{items:[{}]},posterAssociations:[{source:'sonarr',mediaId:8}]};
 assert.deepEqual(downloadRows(data,'active')[0].posterAssociations,[]);
});

test('native client outage keeps ARR and transfer observations independent',()=>{
 const hash='ab'.repeat(20);
 const data={
  radarr:{availability:'ok',items:[]},
  sonarr:{availability:'ok',items:[{id:1,seriesId:8,downloadId:hash}]},
  rdt:{state:'ok',items:[{torrentId:'a',hash}]},
  qbittorrent:{state:'unavailable',items:[]},
  correlations:[{source:'sonarr',queueId:1,state:'matched',torrentId:'a'}],
  posterAssociations:[{torrentId:'a',source:'sonarr',mediaId:8}]
 };
 const rows=downloadRows(data,'active');
 assert.deepEqual(rows.map(row=>row.source),['sonarr','rdt']);
 assert.equal(rows[1].linked.length,0);
 assert.equal(rows[1].posterAssociations.length,0);
 assert.equal(downloadSummary(data).partial,true);
 data.qbittorrent={state:'ok',items:[]};
 assert.equal(downloadRows(data,'active').length,1);
 data.rdt={state:'unavailable',items:[]};
 data.qbittorrent.items=[{hash}];
 data.correlations=[];
 assert.deepEqual(downloadRows(data,'active').map(row=>row.source),['sonarr','qbittorrent']);
});
