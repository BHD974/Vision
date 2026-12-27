const {test}=require('node:test');
const assert=require('node:assert/strict');

class Element{
 constructor(tag){this.tag=tag;this.children=[];this.value='';}
 append(...nodes){this.children.push(...nodes);}
 after(node){this.append(node);}
 replaceChildren(...nodes){this.children=nodes;}
 setAttribute(name,value){this[name]=value;}
 addEventListener(name,fn){this[name]=fn;}
 querySelectorAll(tag){return this.children.flatMap(n=>[...(n.tag===tag?[n]:[]),...n.querySelectorAll(tag)]);}
 get text(){return [this.textContent,...this.children.map(n=>n.text)].join(' ');}
}

test('Home Assistant UI is explicit, write-only and clears private late replies',async t=>{
 const {mountHomeAssistant}=await import('../src/web/js/home-assistant.js');
 const previous={document:globalThis.document,location:globalThis.location,confirm:globalThis.confirm};
 t.after(()=>Object.assign(globalThis,previous));
 globalThis.document={createElement:tag=>new Element(tag),body:{classList:{contains:()=>false}}};
 globalThis.location={hash:'#jarvis'};
 globalThis.confirm=()=>true;
 const anchor=new Element('div'),calls=[];
 const revision='a'.repeat(32);
 let release;
 const request=async(path,options)=>{
  calls.push([path,options]);
  if(path.endsWith('/entities'))return new Promise(resolve=>{release=resolve;});
  return {configured:true,url:'http://homeassistant:8123/',revision,allowedLights:[],commandsEnabled:false};
 };
 const clear=mountHomeAssistant(anchor,request,()=>true);
 const button=name=>anchor.querySelectorAll('button').find(node=>node.name===name);
 const key=()=>anchor.querySelectorAll('input').find(node=>node.type==='password');
 assert.equal(calls.length,0);
 await button('loadHomeAssistant').click();
 assert.equal(key().value,'');
 await button('saveHomeAssistant').click();
 assert.equal(calls.length,1);
 key().value='synthetic-ha-token';
 globalThis.confirm=()=>false;
 await button('saveHomeAssistant').click();
 assert.equal(calls.length,1);
 globalThis.confirm=()=>true;
 await button('saveHomeAssistant').click();
 assert.deepEqual(JSON.parse(calls[1][1].body),{confirm:true,revision,change:{
  action:'replace',url:'http://homeassistant:8123/',token:'synthetic-ha-token'}});
 assert.equal(key().value,'');
 const first=button('readHomeEntities').click();
 assert.deepEqual(JSON.parse(calls[2][1].body),{confirm:true,revision,offset:0});
 release({private:true,readOnly:true,offset:0,total:101,omitted:2,nextOffset:100,entities:[
  {entityId:'sensor.fixture',stateSupported:true,state:'<img onerror=fixture>',unit:null}]});
 await first;
 assert.match(anchor.text,/<img onerror=fixture>/);
 assert.equal(anchor.querySelectorAll('img').length,0);
 const next=button('nextHomeEntities').click();
 assert.equal(JSON.parse(calls[3][1].body).offset,100);
 clear();
 release({private:true,readOnly:true,offset:100,total:101,omitted:2,nextOffset:null,entities:[
  {entityId:'sensor.private_late',stateSupported:true,state:23.5}]});
 await next;
 assert.doesNotMatch(anchor.text,/private_late|fixture|synthetic-ha-token/);
});


test('Home Assistant permissions and preview stay exact and never dispatch',async t=>{
 const {mountHomeAssistant}=await import('../src/web/js/home-assistant.js');
 const previous={document:globalThis.document,location:globalThis.location,confirm:globalThis.confirm};
 t.after(()=>Object.assign(globalThis,previous));
 globalThis.document={createElement:tag=>new Element(tag),body:{classList:{contains:()=>false}}};
 globalThis.location={hash:'#jarvis'};
 globalThis.confirm=()=>true;
 const anchor=new Element('div'),calls=[];
 let revision='a'.repeat(32),allowedLights=[];
 const request=async(path,options)=>{
  calls.push([path,options]);
  if(path.endsWith('/commands/preview')){
   const body=JSON.parse(options.body);
   return {private:true,previewOnly:true,dispatched:false,executionAllowed:false,
    revision,entityId:body.entityId,domain:'light',service:'turn_on',currentState:'off',
    desiredState:'on',alreadySatisfied:false};
  }
  if(options?.method==='POST'){
   allowedLights=JSON.parse(options.body).change.entityIds;
   revision='b'.repeat(32);
  }
  return {configured:true,url:'http://homeassistant:8123/',revision,allowedLights,commandsEnabled:false};
 };
 const clear=mountHomeAssistant(anchor,request,()=>true);
 const button=name=>anchor.querySelectorAll('button').find(node=>node.name===name);
 const ids=()=>anchor.querySelectorAll('input').find(node=>node.name==='homeLightIds');
 await button('loadHomeAssistant').click();
 assert.equal(button('previewHomeOn'),undefined);
 ids().value='switch.fixture';ids().input();
 await button('saveHomeLights').click();
 assert.equal(calls.length,1);
 ids().value='light.room';ids().input();
 globalThis.confirm=()=>false;
 await button('saveHomeLights').click();
 assert.equal(calls.length,1);
 globalThis.confirm=()=>true;
 await button('saveHomeLights').click();
 assert.deepEqual(JSON.parse(calls[1][1].body),{confirm:true,revision:'a'.repeat(32),
  change:{action:'allowLights',entityIds:['light.room']}});
 await button('previewHomeOn').click();
 assert.equal(calls[2][0],'/api/settings/home-assistant/commands/preview');
 assert.deepEqual(JSON.parse(calls[2][1].body),{confirm:true,revision:'b'.repeat(32),entityId:'light.room',action:'turnOn'});
 assert.match(anchor.text,/light.room : off → on/);
 ids().value='light.other';ids().input();
 await button('previewHomeOn').click();
 assert.equal(calls.length,3);
 await button('revokeHomeLights').click();
 assert.deepEqual(JSON.parse(calls[3][1].body).change,{action:'allowLights',entityIds:[]});
 assert.equal(button('previewHomeOn'),undefined);
 assert.ok(calls.every(([path])=>!path.endsWith('/execute')));
 clear();
 assert.doesNotMatch(anchor.text,/light.room/);
});


