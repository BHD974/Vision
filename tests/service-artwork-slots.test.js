const {test}=require('node:test');
const assert=require('node:assert/strict');
const fs=require('node:fs');
const path=require('node:path');
const read=p=>fs.readFileSync(path.resolve(__dirname,'..',p),'utf8');

test('dashboard activates all nine service logos with explicit sources',()=>{
 const html=read('src/dashboard.html');
 for(const [name,file] of [
  ['Radarr','radarr'],['Sonarr','sonarr'],['Prowlarr','prowlarr'],
  ['Plex','plex'],['Quven','quven'],['Tdarr','tdarr'],['RDT-Client','rdtclient'],['Seerr','seerr'],['Lidarr','lidarr']
 ]){
  const expected='<img src="/service-logos/'+file+'.png" alt="" loading="lazy" hidden><strong>'+name+'</strong>';
  assert.ok(html.includes(expected),'Missing reserved artwork for '+name);
 }
 assert.equal((html.match(/class="dash-service-title"/g)||[]).length,9);
 assert.equal((html.match(/class="dash-service cosmic-service-planned"/g)||[]).length,0);
 assert.match(html,/Seerr<\/strong><\/div><span class="muted" id="dash-service-seerr" data-i18n="dashboard.unknownStatus">/);
 assert.equal((html.match(/id="dash-service-seerr"/g)||[]).length,1);
 assert.doesNotMatch(html,/\bonerror=|\bonclick=/i);
});

test('loaded artwork keeps integration status labels and is hidden until successful load',()=>{
 const html=read('src/dashboard.html');
 const statusIds=['radarr','sonarr','prowlarr','plex','quven','tdarr','rdt','seerr','lidarr'];
 for(const id of statusIds)assert.equal(html.split('id="dash-service-'+id+'"').length-1,1);
 const css=read('src/cosmic-dark.css');
 assert.match(css,/\.dash-service-title img:not\(\[hidden\]\)/);
});

test('service artwork enhancement has a routed module and hides missing PNGs',async()=>{
 const html=read('src/dashboard.html');
 const source=read('src/web/js/service-artwork.js');
 const entry=read('src/web/entry.js');
 const app=read('src/app.rs');
 const handler=read('src/http/static_assets.rs');
 assert.equal((html.match(/loading="lazy" hidden>/g)||[]).length,9);
 assert.match(entry,/mountServiceArtwork\(\)/);
 assert.match(app,/\.route\("\/web\/js\/service-artwork\.js", get\(service_artwork_js\)\)/);
 assert.match(handler,/include_str!\("\.\.\/web\/js\/service-artwork\.js"\)/);
 assert.doesNotMatch(source,/innerHTML|outerHTML|insertAdjacentHTML|fetch\(/);
 const {mountServiceArtwork}=await import('data:text/javascript,'+encodeURIComponent(source));
 const images=[
  {hidden:true,complete:true,naturalWidth:48,events:{},hasAttribute(key){return key==='src';},addEventListener(name,cb){this.events[name]=cb;}},
  {hidden:true,complete:true,naturalWidth:0,events:{},hasAttribute(key){return key==='src';},addEventListener(name,cb){this.events[name]=cb;}},
  {hidden:true,complete:false,naturalWidth:0,events:{},hasAttribute(){return false;},addEventListener(name,cb){this.events[name]=cb;}}
 ];
 mountServiceArtwork({querySelectorAll:selector=>{
  assert.equal(selector,'.dash-service-title img[hidden]');return images;
 }});
 assert.equal(images[0].hidden,false,'already loaded artwork must become visible');
 assert.equal(images[1].hidden,true,'missing artwork must remain hidden');
 images[2].naturalWidth=64;images[2].events.load();
 assert.equal(images[2].hidden,true,'deferred artwork must not reveal itself without src');
 images[1].naturalWidth=64;images[1].events.load();
 assert.equal(images[1].hidden,false,'enabled artwork may reveal on load');
 images[1].events.error();
 assert.equal(images[1].hidden,true,'failed artwork must be hidden');
 assert.equal(images[2].hasAttribute('src'),false,'inactive slots never request assets');
});

test('enabled service logos have explicit public routes and bundled source files',()=>{
 const html=read('src/dashboard.html');
 const app=read('src/app/media_routes.rs');
 const handlers=read('src/http/static_assets/logos.rs');
 const services=['radarr','sonarr','prowlarr','plex','quven','tdarr','rdtclient','whisparr'];
 for(const name of services){
  assert.ok(html.includes('src="/service-logos/'+name+'.png"'),'dashboard artwork for '+name);
  assert.ok(app.includes('get(service_logo_'+name+')'),'public route for '+name);
  assert.ok(handlers.includes('service_logo_handler!(service_logo_'+name+','),'bundled handler for '+name);
  const bytes=fs.readFileSync(path.resolve(__dirname,'../src/service-logos/'+name+'.png'));
  assert.ok(bytes.subarray(0,8).equals(Buffer.from('89504e470d0a1a0a','hex')),'valid PNG for '+name);
 }
 assert.equal([...html.matchAll(/<img[^>]*src="\/service-logos\/[^>]+>/g)].length,29);
 assert.doesNotMatch(html,/data-src="\/service-logos\//);
 for(const name of ['seerr','gotify','lidarr']){
  assert.ok(app.includes('get(service_logo_'+name+')'));
  assert.ok(handlers.includes('service_logo_handler!(service_logo_'+name+','));
 }
});

test('configuration headings display bundled service logos',()=>{
 const html=read('src/dashboard.html');
 for(const [id,file] of [["vision","radarr"],["sonarr","sonarr"],["prowlarr","prowlarr"],["plex","plex"],["quven","quven"],["tdarr","tdarr"],["gotify","gotify"],["rdt","rdtclient"],["seerr","seerr"],["lidarr","lidarr"],["whisparr","whisparr"]]){
  assert.ok(html.includes('<h3 id="'+id+'-settings-title"><img class="settings-service-logo" src="/service-logos/'+file+'.png"'));
 }
});

test('NAS integration headings use the three supplied local PNG logos',()=>{
 const html=read('src/dashboard.html');
 for(const [id,file] of [['dsm','synology'],['truenas','truenas'],['unraid','unraid']]){
  assert.ok(html.includes('<h3 id="nas-'+id+'-title"><img class="settings-service-logo" src="/service-logos/'+file+'.png" alt="" width="40" height="40"><span>'));
  const bytes=fs.readFileSync(path.resolve(__dirname,'../src/service-logos/'+file+'.png'));
  assert.equal(bytes.subarray(0,8).toString('hex'),'89504e470d0a1a0a');
 }
});
