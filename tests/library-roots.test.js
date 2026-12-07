const {test}=require('node:test');
const assert=require('node:assert/strict');
const {rootGroups,rootMatches}=require('../src/web/js/dom.js');
test('root tabs separate exact roots, retain empty libraries and unknown items',()=>{
 const items=[{rootFolderPath:'/data/Films'},{rootFolderPath:'/data/Films 3D'},{rootFolderPath:null}];
 const groups=rootGroups(['/data/Films','/data/Films 3D','/data/Concerts'],items);
 assert.deepEqual(groups.map(g=>g.count),[3,1,1,0,1]);
 assert.equal(rootMatches(items[1],'/data/Films',groups),false);
 assert.equal(rootMatches(items[2],'',groups),true);
});
test('Windows root casing and separators are normalized',()=>{
 const groups=rootGroups(['D:/Films'],[{rootFolderPath:'d:\\Films\\'}]);
 assert.equal(groups[1].count,1);
});
