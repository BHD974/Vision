const {test}=require('node:test');
const assert=require('node:assert/strict');
const fs=require('node:fs');
const path=require('node:path');
const read=p=>fs.readFileSync(path.resolve(__dirname,'..',p),'utf8');

test('Cosmic Dark stylesheet is served after the dashboard base stylesheet',()=>{
 const html=read('src/dashboard.html');
 assert.match(html,/<link rel="stylesheet" href="\/dashboard\.css"><link rel="stylesheet" href="\/cosmic-dark\.css\?v=0\.7\.9">/);
 assert.match(read('src/app.rs'),/\.route\("\/cosmic-dark\.css", get\(cosmic_dark_css\)\)/);
 assert.match(read('src/http/static_assets.rs'),/include_str!\("\.\.\/cosmic-dark\.css"\)/);
});

test('Cosmic Dark styles keep the base CSS below the source limit',()=>{
 const base=read('src/dashboard.css');
 const cosmic=read('src/cosmic-dark.css');
 assert.ok(base.split(/\r?\n/).length<400,'base CSS exceeds 400 lines');
 assert.ok(cosmic.split(/\r?\n/).length<400,'Cosmic Dark CSS exceeds 400 lines');
 assert.match(cosmic,/\.integration-disclosure>\.integration-edit/);
 assert.match(cosmic,/\.integration-dialog/);
 assert.doesNotMatch(base,/\/\* Cosmic Dark: near-black surfaces/);
});

test('Cosmic Dark targets mounted integration cards rather than removed summary nodes',()=>{
 const cosmic=read('src/cosmic-dark.css');
 assert.doesNotMatch(cosmic,/\.integration-disclosure>summary/);
 assert.doesNotMatch(cosmic,/\.integration-disclosure\+\.integration-edit/);
 assert.match(cosmic,/\.integration-heading \.tag\{font-size:11px\}/);
 assert.match(cosmic,/\.integration-disclosure>\.integration-edit/);
});

test('approved cosmic artwork is bundled and explicitly routed',()=>{
 const css=read('src/cosmic-dark.css'),app=read('src/app.rs'),assets=read('src/http/static_assets/cosmic.rs');
 for(const name of ['hero','sidebar','footer']){
  const file='cosmic-assets/cosmic-'+name+'.webp';
  assert.ok(css.includes('/'+file+'?v=0.7.0.4'));
  assert.ok(app.includes('"/'+file+'"'));
  assert.ok(assets.includes('include_bytes!("../../'+file+'")'));
  const bytes=fs.readFileSync(path.resolve(__dirname,'../src',file));
  assert.equal(bytes.toString('ascii',0,4),'RIFF');
  assert.equal(bytes.toString('ascii',8,12),'WEBP');
 }
});

test('approved favicon is served as a versioned high-resolution ICO',()=>{
 const html=read('src/dashboard.html');
 assert.ok(html.includes('<link rel="icon" type="image/x-icon" href="/favicon.ico?v=0.7.9">'));
 assert.ok(read('src/http/static_assets.rs').includes('include_bytes!("../favicon.ico")'));
 const data=fs.readFileSync(path.resolve(__dirname,'../src/favicon.ico'));
 assert.equal(data.readUInt16LE(0),0);
 assert.equal(data.readUInt16LE(2),1);
 const count=data.readUInt16LE(4);
 assert.ok(count>=1,'ICO must contain at least one image');
 let hasHighResolution=false;
 for(let i=0;i<count;i++){
  const offset=6+i*16;
  assert.ok(offset+16<=data.length,'ICO directory exceeds file boundary');
  const width=data.readUInt8(offset)||256, height=data.readUInt8(offset+1)||256;
  const size=data.readUInt32LE(offset+8),begin=data.readUInt32LE(offset+12);
  assert.ok(size>8&&begin+size<=data.length,'ICO image exceeds file boundary');
  assert.equal(data.toString('hex',begin,begin+8),'89504e470d0a1a0a');
  assert.equal(data.readUInt32BE(begin+16),width,'PNG width must match ICO entry');
  assert.equal(data.readUInt32BE(begin+20),height,'PNG height must match ICO entry');
  if(width>=256&&height>=256)hasHighResolution=true;
 }
 assert.ok(hasHighResolution,'Expected user-provided 256px favicon');
});

test('Seerr starts with unknown connection status until verified',()=>{
 const html=read('src/dashboard.html');
 assert.match(html,/<strong>Seerr<\/strong><\/div><span class="muted" id="dash-service-seerr" data-i18n="dashboard.unknownStatus">État inconnu<\/span>/);
 assert.ok(html.includes('/service-logos/seerr.png'));
 assert.ok(html.includes('href="#demandes"'));
 assert.ok(html.includes('id="seerr-settings-title"'));
 assert.doesNotMatch(html,/Prévu · non intégré/);
});


test('the cosmic motto addresses the actual decision-maker',()=>{
 const html=read('src/dashboard.html');
 assert.ok(html.includes('Vision analyse, Jarvis assiste, tu décides.'));
 assert.ok(!html.includes('Tony décide'));
});
test('Dashboard displays only the numeric version from consistent Cargo metadata',()=>{
 const cargo=read('Cargo.toml'),lock=read('Cargo.lock');
 const version=cargo.match(/^version = "([^"]+)"$/m)?.[1];
 assert.ok(version);
 assert.equal(lock.match(/name = "arr-manager"\s+version = "([^"]+)"/)?.[1],version);
 assert.ok(read('src/dashboard.html').includes('__APP_VERSION__'));
 const assets=read('src/http/static_assets.rs');
 assert.match(assets,/let version = concat!\(\s*env!\("CARGO_PKG_VERSION_MAJOR"\),\s*"\.",\s*env!\("CARGO_PKG_VERSION_MINOR"\),\s*"\.",\s*env!\("CARGO_PKG_VERSION_PATCH"\),\s*\);/);
 assert.ok(assets.includes('replace("__APP_VERSION__", version)'));
});

test('cosmic artwork responses require cache revalidation',()=>{
 const assets=read('src/http/static_assets/cosmic.rs');
 for(const name of ['hero','sidebar','footer']){
  assert.match(assets,new RegExp('fn cosmic_'+name+'\\(\\)[^}]*header::CACHE_CONTROL, "no-cache"'));
 }
});

test('login background WebP is bundled, routed and restricted to the authentication gate',()=>{
 const css=read('src/cosmic-dark.css');
 const router=read('src/app.rs');
 const assets=read('src/http/static_assets/cosmic.rs');
 const path=require('node:path').resolve(__dirname,'../src/cosmic-assets/login-background.webp');
 const bytes=fs.readFileSync(path);
 assert.equal(bytes.toString('ascii',0,4),'RIFF');
 assert.equal(bytes.toString('ascii',8,12),'WEBP');
 assert.ok(bytes.length>10000);
 assert.match(router,/\.route\(\s*"\/cosmic-assets\/login-background\.webp",\s*get\(cosmic_login_background\),?\s*\)/);
 assert.match(assets,/include_bytes!\("\.\.\/\.\.\/cosmic-assets\/login-background\.webp"\)/);
 assert.match(css,/body\.auth-gate\{background:[^}]*login-background\.webp/);
 assert.match(css,/body\.auth-gate #compte\{background:/);
 assert.doesNotMatch(css,/body:not\(\.auth-gate\)[^}]*login-background/);
});
