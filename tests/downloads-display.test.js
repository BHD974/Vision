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
