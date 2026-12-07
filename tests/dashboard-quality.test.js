// Node's built-in test runner; no extra dependency.
const {test}=require('node:test');
const assert=require('node:assert/strict');
const quality=require('../src/web/js/quality.js');
const sonarr=require('../src/web/js/sonarr-analysis.js');
function assess(movie,groups){return quality.qualityAssessment(movie,groups,true);}
const movie={hasFile:true,quality:'WEB-DL 1080p',relativePath:'Film.1080p.HDR10.x265.mkv',videoDynamicRange:'HDR10',videoCodec:'HEVC',edition:null};
test('higher target resolution is a confirmed mismatch',()=>{
  const r=assess(movie,[['2160p','4K','UHD']]);
  assert.equal(r.status,'upgrade');
  assert.equal(r.missing.length,1);
});
test('4K synonyms match 2160p file quality',()=>{
  const r=assess({...movie,quality:'Bluray-2160p',relativePath:'Film.2160p.mkv'},[['4K']]);
  assert.equal(r.status,'satisfied');
});
test('HEVC is equivalent to x265 and H265',()=>{
  assert.equal(assess(movie,[['h265']]).status,'satisfied');
  assert.equal(assess(movie,[['x265']]).status,'satisfied');
});
test('H264 aliases include x264 and AVC',()=>{
  assert.equal(assess({...movie,videoCodec:'AVC',relativePath:'Film.mkv'},[['x264']]).status,'satisfied');
});
test('HDR10+ is distinct from HDR10',()=>{
  const r=assess(movie,[['HDR10+']]);
  assert.equal(r.status,'upgrade');
});
test('Dolby Vision aliases are equivalent',()=>{
  const r=assess({...movie,videoDynamicRange:'Dolby Vision'},[['DV','DoVi']]);
  assert.equal(r.status,'satisfied');
});
test('unknown edition is not falsely flagged as upgrade',()=>{
  const r=assess(movie,[['IMAX']]);
  assert.equal(r.status,'unknown');
  assert.equal(r.unknown.length,1);
});
test('IMAX can be recognized in the edition metadata',()=>{
  assert.equal(assess({...movie,edition:'IMAX'},[['IMAX']]).status,'satisfied');
});
test('custom Unicode terms are supported',()=>{
  const r=assess({...movie,relativePath:'映画.ドラゴンボール.mkv'},[['ドラゴンボール']]);
  assert.equal(r.status,'satisfied');
});
test('missing technical codec information stays uncertain',()=>{
  const r=assess({...movie,videoCodec:null,relativePath:'Film.mkv'},[['AV1']]);
  assert.equal(r.status,'unknown');
});
test('films without files are not assessed as upgrades',()=>{
  const r=assess({...movie,hasFile:false},[['2160p']]);
  assert.equal(r.status,'unconfigured');
});

function scoreRelease(release,groups){const context={release,groups,result:null};context.result=quality.releaseVisionScore(release,groups);return JSON.parse(JSON.stringify(context.result));}
test('Vision Score counts OR groups once and reports unverified criteria',()=>{
 const r=scoreRelease({title:'Film.2160p.DV.HEVC.MULTi'},[['4K','2160p'],['DV'],['AV1'],['MULTi']]);
 assert.equal(r.score,75);assert.equal(r.unknown,1);assert.equal(r.maximum,100);
});
test('Vision Score is null without objectives',()=>assert.equal(scoreRelease({title:'Film'},[]),null));
test('Vision Score reaches 100 with all groups matched',()=>assert.equal(scoreRelease({title:'Film.2160p.AV1'},[['4K'],['AV1']]).score,100));
test('current file score separates known mismatch from unknown',()=>{const r=assess(movie,[['1080p'],['AV1'],['IMAX']]);assert.equal(r.vision.score,33);assert.equal(r.vision.maximum,67);});

function combine(global,override){const context={global,override,result:null};context.result=quality.combineMovieGroups(global,override);return JSON.parse(JSON.stringify(context.result));}
test('inheritance follows global objectives',()=>assert.deepEqual(combine([['AV1']],undefined),[['AV1']]));
test('additive objectives follow changes and avoid identical groups',()=>assert.deepEqual(combine([['AV1'],['4K','2160p']],{additive:true,groups:[['2160p','4k'],['IMAX']]}),[['AV1'],['4K','2160p'],['IMAX']]));
test('replacement does not depend on global objectives',()=>assert.deepEqual(combine(null,{groups:[['IMAX']]}),[['IMAX']]));
test('additive mode requires loaded global objectives',()=>assert.equal(combine(null,{additive:true,groups:[['IMAX']]}),null));