test('Home Assistant real command requires opt-in, fresh preparation and explicit confirmation',async t=>{
 const {mountHomeAssistant}=await import('../src/web/js/home-assistant.js');
 const previous={document:globalThis.document,location:globalThis.location,confirm:globalThis.confirm};
 t.after(()=>Object.assign(globalThis,previous));
 globalThis.document={createElement:tag=>new Element(tag),body:{classList:{contains:()=>false}}};
 globalThis.location={hash:'#jarvis'};
 globalThis.confirm=()=>true;
 const anchor=new Element('div'),calls=[];
 let revision='a'.repeat(32),enabled=false,release,hold=false,uncertain=false;
 const request=async(path,options)=>{
  const body=options?.body?JSON.parse(options.body):null;
  calls.push([path,body]);
  if(path.endsWith('/prepare')){
   const result={private:true,dispatched:false,alreadySatisfied:false,confirmationRequired:true,
    ticket:'c'.repeat(32),revision,entityId:body.entityId,currentState:'off',desiredState:'on',expiresInSeconds:60};
   if(hold)return new Promise(resolve=>{release=()=>resolve(result);});
   return result;
  }
  if(path.endsWith('/execute'))return {private:true,dispatchAttempted:true,
   outcome:uncertain?'uncertain':'accepted',physicalStateVerified:false,retryAllowed:false};
  if(body?.change?.action==='execution'){enabled=body.change.enabled;revision='b'.repeat(32);}
  return {configured:true,url:'http://homeassistant:8123/',revision,allowedLights:['light.room'],commandsEnabled:enabled};
 };
 const clear=mountHomeAssistant(anchor,request,()=>true);
 const button=name=>anchor.querySelectorAll('button').find(node=>node.name===name);
 const executeCalls=()=>calls.filter(([path])=>path.endsWith('/execute'));
 await button('loadHomeAssistant').click();
 assert.equal(button('prepareHomeOn'),undefined);
 globalThis.confirm=()=>false;
 await button('toggleHomeExecution').click();
 assert.equal(calls.length,1);
 globalThis.confirm=()=>true;
 await button('toggleHomeExecution').click();
 assert.deepEqual(calls[1][1],{confirm:true,revision:'a'.repeat(32),change:{action:'execution',enabled:true}});
 await button('prepareHomeOn').click();
 assert.deepEqual(calls[2][1],{confirm:true,revision:'b'.repeat(32),entityId:'light.room',action:'turnOn'});
 assert.equal(executeCalls().length,0);
 const canceled=button('confirmHomeExecution');
 globalThis.confirm=()=>false;
 await canceled.click();
 globalThis.confirm=()=>true;
 await canceled.click();
 assert.equal(executeCalls().length,0);
 await button('prepareHomeOn').click();
 const confirmed=button('confirmHomeExecution');
 await confirmed.click();
 await confirmed.click();
 assert.equal(executeCalls().length,1);
 assert.deepEqual(executeCalls()[0][1],{confirm:true,ticket:'c'.repeat(32)});
 uncertain=true;
 await button('prepareHomeOn').click();
 await button('confirmHomeExecution').click();
 assert.equal(executeCalls().length,2);
 assert.equal(button('confirmHomeExecution'),undefined);
 hold=true;
 const late=button('prepareHomeOn').click();
 clear();release();await late;
 assert.equal(button('confirmHomeExecution'),undefined);
 assert.equal(executeCalls().length,2);
 assert.doesNotMatch(anchor.text,/light.room/);
});
