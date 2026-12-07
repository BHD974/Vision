const {test}=require('node:test');
const assert=require('node:assert/strict');
const {createSonarrSearch}=require('../src/web/js/sonarr-search.js');
test('stale or detached episode searches never call the API',async()=>{
 const previous=global.fetch;let calls=0;
 global.fetch=async()=>{calls++;throw Error('unexpected fetch');};
 try{
  for(const current of [true,false]){
   const search=createSonarrSearch(()=>current);
   const container={isConnected:!current};
   await search.showSpecialProwlarrCandidates(1,{id:2},container,1);
   await search.showSonarrEpisodeReleases(1,{id:2},container,1);
  }
  assert.equal(calls,0);
 }finally{global.fetch=previous;}
});
