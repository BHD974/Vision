const {test}=require('node:test');
const assert=require('node:assert/strict');
const {playbackRings,playbackRing}=require('../src/web/js/dom.js');

function fakeNode(tag){
 return {
  tag,children:[],attrs:{},className:'',textContent:'',
  setAttribute(key,value){this.attrs[key]=String(value);},
  append(...children){this.children.push(...children);}
 };
}
function withDocument(fn){
 const before=global.document;
 global.document={
  createElement:fakeNode,
  createElementNS:(_namespace,tag)=>fakeNode(tag)
 };
 try{return fn();}finally{global.document=before;}
}
test('playback rings represent the four actual modes in a stable order',()=>withDocument(()=>{
 const cards=playbackRings({playing_samples:20,modes:{direct_play:10,direct_stream:5,transcode:3,unknown:2}});
 assert.deepEqual(cards.map(x=>x.children[1].textContent),['Direct Play','Direct Stream','Transcodage','Mode inconnu']);
 assert.deepEqual(cards.map(x=>x.children[0].children[1].textContent),['50 %','25 %','15 %','10 %']);
 assert.equal(cards[0].children[0].children[0].children[1].attrs['stroke-dasharray'],'50 100');
}));
test('missing, empty and hostile counts do not render invented arcs',()=>withDocument(()=>{
 for(const [count,total] of [[0,0],[4,0],[-1,20],[30,20],[NaN,30]]){
  const card=playbackRing('Mode',count,total,'unknown');
  const svg=card.children[0].children[0];
  assert.equal(card.children[0].children[1].textContent,'—');
  assert.equal(svg.children.length,1,'no progress arc for unknown share');
 }
 const cards=playbackRings(null);
 assert.equal(cards.length,4);
 assert.ok(cards.every(x=>x.children[0].children[1].textContent==='—'));
}));