const {test}=require('node:test');
const assert=require('node:assert/strict');

test('An apparent score improvement cannot silently switch edition or trust contradictory claims',async()=>{
 const q=await import('../src/web/js/quality.js');
 const groups=[['1080p'],['av1']];
 const movie={hasFile:true,quality:'Bluray-1080p',edition:"Director's Cut",videoCodec:'h264',size:9000};
 function check(title,extra={},current=movie){
  const release={title,rejected:false,size:4000,grabAvailable:true,...extra};
  const before=q.qualityAssessment(current,groups,true).vision;
  const after=q.releaseVisionScore(release,groups);
  const comparison=q.compareVisionRelease(current,release,before,after);
  return {note:q.describeVisionComparison(comparison),suggestion:q.visionRecommendation(release,before,after,comparison,true)};
 }
 const match='Film.Directors.Cut.1080p.AV1';
 assert.ok(check(match).suggestion);
 for(const title of ['Film.IMAX.1080p.AV1','Film.1080p.AV1',match+'.IMAX',match+'.x264',match+'.2160p']){
  const result=check(title);
  assert.equal(result.suggestion,null,title);
  assert.match(result.note,/édition|contradictoire/i);
 }
 for(const fields of [{quality:'Bluray-720p'},{rejections:['blocked']},{rejected:true},{source:'prowlarr'},{protocol:'torrent',seeders:0}]){
  assert.equal(check(match,fields).suggestion,null);
 }
 assert.equal(check('Film.2160p.AV1',{}, {...movie,edition:null}).suggestion,null);
 assert.match(check(match).note,/av1/i);
 assert.ok(!check(match).note.includes('private'));
});

test('Sonarr keeps contradictory releases and Prowlarr leads out of suggestions',async()=>{
 const s=await import('../src/web/js/sonarr-analysis.js');
 const episode={id:1,hasFile:false,monitored:true,airDateUtc:'2020-01-01T00:00:00Z'};
 const release={title:'Episode.1080p.AV1',grabAvailable:true,rejected:false,guid:'fixture',indexerId:2};
 const suggest=r=>s.sonarrReleaseRecommendation(episode,r,s.sonarrReleaseComparison(episode,null,[['av1']],r,false));
 assert.ok(suggest(release));
 assert.equal(suggest({...release,source:'prowlarr'}),null);
 assert.equal(suggest({...release,title:'Episode.AV1.x264'}),null);
 assert.equal(suggest({...release,quality:{quality:{name:'WEB-720p'}}}),null);
});

test('Possible season packs respect episode overrides and never certify coverage',async()=>{
 const {sonarrSeasonProjection}=await import('../src/web/js/sonarr-analysis.js');
 const episodes=[1,2].map(id=>({id,seasonNumber:3,hasFile:false}));
 const settings={groups:[['av1']],profiles:{'episode:9:2':{groups:[['h265']],additive:false}}};
 const result=sonarrSeasonProjection(episodes,{files:new Map()},settings,{id:9},{title:'S03.AV1',source:'prowlarr'});
 assert.equal(result.score,50);
 assert.equal(result.coverageVerified,false);
 assert.equal(result.current.score,null);
});
