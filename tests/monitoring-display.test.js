const {test}=require('node:test');
const assert=require('node:assert/strict');
const {libraryIcon,playbackPercent}=require('../src/web/js/dom.js');
test('library categories have safe icons and unknown types fall back',()=>{
 assert.equal(libraryIcon('movies')[1],'films');
 assert.equal(libraryIcon('books')[1],'books');
 assert.equal(libraryIcon('__proto__')[1],'other');
});
test('playback modes display percentages only, without invented zero totals',()=>{
 assert.equal(playbackPercent(9928,19639),'51 %');
 assert.equal(playbackPercent(0,19639),'0 %');
 assert.equal(playbackPercent(0,0),'—');
 assert.equal(playbackPercent(10,5),'—');
});

test('unified monitoring preserves unknown Quven fields and source identity',()=>{
 const {monitoringSession}=require('../src/web/js/dom.js');
 const q=monitoringSession('quven',{title:'Film',durationSeconds:100,positionSeconds:50,isTranscoding:false});
 assert.equal(q.progress,50);
 assert.equal(q.mode,'direct_or_stream');
 assert.equal(q.user,null);
 assert.equal(q.bandwidthKbps,null);
 const p=monitoringSession('plex',{title:'Film',posterId:12,mode:'direct_play',bandwidthKbps:0});
 assert.equal(p.poster,'/api/plex/poster/12');
 assert.equal(p.bandwidthKbps,0);
 assert.equal(p.progress,null);
 assert.notEqual(p.source,q.source);
});

test('unified history keeps native timestamps and unknown completion',()=>{
 const {monitoringHistory}=require('../src/web/js/dom.js');
 assert.equal(monitoringHistory('plex',{viewedAt:123,posterId:7}).time,123000);
 assert.equal(monitoringHistory('plex',{viewedAt:123}).completion,null);
 assert.equal(monitoringHistory('quven',{endedUtc:'invalid'}).time,null);
 assert.equal(monitoringHistory('quven',{watchedToEnd:false}).completion,'Non terminé');
});

test('monitoring graph preserves missing source values',async()=>{
 const {graphValue}=await import('../src/web/js/monitoring.js');
 assert.equal(graphValue({plex:{sessions:0},quven:null},'all','sessions'),null);
 assert.equal(graphValue({plex:{sessions:0},quven:{sessions:2}},'all','sessions'),2);
 assert.equal(graphValue({plex:{sessions:0}},'plex','sessions'),0);
});

test('recent rankings keep provider identities separate',async()=>{
 const {recentRankings,peakHours}=await import('../src/web/js/monitoring.js');
 const r=recentRankings([{source:'plex',items:[{mediaId:'1',title:'A'},{mediaId:'1',title:'A'}]},{source:'quven',items:[{mediaId:'1',title:'A'}]}]);
 assert.deepEqual(r.media.map(x=>x.count),[2,1]);
 assert.equal(peakHours([{time:100,plex:{sessions:0}}],'plex',6,100).filter(x=>x.average===0).length,1);
});

test('history breakdown preserves source and unknown types',async()=>{
 const {historyBreakdown}=await import('../src/web/js/monitoring.js');
 const rows=historyBreakdown([{source:'plex',items:[{type:'movie'},{type:'movie'},{}]},{source:'quven',items:[{kind:'movie'}]}]);
 assert.equal(rows[0].count,2);
 assert.equal(rows.length,3);
});

test('corrupted Plex player label falls back to native product',async()=>{
 const {monitoringSession}=await import('../src/web/js/dom.js');
 assert.equal(monitoringSession('plex',{player:'T?l?viseur',playerProduct:'Plex for LG'}).player,'Plex for LG');
 assert.equal(monitoringSession('plex',{player:'Téléviseur',playerProduct:'Plex for LG'}).player,'Téléviseur');
});

