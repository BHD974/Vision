const {test}=require('node:test');
const assert=require('node:assert/strict');
const {createQuven}=require('../src/web/js/quven.js');

test('old Quven settings response cannot overwrite a new session',async()=>{
 const nodes=new Map(), previousDocument=global.document, previousFetch=global.fetch;
 const pending=[];
 global.document={getElementById(id){
  if(!nodes.has(id))nodes.set(id,{value:'',disabled:false,textContent:'',
   addEventListener(){},replaceChildren(){this.textContent='';},setAttribute(){},removeAttribute(){}});
  return nodes.get(id);
 }};
 global.fetch=()=>new Promise(resolve=>pending.push(resolve));
 try{
  const quven=createQuven(()=>true);
  const old=quven.loadQuvenSettingsStatus();
  quven.clearQuvenPrivateData();
  const fresh=quven.loadQuvenSettingsStatus();
  pending[1]({ok:true,json:async()=>({url:'https://new.example',configured:true})});
  await fresh;
  pending[0]({ok:true,json:async()=>({url:'https://old.example',configured:false})});
  await old;
  assert.equal(nodes.get('quven-url').value,'https://new.example');
  assert.match(nodes.get('quven-feedback').textContent,/configuré/);
 }finally{global.document=previousDocument;global.fetch=previousFetch;}
});
