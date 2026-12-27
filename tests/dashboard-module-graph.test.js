// Contract test for real ES-module imports; syntax-only checks miss unresolved exports.
// Uses Node built-ins and reads repository files, never starts a server or downloads media.
const {test}=require('node:test');
const assert=require('node:assert/strict');
const fs=require('node:fs');
const path=require('node:path');
const root=path.resolve(__dirname,'../src/web');
const routeToFile=url=>url==='/dashboard.js'?path.join(root,'entry.js'):url.startsWith('/web/')?path.resolve(__dirname,'../src',url.slice(1)):null;
const modules=new Map();
const imports=/\b(?:import|export)\s+(?:[^'";]*?\sfrom\s*)?['"]([^'"\n]+)['"]/g;
const names=/\bexport\s+(?:async\s+)?(?:function|const|class|let)\s+(\w+)|\bexport\s*\{([^}]+)\}/g;
function exportsOf(source){const out=new Set();for(const m of source.matchAll(names)){if(m[1])out.add(m[1]);if(m[2])for(const part of m[2].split(',')){const n=part.trim().split(/\s+as\s+/).pop().trim();if(n)out.add(n);}}return out;}
function visit(file){file=path.normalize(file);if(modules.has(file))return;assert.ok(file.startsWith(root+path.sep),'module outside web directory: '+file);assert.ok(fs.existsSync(file),'missing module: '+file);const source=fs.readFileSync(file,'utf8');modules.set(file,source);for(const match of source.matchAll(imports)){const spec=match[1];const target=spec.startsWith('/')?routeToFile(spec):path.resolve(path.dirname(file),spec);assert.ok(target,'unsupported module route: '+spec);visit(target);const clause=source.slice(match.index,match.index+match[0].length);const braces=clause.match(/\{([^}]+)\}/);if(!braces)continue;const available=exportsOf(fs.readFileSync(target,'utf8'));for(const item of braces[1].split(',')){const name=item.trim().split(/\s+as\s+/)[0].trim();assert.ok(available.has(name),file+' imports missing export '+name+' from '+target);}}}
test('entry point and all module imports resolve to named exports',()=>{visit(path.join(root,'entry.js'));assert.ok(modules.size>=15,'native module tree incomplete');});

test('every imported module has an explicit HTTP route',()=>{
 visit(path.join(root,'entry.js'));
 const app=fs.readFileSync(path.resolve(root,'../app.rs'),'utf8');
 // Bundled public assets are explicitly merged from the media route module.
 assert.ok(app.includes('.merge(media_routes::bundled_assets())'),'bundled assets not mounted');
 const router=app+'\n'+fs.readFileSync(path.resolve(root,'../app/media_routes.rs'),'utf8');
 const routes=new Set(Array.from(router.matchAll(/\.route\(\s*"([^"]+)"/g),m=>m[1]));
 for(const file of modules.keys()){
  const url=file===path.join(root,'entry.js')?'/dashboard.js':'/web/'+path.relative(root,file).split(path.sep).join('/');
  assert.ok(routes.has(url),'missing HTTP route: '+url);
 }
});
