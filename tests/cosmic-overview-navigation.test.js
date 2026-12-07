const {test}=require('node:test');
const assert=require('node:assert/strict');
const fs=require('node:fs');
const path=require('node:path');
const source=file=>fs.readFileSync(path.resolve(__dirname,'..',file),'utf8');
test('Vision previews at most three sessions but exposes a path to the complete list',()=>{
 const code=source('src/web/js/monitoring.js');
 assert.match(code,/active\.slice\(0,3\)/);
 assert.match(code,/else if\(active\.length>3\)/);
 assert.match(code,/more\.href='#monitoring'/);
 assert.match(code,/more\.textContent='Voir les '/);
 assert.match(source('src/cosmic-dark.css'),/#vision-playback \.vision-more:focus-visible/);
});
