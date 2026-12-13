const {test}=require('node:test');
const assert=require('node:assert/strict');
const {pageFromHash,createTabRefresh}=require('../src/web/js/tab-refresh.js');
const tick=()=>new Promise(resolve=>setImmediate(resolve));

test('unknown or malformed navigation resolves to the dashboard',()=>{
 assert.equal(pageFromHash('#historique'),'historique');
 assert.equal(pageFromHash('#doctor'),'doctor');
 assert.equal(pageFromHash('#unknown'),'dashboard');
 assert.equal(pageFromHash('#__proto__'),'dashboard');
 assert.equal(pageFromHash('monitoring'),'dashboard');
});
test('only visible page tasks run; same page does not repeat',async()=>{
 const calls=[];
 const refresh=createTabRefresh(()=>true,{
  dashboard:{dash:()=>calls.push('dashboard')},
  libraries:{plex:()=>calls.push('plex'),quven:()=>calls.push('quven')}
 });
 refresh.open('#dashboard');
 refresh.open('#dashboard');
 await tick();
 assert.deepEqual(calls,['dashboard']);
 refresh.open('#libraries');await tick();
 assert.deepEqual(calls,['dashboard','plex','quven']);
});
test('in-flight and cooldown prevent simultaneous duplicate requests',async()=>{
 let count=0,time=100;
 let finish;
 const pending=new Promise(resolve=>{finish=resolve;});
 const refresh=createTabRefresh(()=>true,{dashboard:{read:()=>{count++;return pending;}}},{now:()=>time,cooldownMs:1500});
 refresh.open('#dashboard');await tick();
 refresh.open('#compte');refresh.open('#dashboard');await tick();
 assert.equal(count,1);
 finish();await tick();
 time=200;refresh.open('#compte');refresh.open('#dashboard');await tick();
 assert.equal(count,1);
 time=1700;refresh.open('#compte');refresh.open('#dashboard');await tick();
 assert.equal(count,2);
});
test('authentication gate and reset allow a new session',async()=>{
 let authorized=false,count=0;
 const refresh=createTabRefresh(()=>authorized,{dashboard:{read:()=>{count++;}}});
 refresh.open('#dashboard');await tick();assert.equal(count,0);
 authorized=true;refresh.open('#dashboard');await tick();assert.equal(count,1);
 authorized=false;refresh.reset();
 authorized=true;refresh.open('#dashboard');await tick();assert.equal(count,2);
});

test('heavy catalogs use their own longer cooldown on navigation',async()=>{
 let time=100,count=0,activity=0;
 const refresh=createTabRefresh(()=>true,{
  dashboard:{radarr:()=>{count++;},activity:()=>{activity++;}},
  libraries:{other:()=>{}}
 },{now:()=>time,cooldownMs:30000,cooldowns:{radarr:300000}});
 refresh.open('#dashboard');await tick();
 assert.equal(count,1);assert.equal(activity,1);
 time=31000;refresh.open('#libraries');refresh.open('#dashboard');await tick();
 assert.equal(count,1);assert.equal(activity,2);
 time=300101;refresh.open('#libraries');refresh.open('#dashboard');await tick();
 assert.equal(count,2);assert.equal(activity,3);
});
test('old in-flight completion cannot release new session request',async()=>{
 let authorized=true,count=0,finishOld,finishNew;
 const old=new Promise(resolve=>{finishOld=resolve;});
 const newer=new Promise(resolve=>{finishNew=resolve;});
 const refresh=createTabRefresh(()=>authorized,{dashboard:{read:()=>{
  count++;return count===1?old:newer;
 }}},{cooldownMs:0});
 refresh.open('#dashboard');await tick();
 authorized=false;refresh.reset();
 authorized=true;refresh.open('#dashboard');await tick();
 assert.equal(count,2);
 finishOld();await tick();
 refresh.open('#compte');refresh.open('#dashboard');await tick();
 assert.equal(count,2,'previous session completion must not release active request');
 finishNew();await tick();
 refresh.open('#compte');refresh.open('#dashboard');await tick();
 assert.equal(count,3);
});
test('scheduled task after logout does not start a network call',async()=>{
 let authorized=true,count=0;
 const refresh=createTabRefresh(()=>authorized,{dashboard:{read:()=>{count++;}}});
 refresh.open('#dashboard');
 authorized=false;refresh.reset();
 await tick();
 assert.equal(count,0);
});

test('settings hub is a known navigation page',()=>{
 assert.equal(pageFromHash('#parametres'),'parametres');
 assert.equal(pageFromHash('#integrations'),'integrations');
 assert.equal(pageFromHash('#compte'),'compte');
});