test('compact category rankings preserve provider identity and aggregate known series',async()=>{
 const {mediaKindRankings}=await import('../src/web/js/monitoring.js');
 const rows=mediaKindRankings([
  {source:'plex',items:[
   {mediaId:'1',type:'movie',title:'Movie A'},
   {mediaId:'1',type:'movie',title:'Movie A'},
   {mediaId:'2',type:'episode',title:'Ep 1',series:'Series A'},
   {mediaId:'3',type:'episode',title:'Ep 2',series:'Series A'},
   {mediaId:'4',type:'track',title:'Track A'}]},
  {source:'quven',items:[
   {mediaId:'1',kind:'movie',title:'Movie A'},
   {mediaId:'10',kind:'episode',title:'Ep 10'},
   {mediaId:'11',kind:'unknown',title:'Mystery'}]}
 ]);
 assert.deepEqual(rows.movies.map(x=>x.count),[2,1]);
 assert.equal(rows.shows[0].label,'Series A');
 assert.equal(rows.shows[0].count,2);
 assert.equal(rows.music[0].label,'Track A');
 assert.equal(rows.shows.length,2);
});
test('compact rankings reject missing identities, malformed types and hostile keys',async()=>{
 const {mediaKindRankings}=await import('../src/web/js/monitoring.js');
 const ranked=mediaKindRankings([
  {source:'plex',items:[{type:'movie',title:'No ID'},{mediaId:'0',type:'__proto__',title:'Bad type'},null,{mediaId:'1',type:'movie',title:'Film'}]},
  {source:'quven',items:null}
 ]);
 assert.deepEqual(ranked.movies.map(x=>x.label),['Film']);
 assert.deepEqual(ranked.shows,[]);
 assert.deepEqual(ranked.music,[]);
});

test('rankings keep a later valid poster for the same media identity',async()=>{
 const {recentRankings,mediaKindRankings}=await import('../src/web/js/monitoring.js');
 const events=[{source:'plex',items:[
  {mediaId:'7',type:'movie',title:'Film sans affiche'},
  {mediaId:'7',type:'movie',title:'Film sans affiche',posterId:77}
 ]}];
 assert.equal(recentRankings(events).media[0].poster,'/api/plex/poster/77');
 assert.equal(mediaKindRankings(events).movies[0].poster,'/api/plex/poster/77');
 assert.equal(mediaKindRankings(events).movies[0].count,2);
});

test('monitoring compact rankings keep no data distinct from a zero count',async()=>{
 const {mediaKindRankings}=await import('../src/web/js/monitoring.js');
 const entries=mediaKindRankings([{source:'plex',items:[]},{source:'quven',items:null}]);
 assert.deepEqual(entries.movies,[]);
 assert.deepEqual(entries.shows,[]);
 assert.deepEqual(entries.music,[]);
});

