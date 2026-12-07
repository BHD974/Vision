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
test('Vision shows honest empty states and does not synthesize absent sessions or posters',()=>{
 const js=source('src/web/js/monitoring.js');
 for(const message of ['Aucune lecture en cours.','Lectures indisponibles.','Aucun ajout récent.','Ajouts Plex indisponibles.'])
  assert.ok(js.includes(message),'Missing honest empty-state message: '+message);
 assert.match(js,/if\(!active.length\)/);
 assert.match(js,/if\(!items\?\.length\)/);
});
