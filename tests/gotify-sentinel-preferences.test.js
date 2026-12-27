const {test}=require('node:test');
const assert=require('node:assert/strict');
const {readFileSync}=require('node:fs');
const {createGotify}=require('../src/web/js/gotify.js');

test('Sentinel exposes a separate accessible default-off notification switch',()=>{
 const html=readFileSync('src/dashboard.html','utf8');
 const input=html.match(/<input\b(?=[^>]*\sid="gotify-pref-sentinel"(?:\s|\/?>))[^>]*>/)?.[0];
 assert.ok(input,'Sentinel switch must exist');
 assert.match(input,/\stype="checkbox"/);
 assert.match(input,/\srole="switch"/);
 assert.doesNotMatch(input,/\schecked(?=\s|=|\/?>)/);
 assert.match(html,/for="gotify-pref-sentinel"/);
});

test('Sentinel opt-in loads, saves, confirms activation and clears on logout',async t=>{
 const nodes=new Map();
 function get(id){
  if(!nodes.has(id))nodes.set(id,{
   checked:false,disabled:false,value:'',dataset:{},listeners:{},
   options:[{value:'5'}],elements:[],reset(){},replaceChildren(){},
   addEventListener(type,handler){this.listeners[type]=handler;}
  });
  return nodes.get(id);
 }
 get('notification-categories').dataset.loaded='1';
 get('notification-categories-save').disabled=true;
 let authenticated=true,accepted=true,confirmations=0,posts=0;
 let stored={
  enabled:true,deliveryEnabled:true,intervalMinutes:5,
  sources:{radarr:false,sonarr:false,lidarr:false},priority:5,
  groupNotifications:false,summaryItems:10,sentinelAlerts:true
 };
 const fixture={
  document:{getElementById:get},
  confirm:()=>{confirmations++;return accepted;},
  fetch:async(path,options={})=>{
   if(path==='/api/gotify/preferences'){
    if(options.method==='POST'){posts++;stored=JSON.parse(options.body);}
    return Response.json(stored);
   }
   if(path==='/api/gotify/deliveries')return Response.json({});
   throw Error('Unexpected request: '+path);
  }
 };
 for(const [key,value] of Object.entries(fixture)){
  const original=Object.getOwnPropertyDescriptor(globalThis,key);
  t.after(()=>original?Object.defineProperty(globalThis,key,original):delete globalThis[key]);
  Object.defineProperty(globalThis,key,{value,configurable:true,writable:true});
 }
 // Delivery counters are optional in this fixture.
 get('gotify-collector-sources').replaceChildren=()=>{};
 fixture.document.createElement=()=>({append(){},textContent:'',className:''});
 get('gotify-collector-sources').append=()=>{};
 const ui=createGotify(()=>authenticated);
 const toggle=get('gotify-pref-sentinel');
 const save=()=>get('gotify-pref-save').listeners.click();
 await ui.loadPreferences();
 assert.equal(toggle.checked,true);
 toggle.checked=false;
 await save();
 assert.equal(stored.sentinelAlerts,false);
 assert.equal(posts,1);
 assert.equal(confirmations,0);
 toggle.checked=true;
 accepted=false;
 await save();
 assert.equal(posts,1);
 assert.equal(toggle.checked,false);
 toggle.checked=true;
 accepted=true;
 await save();
 assert.equal(stored.sentinelAlerts,true);
 assert.equal(posts,2);
 assert.equal(confirmations,2);
 authenticated=false;
 ui.clearGotifyPrivateData();
 assert.equal(toggle.checked,false);
 authenticated=true;
 get('notification-categories').dataset.loaded='1';
 get('notification-categories-save').disabled=true;
 delete stored.sentinelAlerts;
 await ui.loadPreferences();
 assert.equal(toggle.checked,false);
});
