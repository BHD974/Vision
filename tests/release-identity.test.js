const {test}=require('node:test');
const assert=require('node:assert/strict');
const identity=require('../src/web/js/release-identity.js');
test('release identity requires nonblank GUID and positive safe integer indexer',()=>{
 assert.equal(identity.validGrabIdentity('guid',1),true);
 for(const id of [0,-1,1.5,'1',Number.MAX_SAFE_INTEGER+1])assert.equal(identity.validGrabIdentity('guid',id),false);
 assert.equal(identity.validGrabIdentity(' ',1),false);
 assert.equal(identity.validReleaseText('é'.repeat(513)),false);
});
test('Prowlarr identity also requires title and size',()=>{
 const release={guid:'g',indexerId:1,title:'Film',size:42};
 assert.equal(identity.validProwlarrIdentity(release),true);
 assert.equal(identity.validProwlarrIdentity({...release,size:0}),false);
 assert.equal(identity.validProwlarrIdentity({...release,title:''}),false);
 assert.deepEqual(identity.prowlarrVerification(release),{guid:'g',indexer_id:1,title:'Film',size:42,indexer:null});
});
test('confirmed release retains explicit confirmation and counterpart flag',()=>{
 assert.deepEqual(identity.confirmedRelease('g',1,'Film','Indexer',true),{guid:'g',indexer_id:1,confirm:true,selection:{title:'Film',indexer:'Indexer',counterpart:true}});
});
