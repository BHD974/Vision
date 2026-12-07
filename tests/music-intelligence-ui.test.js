const {test}=require('node:test');
const assert=require('node:assert/strict');
const fs=require('node:fs');
test('Deezer configuration stays inside authenticated integration tab',()=>{
 const html=fs.readFileSync('src/dashboard.html','utf8');
 const rust=fs.readFileSync('src/app.rs','utf8');
 const startup=fs.readFileSync('src/startup.rs','utf8');
 const js=fs.readFileSync('src/web/js/deezer.js','utf8');
 for(const id of ['deezer-enabled','deezer-test','deezer-save','deezer-settings-status'])
  assert.ok(html.includes('id="'+id+'"'),id);
 assert.match(rust,/\/api\/settings\/deezer/);
 assert.match(rust,/\/web\/js\/deezer\.js/);
 assert.match(startup,/deezer\.json/);
 assert.doesNotMatch(js,/localStorage|sessionStorage|innerHTML|outerHTML|insertAdjacentHTML/);
});
test('Music artwork is restricted to fixed image hosts',async()=>{
 const {safeMusicArt}=await import('../src/web/js/lidarr.js');
 assert.ok(safeMusicArt('https://cdn-images.dzcdn.net/images/artist/cover.jpg'));
 assert.ok(safeMusicArt('https://assets.fanart.tv/fanart/music/cover.jpg'));
 assert.ok(safeMusicArt('https://cdn-images.dzcdn.net/images/cover/cover.jpg'));
 for(const url of ['http://cdn-images.dzcdn.net/images/artist/image.jpg',
  'https://cdn-images.dzcdn.net.evil.example/a.jpg',
  'https://localhost/a.jpg','file:///etc/passwd','javascript:alert(1)',
  'https://user:pass@cdn-images.dzcdn.net/a.jpg'])
  assert.equal(safeMusicArt(url),null,url);
});

test('Discovery suggestion feedback has an accessible local status and no silent failures',()=>{
 const html=fs.readFileSync('src/dashboard.html','utf8');
 const seerr=fs.readFileSync('src/web/js/seerr.js','utf8');
 const discovery=fs.readFileSync('src/web/js/discovery.js','utf8');
 assert.match(html,/id="discovery-media-action-status"[^>]*role="status"/);
 assert.match(seerr,/return preview\(item,feedback,stillCurrent\)/);
 assert.match(seerr,/feedback\.textContent=error\.message/);
 assert.match(discovery,/Examiner la suggestion/);
 assert.doesNotMatch(discovery,/Examiner la demande/);
});

test('Discovery is a separate destination, without confusing suggestions with real requests',()=>{
 const html=fs.readFileSync('src/dashboard.html','utf8');
 const entry=fs.readFileSync('src/web/entry.js','utf8');
 const discovery=fs.readFileSync('src/web/js/discovery.js','utf8');
 assert.match(html,/href="#discovery"/);
 assert.match(html,/data-page="discovery"/);
 const page=html.match(/<section class="dash-content discovery-page"[\s\S]*?<section class="dash-content lidarr-page"/);
 assert.ok(page);
 assert.match(page[0],/id="discovery-media-results"/);
 assert.match(page[0],/id="discovery-music-results"/);
 assert.match(entry,/discovery:\{discovery:loadDiscovery\}/);
 assert.match(discovery,/location\.hash!==['"]#discovery['"]/);
});

test('Discovery confirmation dialogs remain visible when old service pages are hidden',()=>{
 const html=fs.readFileSync('src/dashboard.html','utf8');
 assert.match(html,/<\/section><dialog id="lidarr-confirm-dialog"/);
 assert.match(html,/<\/section><dialog id="seerr-confirm-dialog"/);
 assert.equal((html.match(/id="lidarr-confirm-dialog"/g)||[]).length,1);
 assert.equal((html.match(/id="seerr-confirm-dialog"/g)||[]).length,1);
});

test('Discovery first opens read-only details and validates only after a separate action',()=>{
 const html=fs.readFileSync('src/dashboard.html','utf8');
 const js=fs.readFileSync('src/web/js/discovery.js','utf8');
 const seerr=fs.readFileSync('src/web/js/seerr.js','utf8');
 for(const id of ['discovery-preview-dialog','discovery-preview-title','discovery-preview-overview','discovery-preview-verify','discovery-preview-status'])
  assert.ok(html.includes('id="'+id+'"'));
 assert.match(js,/showMediaPreview\(item\);return;/);
 assert.match(js,/await previewMedia\(item,el\('discovery-preview-status'\),active\)/);
 assert.match(seerr,/!stillCurrent\(\)/);
 assert.match(js,/textContent=item.title/);
});
