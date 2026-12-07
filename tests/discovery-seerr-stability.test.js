const {test}=require('node:test');
const assert=require('node:assert/strict');
const fs=require('node:fs');
test('Discovery preview results are scoped to the current dialog and route',()=>{
 const js=fs.readFileSync('src/web/js/discovery.js','utf8');
 assert.match(js,/revision===previewRevision&&location.hash==='#discovery'/);
 assert.match(js,/finally\{if\(valid\(token\)&&revision===previewRevision\)button.disabled=false/);
});
test('Seerr requires an open confirmation dialog before submission',()=>{
 const js=fs.readFileSync('src/web/js/seerr.js','utf8');
 assert.match(js,/requestBusy\|\|!pending\|\|!el\('seerr-confirm-dialog'\).open/);
 assert.match(js,/confirmation:\{accountId:chosen.accountId,accepted:true\}/);
});

test('Discovery ignores deferred responses after navigation away',()=>{
 const js=fs.readFileSync('src/web/js/discovery.js','utf8');
 assert.equal((js.match(/const pageActive=\(\)=>location.hash==='#discovery'/g)||[]).length,2);
 assert.match(js,/!pageActive\(\)\|\|revision!==mediaRevision/);
 assert.match(js,/!pageActive\(\)\|\|revision!==musicRevision/);
});
