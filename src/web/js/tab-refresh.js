// A page visit schedules only relevant reads, including read-only analyses when configured.
const PAGES=new Set(['dashboard','bibliotheque','series','libraries','storage','doctor','downloads','demandes','discovery','approbations','musique','monitoring','historique','parametres','integrations','options','modules','console','compte','notifications','jarvis']);
export function pageFromHash(hash) {
 const name=typeof hash==='string'&&hash.startsWith('#')?hash.slice(1):'';
 return PAGES.has(name)?name:'dashboard';
}
const DEFAULT_COOLDOWN_MS=30000;
export function createTabRefresh(isAuthenticated,tasks,{
 now=()=>Date.now(),cooldownMs=DEFAULT_COOLDOWN_MS,cooldowns={}
}={}) {
 const inFlight=new Map(),lastStarted=new Map();
 let activePage=null,session=0;
 function open(hash) {
  if(!isAuthenticated()){reset();return;}
  const page=pageFromHash(hash);
  const visiblePage=page==='parametres'?'integrations':page;
  if(visiblePage===activePage)return;
  activePage=visiblePage;
  for(const [key,task] of Object.entries(tasks[page]||tasks[visiblePage]||{})) {
   const time=now(),override=cooldowns[key];
   const duration=Number.isFinite(override)&&override>=0?override:cooldownMs;
   const previous=lastStarted.get(key);
   if(inFlight.has(key)||(previous!==undefined&&time>=previous&&time-previous<duration))continue;
   const ticket={session};
   inFlight.set(key,ticket);lastStarted.set(key,time);
   Promise.resolve().then(()=>{
    if(ticket.session!==session)return;
    if(!isAuthenticated()){
     if(inFlight.get(key)===ticket)lastStarted.delete(key);
     return;
    }
    if(activePage!==visiblePage && !Object.hasOwn(tasks[activePage]||{},key)){
     if(inFlight.get(key)===ticket)lastStarted.delete(key);
     return;
    }
    return task();
   }).catch(()=>{
    // Modules display their own errors; never log upstream bodies or credentials.
    if(inFlight.get(key)===ticket) {
     lastStarted.delete(key);
     console.warn('Actualisation impossible : '+key);
    }
   }).finally(()=>{if(inFlight.get(key)===ticket)inFlight.delete(key);});
  }
 }
 function reset(){session++;activePage=null;lastStarted.clear();inFlight.clear();}
 return {open,reset};
}
