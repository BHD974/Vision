import {translate as tr} from './i18n.js';
import {apiFetch} from '/web/api.js';

export function mountJarvisInstructions(){
 const form=document.getElementById('jarvis-instructions-form');
 const native=document.getElementById('jarvis-native');
 const enabled=document.getElementById('jarvis-custom-enabled');
 const custom=document.getElementById('jarvis-custom');
 const save=document.getElementById('jarvis-instructions-save');
 const count=document.getElementById('jarvis-instructions-count');
 const feedback=document.getElementById('jarvis-instructions-feedback');
 const endpoint='/api/settings/gateway/instructions';
 let generation=0,loaded=false,busy=false,dirty=false;
 const authenticated=()=>!document.body.classList.contains('auth-gate');
 function controls(){
  const bytes=new TextEncoder().encode(custom.value).length;
  count.textContent=bytes+' / 8000 B';
  native.disabled=enabled.disabled=custom.disabled=!loaded||busy;
  save.disabled=!loaded||busy||!dirty||bytes>8000;
 }
 function show(data){
  native.checked=data.nativeEnabled===true;
  enabled.checked=data.customEnabled===true;
  custom.value=data.custom||'';
  loaded=true;dirty=false;
 }
 async function request(options){
  const response=await apiFetch(endpoint,{credentials:'same-origin',cache:'no-store',...options});
  if(!response.ok)throw Error('HTTP '+response.status);
  return response.json();
 }
 function clear(){
  generation++;loaded=busy=dirty=false;
  native.checked=enabled.checked=false;custom.value='';feedback.textContent='';controls();
 }
 async function refresh(){
  if(!authenticated()||busy||dirty)return;
  const epoch=++generation;
  busy=true;controls();
  try{
   const data=await request();
   if(epoch===generation&&authenticated()){show(data);feedback.textContent='';}
  }catch{
   if(epoch===generation)feedback.textContent=tr('jarvis.instructions.loadFailure','Unable to load instructions.');
  }finally{if(epoch===generation){busy=false;controls();}}
 }
 form.addEventListener('input',()=>{dirty=true;controls();});
 form.addEventListener('submit',async event=>{
  event.preventDefault();
  if(!authenticated()||save.disabled)return;
  const epoch=++generation;
  busy=true;controls();
  try{
   const data=await request({method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({nativeEnabled:native.checked,customEnabled:enabled.checked,custom:custom.value})});
   if(epoch===generation&&authenticated()){show(data);feedback.textContent=tr('jarvis.instructions.saved','Instructions saved.');}
  }catch{
   if(epoch===generation)feedback.textContent=tr('jarvis.instructions.saveFailure','Unable to save instructions.');
  }finally{if(epoch===generation){busy=false;controls();}}
 });
 controls();
 return {refresh,clear};
}
