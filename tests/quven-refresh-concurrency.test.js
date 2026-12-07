const {test}=require('node:test');
const assert=require('node:assert/strict');
const {createQuven}=require('../src/web/js/quven.js');

test('duplicate Quven refreshes preserve active request ownership',async()=>{
 const nodes=new Map();
 const previousDocument=global.document, previousFetch=global.fetch;
 global.document={getElementById(id){
  if(!nodes.has(id)) nodes.set(id,{disabled:false,textContent:'',
   addEventListener(){},replaceChildren(){},append(){},setAttribute(){},removeAttribute(){}});
  return nodes.get(id);
 }};
 try{
  for(const [method,buttonId,count] of [
   ['loadQuvenOverview','quven-overview-refresh',3],
   ['loadQuvenSessions','quven-sessions-refresh',1]
  ]){
   for(const ok of [true,false]){
    const pending=[];
    global.fetch=()=>new Promise(resolve=>pending.push(resolve));
    const quven=createQuven(()=>true);
    const button=document.getElementById(buttonId);
    const first=quven[method]();
    assert.equal(button.disabled,true);
    await quven[method]();
    assert.equal(pending.length,count);
    for(const resolve of pending) resolve({ok,json:async()=>({items:[],error:'Unavailable'})});
    await first;
    assert.equal(button.disabled,false);
   }
  }
 }finally{global.document=previousDocument;global.fetch=previousFetch;}
});
