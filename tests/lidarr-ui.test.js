const {test}=require('node:test');
const assert=require('node:assert/strict');
const fs=require('node:fs');
const path=require('node:path');
const root=path.resolve(__dirname,'../src');
const html=fs.readFileSync(path.join(root,'dashboard.html'),'utf8');
const js=fs.readFileSync(path.join(root,'web/js/lidarr.js'),'utf8');
const routes=fs.readFileSync(path.join(root,'app.rs'),'utf8');
const nav=fs.readFileSync(path.join(root,'web/js/tab-refresh.js'),'utf8');
const account=fs.readFileSync(path.join(root,'web/js/account.js'),'utf8');
test('Lidarr has a dedicated music view and protected endpoints',()=>{
 assert.match(html,/href="#musique"/);
 assert.match(html,/data-page="musique"/);
 assert.match(html,/id="lidarr-results"/);
 assert.match(html,/id="lidarr-confirm-dialog"/);
 assert.match(html,/id="lidarr-quality-profile"/);
 assert.match(html,/id="lidarr-metadata-profile"/);
 assert.match(html,/id="lidarr-root-profile"/);
 assert.match(nav,/'musique'/);
 assert.match(account,/musique:'Musique'/);
 for(const route of ['/api/lidarr/artists','/api/lidarr/artists/validate','/api/lidarr/artists/search','/api/lidarr/options']){
  assert.ok(routes.includes('"'+route+'"'),route);
 }
 assert.match(routes,/\.route\("\/web\/js\/lidarr\.js", get\(lidarr_module_js\)\)/);
});
test('Lidarr frontend never stores the API key or auto-creates artists',()=>{
 assert.match(js,/createLidarr/);
 assert.match(js,/lidarr-api'\)\.value=''/);
 assert.match(js,/lidarr-confirm-button/);
 assert.match(js,/confirmed:true/);
 assert.match(js,/optionsReady=false/);
 assert.match(js,/readApiJson/);
 assert.match(fs.readFileSync(path.join(root,'web/api.js'),'utf8'),/await apiFetch\(path,/);
 assert.doesNotMatch(js,/localStorage|sessionStorage|innerHTML|insertAdjacentHTML/);
});
