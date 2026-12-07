const {test}=require('node:test');
const assert=require('node:assert/strict');
const fs=require('node:fs');
const read=path=>fs.readFileSync(path,'utf8');
test('Stable release identity matches Cargo manifests',()=>{
 assert.match(read('Cargo.toml'),/^version = "1\.0\.0"$/m);
 assert.match(read('Cargo.lock'),/name = "arr-manager"\nversion = "1\.0\.0"/);
});
test('Validated RC1 remains distinct from pending stable deployment',()=>{
 const status=read('PROJECT_STATUS.md'),recipe=read('docs/RECETTE_1.0.0.md');
 assert.match(status,/1\.0\.0-rc\.1/);
 assert.match(status,/Stable non publiée/);
 assert.match(recipe,/RC1 validée/);
 assert.match(recipe,/Aucun accès NAS/);
});
