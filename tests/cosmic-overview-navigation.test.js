const {test}=require('node:test');
const assert=require('node:assert/strict');
const fs=require('node:fs');
const path=require('node:path');
const source=file=>fs.readFileSync(path.resolve(__dirname,'..',file),'utf8');
test('Vision keeps Monitoring navigation without duplicate session preview',()=>{
 const html=source('src/dashboard.html');
 const code=source('src/web/js/monitoring.js');
 assert.match(html,/href="#monitoring" data-i18n="nav.monitoringLink">Consulter le monitoring<\/a>/);
 assert.doesNotMatch(html,/id="vision-playback"/);
 assert.match(code,/el\('monitoring-sessions'\)/);
});
