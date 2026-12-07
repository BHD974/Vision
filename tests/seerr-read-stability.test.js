const {test}=require('node:test');
const assert=require('node:assert/strict');
const fs=require('node:fs');
test('Seerr shares only in-flight media reads and clears them on invalidation',()=>{
 const js=fs.readFileSync('src/web/js/seerr.js','utf8');
 assert.match(js,/if\(mediaReads.has\(key\)\)return mediaReads.get\(key\)/);
 assert.match(js,/if\(mediaReads.get\(key\)===promise\)mediaReads.delete\(key\)/);
 assert.equal((js.match(/mediaReads.clear\(\)/g)||[]).length,2);
 assert.match(js,/await readMedia\(item.mediaType,item.id\)/);
 assert.match(js,/void readMedia\(item.mediaType,item.tmdbId\)/);
 assert.match(js,/more&&\(!hasMore\|\|el\('seerr-requests-more'\).disabled\)/);
});
