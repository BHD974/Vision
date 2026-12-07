const test=require('node:test');
const assert=require('node:assert/strict');
const fs=require('node:fs');
test('confirmed Seerr requests notify Discovery and stale results remain excluded',()=>{
 const seerr=fs.readFileSync('src/web/js/seerr.js','utf8');
 const discovery=fs.readFileSync('src/web/js/discovery.js','utf8');
 const entry=fs.readFileSync('src/web/entry.js','utf8');
 assert.ok(seerr.indexOf('if(data.submitted!==true)')<seerr.indexOf('onSubmitted(chosen.intent)'));
 assert.ok(entry.includes('intent=>onMediaSubmitted(intent)'));
 assert.ok(discovery.includes('submitted.add(key)'));
 assert.ok(discovery.includes('!submitted.has(item.mediaType'));
 assert.ok(discovery.includes('void loadMedia(true)'));
 assert.ok(discovery.includes('submitted.clear()'));
});
