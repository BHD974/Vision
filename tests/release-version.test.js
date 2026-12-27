const {test}=require('node:test');
const assert=require('node:assert/strict');
const fs=require('node:fs');
const read=path=>fs.readFileSync(path,'utf8');
test('Vision 2.1.1 matches Cargo manifests and changelog',()=>{
 assert.match(read('Cargo.toml'),/^version = "2\.1\.1"$/m);
 assert.match(read('Cargo.lock'),/name = "arr-manager"\nversion = "2\.1\.1"/);
 assert.match(read('CHANGELOG.md'),/^## 2\.1\.1 /m);
 assert.match(read('README.md'),/badge\/Version-2\.1\.1-/);
 assert.ok(read('README.md').includes('(docs/Infinity-2.1-upgrade.md)'));
 assert.match(read('docs/Infinity-2.1-upgrade.md'),/^# Vision 2\.1\.0 /);
 const html=read('src/dashboard.html');
 assert.match(html,/<title>ArrManager Vision — Infinity Stone<\/title>/);
 assert.match(html,/<span>Vision ♾️ Infinity Stone<\/span>/);
 assert.match(html,/<h3>Vision ♾️ Infinity Stone<\/h3>/);
 assert.match(html,/<div class="eyebrow">Infinity Stone<\/div>/);
 assert.match(html,/data-vision-module="mind-stone"/);
 assert.doesNotMatch(html,/>[^<]*Mind Stone</);
});
test('Stable remains distinct from pending Analytics deployment',()=>{
 const status=read('PROJECT_STATUS.md'),recipe=read('docs/RECETTE_1.0.0.md');
 assert.match(status,/1\.0\.0-rc\.1/);
 assert.match(status,/Beta non publiée/);
 assert.match(recipe,/RC1 validée/);
 assert.match(recipe,/Aucun accès NAS/);
});
