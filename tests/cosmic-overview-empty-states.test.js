const {test}=require('node:test');
const assert=require('node:assert/strict');
const fs=require('node:fs');
const path=require('node:path');
const source=file=>fs.readFileSync(path.resolve(__dirname,'..',file),'utf8');
test('Vision recent posters use a responsive grid rather than fixed five narrow columns',()=>{
 const css=source('src/cosmic-dark.css');
 assert.match(css,/#vision-recent\{display:grid;grid-template-columns:repeat\(auto-fit,minmax\(min\(100%,105px\),1fr\)\)/);
 assert.doesNotMatch(css,/#vision-recent\{display:grid;grid-template-columns:repeat\(5,minmax\(0,1fr\)\)/);
});
test('Vision does not fetch removed duplicate session and recent panels',()=>{
 const js=source('src/web/js/monitoring.js');
 const html=source('src/dashboard.html');
 for(const id of ['vision-playback','vision-recent','vision-playback-status','vision-recent-status'])
  assert.ok(!html.includes('id="'+id+'"'),'Removed dashboard panel still present: '+id);
 assert.ok(!js.includes("el('vision-recent')"));
 assert.ok(!js.includes("el('vision-playback')"));
 assert.match(js,/async function loadRecent\(\)/);
});
