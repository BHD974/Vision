const {test}=require('node:test');
const assert=require('node:assert/strict');
const fs=require('node:fs');
test('Quven improvement results expose only safe presentation fields',async()=>{
 const {improvementRows}=await import('../src/web/js/quven-improvable.js');
 assert.deepEqual(improvementRows(null),[]);
 const rows=improvementRows({items:[
  {title:'Dark',kind:'Show',year:2017,posterUrl:'https://image.tmdb.org/t/p/w342/poster.jpg',
   path:'/private/media',key:'qvn_secret',findings:[{reason:'low_resolution',count:8,quality:'720p'}]},
  {title:'Incomplete',kind:'Movie',findings:[]},{title:null,kind:'Movie',findings:[]}
 ]});
 assert.equal(rows.length,2);
 assert.equal(rows[0].title,'Dark');
 assert.match(rows[0].detail,/8/);
 assert.equal(rows[0].subtitle,'Show · 2017');
 assert.equal(JSON.stringify(rows).includes('/private/media'),false);
 assert.equal(JSON.stringify(rows).includes('qvn_secret'),false);
});
test('Quven improvements route and UI are explicitly bundled and read only',()=>{
 const app=fs.readFileSync('src/app.rs','utf8');
 const assets=fs.readFileSync('src/http/static_assets.rs','utf8');
 const doctor=fs.readFileSync('src/web/js/media-doctor.js','utf8');
 const html=fs.readFileSync('src/dashboard.html','utf8');
 const client=fs.readFileSync('src/web/js/quven-improvable.js','utf8');
 assert.match(app,/\/api\/quven\/improvable\//);
 assert.match(app,/\/web\/js\/quven-improvable\.js/);
 const quvenAssets=fs.readFileSync('src/http/static_assets/quven.rs','utf8');
 assert.match(assets,/mod quven;/);
 assert.match(quvenAssets,/include_str!\("\.\.\/\.\.\/web\/js\/quven-improvable\.js"\)/);
 assert.match(doctor,/createQuvenImprovable\(isAuthenticated\)/);
 for(const id of ['quven-improvable-refresh','quven-improvable-library','quven-improvable-reason',
  'quven-improvable-language','quven-improvable-status','quven-improvable-list',
  'quven-improvable-prev','quven-improvable-next','quven-improvable-more'])
  assert.ok(html.includes('id="'+id+'"'),id);
 assert.doesNotMatch(client,/innerHTML|outerHTML|insertAdjacentHTML|method:'POST'|method:"POST"/);
});

test('Quven filter changes invalidate in-flight results and do not display stale media',async()=>{
 const {createQuvenImprovable}=await import('../src/web/js/quven-improvable.js');
 const {activateI18n,createI18n}=await import('../src/web/js/i18n.js');
 const savedDocument=globalThis.document,savedFetch=globalThis.fetch,savedOption=globalThis.Option;
 const nodes=new Map();
 class Element {
  constructor(id){this.id=id;this.disabled=false;this.hidden=false;this.value='';this.textContent='';this.handlers=new Map();}
  addEventListener(name,fn){this.handlers.set(name,fn);}
  replaceChildren(){}
  add(){}
  querySelector(){return null;}
  trigger(name){return this.handlers.get(name)?.();}
 }
 globalThis.document=new EventTarget();
 document.getElementById=id=>{
  if(!nodes.has(id))nodes.set(id,new Element(id));
  return nodes.get(id);
 };
 globalThis.Option=class {constructor(title,value){this.title=title;this.value=value;}};
 let finish;
 globalThis.fetch=()=>new Promise(resolve=>{finish=resolve;});
 const library=document.getElementById('quven-improvable-library');
 const reason=document.getElementById('quven-improvable-reason');
 library.value='12345678-1234-1234-1234-123456789abc';
 reason.value='low_resolution';
 try{
  createQuvenImprovable(()=>true);
  const request=document.getElementById('quven-improvable-refresh').trigger('click');
  assert.equal(document.getElementById('quven-improvable-refresh').disabled,true);
  reason.value='redundant_version';
  reason.trigger('change');
  assert.equal(document.getElementById('quven-improvable-refresh').disabled,false);
  finish({ok:true,json:async()=>({items:[{title:'Stale',kind:'Movie',findings:[]}],page:1,pageSize:50,totalCount:1})});
  await request;
  assert.equal(document.getElementById('quven-improvable-list').textContent,'');
  assert.equal(document.getElementById('quven-improvable-next').disabled,true);
  assert.match(document.getElementById('quven-improvable-status').textContent,/Critère modifié/);
  const engine=createI18n({en:{'quven.review.selectionChanged':'Criterion changed.'}},'en');
  activateI18n(engine);
  document.dispatchEvent(new Event('vision:language'));
  assert.equal(document.getElementById('quven-improvable-status').textContent,'Criterion changed.');
 }finally{
  activateI18n(null);
  globalThis.document=savedDocument;
  globalThis.fetch=savedFetch;
  globalThis.Option=savedOption;
 }
});