test('return from account refreshes settings after cooldown without account reads',async()=>{
 let time=0,count=0;
 const refresh=createTabRefresh(()=>true,{parametres:{settings:()=>{count++;}}},{now:()=>time,cooldownMs:30});
 refresh.open('#parametres');await tick();
 time=31;refresh.open('#compte');await tick();assert.equal(count,1);
 refresh.open('#parametres');await tick();assert.equal(count,2);
});

 test('rejected refresh can retry on next visit without waiting for cooldown',async()=>{
 let count=0;
 const refresh=createTabRefresh(()=>true,{dashboard:{read:()=>{
  if(++count===1)throw Error('offline');
 }}},{now:()=>100,cooldownMs:300000});
 refresh.open('#dashboard');await tick();
 refresh.open('#compte');refresh.open('#dashboard');await tick();
 assert.equal(count,2);
 refresh.open('#compte');refresh.open('#dashboard');await tick();
 assert.equal(count,2);
});
 test('old rejected refresh cannot invalidate new session cooldown',async()=>{
 let rejectOld,count=0;
 const old=new Promise((_,reject)=>{rejectOld=reject;});
 const refresh=createTabRefresh(()=>true,{dashboard:{read:()=>++count===1?old:undefined}},
  {now:()=>100,cooldownMs:300000});
 refresh.open('#dashboard');await tick();
 refresh.reset();refresh.open('#dashboard');await tick();
 rejectOld(Error('offline'));await tick();
 refresh.open('#compte');refresh.open('#dashboard');await tick();
 assert.equal(count,2);
});

test('settings aliases do not refresh the same visible page twice',async()=>{
 let count=0;
 const settings={read:()=>{count++;}};
 const refresh=createTabRefresh(()=>true,{parametres:settings,integrations:settings},{cooldownMs:0});
 refresh.open('#parametres');await tick();
 refresh.open('#integrations');await tick();assert.equal(count,1);
 refresh.open('#compte');refresh.open('#integrations');await tick();assert.equal(count,2);
});

test('read-only analyses are scheduled on their own tab',async()=>{
 const calls=[];
 const refresh=createTabRefresh(()=>true,{storage:{storage:()=>calls.push('storage')},doctor:{doctor:()=>calls.push('doctor')}},{cooldownMs:300000});
 refresh.open('#storage');refresh.open('#storage');await Promise.resolve();
 assert.deepEqual(calls,['storage']);
 refresh.open('#doctor');await Promise.resolve();assert.deepEqual(calls,['storage','doctor']);
});

test('rapid navigation skips obsolete scheduled reads without consuming cooldown',async()=>{
 const calls=[];
 const refresh=createTabRefresh(()=>true,{dashboard:{read:()=>calls.push('dashboard')},libraries:{library:()=>calls.push('libraries')}});
 refresh.open('#dashboard');refresh.open('#libraries');await tick();
 assert.deepEqual(calls,['libraries']);
 refresh.open('#dashboard');await tick();
 assert.deepEqual(calls,['libraries','dashboard']);
});

test('Discovery has a dedicated read-only page and refresh identity',()=>{
 assert.equal(pageFromHash('#discovery'),'discovery');
});

test('Options page is routed independently rather than refreshing the dashboard',()=>{
 assert.equal(pageFromHash('#options'),'options');
});

test('a skipped unauthenticated read does not consume cooldown',async()=>{
 let authorized=true,count=0;
 const refresh=createTabRefresh(()=>authorized,{dashboard:{read:()=>{count++;}}},{now:()=>100});
 refresh.open('#dashboard');authorized=false;await tick();
 authorized=true;refresh.open('#compte');refresh.open('#dashboard');await tick();
 assert.equal(count,1);
});

 test('rapid navigation between pages sharing a catalog keeps the scheduled read',async()=>{
 const calls=[];
 const read=()=>calls.push('radarr');
 const refresh=createTabRefresh(()=>true,{dashboard:{radarr:read},bibliotheque:{radarr:read}});
 refresh.open('#dashboard');refresh.open('#bibliotheque');await tick();
 assert.deepEqual(calls,['radarr']);
 });

test('dashboard intelligence uses the shared page scheduler',()=>{
 const entry=require('node:fs').readFileSync('src/web/entry.js','utf8');
 assert.match(entry,/dashboard:\{[^\n]*intelligence:loadIntelligence/);
 assert.doesNotMatch(entry,/void loadIntelligence\(\)/);
});

test('navigation while unauthenticated resets stale page and permits same-page reload after login',async()=>{
 let authorized=true,calls=0;
 const refresh=createTabRefresh(()=>authorized,{dashboard:{read:()=>{calls++;}}});
 refresh.open('#dashboard');await tick();assert.equal(calls,1);
 authorized=false;refresh.open('#dashboard');
 authorized=true;refresh.open('#dashboard');await tick();
 assert.equal(calls,2);
});
