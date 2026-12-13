const {test}=require('node:test');
const assert=require('node:assert/strict');
const fs=require('node:fs');
const read=path=>fs.readFileSync(path,'utf8');
test('Vision 1.5.2 matches Cargo manifests and changelog',()=>{
 assert.match(read('Cargo.toml'),/^version = "1\.5\.2"$/m);
 assert.match(read('Cargo.lock'),/name = "arr-manager"\nversion = "1\.5\.2"/);
 assert.match(read('CHANGELOG.md'),/^## 1\.5\.2 /m);
});
test('Stable remains distinct from pending Analytics deployment',()=>{
 const status=read('PROJECT_STATUS.md'),recipe=read('docs/RECETTE_1.0.0.md');
 assert.match(status,/1\.0\.0-rc\.1/);
 assert.match(status,/Beta non publiée/);
 assert.match(recipe,/RC1 validée/);
 assert.match(recipe,/Aucun accès NAS/);
});
