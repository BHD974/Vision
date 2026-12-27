const {test}=require('node:test');
const assert=require('node:assert/strict');

class Element {
 constructor(tag){this.tag=tag;this.children=[];this.style={};this.events={};this.value='';}
 append(...nodes){this.children.push(...nodes);}
 replaceChildren(...nodes){this.children=nodes;this.value=nodes[0]?.value||'';}
 before(){}
 after(node){this.append(node);}
 setAttribute(key,value){this[key]=value;}
 addEventListener(name,fn){this.events[name]=fn;}
 querySelectorAll(tag){return this.children.flatMap(n=>[...(n.tag===tag?[n]:[]),...n.querySelectorAll(tag)]);}
 get selectedOptions(){return this.children.filter(n=>String(n.value)===String(this.value));}
 click(){assert(!this.disabled);return this.events.click();}
}

test('Portainer settings never load grants and preserve manual controls and alerts',async t=>{
 const {createPortainer}=await import('../src/web/js/portainer.js');
 const elements=new Map();
 function get(id){
  if(!elements.has(id))elements.set(id,new Element('div'));
  return elements.get(id);
 }
 const ids=['a','b','c'].map(x=>x.repeat(64));
 const items=ids.map((id,i)=>({names:['/demo'+i],id,state:i===1?'exited':'running'}));
 let confirmed=false,saveFails=false;
 const paths=[];
 const posts=[];
 const {document,window,fetch}=globalThis;
 t.after(()=>Object.assign(globalThis,{document,window,fetch}));
 globalThis.document={getElementById:get,createElement:tag=>new Element(tag),addEventListener(){}};
 globalThis.window={confirm:()=>confirmed};
 globalThis.fetch=async(path,options)=>{
  paths.push(path);
  const body=options.body&&JSON.parse(options.body);
  if(body)posts.push({path,body});
  let json={};
  if(path==='/api/settings/portainer'&&body&&saveFails)return Response.json({error:'Configuration refusée'},{status:400});
  if(path.endsWith('/environments'))json={items:[{id:2,name:'Docker'}]};
  if(path.endsWith('/containers'))json={items,installation:'demo'};
  if(path.endsWith('/alerts'))json={containers:[],grace_seconds:120};
  return Response.json(json);
 };
 const app=createPortainer(()=>true);
 await app.refresh();
 const panel=get('portainer-settings-feedback');
 const monitoring=get('portainer-containers');
 assert.equal(panel.querySelectorAll('article').length,0);
 assert.equal(monitoring.querySelectorAll('button').length,6);
 const manual=()=>monitoring.querySelectorAll('button').filter(b=>/Démarrer|Redémarrer/.test(b.textContent));
 for(const button of manual())await button.click();
 assert.deepEqual(posts,[]);
 confirmed=true;
 for(const button of manual())await button.click();
 assert.deepEqual(posts.map(x=>x.path.split('/').pop()),['restart','start','restart']);
 for(const {body} of posts)assert.deepEqual(body,{confirm:true,installation:'demo'});
 await monitoring.querySelectorAll('button')[0].click();
 assert.equal(posts.at(-1).path,'/api/settings/portainer/alerts');
 assert.equal(posts.at(-1).body.containers[0].id,ids[0]);
 saveFails=true;
 get('portainer-url').value='http://example.test';
 get('portainer-key').value='fixture';
 await get('portainer-save').click();
 assert.match(get('portainer-settings-feedback').textContent,/Configuration refusée/);
 assert.equal(monitoring.querySelectorAll('button').length,6);
 assert.ok(monitoring.querySelectorAll('button').every(button=>button.disabled));
 assert.equal(panel.querySelectorAll('article').length,0);
 await app.refresh();
 assert.ok(monitoring.querySelectorAll('button').every(button=>!button.disabled));
 assert.ok(paths.every(path=>!/restart-policy|delegation|restart-preflight|execute-portainer/.test(path)));
 app.clear();
 assert.equal(monitoring.querySelectorAll('article').length,0);
});
