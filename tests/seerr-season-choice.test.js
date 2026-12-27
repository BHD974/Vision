const {test}=require('node:test');
const assert=require('node:assert/strict');
const {seasonOptions,selectedSeasons}=require('../src/web/js/seerr.js');

test('Seerr never widens an empty or ambiguous choice to the complete series',()=>{
 const rows=[3,0,2,2,1,-1,'4'].map(seasonNumber=>({seasonNumber}));
 const options=seasonOptions(rows);
 assert.deepEqual(options,[1,3]);
 assert.equal(selectedSeasons(options,false,[]),null);
 assert.equal(selectedSeasons(options,true,[1]),null);
 assert.equal(selectedSeasons(options,false,[2]),null);
 assert.equal(selectedSeasons(options,false,[3,3]),null);
 assert.deepEqual(selectedSeasons(options,false,[3,1]),{seasons:[1,3]});
 assert.deepEqual(selectedSeasons(options,true,[]),{});
});

test('direct season preview and final request use the same selected numbers',async t=>{
 const {createSeerr}=require('../src/web/js/seerr.js');
 const previous=global.document;
 t.after(()=>{if(previous===undefined)delete global.document;else global.document=previous;});
 const elements=new Map();
 function element(){
  return {children:[],listeners:{},checked:false,open:false,value:'',
   append(...items){this.children.push(...items);},
   get options(){return this.children;},replaceChildren(){this.children=[];},
   addEventListener(event,fn){this.listeners[event]=fn;},
   showModal(){this.open=true;},close(){this.open=false;this.listeners.close?.();}
  };
 }
 function el(id){if(!elements.has(id))elements.set(id,element());return elements.get(id);}
 global.document={dispatchEvent(){},getElementById:el,createElement:element,createTextNode:text=>({textContent:text})};
 const writes=[],checks=[];
 t.mock.method(globalThis,'fetch',async(url,options)=>{
  const body=options.body?JSON.parse(options.body):{};
  if(url.endsWith('/validate')){
   checks.push(body);
   return Response.json({valid:true,availabilityVerified:true,mediaId:7,mediaType:'tv',accountId:2,
    seasonOptions:[{seasonNumber:1},{seasonNumber:3}],requestPreview:{seasons:body.seasons??'all'}});
  }
  if(url.includes('/destinations?'))return Response.json({destinations:[{serverId:0,rootFolder:'/media',isDefault:true}]});
  if(url.endsWith('/preflight-seerr'))return Response.json({proposalId:'sample',readyForHumanConfirmation:true,
   humanSessionRequired:true,gatewayExecutionAllowed:false,reviewPhase:'approved_not_executed',
   target:{source:'tmdb',mediaType:'series',externalId:7},seasons:[3]});
  if(url.endsWith('/execute-seerr')){writes.push(body);return Response.json({execution:{state:'submitted',requestId:12}});}
  if(url.endsWith('/request')){writes.push(body);return Response.json({submitted:true,requestId:11});}
  return {ok:true,json:async()=>({results:[]})};
 });
 const ui=createSeerr(()=>true,()=>{});
 assert.equal(await ui.previewDiscoveryMedia({id:7,mediaType:'tv',title:'Demo'}),true);
 const submit=el('seerr-confirm-submit').listeners.click;
 await submit();
 assert.equal(writes.length,0);
 const third=el('seerr-confirm-seasons').children[3].children[0];
 third.checked=true;third.listeners.change();
 await submit();
 // Let both background refreshes consume their mocked JSON before restoring the DOM.
 await new Promise(resolve=>setImmediate(resolve));
 assert.deepEqual(checks[1].seasons,[3]);
 assert.equal(writes.length,1);
 assert.deepEqual(writes[0].seasons,[3]);
 assert.equal(writes[0].serverId,0);
 assert.equal(writes[0].confirmation.accountId,2);
 const item={id:'sample',status:'approved',expiresAt:Date.now()/1000+120,input:{
  kind:'seerr_request',title:'Demo',target:{source:'tmdb',mediaType:'series',externalId:7}}};
 assert.equal(await ui.previewApprovedMedia(item,{},()=>true),false);
 item.input.seasons=[3];
 assert.equal(await ui.previewApprovedMedia(item,{},()=>true),true);
 assert.deepEqual(checks.at(-1).seasons,[3]);
 assert.equal(el('seerr-confirm-seasons').hidden,true);
 await submit();
 await new Promise(resolve=>setImmediate(resolve));
 assert.deepEqual(writes[1].seasons,[3]);
});
