const {test}=require('node:test');
const assert=require('node:assert/strict');
const fs=require('node:fs');
const path=require('node:path');

test('stale Lidarr validation cannot re-enable add after profile changes or dialog close', async()=>{
 const source=fs.readFileSync(path.resolve(__dirname,'../src/web/js/lidarr.js'),'utf8');
 const listeners=new Map(),elements=new Map();
 class Node {
  constructor(tag='div') {this.tag=tag;this.children=[];this.value='';this.disabled=false;this.open=false;this.textContent='';}
  addEventListener(name,fn){listeners.set(this.id+':'+name,fn);}
  replaceChildren(...items){this.children=items;}
  append(...items){this.children.push(...items);}
  add(item){this.children.push(item);}
  setAttribute(name,value){this[name]=value;}
  showModal(){this.open=true;}
  close(){this.open=false;listeners.get(this.id+':close')?.();}
  get childElementCount(){return this.children.length;}
 }
 globalThis.document={
  createElement:tag=>new Node(tag),
  getElementById:id=>{
   if(!elements.has(id)){const node=new Node();node.id=id;elements.set(id,node);}
   return elements.get(id);
  }
 };
 globalThis.Option=class {constructor(label,value){this.label=label;this.value=value;}};
 const el=id=>document.getElementById(id);
 const respond=data=>({ok:true,json:async()=>data});
 const artist={artistName:'Example',foreignArtistId:'12345678-1234-1234-1234-123456789abc',alreadyAdded:false};
 let releaseValidation=null,validationCalls=0,addCalls=0;
 const originalFetch=globalThis.fetch;
 globalThis.fetch=async url=>{
  if(url==='/api/settings/lidarr')return respond({configured:true,url:'http://lidarr:8686'});
  if(url.startsWith('/api/lidarr/artists/search?'))return respond({results:[artist]});
  if(url==='/api/lidarr/options')return respond({
   qualityProfiles:[{id:1,name:'Lossless'}],
   metadataProfiles:[{id:2,name:'Full'},{id:4,name:'Alternative'}],
   rootFolders:[{id:3,path:'/music'}]
  });
  if(url==='/api/lidarr/artists/validate'){
   validationCalls++;
   if(validationCalls===1)return new Promise(resolve=>{releaseValidation=()=>resolve(respond({
    valid:true,foreignArtistId:artist.foreignArtistId,artistName:'Example',
    monitorWholeArtist:true,searchForMissingAlbums:false,rootFolderPath:'/music'
   }));});
   return respond({valid:true,foreignArtistId:artist.foreignArtistId,artistName:'Example',
    monitorWholeArtist:true,searchForMissingAlbums:false,rootFolderPath:'/music'});
  }
  if(url==='/api/lidarr/artists'){addCalls++;return respond({added:true,foreignArtistId:artist.foreignArtistId});}
  throw Error('Unexpected request: '+url);
 };
 try{
  const i18nUrl=require('node:url').pathToFileURL(path.resolve(__dirname,'../src/web/js/i18n.js')).href;
  const apiUrl=require('node:url').pathToFileURL(path.resolve(__dirname,'../src/web/api.js')).href;
  const moduleSource=source.replace("'./i18n.js'",JSON.stringify(i18nUrl)).replace("'../api.js'",JSON.stringify(apiUrl));
  const url='data:text/javascript,'+encodeURIComponent(moduleSource);
  const {createLidarr}=await import(url);
  const component=createLidarr(()=>true,()=>{});
  await component.loadLidarrSettingsStatus();
  el('lidarr-query').value='Example';
  el('lidarr-kind').value='artist';
  await listeners.get('lidarr-search-form:submit')({preventDefault(){}});
  const card=el('lidarr-results').children[0];
  const action=card.children[1].children.at(-1);
  action.children=[];
  action.id='artist-action';
  action.addEventListener('click',()=>{});
  // The actual search result callback was installed before its ID was assigned.
  // Read it through the stored handler by matching the registered click entry.
  const handlers=[...listeners.entries()].filter(([name])=>name.endsWith(':click')&&!name.startsWith('lidarr-'));
  assert.ok(handlers.length>0);
  handlers[0][1]();
  await new Promise(resolve=>setImmediate(resolve));
  assert.equal(el('lidarr-confirm-dialog').open,true);
  for(const [name,value] of [['quality','1'],['metadata','2'],['root','3']])
   el('lidarr-'+name+'-profile').value=value;
  const verification=listeners.get('lidarr-confirm-verify:click')();
  assert.ok(releaseValidation);
  el('lidarr-metadata-profile').value='4';
  listeners.get('lidarr-metadata-profile:change')();
  releaseValidation();
  await verification;
  assert.equal(el('lidarr-confirm-button').disabled,true);
  assert.equal(addCalls,0);
  await listeners.get('lidarr-confirm-verify:click')();
  assert.equal(el('lidarr-confirm-button').disabled,false);
  el('lidarr-confirm-dialog').close();
  assert.equal(el('lidarr-confirm-button').disabled,true);
  await listeners.get('lidarr-confirm-button:click')();
  assert.equal(addCalls,0);
 }finally{
  globalThis.fetch=originalFetch;
  delete globalThis.document;
  delete globalThis.Option;
 }
});
