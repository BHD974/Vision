const {test}=require('node:test');
const assert=require('node:assert/strict');
const fs=require('node:fs');
const path=require('node:path');
const read=file=>fs.readFileSync(path.resolve(__dirname,'..',file),'utf8');

test('Web Intelligence UI has independent provider controls and never displays tokens',()=>{
 const html=read('src/dashboard.html');
 const js=read('src/web/js/web-intelligence.js');
 const entry=read('src/web/entry.js');
 for(const id of ['webint-form','webint-wikipedia','webint-wikidata','webint-tmdb',
  'webint-tmdb-token','webint-tvdb','webint-tvdb-key','webint-tvdb-pin','webint-save']){
  assert.ok(html.includes('id="'+id+'"'),id);
 }
 assert.match(js,/api\/settings\/web-intelligence/);
 assert.match(js,/resetSecrets/);
 assert.match(entry,/webIntelligence\?\.clear\(\)/);
 assert.doesNotMatch(js,/(?:innerHTML|outerHTML|insertAdjacentHTML)/);
});

test('Five locale catalogs have matching Web Intelligence keys',()=>{
 const langs=['en','fr','es','it','de'];
 const catalogs=langs.map(lang=>JSON.parse(read('src/i18n/'+lang+'.json')));
 const keys=Object.keys(catalogs[0]).filter(key=>key.startsWith('web.')||key==='gateway.scope.web');
 assert.ok(keys.length>=15);
 for(const catalog of catalogs){
  assert.deepEqual(Object.keys(catalog).filter(key=>key.startsWith('web.')||key==='gateway.scope.web').sort(),keys.slice().sort());
  assert.ok(keys.every(key=>typeof catalog[key]==='string'&&catalog[key].trim()));
 }
});
