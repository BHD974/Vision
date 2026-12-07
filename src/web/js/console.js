import { apiFetch } from '../api.js';
import { localModuleVisibilityReport } from './module-visibility.js';

const ALLOWED=new Set(['artwork','modules','help','version','status','validate','integrations','notifications','discovery','gateway','seerr','report','gotify-test','gotify-test-movie','gotify-test-series','gotify-test-anime','clear']);
const IMPORT_TESTS=Object.freeze({'gotify-test-movie':'movie','gotify-test-series':'series','gotify-test-anime':'anime'});
export async function sendGotifyTest(kind, signal) {
 const response=await apiFetch(kind?'/api/gotify/test-import/'+kind:'/api/gotify/test-message',{method:'POST',credentials:'same-origin',cache:'no-store',signal});
 if(response.status===404&&kind)throw Error('Aucun import correspondant dans la fenêtre de recherche.');
 if(response.status===408||response.status===504)throw Error('Recherche expirée. Vérifier Gotify avant de réessayer.');
 if(!response.ok)throw Error('Envoi non confirmé (HTTP '+response.status+'). Vérifier Gotify avant de réessayer.');
 const data=await response.json();
 if(data.sent!==true)throw Error('Envoi non confirmé. Vérifier Gotify avant de réessayer.');
 return {sent:true,notes:'Gotify a confirmé la création du message. Réception sur le téléphone à vérifier.'};
}
// Keep independent read-only diagnostic results even if one endpoint fails.
export async function collectReport(read,signal,localChecks){
 const report={};
 for(const [name,path] of Object.entries({
  integrations:'/api/settings/console/validate',
  notifications:'/api/settings/console/notifications',
  discovery:'/api/settings/console/discovery',
  gateway:'/api/settings/console/gateway',
  seerr:'/api/settings/console/seerr'
 })){
  if(signal.aborted){report[name]={checks:[{check:name,status:'SKIP',explanation:'Délai global dépassé.'}]};continue;}
  try{
   const value=await read(path,signal);
   const object=value&&typeof value==='object'&&!Array.isArray(value);
   const checks=object&&Array.isArray(value.checks)&&value.checks.length>0
    &&value.checks.every(check=>check&&typeof check==='object'
     &&['PASS','FAIL','WARN','SKIP'].includes(check.status));
   const summary=name==='notifications'&&object&&['PASS','FAIL','WARN','SKIP'].includes(value.status);
   report[name]=checks||summary?value
    :{checks:[{check:name,status:'FAIL',explanation:'Réponse du diagnostic invalide.'}]};
  }catch{report[name]={checks:[{check:name,status:'FAIL',explanation:'Diagnostic indisponible ou expiré.'}]};}
 }
 if(localChecks&&!signal.aborted){
  for(const [name,check] of Object.entries(localChecks)){
   try{report[name]=check();}catch{report[name]={checks:[{check:name,status:'FAIL',explanation:'Diagnostic local indisponible.'}]};}
  }
 }
 return report;
}
const MAX_OUTPUT=24000;
const HELP='artwork · modules · help · version · status · validate · integrations · notifications · discovery · gateway · seerr · report · gotify-test · gotify-test-movie · gotify-test-series · gotify-test-anime · clear';
/** Read-only browser-session artwork health, with no external service calls. */
export function localArtworkReport(win=window){
 let snapshot=null;
 try{
  win.dispatchEvent(new CustomEvent('vision-artwork-diagnostic',{
   detail:{resolve:result=>{snapshot=result;}}
  }));
 }catch{return {schemaVersion:1,mode:'local-observation',readOnly:true,
  checks:[{check:'Artwork Monitoring',status:'FAIL',explanation:'Diagnostic local indisponible.'}]};}
 if(!snapshot)return {schemaVersion:1,mode:'local-observation',readOnly:true,
  checks:[{check:'Artwork Monitoring',status:'SKIP',explanation:'Le module Monitoring n est pas charge dans cette session.'}]};
 const keys=['cacheEntries','activeLookups','queuedLookups','attempts','matched','missing','cacheHits'];
 let capacity=null,concurrency=null,values={};
 try{
  capacity=snapshot&&typeof snapshot==='object'?snapshot.capacity:null;
  concurrency=snapshot&&typeof snapshot==='object'?snapshot.concurrency:null;
  values=Object.fromEntries(keys.map(key=>[key,snapshot&&typeof snapshot==='object'?snapshot[key]:null]));
 }catch{
  return {schemaVersion:1,mode:'local-observation',readOnly:true,
   checks:[{check:'Artwork Monitoring',status:'FAIL',explanation:'Diagnostic local invalide.'}]};
 }
 const valid=Number.isSafeInteger(capacity)&&capacity>0&&capacity<=1024
  &&Number.isSafeInteger(concurrency)&&concurrency>0&&concurrency<=8
  &&Object.values(values).every(value=>Number.isSafeInteger(value)&&value>=0)
  &&values.cacheEntries<=capacity&&values.activeLookups<=concurrency
  &&values.matched+values.missing<=values.attempts;
 const counts=(source,keys)=>Object.fromEntries(keys.filter(key=>
  Number.isSafeInteger(source?.[key])&&source[key]>=0).map(key=>[key,source[key]]));
 const reasons=counts(snapshot,['ineligible','capacityRejected','requestErrors','ambiguous','invalidCover','noExactMatch']);
 const render=counts(snapshot.render,['nativeLoads','nativeErrors','fallbackTriggers','fallbackLoads','fallbackErrors','fallbackUnavailable']);
 return {schemaVersion:1,mode:'local-observation',readOnly:true,scope:'current_browser_session',
  ...(valid?{reasons,render}:{}),
  ...(valid?{capacity,concurrency,...values}:{}),checks:[{check:'Cache et requêtes des pochettes',
   status:valid?'PASS':'FAIL',explanation:valid
    ?'Compteurs locaux cohérents ; disponibilité des pochettes Plex non vérifiée.'
    :'Compteurs locaux incohérents ou incomplets.'},
   ...(valid?[{check:'Correspondances Deezer observées',
    status:values.matched+values.missing===0?'SKIP':values.missing>0?'WARN':'PASS',
    explanation:values.matched+values.missing===0
     ?'Aucune recherche terminée dans cette session.'
     :values.missing>0?'Des recherches sont restées sans pochette ; affichage réel non vérifié.'
      :'Correspondances trouvées ; affichage réel non vérifié.'}]:[])]};
}
export function browserModuleReport(doc,win){
 let store=null;
 try{store=win.localStorage;}catch{}
 return localModuleVisibilityReport(doc,store);
}
export function createConsole(isAuthenticated){
 const element=id=>document.getElementById(id);
 const output=element('console-output'),feedback=element('console-feedback');
 const selector=element('console-command'),execute=element('console-execute');
 const runAll=element('console-run');
 let current=null,serial=0,controller=null;
 function busy(value){execute.disabled=value;runAll.disabled=value;}
 function clear(){serial++;controller?.abort();controller=null;current=null;output.textContent='';feedback.textContent='Aucune commande exécutée.';busy(false);}
 async function read(path,signal){
  const response=await apiFetch(path,{credentials:'same-origin',cache:'no-store',signal});
  if(!response.ok)throw Error('Diagnostic indisponible (HTTP '+response.status+')');
  return response.json();
 }
 async function run(command){
  if(!isAuthenticated())return;
  if(!ALLOWED.has(command)){feedback.textContent='Commande interdite.';return;}
  if(command==='clear'){clear();return;}
  if(controller)return;
  const importTest=Object.hasOwn(IMPORT_TESTS,command);
  if((command==='gotify-test'||importTest)&&!confirm('Envoyer une notification de test sur Gotify maintenant ?'))return;
  const token=++serial;
  controller=new AbortController();
  const signal=controller.signal;
  const activeController=controller;
  const timer=setTimeout(()=>activeController.abort(),120000);
  current=null;output.textContent='';busy(true);feedback.textContent='Diagnostic en cours…';
  try{
   let result;
   if(command==='help')result={commands:HELP,notes:'Diagnostics uniquement. Aucun accès au système.'};
   else if(command==='artwork')result=localArtworkReport();
   else if(command==='modules')result=browserModuleReport(document,window);
   else if(command==='gotify-test'||importTest){
    result=await sendGotifyTest(importTest?IMPORT_TESTS[command]:null,signal);
   } else if(command==='version'||command==='validate'||command==='integrations'||command==='status') {
    const data=await read('/api/settings/console/validate',signal);
    result=command==='version'?{version:data.version}:command==='status'?{version:data.version,mode:data.mode}:data;
   } else if(command==='notifications') result=await read('/api/settings/console/notifications',signal);
   else if(command==='discovery') result=await read('/api/settings/console/discovery',signal);
   else if(command==='gateway') result=await read('/api/settings/console/gateway',signal);
   else if(command==='seerr') result=await read('/api/settings/console/seerr',signal);
   else result=await collectReport(read,signal,{
    artwork:()=>localArtworkReport(),modules:()=>browserModuleReport(document,window)
   });
   if(token!==serial||!isAuthenticated())return;
   current=result;
   const content=JSON.stringify(result,null,2);
   output.textContent=content.length<=MAX_OUTPUT?content:content.slice(0,MAX_OUTPUT)+'\n[rapport tronqué]';
   feedback.textContent='Commande '+command+' terminée.';
  }catch(error){if(token===serial)feedback.textContent=(command==='gotify-test'||importTest)?(error.name==='AbortError'?'Recherche expirée. Vérifier Gotify avant de réessayer.':error.message):'Impossible de terminer le diagnostic.';}
  finally{clearTimeout(timer);if(token===serial){controller=null;busy(false);}}
 }
 element('console-form').addEventListener('submit',event=>{event.preventDefault();void run(selector.value);});
 element('console-run').addEventListener('click',()=>void run('report'));
 element('console-clear').addEventListener('click',clear);
 element('console-copy').addEventListener('click',async()=>{
  if(current===null){feedback.textContent='Aucun rapport à copier.';return;}
  try{await navigator.clipboard.writeText(JSON.stringify(current,null,2));feedback.textContent='Rapport copié.';}
  catch{feedback.textContent='Copie impossible dans ce navigateur.';}
 });
 element('console-export').addEventListener('click',()=>{
  if(current===null){feedback.textContent='Aucun rapport à exporter.';return;}
  const file=new Blob([JSON.stringify(current,null,2)],{type:'application/json'});
  const url=URL.createObjectURL(file);
  const link=document.createElement('a');link.href=url;link.download='vision-diagnostic.json';
  link.click();URL.revokeObjectURL(url);
 });
 return {clear,run};
}
