const {test}=require('node:test');
const assert=require('node:assert/strict');
const {validQuvenPage,quvenPlaybackEvidence,quvenRows}=require('../src/web/js/quven-retention.js');
const id='12345678-1234-1234-1234-123456789abc';
const series='aabbccdd-1234-1234-1234-123456789abc';
const source={mediaId:id,kind:'Movie',title:'Film',fileCount:1,
 sizeBytes:1000,addedUtc:'2026-04-11T08:23:51Z',tmdbId:42};
const page={items:[source],page:1,pageSize:100,totalCount:1};

test('Quven inventory is bounded and validates native identity, type and offset',()=>{
 assert.equal(validQuvenPage(page,1,'movie'),true);
 assert.equal(validQuvenPage({...page,page:2},2,'movie'),false);
 assert.equal(validQuvenPage(page,1,'show'),false);
 assert.equal(validQuvenPage({...page,items:[{...source,mediaId:'../secret'}]},1,'movie'),false);
 assert.equal(validQuvenPage({...page,items:Array(101).fill(source)},1,'movie'),false);
});

test('Quven history proves a play only with native item or parent series identity',()=>{
 const history={items:[{kind:'Movie',mediaId:id,endedUtc:'2026-04-12T10:00:00Z'},
  {kind:'Episode',mediaId:'different',series:{seriesId:series},endedUtc:'2026-04-12T11:00:00Z'}]};
 assert.equal(quvenPlaybackEvidence(source,'movie',history).watched,true);
 assert.equal(quvenPlaybackEvidence({mediaId:series},'show',history).watched,true);
 assert.equal(quvenPlaybackEvidence({mediaId:id},'show',history).watched,false);
 assert.equal(quvenPlaybackEvidence(source,'movie',{items:[]}).watched,false);
});

test('Missing Quven history and sizes remain unknown; no paths or keys are copied',()=>{
 const data={...page,items:[{...source,sizeBytes:null,addedUtc:null,
  filePath:'/mnt/example-media',apiKey:'private'}]};
 const [item]=quvenRows(data,'movie','Films',{items:[]});
 assert.equal(item.size,null);
 assert.equal(item.addedAt,null);
 assert.equal(item.watchStatus,'unknown');
 assert.equal(item.storageKey,'quven:'+id);
 assert.equal(item.tmdbId,42);
 assert.equal(item.filePath,undefined);
 assert.ok(!JSON.stringify(item).includes('private'));
 assert.ok(!JSON.stringify(item).includes('/mnt/example-media'));
});

test('Quven observations never merge unrelated titles or fabricate completed series',()=>{
 const data={items:[{...source,mediaId:series,kind:'Show',sizeBytes:5000}],page:1,pageSize:100,totalCount:1};
 const rows=quvenRows(data,'show','Séries',{items:[]});
 assert.equal(rows[0].progress,'unknown');
 assert.equal(rows[0].watchStatus,'unknown');
 assert.equal(rows[0].origin,'quven');
 assert.equal(rows[0].size,5000);
});

test('Cross-server evidence rejects conflicting IDs and ambiguous native matches',()=>{
 const {crossQuvenEvidence}=require('../src/web/js/quven-retention.js');
 const event={kind:'Movie',mediaId:id,tmdbId:42,imdbId:'tt123',endedUtc:'2026-04-12T10:00:00Z'};
 assert.equal(crossQuvenEvidence(['tmdb://42'],'movie',{items:[event]}).watched,true);
 assert.equal(crossQuvenEvidence(['tmdb://42','imdb://tt999'],'movie',{items:[event]}).watched,false);
 assert.equal(crossQuvenEvidence(['tmdb://42'],'movie',{items:[event,{...event,mediaId:series}]}).watched,false);
 assert.equal(crossQuvenEvidence(['tmdb://42'],'show',{items:[event]}).watched,false);
 assert.equal(crossQuvenEvidence(['tmdb://42'],'show',{items:[{kind:'Episode',series:{seriesId:series,tmdbId:42}}]}).watched,true);
});

test('Quven history extends bounded offsets without inventing event identity',()=>{
 const {quvenHistoryNext,extendQuvenHistory}=require('../src/web/js/quven-retention.js');
 const first={offset:0,limit:50,totalCount:51,items:Array(50).fill({mediaId:id})};
 const last={offset:50,limit:50,totalCount:51,items:[{mediaId:id}]};
 assert.equal(quvenHistoryNext(first),50);
 const merged=extendQuvenHistory(first,last);
 assert.equal(merged.items.length,51);
 assert.equal(quvenHistoryNext(merged),null);
 assert.throws(()=>extendQuvenHistory(first,{...last,offset:100}));
});

test('Catalogue consolidation is reciprocal and does not add Quven bytes',()=>{
 const {consolidateCatalogue}=require('../src/web/js/quven-retention.js');
 const p={id:'1',type:'movie',externalIds:['tmdb://42'],sourceTitle:'Plex',size:100,watchStatus:'unknown'};
 const q={id,origin:'quven',type:'movie',tmdbId:42,sourceTitle:'Quven',size:200,watchStatus:'observed'};
 const merged=consolidateCatalogue([p,q]);
 assert.equal(merged.length,1);assert.equal(merged[0].size,100);assert.equal(merged[0].watchStatus,'observed');
 assert.equal(consolidateCatalogue([p,{...p,id:'2'},q]).length,3);
 assert.equal(consolidateCatalogue([p,{...q,type:'show'}]).length,2);
});

test('Contradictory history for the same native identity vetoes positive cross evidence',()=>{
 const {crossQuvenEvidence}=require('../src/web/js/quven-retention.js');
 const items=[{kind:'Movie',mediaId:id,tmdbId:42},{kind:'Movie',mediaId:id,tmdbId:43}];
 assert.equal(crossQuvenEvidence(['tmdb://42'],'movie',{items}).watched,false);
 assert.equal(crossQuvenEvidence(['tmdb://42'],'movie',{items:items.slice(0,1)}).watched,true);
});
