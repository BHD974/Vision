const {test}=require('node:test');
const assert=require('node:assert/strict');
const {createRadarrLibrary}=require('../src/web/js/radarr-library.js');
const {createSonarrLibrary}=require('../src/web/js/sonarr-library.js');
test('library responses from previous sessions cannot populate catalogs',async()=>{
 const nodes=new Map(),pending=[],oldDocument=global.document,oldFetch=global.fetch;
 global.document=new EventTarget();
 global.document.querySelectorAll=()=>[];
 global.document.getElementById=id=>{
  if(!nodes.has(id))nodes.set(id,{disabled:false,textContent:'',value:'',addEventListener(){},replaceChildren(){},setAttribute(){},removeAttribute(){}});
  return nodes.get(id);
 };
 global.fetch=()=>new Promise(resolve=>pending.push(resolve));
 const noop=()=>{};
 try{
  const radarr=createRadarrLibrary(()=>true,noop,noop,noop,noop,noop);
  const sonarr=createSonarrLibrary(()=>true,{},noop,noop,noop);
  for(const [load,clear,read,key,field,button] of [
   [radarr.loadRadarrMovies,radarr.clearRadarrLibrary,radarr.readRadarrLibrary,'libraryMovies','movies','vision-load'],
   [sonarr.loadSonarrSeries,sonarr.clearSonarrLibrary,sonarr.readSonarrLibrary,'sonarrSeries','series','series-refresh']
  ]){
   const old=load();clear();const fresh=load();
   pending.shift()({ok:true,json:async()=>({[field]:[{id:1}]})});await old;
   document.dispatchEvent(new Event('vision:language'));
   assert.deepEqual(read()[key],[]);
   assert.equal(pending.length,1);
   assert.equal(nodes.get(button).disabled,true);
   pending.shift()({ok:false,json:async()=>({error:'offline'})});await fresh;
   assert.equal(nodes.get(button).disabled,false);
  }
 }finally{global.document=oldDocument;global.fetch=oldFetch;}
});