test('metadata overrides misleading filename codec',()=>assert.equal(assess({...movie,relativePath:'Film.AV1.mkv'},[['AV1']]).status,'upgrade'));
test('metadata overrides misleading filename resolution',()=>assert.equal(assess({...movie,relativePath:'Film.2160p.mkv'},[['2160p']]).status,'upgrade'));
test('unknown codec is not a confirmed mismatch',()=>assert.equal(assess({...movie,videoCodec:'unknown',relativePath:'Film.mkv'},[['AV1']]).status,'unknown'));
test('folder name does not establish IMAX edition',()=>assert.equal(assess({...movie,relativePath:'IMAX/Film.mkv'},[['IMAX']]).status,'unknown'));
test('composite Dolby Vision metadata is recognized',()=>assert.equal(assess({...movie,videoDynamicRange:'DolbyVisionHDR10'},[['DV'],['HDR10']]).status,'satisfied'));

function compare(movie,release,current,candidate){const context={movie,release,current,candidate,result:null};context.result=quality.compareVisionRelease(movie,release,current,candidate);return JSON.parse(JSON.stringify(context.result));}
test('comparison reports score gain and storage savings',()=>assert.deepEqual(compare({hasFile:true,size:100},{size:60},{score:50},{score:75}),{delta:25,bytes:-40,percent:-40}));
test('comparison does not invent missing file size or score',()=>assert.deepEqual(compare({hasFile:false},{size:60},null,{score:75}),{delta:null,bytes:null,percent:null}));
test('release score exposes recognized and unverified objectives',()=>{const r=scoreRelease({title:'Film.AV1'},[['AV1'],['IMAX']]);assert.deepEqual(r.recognized,['AV1']);assert.deepEqual(r.unverified,['IMAX']);});

function recommend(release,current,candidate,comparison,eligible=true){const context={release,current,candidate,comparison,eligible,result:null};context.result=quality.visionRecommendation(release,current,candidate,comparison,eligible);return context.result;}
const before={score:50,maximum:50,recognized:['AV1']},after={score:100,recognized:['AV1','IMAX']};
test('Vision recommends combined improvement and savings',()=>assert.equal(recommend({rejected:false},before,after,{delta:50,bytes:-10}),'Conformité et économie de stockage'));
test('Vision never recommends rejected or unavailable releases',()=>{assert.equal(recommend({rejected:true},before,after,{delta:50,bytes:-10}),null);assert.equal(recommend({rejected:false},before,after,{delta:50,bytes:-10},false),null);});
test('Vision avoids sacrificing recognized objectives',()=>assert.equal(recommend({rejected:false},before,{score:50,recognized:['IMAX']},{delta:0,bytes:-10}),null));
test('Vision recommends comparable conformity with smaller size',()=>assert.equal(recommend({rejected:false},before,before,{delta:0,bytes:-10}),'Économie de stockage à conformité comparable'));
test('Vision avoids claiming improvement within current uncertainty',()=>assert.equal(recommend({rejected:false},{...before,maximum:100},after,{delta:50,bytes:10}),null));

test('library replacement then film complement respects precedence',()=>assert.deepEqual(combine(combine([['1080p'],['AV1']],{groups:[['2160p'],['DV']]}),{additive:true,groups:[['IMAX']]}),[['2160p'],['DV'],['IMAX']]));
test('film replacement overrides inherited library objectives',()=>assert.deepEqual(combine(combine([['AV1']],{additive:true,groups:[['DV']]}),{groups:[['1080p']]}),[['1080p']]));
test('global changes propagate through both additive layers',()=>assert.deepEqual(combine(combine([['HEVC']],{additive:true,groups:[['DV']]}),{additive:true,groups:[['IMAX']]}),[['HEVC'],['DV'],['IMAX']]));


