const {test}=require('node:test');
const assert=require('node:assert/strict');

test('Plex movie editions stay distinct and matching metadata never proves redundancy',async()=>{
 const {editionComparisons,editionNote}=await import('../src/web/js/quven-retention.js');
 const media=[{videoCodec:'hevc',audioCodec:'aac',resolution:'1080',container:'mkv',parts:[{size:12345}]}];
 const entry=(id,edition,extra={})=>({id:String(id),type:'movie',title:'Same',duration:100000,
  externalIds:['tmdb://7','imdb://tt0000007'],media,edition,...extra});
 const a=entry(1,'theatrical');
 const b=entry(2,'directorsCut');
 const c=entry(3,'imax');
 const d=entry(4,'theatrical');
 const e=entry(5,null);
 const comparisons=editionComparisons([a,b,c,d,e]);
 assert.equal(comparisons.get('1').possibleDuplicate,true);
 assert.equal(comparisons.get('2').possibleDuplicate,false);
 assert.equal(comparisons.get('3').possibleDuplicate,false);
 assert.equal(comparisons.get('5').possibleDuplicate,false);
 assert.equal(comparisons.get('1').unclassified,1);
 assert.match(editionNote(comparisons.get('1'),'fr'),/Doublon possible/);
 assert.doesNotMatch(editionNote(comparisons.get('2'),'fr'),/Doublon/);
 assert.deepEqual(comparisons.get('1').editions,['directorsCut','imax','theatrical']);
 assert.equal(comparisons.get('1').redundancyVerified,false);
 assert.deepEqual(editionComparisons([e,d,c,b,a]).get('1'),comparisons.get('1'));
 for(const extra of [
  {duration:100001},{duration:null},{media:[]},{media:[...media,...media]},
  {media:[{...media[0],parts:[{size:12345},{size:1}]}]},
  {media:[{...media[0],audioCodec:'ac3'}]},
  {media:[{...media[0],resolution:'720'}]},
  {media:[{...media[0],parts:[{size:0}]}]},
  {externalIds:['tmdb://7','imdb://tt999']},{externalIds:['tmdb://8']},
  {externalIds:[]},{externalIds:['tmdb://7','tmdb://8']},{origin:'quven'},
  {type:'show'},{edition:'private/path'}
 ]){
  const pair=editionComparisons([a,{...d,...extra}]);
  assert.ok(!pair.get('1')?.possibleDuplicate);
  assert.ok(!JSON.stringify([...pair]).includes('private'));
 }
 assert.ok(!editionComparisons([a,d,d]).get('1')?.possibleDuplicate);
 assert.equal(editionComparisons([entry(9,null,{media:[...media,...media]})]).get('9').versions,2);
});
