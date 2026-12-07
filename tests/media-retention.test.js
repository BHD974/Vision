const {test}=require('node:test');
const assert=require('node:assert/strict');
const fs=require('node:fs');
const {plexWatchStatus,matchSonarr,declaredSeriesSize,filterAudit,historyEvidence,matchRadarr,knownStorage,inactiveEvidence,seriesProgress,globalWatchEvidence}=require('../src/web/js/media-retention.js');

test('only explicit zero-view counter is unviewed in Plex',()=>{
 assert.equal(plexWatchStatus(0),'zero_declared');
 assert.equal(plexWatchStatus(null),'unknown');
 assert.equal(plexWatchStatus(undefined),'unknown');
 assert.equal(plexWatchStatus(-1),'unknown');
 assert.equal(plexWatchStatus(1),'observed');
});
test('Sonarr association requires one stable TVDB or TMDB GUID match',()=>{
 const source={externalIds:['tvdb://23','imdb://tt1']};
 const one=[{id:7,tvdbId:23,title:'Different title'}];
 assert.equal(matchSonarr(source,one).id,7);
 assert.equal(matchSonarr({externalIds:[]},one),null);
 assert.equal(matchSonarr(source,[...one,{id:8,tvdbId:23}]),null);
});
test('incomplete Sonarr season bytes never become reclaimable size',()=>{
 assert.equal(declaredSeriesSize({seasons:[{seasonNumber:1,statistics:{sizeOnDisk:150}},{seasonNumber:2,statistics:{}}]}),null);
 assert.equal(declaredSeriesSize({seasons:[{seasonNumber:1,statistics:{sizeOnDisk:100}},{seasonNumber:2,statistics:{sizeOnDisk:200}}]}),300);
});
test('filters do not misclassify unknown size or counters',()=>{
 const items=[{title:'A',watchStatus:'unknown',size:null,addedAt:null},
  {title:'B',watchStatus:'zero_declared',size:120e9,addedAt:100}];
 assert.deepEqual(filterAudit(items,{status:'zero_declared'}).map(x=>x.title),['B']);
 assert.deepEqual(filterAudit(items,{size:100}).map(x=>x.title),['B']);
});
test('retention cards and protected module route are in dashboard',()=>{
 const html=fs.readFileSync('src/dashboard.html','utf8');
 const rust=fs.readFileSync('src/app.rs','utf8');
 assert.match(html,/id="doctor-audit-series"/);
 assert.match(html,/id="doctor-audit-libraries"/);
 assert.match(html,/id="doctor-audit-next"/);
 assert.match(rust,/\/web\/js\/media-retention\.js/);
});

test('Plex history uses native IDs and media type, not title similarity',()=>{
 const entries=[{type:'episode',posterId:42,viewedAt:100},{type:'episode',posterId:42,viewedAt:200},{type:'movie',mediaId:'42',viewedAt:300}];
 assert.deepEqual(historyEvidence(entries,'42','show'),{count:2,last:200});
 assert.deepEqual(historyEvidence(entries,'42','movie'),{count:1,last:300});
 assert.deepEqual(historyEvidence(entries,'43','show'),{count:0,last:null});
});

test('storage deduplicates native Arr identities and rejects conflicting sizes',()=>{
 assert.deepEqual(knownStorage([{storageKey:'show:1',size:10},{storageKey:'show:1',size:10},{storageKey:'movie:1',size:20},{size:99}]),{bytes:30,count:2});
 assert.deepEqual(knownStorage([{storageKey:'show:1',size:10},{storageKey:'show:1',size:20}]),{bytes:0,count:0});
});
test('Radarr association requires a unique external ID and existing file',()=>{
 const movie={id:1,tmdbId:42,hasFile:true,size:100};
 assert.equal(matchRadarr({externalIds:['tmdb://42']},[movie]),movie);
 assert.equal(matchRadarr({externalIds:['tmdb://42']},[movie,{...movie,id:2}]),null);
});
test('inactivity is positive dated evidence, never inferred from missing history',()=>{
 assert.equal(inactiveEvidence({lastViewed:null},6,20000000),false);
 assert.equal(inactiveEvidence({lastViewed:1},6,20000000),true);
});

test('series progress requires explicit coherent episode counters',()=>{
 assert.equal(seriesProgress(10,3),'partial');
 assert.equal(seriesProgress(10,10),'complete');
 assert.equal(seriesProgress(10,null),'unknown');
 assert.equal(seriesProgress(10,11),'unknown');
});

test('series zero filter uses episode progress and excludes positive history',()=>{
 const rows=[{type:'show',title:'A',progress:'zero_declared',watchStatus:'unknown'},{type:'show',title:'B',progress:'unknown',watchStatus:'zero_declared'},{type:'show',title:'C',progress:'zero_declared',watchStatus:'observed'}];
 assert.deepEqual(filterAudit(rows,{status:'zero_declared'}).map(x=>x.title),['A']);
});

test('global viewing is unknown without positive evidence even with zero Plex counters',()=>{
 const item={id:'42',type:'show',watchStatus:'zero_declared',progress:'zero_declared'};
 assert.equal(globalWatchEvidence(item,[]),'unknown');
 assert.equal(globalWatchEvidence({...item,progress:'partial'},[]),'observed');
 assert.equal(globalWatchEvidence(item,[{type:'episode',posterId:42,viewedAt:100}]),'observed');
 assert.equal(globalWatchEvidence(item,[{type:'movie',mediaId:42,viewedAt:100}]),'unknown');
});
test('duplicate season identifiers invalidate declared storage',()=>{
 const season={seasonNumber:1,statistics:{sizeOnDisk:100}};
 assert.equal(declaredSeriesSize({seasons:[season,season]}),null);
});

test('conflicting external identifiers prevent false Radarr and Sonarr associations',()=>{
 const movie={id:1,tmdbId:42,imdbId:'tt123',hasFile:true};
 assert.equal(matchRadarr({externalIds:['tmdb://42','imdb://tt999']},[movie]),null);
 assert.equal(matchRadarr({externalIds:['tmdb://42','tmdb://43']},[movie]),null);
 assert.equal(matchRadarr({externalIds:['tmdb://42','imdb://tt123']},[movie]),movie);
 const show={id:2,tvdbId:42,tmdbId:43};
 assert.equal(matchSonarr({externalIds:['tvdb://42','tmdb://44']},[show]),null);
 assert.equal(matchSonarr({externalIds:['tvdb://42','tmdb://43']},[show]),show);
});

test('invalid and future playback dates do not establish inactivity',()=>{
 assert.equal(inactiveEvidence({lastViewed:20000001},6,20000000),false);
 assert.equal(inactiveEvidence({lastViewed:-1},6,20000000),false);
});

test('age filters reject missing, zero and future addition dates',()=>{
 const rows=[{title:'missing'},{title:'zero',addedAt:0},{title:'future',addedAt:Math.floor(Date.now()/1000)+100},{title:'old',addedAt:100}];
 assert.deepEqual(filterAudit(rows,{age:3}).map(x=>x.title),['old']);
});
