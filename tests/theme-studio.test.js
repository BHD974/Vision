const {test}=require('node:test');
const assert=require('node:assert/strict');
const fs=require('node:fs');
const path=require('node:path');
const read=file=>fs.readFileSync(path.resolve(__dirname,'..',file),'utf8');

test('Theme Studio is mounted in existing Options without changing sidebar preferences',()=>{
 const html=read('src/dashboard.html'),entry=read('src/web/entry.js');
 for(const id of ['theme-presets','theme-primary','theme-secondary','theme-void','theme-opacity','theme-opacity-value','theme-artwork','theme-reset','theme-status']){
  assert.ok(html.includes('id="'+id+'"'),id);
 }
 assert.match(html,/id="sidebar-order-options"/);
 assert.match(html,/id="sidebar-options-reset"/);
 assert.match(entry,/import \{ mountThemeStudio \} from '\/web\/js\/theme-studio\.js';/);
 assert.match(entry,/const refreshThemeAssets=mountThemeStudio\(\);/);
 assert.match(entry,/void refreshThemeAssets\(\)/);
});

test('theme artwork uses a persistent authenticated API and publicly visible image routes',()=>{
 const app=read('src/app.rs');
 const server=read('src/theme_studio.rs');
 const asset=read('src/http/static_assets.rs');
 assert.match(app,/\.route\("\/theme-assets\/:kind", get\(theme_studio::serve\)\)/);
 assert.match(app,/\.route\("\/api\/theme\/assets", get\(theme_studio::status\)\)/);
 assert.match(app,/post\(theme_studio::upload\)/);
 assert.match(app,/delete\(theme_studio::restore\)/);
 assert.match(app,/DefaultBodyLimit::max/);
 assert.match(server,/config\.theme_dir/);
 assert.match(server,/MAX_ARTWORK_BYTES/);
 assert.match(server,/fn image_type/);
 assert.match(asset,/include_str!\("\.\.\/theme-studio\.css"\)/);
 assert.match(asset,/include_str!\("\.\.\/web\/js\/theme-studio\.js"\)/);
});

test('palette selection and image handling are safe and reversible',()=>{
 const js=read('src/web/js/theme-studio.js');
 const css=read('src/theme-studio.css');
 const html=read('src/dashboard.html');
 for(const name of ['Cosmic Dark','Mind Stone','Space Stone','Time Stone','Reality Stone','Soul Stone','Infinity Dark','Personnalisé']){
  assert.ok(js.includes(name),name);
 }
 assert.match(js,/localStorage\.setItem\(KEY/);
 assert.match(js,/credentials:'same-origin'/);
 assert.match(js,/method:'DELETE'/);
 assert.match(js,/method:'POST'/);
 assert.doesNotMatch(js,/(?:innerHTML|outerHTML|insertAdjacentHTML)/);
 assert.match(css,/#account-login label:has\(#admin-remember\)/);
 assert.match(css,/#account-login #admin-remember:checked::after/);
 // The stylesheet revision changes independently of the running package during development.
 assert.match(html,/<link\b(?=[^>]*\srel="stylesheet")(?=[^>]*\shref="\/theme-studio\.css\?v=1\.7\.2")[^>]*>/);
 assert.match(css,/--theme-artwork-opacity/);
 assert.doesNotMatch(css,/theme-has-character/);
 const gateway=html.match(/<label\b[^>]*>\s*<input\b(?=[^>]*\sid="gateway-enabled"(?:\s|\/?>))(?=[^>]*\stype="checkbox")(?=[^>]*\srole="switch")[^>]*>/);
 assert.ok(gateway,'Gateway uses the shared native switch');
 assert.match(css,/input\[role="switch"\]:checked\s*\{\s*background:#14834b\s*\}/);
 assert.match(css,/input\[role="switch"\]:checked::before\s*\{\s*transform:translateX\(20px\)\s*\}/);
});

test('theme preview uses exactly one login image layer and defaults to full opacity',()=>{
 const js=read('src/web/js/theme-studio.js'),css=read('src/theme-studio.css');
 assert.match(js,/const opacity=saved\?\.opacity===undefined\?100/);
 assert.match(css,/body\.auth-gate \.shell::before/);
 assert.doesNotMatch(css,/body\.auth-gate::before/);
 assert.match(js,/let busy=false/);
});

test('artwork status reads cannot overwrite a newer read or mutation',async()=>{
 const {createArtworkReadGuard}=await import('../src/web/js/theme-studio.js');
 const guard=createArtworkReadGuard();
 const old=guard.begin(),fresh=guard.begin();
 assert.equal(guard.current(old),false);
 assert.equal(guard.current(fresh),true);
 guard.invalidate();
 assert.equal(guard.current(fresh),false);
 assert.equal(guard.current(guard.begin()),true);
});
