const {test}=require('node:test');
const assert=require('node:assert/strict');
const fs=require('node:fs');
const read=path=>fs.readFileSync(path,'utf8');
test('Vision 1.4.0 matches Cargo manifests',()=>{
 assert.match(read('Cargo.toml'),/^version = "1\.4\.0"$/m);
 assert.match(read('Cargo.lock'),/name = "arr-manager"\nversion = "1\.4\.0"/);
});
test('Public release documentation and Compose match Vision',()=>{
 assert.match(read('README.md'),/Version-1\.4\.0/);
 assert.match(read('compose.yaml'),/ghcr\.io\/bhd974\/vision:latest/);
 assert.match(read('CHANGELOG.md'),/1\.4\.0/);
 assert.equal(fs.existsSync('.github/workflows/publish.yml'),true);
});
