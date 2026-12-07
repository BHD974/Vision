const {test}=require('node:test');
const assert=require('node:assert/strict');

test('Plex playback history can request an exact album fallback without inventing identities',async()=>{
 const {plexHistoryFallback}=await import('../src/web/js/plex-history-artwork.js');
 const item={type:'track',artist:'Eminem',album:'8 Mile'};
 const requests=[];
 const fallback=plexHistoryFallback(item,async value=>{
  requests.push(value);
  return 'https://cdn-images.dzcdn.net/images/cover/demo.jpg';
 });
 assert.equal(requests.length,0);
 assert.equal(await fallback(),'https://cdn-images.dzcdn.net/images/cover/demo.jpg');
 assert.deepEqual(requests,[item]);
 for(const invalid of [
  {type:'audiobook',artist:'Author',album:'Book'},
  {type:'track',artist:'Eminem'},
  {type:'album',artist:'',album:'8 Mile'},
  {type:'movie',artist:'Eminem',album:'8 Mile'}
 ])assert.equal(plexHistoryFallback(invalid,async()=>{throw Error('must not fetch');}),null);
});
