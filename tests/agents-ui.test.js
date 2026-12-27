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

test('agent settings are explicit, keys never reflected, late replies discarded',async t=>{
 const {mountAgents}=await import('../src/web/js/agents.js');
 const previous={document:globalThis.document,location:globalThis.location,confirm:globalThis.confirm};
 t.after(()=>Object.assign(globalThis,previous));
 globalThis.document={createElement:tag=>new Element(tag),body:{classList:{contains:()=>false}}};
 globalThis.location={hash:'#jarvis'};
 globalThis.confirm=()=>true;
 const anchor=new Element('div'),calls=[];
 const model={id:'remote',adapter:'nvidia',origin:'https://integrate.api.nvidia.com/',
  model:'nvidia/example',credentialConfigured:true,advisoryTopics:['av1Compatibility'],delegatedAdvisory:false};
 let release;
 const request=async(path,options)=>{
  calls.push([path,options]);
  if(path.endsWith('/probe'))return new Promise(resolve=>{release=resolve;});
  if(path.endsWith('/advisory'))return {modelId:'remote',advisoryOnly:true,verifiedFacts:false,
   executionAllowed:false,advice:'<img onerror=fixture>'};
  return {models:[model],revision:'a'.repeat(64)};
 };
 const clear=mountAgents(anchor,request,()=>true);
 const button=name=>anchor.querySelectorAll('button').find(node=>node.name===name);
 assert.equal(calls.length,0);
 await button('loadAgents').click();
 assert.equal(calls.length,1);
 const secret=anchor.querySelectorAll('input').find(node=>node.type==='password');
 assert.equal(secret.value,'');
 await button('saveAgents').click();
 assert.equal(calls.length,2);
 const retained=JSON.parse(calls[1][1].body);
 assert.equal(retained.revision,'a'.repeat(64));
 assert.equal(Object.hasOwn(retained.models[0],'apiKey'),false);
 anchor.querySelectorAll('input').find(node=>node.type==='password').value='test-only-provider-key';
 await button('saveAgents').click();
 assert.equal(JSON.parse(calls[2][1].body).models[0].apiKey,'test-only-provider-key');
 assert.equal(anchor.querySelectorAll('input').find(node=>node.type==='password').value,'');
 globalThis.confirm=()=>false;
 await button('adviseAgents').click();
 assert.equal(calls.length,3);
 globalThis.confirm=()=>true;
 await button('adviseAgents').click();
 const body=JSON.parse(calls[3][1].body);
 assert.match(body.requestId,/^[a-f0-9]{32}$/);
 assert.equal(body.revision,'a'.repeat(64));
 assert.deepEqual(Object.keys(body).sort(),['confirm','modelId','requestId','revision','topic']);
 assert.match(anchor.text,/<img onerror=fixture>/);
 assert.equal(anchor.querySelectorAll('img').length,0);
 const pending=button('probeAgents').click();
 clear();
 release({modelId:'remote',syntheticProbeVerified:true});
 await pending;
 assert.doesNotMatch(anchor.text,/Sonde réussie|fixture/);
});
