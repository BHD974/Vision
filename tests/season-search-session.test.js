const {test}=require('node:test');
const assert=require('node:assert/strict');
const {createSeasonSearch}=require('../src/web/js/season-search.js');
test('stale or detached season search buttons cannot start requests',async()=>{
 const previousDocument=global.document,previousFetch=global.fetch;
 let calls=0;
 const node=()=>({setAttribute(key,value){this[key]=value;},isConnected:true,disabled:false,addEventListener(name,fn){this[name]=fn;}});
 global.document={createElement:node};
 global.fetch=async()=>{calls++;throw Error('unexpected request');};
 try{
  for(const current of [true,false]){
   const buttons=createSeasonSearch({id:1,item:{},request:1,picker:node(),seasons:new Map(),inventory:{},settings:{},isCurrent:()=>current});
   for(const button of [buttons.packSearch,buttons.prowlarrSeasonSearch,buttons.seasonSearch]){
    assert.ok(button['data-i18n']);
    button.isConnected=!current;await button.click();
    button.isConnected=true;button.disabled=true;await button.click();
   }
  }
  assert.equal(calls,0);
 }finally{global.document=previousDocument;global.fetch=previousFetch;}
});
