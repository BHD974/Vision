const {test}=require('node:test');
const assert=require('node:assert/strict');
const {fileName,safePoster,renderHistory,historyRow,artworkRenderDiagnostics}=require('../src/web/js/dom.js');
test('history strips Unix and Windows directory paths',()=>{
 assert.equal(fileName('/data/media/Film.mkv'),'Film.mkv');
 assert.equal(fileName('C:\\Media\\Film.mkv'),'Film.mkv');
 assert.equal(fileName(null),'');
});
test('poster URL rejects untrusted origins and credentials',()=>{
 assert.equal(safePoster('https://image.tmdb.org/t/p/w500/a.jpg'),'https://image.tmdb.org/t/p/w500/a.jpg');
 for(const url of ['http://image.tmdb.org/a','https://evil.example/a','https://user@image.tmdb.org/a'])assert.equal(safePoster(url),null);
});
test('history defaults to ten and expands then collapses',()=>{
 const rows=Array.from({length:20},(_,i)=>i);
 const list={replaceChildren(...items){this.items=items;}};
 const toggle={setAttribute(k,v){this[k]=v;}};
 renderHistory(list,toggle,rows,false);assert.equal(list.items.length,10);
 renderHistory(list,toggle,rows,true);assert.equal(list.items.length,20);
 renderHistory(list,toggle,rows,false);assert.equal(list.items.length,10);
 renderHistory(list,toggle,rows.slice(0,5),false);assert.equal(toggle.hidden,true);
});

test('collapsed history constructs only visible cards',()=>{
 const rows=Array.from({length:50},(_,i)=>i);
 const list={replaceChildren(...items){this.items=items;}};
 const toggle={setAttribute(){}};
 let built=0;
 const build=row=>{built++;return row;};
 renderHistory(list,toggle,rows,false,build);
 assert.equal(built,10);assert.equal(toggle.hidden,false);
 renderHistory(list,toggle,rows,true,build);
 assert.equal(built,60);assert.equal(list.items.length,50);
});

function fakeDocument(){
 return {createElement(){
  return {children:[],events:{},isConnected:false,
   append(...children){this.children.push(...children);},
   addEventListener(name,fn){this.events[name]=fn;},
   remove(){this.removed=true;}
  };
 }};
}
test('late artwork fallback never appends into a detached history row',async()=>{
 const previous=global.document;
 global.document=fakeDocument();
 try{
  let resolve;
  const pending=new Promise(done=>{resolve=done;});
  const row=historyRow('Title','Detail',null,'',()=>pending);
  row.isConnected=true;
  await Promise.resolve();
  row.isConnected=false;
  resolve('https://cdn-images.dzcdn.net/images/cover/test.jpg');
  await pending;
  await Promise.resolve();
  assert.equal(row.children[0].children.length,0);
 }finally{global.document=previous;}
});
test('native image failure triggers fallback and observes actual load',async()=>{
 const previous=global.document;
 global.document=fakeDocument();
 try{
  const before=artworkRenderDiagnostics();
  const row=historyRow('Title','Detail','/api/plex/poster/987654','',
   async()=> 'https://cdn-images.dzcdn.net/images/cover/test.jpg');
  row.isConnected=true;
  const frame=row.children[0];
  frame.children[0].events.error();
  await Promise.resolve();
  assert.equal(frame.children.length,2);
  frame.children[1].events.load();
  const after=artworkRenderDiagnostics();
  assert.equal(after.nativeErrors,before.nativeErrors+1);
  assert.equal(after.fallbackTriggers,before.fallbackTriggers+1);
  assert.equal(after.fallbackLoads,before.fallbackLoads+1);
 }finally{global.document=previous;}
});

test('artwork lookup counters survive recreation with session storage',async()=>{
 const {createMusicArtworkLoader}=require('../src/web/js/music-artwork.js');
 const previous=global.sessionStorage;
 const values=new Map();
 global.sessionStorage={getItem:key=>values.get(key)??null,setItem:(key,value)=>values.set(key,value)};
 try{
  const read=async()=>({matched:true,source:'deezer',imageUrl:'https://cdn-images.dzcdn.net/images/cover/test.jpg'});
  const load=createMusicArtworkLoader(read,128,()=>1000);
  await load({type:'track',artist:'Artist',album:'Album'});
  const restored=createMusicArtworkLoader(read,128,()=>2000).diagnostics();
  assert.equal(restored.attempts,1);
  assert.equal(restored.matched,1);
  assert.equal(restored.cacheEntries,0);
  assert.equal(createMusicArtworkLoader(read,128,()=>3601001).diagnostics().attempts,0);
  assert.ok(![...values.values()].join('').includes('Artist'));
 }finally{
  if(previous===undefined)delete global.sessionStorage;
  else global.sessionStorage=previous;
 }
});
