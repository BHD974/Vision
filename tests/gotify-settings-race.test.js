const {test}=require('node:test');
const assert=require('node:assert/strict');
const {createGotify}=require('../src/web/js/gotify.js');
test('Gotify status refresh cannot unlock a pending test notification',async()=>{
 const nodes=new Map(),pending=[],oldDocument=global.document,oldFetch=global.fetch,oldConfirm=global.confirm;
 global.document={getElementById(id){
  if(!nodes.has(id))nodes.set(id,{value:'',disabled:false,textContent:'',addEventListener(_,fn){this.click=fn;}});
  return nodes.get(id);
 }};
 global.confirm=()=>true;
 global.fetch=()=>new Promise(resolve=>pending.push(resolve));
 const response=data=>({ok:true,json:async()=>data});
 try{
  const gotify=createGotify(()=>true);
  const initial=gotify.loadGotifySettingsStatus();
  pending[0](response({configured:true}));await initial;
  const stale=gotify.loadGotifySettingsStatus();
  const sending=nodes.get('gotify-send-test').click();
  pending[1](response({configured:true}));await stale;
  await gotify.loadGotifySettingsStatus();
  assert.equal(nodes.get('gotify-send-test').disabled,true);
  await nodes.get('gotify-send-test').click();
  assert.equal(pending.length,3);
  pending[2](response({sent:true}));await sending;
  assert.equal(nodes.get('gotify-send-test').disabled,false);
  assert.match(nodes.get('gotify-feedback').textContent,/envoyée/);
 }finally{global.document=oldDocument;global.fetch=oldFetch;global.confirm=oldConfirm;}
});