function inventorySummary(data){
 const context={data,result:null};
 context.result=sonarr.sonarrInventory(data,Date.parse("2026-01-01T00:00:00Z")).summary(data.episodes);
 return JSON.parse(JSON.stringify(context.result));
}
test('Sonarr shared file counts once for two episodes',()=>{
 const s=inventorySummary({episodeFilesAvailable:true,episodeFiles:[{id:7,size:1024}],episodes:[{hasFile:true,episodeFileId:7},{hasFile:true,episodeFileId:7}]});
 assert.equal(s.present,2);assert.equal(s.fileCount,1);assert.equal(s.bytes,1024);assert.equal(s.partial,false);
});
test('Sonarr missing counts exclude future and unmonitored episodes',()=>{
 const s=inventorySummary({episodeFilesAvailable:true,episodeFiles:[],episodes:[{hasFile:false,monitored:true,airDateUtc:'2025-01-01T00:00:00Z'},{hasFile:false,monitored:true,airDateUtc:'2027-01-01T00:00:00Z'},{hasFile:false,monitored:false},{hasFile:false,monitored:true}]});
 assert.equal(s.missing,1);assert.equal(s.future,1);assert.equal(s.unmonitored,1);assert.equal(s.unknown,1);
});
test('Sonarr unavailable inventory is not zero storage',()=>{
 const s=inventorySummary({episodeFilesAvailable:false,episodes:[{hasFile:true,episodeFileId:7}]});
 assert.equal(s.present,1);assert.equal(s.fileCount,null);assert.equal(s.bytes,null);assert.equal(s.partial,true);
});
test('Sonarr unresolved file and unknown size mark partial totals',()=>{
 const s=inventorySummary({episodeFilesAvailable:true,episodeFiles:[{id:7,size:null}],episodes:[{hasFile:true,episodeFileId:7},{hasFile:true,episodeFileId:8}]});
 assert.equal(s.fileCount,1);assert.equal(s.partial,true);
});


function sonarrGroups(settings,series,season=null,episode=null){
 const context={settings,series,season,episode,result:null};
 context.result=sonarr.effectiveSonarrGroups(settings,series,season,episode);
 return JSON.parse(JSON.stringify(context.result));
}
test('Sonarr objectives inherit and combine all five scopes',()=>{
 const settings={groups:[['1080p']],profiles:{'library:/anime':{additive:true,groups:[['AV1']]},'series:1':{additive:true,groups:[['MULTi']]},'season:1:0':{additive:true,groups:[['HDR']]},'episode:1:9':{additive:true,groups:[['AV1'],['VF']]}}};
 assert.deepEqual(sonarrGroups(settings,{id:1,rootFolderPath:'/anime'},0,9),[['1080p'],['AV1'],['MULTi'],['HDR'],['VF']]);
});
test('Sonarr season replacement overrides parents and propagates to episode',()=>{
 const settings={groups:[['1080p']],profiles:{'season:1:2':{additive:false,groups:[['2160p']]}}};
 assert.deepEqual(sonarrGroups(settings,{id:1},2,9),[['2160p']]);
 assert.deepEqual(sonarrGroups(settings,{id:2},2,9),[['1080p']]);
});
test('Sonarr unknown library remains uncertain unless replaced',()=>{
 const settings={groups:[['1080p']],profiles:{'library:/anime':{additive:true,groups:[['AV1']]},'series:2':{additive:false,groups:[['2160p']]}}};
 assert.equal(sonarrGroups(settings,{id:1}),null);
 assert.deepEqual(sonarrGroups(settings,{id:2}),[['2160p']]);
});
test('Sonarr global changes propagate to inherited episodes',()=>{
 const settings={groups:[['1080p']],profiles:{'episode:1:9':{additive:true,groups:[['VF']]}}};
 assert.deepEqual(sonarrGroups(settings,{id:1},1,9),[['1080p'],['VF']]);
 settings.groups=[['2160p']];
 assert.deepEqual(sonarrGroups(settings,{id:1},1,9),[['2160p'],['VF']]);
});


function episodeScore(ep,file,groups){
 const context={ep,file,groups,result:null};
 context.result=sonarr.sonarrEpisodeAssessment(ep,file,groups);
 return JSON.parse(JSON.stringify(context.result));
}
test('Sonarr French language does not prove VFF or VFQ',()=>{
 const a=episodeScore({hasFile:true},{languages:[{name:'French'}],mediaInfo:{audioCodec:'AC3',resolution:'1920x1080',videoCodec:'AV1'}},[['French'],['VFF'],['AC3'],['1080p'],['AV1']]);
 assert.equal(a.vision.score,80);assert.equal(a.vision.maximum,100);assert.deepEqual(a.unknown,['VFF']);
});
test('Sonarr absent file has no quality score',()=>assert.equal(episodeScore({hasFile:false},null,[['AV1']]).vision,null));
test('Sonarr missing metadata yields uncertainty rather than mismatch',()=>{
 const a=episodeScore({hasFile:true},null,[['AV1']]);assert.equal(a.vision.score,0);assert.equal(a.vision.maximum,100);
});
test('Sonarr mixed OR group stays uncertain when language cannot be confirmed',()=>{
 const a=episodeScore({hasFile:true},{mediaInfo:{videoCodec:'HEVC'}},[['AV1','VFF']]);assert.equal(a.status,'unknown');
});
test('Sonarr aggregate excludes absent episodes and weights criteria',()=>{
 const context={result:null};
 context.result=sonarr.sonarrQualitySummary([{id:1,seasonNumber:1,hasFile:true,episodeFileId:7},{id:2,seasonNumber:1,hasFile:true,episodeFileId:8},{id:3,seasonNumber:1,hasFile:false}],{files:new Map([[7,{mediaInfo:{videoCodec:"AV1"}}],[8,{mediaInfo:{videoCodec:"HEVC",resolution:"1920x1080"}}]])},{groups:[["AV1"]],profiles:{"episode:1:2":{additive:true,groups:[["1080p"]]}}},{id:1});
 assert.equal(context.result.score,67);assert.equal(context.result.scored,2);assert.equal(context.result.total,3);
});


