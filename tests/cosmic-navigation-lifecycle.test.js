const {test}=require('node:test');
const assert=require('node:assert/strict');
const fs=require('node:fs');
const path=require('node:path');
const source=fs.readFileSync(path.resolve(__dirname,'../src/web/js/monitoring.js'),'utf8');
test('page navigation invalidates every in-flight monitoring family',()=>{
 const body=source.match(/function startMonitoring\(\)\{([\s\S]*?)\n \}/)?.[1];
 assert.ok(body,'navigation lifecycle exists');
 for(const name of ['overviewGeneration','generation','historyGeneration','graphGeneration','recentGeneration'])
  assert.ok(body.includes('++'+name),'Missing invalidation: '+name);
 assert.match(body,/clearInterval\(timer\);timer=null/);
});
test('overview requests are applied only to the currently authenticated Vision page',()=>{
 assert.match(source,/const valid=\(\)=>request===overviewGeneration&&epoch===overviewEpoch&&overviewActive\(\)/);
 assert.match(source,/const overviewActive=\(\)=>isAuthenticated\(\)/);
 assert.match(source,/if\(!valid\(\)\)return/g);
});

test('module preferences do not schedule dashboard or integration reads',async()=>{
 const {pageFromHash,createTabRefresh}=require('../src/web/js/tab-refresh.js');
 assert.equal(pageFromHash('#modules'),'modules');
 let reads=0;
 const refresh=createTabRefresh(()=>true,{
  dashboard:{dashboard:()=>{reads++;}},
  integrations:{integrations:()=>{reads++;}}
 });
 refresh.open('#modules');
 await Promise.resolve();
 assert.equal(reads,0);
 refresh.open('#dashboard');
 await Promise.resolve();
 assert.equal(reads,1);
});

test('History graph failures obey the same authentication and navigation guard as successes',()=>{
 assert.match(source,/catch\{\s*if\(request!==graphGeneration\|\|!isAuthenticated\(\)\|\|location.hash!=='#historique'\)return;\s*samples=\[\]/);
});
test('History recent Plex cards retain lazy music artwork fallback',()=>{
 assert.match(source,/recentPlexPoster\(x\),musicArtwork:x/);
 assert.match(source,/x\.musicArtwork\?\(\)=>lazyMusicArtwork\(x\.musicArtwork\)/);
});