// Regression for desktop Monitoring shrink-to-fit layout after the 0.6.3.4 overflow screenshot.
test('monitoring dashboard uses a single full-width track and confines poster scrolling',()=>{
 const {readFileSync}=require('node:fs');
 const css=readFileSync(require('node:path').join(__dirname,'../src/dashboard.css'),'utf8');
 const rules=css.replace(/\/\*[\s\S]*?\*\//g,'').split('}').map(block=>block.split('{')).filter(parts=>parts.length===2);
 const declarations=selector=>rules.filter(([s])=>s.trim().split(',').some(x=>x.trim()===selector)).flatMap(([,body])=>body.split(';').map(x=>x.trim()));
 assert.ok(declarations('[data-page="monitoring"].dash-content').includes('grid-template-columns:minmax(0,1fr)'));
 assert.ok(declarations('[data-page="monitoring"]>.panel').includes('min-width:0'));
 assert.ok(declarations('#monitoring-recent-list').includes('overflow-x:auto'));
 assert.ok(declarations('#monitoring-recent-list').includes('max-width:100%'));
 assert.ok(declarations('#monitoring-sessions').some(x=>x.startsWith('grid-template-columns:repeat(auto-fill,')));
});


test('Quven 1.5.19 supports authorized identities, exact playback methods and bitrates',async()=>{
 const {monitoringSession,monitoringHistory}=require('../src/web/js/dom.js');
 const modern={title:'Film',kind:'Movie',durationSeconds:100,positionSeconds:50,
  isTranscoding:false,playbackMethod:'DirectStream',bitrateKbps:8000,
  viewer:{id:'viewer-1',name:'Alex'},device:{name:'Salon',platform:'Linux'}};
 const s=monitoringSession('quven',modern);
 assert.equal(s.mode,'direct_stream');
 assert.equal(s.bandwidthKbps,8000);
 assert.equal(s.user,'Alex');
 assert.equal(s.player,'Salon');
 assert.equal(monitoringSession('quven',{...modern,playbackMethod:'FutureMode'}).mode,'unknown');
 const h=monitoringHistory('quven',{...modern,endedUtc:'2026-11-29T10:00:00Z'});
 assert.equal(h.mode,'direct_stream');
 assert.equal(h.bitrateKbps,8000);
 assert.equal(h.user,'Alex');
 const {recentRankings,mediaKindRankings,graphValue}=await import('../src/web/js/monitoring.js');
 const ranked=recentRankings([{source:'quven',items:[{...modern,mediaId:'native',endedUtc:'2026-11-29T10:00:00Z'}]}]);
 assert.equal(ranked.users[0].label,'Alex');
 assert.equal(mediaKindRankings([{source:'quven',items:[{...modern,mediaId:'native',kind:'episode',seriesTitle:'Série'}]}]).shows[0].label,'Série');
 assert.equal(graphValue({plex:{bandwidthKbps:100},quven:{bandwidthKbps:8000}},'all','bandwidthKbps'),8100);
 assert.equal(graphValue({plex:{bandwidthKbps:100},quven:{bandwidthKbps:null}},'all','bandwidthKbps'),null);
});

test('Quven coverage is explicit and parent IDs distinguish same-title series',async()=>{
 const {quvenCoverageLabel,mediaKindRankings}=await import('../src/web/js/monitoring.js');
 assert.match(quvenCoverageLabel({items:[],coverage:{profileCount:2,importedCount:0}}),/2 profils.*0 importées.*inconnu/);
 assert.match(quvenCoverageLabel({items:[]}),/non documentée/);
 const items=['a','b'].map(id=>({kind:'Episode',mediaId:id,series:{seriesId:id,title:'Même titre'}}));
 assert.equal(mediaKindRankings([{source:'quven',items}]).shows.length,2);
});


test('Quven artwork requires canonical IDs and rejects unsafe poster paths',()=>{
 const {seerrArtworkPath,tmdbArtwork}=require('../src/web/js/dom.js');
 assert.equal(seerrArtworkPath('movie',42),'/api/seerr/media/movie/42');
 assert.equal(seerrArtworkPath('show',4242),'/api/seerr/media/tv/4242');
 assert.equal(seerrArtworkPath('movie','42'),null);
 assert.equal(seerrArtworkPath('episode',42),null);
 assert.equal(seerrArtworkPath('movie',0),null);
 assert.equal(tmdbArtwork('/example.jpg'),'https://image.tmdb.org/t/p/w342/example.jpg');
 assert.equal(tmdbArtwork('//attacker.example/poster.jpg'),null);
 assert.equal(tmdbArtwork('/../poster.jpg'),null);
 assert.equal(tmdbArtwork('https://example.com/image.jpg'),null);
});

test('monitoring does not duplicate the dedicated libraries view',()=>{
 const fs=require('node:fs');
 const html=fs.readFileSync('src/dashboard.html','utf8');
 const js=fs.readFileSync('src/web/js/monitoring.js','utf8');
 assert.ok(!html.includes('monitoring-libraries-status'));
 assert.ok(!js.includes('loadLibraries'));
 assert.ok(html.includes('href="#libraries"'));
});

test('recent Plex artwork uses projected album or series poster identity',async()=>{
 const {recentPlexPoster}=await import('../src/web/js/monitoring.js');
 assert.equal(recentPlexPoster({id:'1',posterId:2}),'/api/plex/poster/2');
 assert.equal(recentPlexPoster({id:'1'}),'/api/plex/poster/1');
 assert.equal(recentPlexPoster({id:'1',posterId:'https://invalid'}),null);
});

test('recent media groups only exact cross-server catalogue identities',async()=>{
 const {mergeRecentMedia,plexRecentTmdb}=await import('../src/web/js/monitoring.js');
 const a={type:'movie',tmdbId:42,source:'Plex',date:1},b={...a,source:'Quven',date:2};
 assert.equal(mergeRecentMedia([a,b])[0].source,'Plex + Quven');
 assert.equal(mergeRecentMedia([a,b,{...a}]).length,3);
 assert.equal(mergeRecentMedia([a,{...b,type:'show'}]).length,2);
 assert.equal(mergeRecentMedia([{...a,type:'season'},{...b,type:'season'}]).length,2);
 assert.equal(plexRecentTmdb({externalIds:['tmdb://42']}),42);
 assert.equal(plexRecentTmdb({externalIds:['tmdb://42','tmdb://43']}),null);
});

test('Monitoring recent additions title covers both providers',()=>{
 const html=require('node:fs').readFileSync('src/dashboard.html','utf8');
 assert.ok(html.includes('Ajouts récents unifiés'));
 assert.ok(!html.includes('Ajouts récents · affiches Plex'));
});

test('monitoring musical fallback requires exact Plex album identity',async()=>{
 const {musicArtworkIdentity,lookupMusicArtwork,fillMusicArtwork}=await import('../src/web/js/music-artwork.js');
 assert.deepEqual(musicArtworkIdentity({type:'track',artist:'Artist',album:'Album'}),{artist:'Artist',album:'Album'});
 assert.equal(musicArtworkIdentity({type:'movie',artist:'Artist',album:'Album'}),null);
 assert.equal(musicArtworkIdentity({type:'track',artist:'Artist'}),null);
 const image='https://cdn-images.dzcdn.net/images/cover/abc/1000x1000.jpg';
 assert.equal(await lookupMusicArtwork({type:'track',artist:'Artist',album:'Album'},async path=>{
  assert.match(path,/^\/api\/deezer\/album-artwork\?/);
  return {matched:true,source:'deezer',imageUrl:image};
 }),image);
 assert.equal(await lookupMusicArtwork({type:'track',artist:'Artist',album:'Album'},async()=>({matched:false,imageUrl:'bad'})),null);
 const items=[{type:'track',artist:'Artist',album:'Album'},{type:'track',artist:'Artist',album:'Album'},
  {type:'track',artist:'Artist',album:'Other',posterId:33}];
 let calls=0;
 await fillMusicArtwork(items,async()=>{calls++;return {matched:true,source:'deezer',imageUrl:image};});
 assert.equal(calls,1);
 assert.equal(items[0].posterUrl,image);
 assert.equal(items[1].posterUrl,image);
 assert.equal(items[2].posterUrl,undefined);
});
test('lazy music cover fallback rotates a single-entry cache',async()=>{
 const {createMusicArtworkLoader}=await import('../src/web/js/music-artwork.js');
 let calls=0;
 const loader=createMusicArtworkLoader(async()=>{calls++;return {matched:true,source:'deezer',imageUrl:'https://cdn-images.dzcdn.net/images/cover/abc/1000x1000.jpg'};},1);
 const album={type:'track',artist:'Artist',album:'Album'};
 assert.equal(calls,0);
 assert.ok(await loader(album));
 assert.ok(await loader({...album}));
 assert.equal(calls,1);
 assert.ok(await loader({...album,album:'Different'}));
 loader.clear();
 assert.ok(await loader({...album,album:'Different'}));
 assert.equal(calls,3);
});

test('Plex history defers the exact Deezer album lookup until poster fallback is invoked',async()=>{
 const {plexHistoryFallback}=await import('../src/web/js/plex-history-artwork.js');
 const {createMusicArtworkLoader}=await import('../src/web/js/music-artwork.js');
 let calls=0;
 const image='https://cdn-images.dzcdn.net/images/cover/abc/1000x1000.jpg';
 const loader=createMusicArtworkLoader(async()=>{
  calls++;
  return {matched:true,source:'deezer',imageUrl:image};
 });
 const fallback=plexHistoryFallback({type:'track',artist:'Eminem',album:'8 Mile'},loader);
 assert.equal(calls,0);
 assert.equal(await fallback(),image);
 assert.equal(calls,1);
 assert.equal(await fallback(),image);
 assert.equal(calls,1);
});

test('monitoring creates poster elements only for visible archive rows',()=>{
 const fs=require('node:fs');
 const code=fs.readFileSync('src/web/js/monitoring.js','utf8');
 assert.ok(code.includes('historyRows=items.slice(0,100);'));
 assert.ok(code.includes('historyRows,historyExpanded,x=>historyRow('));
 assert.ok(!code.includes('historyRows=items.slice(0,100).map('));
 assert.ok(!code.includes('const plexItems=results.find('));
});

test('music artwork negative cache expires and settled entries rotate',async()=>{
 const {createMusicArtworkLoader}=await import('../src/web/js/music-artwork.js');
 let now=0,calls=0;
 const image='https://cdn-images.dzcdn.net/images/cover/abc/1000x1000.jpg';
 const loader=createMusicArtworkLoader(async()=>({matched:++calls>1,source:'deezer',imageUrl:image}),2,()=>now);
 const item=album=>({type:'track',artist:'Artist',album});
 assert.equal(await loader(item('A')),null);
 assert.equal(await loader(item('A')),null);
 assert.equal(calls,1);
 now=60001;
 assert.equal(await loader(item('A')),image);
 await loader(item('B'));
 assert.equal(await loader(item('C')),image);
 assert.equal(calls,4);
});
test('music artwork requests limit concurrent lookups',async()=>{
 const {createMusicArtworkLoader}=await import('../src/web/js/music-artwork.js');
 const pending=[];
 const loader=createMusicArtworkLoader(()=>new Promise(resolve=>pending.push(resolve)));
 const tasks=Array.from({length:5},(_,i)=>loader({type:'track',artist:'Artist',album:String(i)}));
 assert.equal(pending.length,3);
 pending.splice(0).forEach(resolve=>resolve(null));
 await new Promise(resolve=>setImmediate(resolve));
 assert.equal(pending.length,2);
 pending.splice(0).forEach(resolve=>resolve(null));
 await Promise.all(tasks);
});
test('Plex playback and rankings preserve album identity for lazy artwork',async()=>{
 const {monitoringSession}=await import('../src/web/js/dom.js');
 const {recentRankings,mediaKindRankings}=await import('../src/web/js/monitoring.js');
 const item={type:'track',mediaId:'1',artist:'Artist',album:'Album',title:'Song'};
 const expected={type:'track',artist:'Artist',album:'Album'};
 assert.deepEqual(monitoringSession('plex',item).musicArtwork,expected);
 const events=[{source:'plex',items:[item]}];
 assert.deepEqual(recentRankings(events).media[0].musicArtwork,expected);
 assert.deepEqual(mediaKindRankings(events).music[0].musicArtwork,expected);
});

test('artwork cache clear discards stale in-flight results and preserves new generation',async()=>{
 const {createMusicArtworkLoader}=await import('../src/web/js/music-artwork.js');
 const pending=[];
 const loader=createMusicArtworkLoader(()=>new Promise(resolve=>pending.push(resolve)));
 const sample={type:'track',artist:'Artist',album:'Album'};
 const old=loader(sample);
 assert.equal(pending.length,1);
 loader.clear();
 const fresh=loader(sample);
 assert.equal(pending.length,2);
 const url='https://cdn-images.dzcdn.net/images/cover/test/1000x1000.jpg';
 pending[0]({matched:true,source:'deezer',imageUrl:url});
 assert.equal(await old,null);
 assert.equal(loader.diagnostics().matched,0);
 pending[1]({matched:true,source:'deezer',imageUrl:url});
 assert.equal(await fresh,url);
 assert.equal(await loader(sample),url);
 assert.equal(loader.diagnostics().matched,1);
});

test('artwork cache reset resolves queued jobs and isolates late completions',async()=>{
 const {createMusicArtworkLoader}=await import('../src/web/js/music-artwork.js');
 const pending=[];
 const loader=createMusicArtworkLoader(()=>new Promise(resolve=>pending.push(resolve)));
 const tasks=Array.from({length:5},(_,i)=>loader({type:'track',artist:'Artist',album:String(i)}));
 assert.equal(pending.length,3);
 loader.clear();
 assert.equal(loader.diagnostics().queuedLookups,0);
 pending.splice(0).forEach(resolve=>resolve(null));
 await Promise.all(tasks);
 assert.equal(loader.diagnostics().matched,0);
 assert.equal(loader.diagnostics().missing,0);
});

test('monitoring omits identified-user ranking UI but retains source data',()=>{
 const html=require('node:fs').readFileSync('src/dashboard.html','utf8');
 assert.ok(!html.includes('id="monitoring-ranking-users"'));
 assert.ok(!html.includes('Utilisateurs identifiés (Plex / Quven)'));
 assert.ok(html.includes('id="monitoring-ranking-media"'));
});

test('Deezer fallback diagnostics distinguish ambiguous, missing and HTTP errors',async()=>{
 const {createMusicArtworkLoader}=await import('../src/web/js/music-artwork.js');
 const item={type:'album',artist:'Artist',album:'Album'};
 const ambiguous=createMusicArtworkLoader(async()=>({matched:false,source:'deezer',matchReason:'conflicting_covers'}));
 assert.equal(await ambiguous(item),null);
 assert.equal(ambiguous.diagnostics().ambiguous,1);
 const absent=createMusicArtworkLoader(async()=>({matched:false,source:'deezer',matchReason:'no_exact_match'}));
 assert.equal(await absent(item),null);
 assert.equal(absent.diagnostics().noExactMatch,1);
 assert.equal(absent.diagnostics().requestErrors,0);
 const failed=createMusicArtworkLoader(async()=>{throw Error('HTTP 503');});
 assert.equal(await failed(item),null);
 assert.equal(failed.diagnostics().requestErrors,1);
 assert.equal(failed.diagnostics().missing,1);
 assert.equal(failed.diagnostics().ambiguous,0);
});