function missingRecommendation(ep,release,v){
 const context={ep,release,v,result:null};
 context.result=sonarr.sonarrReleaseRecommendation(ep,release,v);
 return context.result;
}
test('Sonarr missing episode recommendations require aired monitored episode and full estimated match',()=>{
 const ep={hasFile:false,monitored:true,airDateUtc:'2020-01-01T00:00:00Z'};
 const release={grabAvailable:true,rejected:false,guid:'test',indexerId:1,protocol:'torrent',seeders:2};
 const v={shared:false,candidate:{total:2,matched:2}};
 assert.ok(missingRecommendation(ep,release,v));
 for(const change of [{monitored:false},{airDateUtc:'2999-01-01T00:00:00Z'},{airDateUtc:null},{hasFile:null}])assert.equal(missingRecommendation({...ep,...change},release,v),null);
 for(const change of [{rejected:true},{seeders:0},{grabAvailable:false},{rejections:['rejected']}])assert.equal(missingRecommendation(ep,{...release,...change},v),null);
 assert.equal(missingRecommendation(ep,release,{...v,candidate:{total:2,matched:1}}),null);
});


function compareEpisode(ep,file,groups,release,shared){
 const context={ep,file,groups,release,shared,result:null};
 context.result=sonarr.sonarrReleaseComparison(ep,file,groups,release,shared);
 return context.result;
}
test('Sonarr shared episode file never produces storage savings',()=>{
 const v=compareEpisode({hasFile:true},{size:2000,mediaInfo:{videoCodec:'AV1'}},[['AV1']],{title:'Episode AV1',size:1000},true);
 assert.equal(v.comparison.bytes,null);assert.equal(v.comparison.percent,null);
});
test('Sonarr single episode comparison estimates storage delta',()=>{
 const v=compareEpisode({hasFile:true},{size:2000,mediaInfo:{videoCodec:'AV1'}},[['AV1']],{title:'Episode AV1',size:1000},false);
 assert.equal(v.comparison.bytes,-1000);assert.equal(v.comparison.percent,-50);
});
test('Sonarr comparison without configured objectives has no score',()=>{
 assert.equal(compareEpisode({hasFile:true},null,null,{title:'Episode AV1'},false),null);
});
test('Sonarr shared files cannot trigger upgrade recommendations',()=>{
 const ep={hasFile:true};
 const release={grabAvailable:true,rejected:false,guid:'test',indexerId:1,protocol:'torrent',seeders:2};
 assert.equal(missingRecommendation(ep,release,{shared:true,current:before,candidate:after,comparison:{delta:50,bytes:-10}}),null);
});
test('Sonarr season projection does not claim verified episode coverage',()=>{
 const context={result:null};
 context.result=sonarr.sonarrSeasonProjection([{id:1,seasonNumber:1,hasFile:false}],{files:new Map()},{groups:[["AV1"]],profiles:{}},{id:1},{title:"Season AV1"});
 assert.equal(context.result.coverageVerified,false);assert.equal(context.result.episodes,1);
});


test('quality objective editor preserves alternatives and ignores blank lines',()=>{
 assert.deepEqual(quality.parseQualityObjectives(' 4K | 2160p\r\n\n AV1 |  '),[['4K','2160p'],['AV1']]);
});
test('movie codec categories preserve dashboard grouping',()=>{
 for(const [videoCodec,expected] of [['AV1',0],['av01',0],['H.264',1],['AVC',1],['HEVC',2],['H.265',2],['VP9',3],['unknown',4],[null,4]])assert.equal(quality.movieCodecCategory({videoCodec}),expected);
});
