const {test}=require('node:test');
const assert=require('node:assert/strict');
const fs=require('node:fs');
const path=require('node:path');

const script=fs.readFileSync(path.resolve(__dirname,'../src/web/js/integration-dialogs.js'),'utf8');
const html=fs.readFileSync(path.resolve(__dirname,'../src/dashboard.html'),'utf8');

test('integration dialogs preserve source control nodes and safe text handling',()=>{
 assert.match(script,/dialog\.append\(heading,content,close\)/);
 assert.match(script,/card\.append\(cardHeading,edit\)/);
 assert.match(script,/panel\.replaceWith\(card\)/);
 assert.match(script,/card\.after\(dialog\)/);
 assert.match(script,/heading\.textContent=headingText/);
 assert.match(script,/dialog\.setAttribute\('aria-labelledby',heading\.id\)/);
 assert.match(script,/if\(!dialog\.open\)dialog\.showModal\(\)/);
 assert.doesNotMatch(script,/innerHTML|outerHTML|insertAdjacentHTML|cloneNode\(/);
});

test('integration editor labels and escape controls remain accessible',()=>{
 assert.match(script,/edit\.setAttribute\('aria-controls',dialog\.id\)/);
 assert.match(script,/edit\.setAttribute\('aria-haspopup','dialog'\)/);
 assert.match(script,/close\.addEventListener\('click',\(\)=>dialog\.close\(\)\)/);
 assert.match(script,/dialog\.addEventListener\('click',event=>\{/);
 assert.match(script,/if\(other!==dialog&&other\.open\)\{\s*other\.dataset\.skipFocusReturn='true';\s*other\.close\(\)/);
 assert.match(script,/return \(\)=>\{\s*for\(const dialog of dialogs\)if\(dialog\.open\)\{\s*dialog\.dataset\.skipFocusReturn='true';\s*dialog\.close\(\)/);
});

test('modal mount guards against duplicate buttons and dialog instances',()=>{
 assert.match(script,/panel\.dataset\.dialogMounted==='true'/);
 assert.match(script,/card\.dataset\.dialogMounted='true'/);
});

test('original integration fields remain available exactly once in HTML',()=>{
 for(const id of ['radarr-url','sonarr-url','prowlarr-url','plex-url','quven-url','tdarr-url','rdt-url','gotify-url']){
  assert.equal(html.split('id="'+id+'"').length-1,1,id);
 }
});


test('integration trigger remains outside closed details and opens the live dialog',async()=>{
 const {mountIntegrationDialogs}=await import('../src/web/js/integration-dialogs.js');
 const created=[];
 function element(tag){
  const node={tag,className:'',dataset:{},children:[],handlers:{},attrs:{},open:false,
   append(...children){this.children.push(...children);},
   setAttribute(key,value){this.attrs[key]=value;},
   addEventListener(name,handler){this.handlers[name]=handler;},
   getClientRects(){return this.visible===false?[]:[{width:50}];},
   focus(){this.focusCount=(this.focusCount||0)+1;},
   replaceWith(other){this.replacement=other;},
   after(...others){this.afterNodes=others;},
   getBoundingClientRect(){return {left:100,top:100,right:500,bottom:500};},
   showModal(){this.open=true;},close(){this.open=false;this.handlers.close?.();}};
  created.push(node);
  return node;
 }
 const summary=element('summary');
 summary.querySelector=()=>({textContent:'Connexion Radarr'});
 const content=element('div');
 const panel=element('details');
 panel.className='integration-disclosure';
 panel.querySelector=selector=>selector==='summary'?summary:content;
 const root={querySelectorAll:()=>[panel.replacement||panel]};
 const originalDocument=global.document;
 global.document=Object.assign(new EventTarget(),{createElement:element});
 try{
  const closeAll=mountIntegrationDialogs(root);
  const card=panel.replacement;
  const edit=card.children[1];
  const dialog=card.afterNodes[0];
  assert.equal(card.tag,'div');
  assert.equal(edit.className,'integration-edit');
  assert.equal(dialog.tag,'dialog');
  assert.equal(dialog.children[1],content);
  assert.equal(dialog.attrs['aria-labelledby'],dialog.children[0].id);
  assert.equal(edit.attrs['aria-controls'],dialog.id);
  assert.equal(edit.attrs['aria-haspopup'],'dialog');
  assert.equal(dialog.id,'integration-1-dialog');
  assert.equal(card.dataset.dialogMounted,'true');
  edit.isConnected=true;
  edit.handlers.click();
  assert.equal(dialog.open,true);
  const {createI18n,activateI18n}=await import('../src/web/js/i18n.js');
  const engine=createI18n({en:{'common.configure':'Configure','common.close':'Close'}},'en');
  try{
   activateI18n(engine);
   document.dispatchEvent(new Event('vision:language'));
   assert.equal(edit.textContent,'Configure');
   assert.equal(edit.attrs['aria-label'],'Configure · Connexion Radarr');
   assert.equal(dialog.children[2].attrs['aria-label'],'Close · Connexion Radarr');
   assert.equal(dialog.children[1],content);
   assert.equal(dialog.open,true);
  }finally{activateI18n(null);}
  dialog.children[2].handlers.click();
  assert.equal(dialog.open,false);
  assert.equal(edit.focusCount,1,'closing with the button restores the trigger focus');
  edit.handlers.click();
  dialog.handlers.click({target:dialog.children[1]});
  assert.equal(dialog.open,true,'clicks inside the form must not close the dialog');
  dialog.handlers.click({target:dialog,clientX:120,clientY:120});
  assert.equal(dialog.open,true,'clicking the modal padding must not dismiss it');
  dialog.handlers.click({target:dialog,clientX:80,clientY:120});
  assert.equal(dialog.open,false,'clicking outside the modal rectangle dismisses it');
  assert.equal(edit.focusCount,2,'backdrop dismissal restores focus');
  edit.handlers.click();
  closeAll();
  assert.equal(dialog.open,false);
  assert.equal(edit.focusCount,2,'navigation close must not steal focus');
  const count=created.length;
  mountIntegrationDialogs(root);
  assert.equal(created.length,count,'mounting twice must not duplicate controls');
 }finally{global.document=originalDocument;}
});


test('integration modal close does not force focus onto hidden or disconnected triggers',async()=>{
 const {mountIntegrationDialogs}=await import('../src/web/js/integration-dialogs.js');
 const created=[];
 function createElement(tag){
  const node={tag,dataset:{},children:[],handlers:{},className:'',open:false,isConnected:true,
   append(...items){this.children.push(...items);},setAttribute(){},
   addEventListener(name,handler){this.handlers[name]=handler;},
   replaceWith(next){this.replacement=next;},after(...nodes){this.next=nodes;},
   getClientRects(){return this.hidden?[]:[{width:100}];},
   focus(){this.focusCalls=(this.focusCalls||0)+1;},
   showModal(){this.open=true;},close(){this.open=false;this.handlers.close?.();}};
  created.push(node);return node;
 }
 const source=global.document;
 global.document=Object.assign(new EventTarget(),{createElement});
 try{
  const original=createElement('details');original.className='integration-disclosure';
  const summary=createElement('summary');summary.querySelector=()=>({textContent:'Plex',id:'plex-settings'});
  original.querySelector=selector=>selector==='summary'?summary:createElement('content');
  const closeAll=mountIntegrationDialogs({querySelectorAll:()=>[original]});
  const edit=original.replacement.children[1],dialog=original.replacement.next[0];
  edit.handlers.click();edit.hidden=true;dialog.close();
  assert.equal(edit.focusCalls||0,0,'hidden triggers cannot receive return focus');
  edit.hidden=false;edit.isConnected=false;edit.handlers.click();dialog.close();
  assert.equal(edit.focusCalls||0,0,'removed triggers cannot receive return focus');
  closeAll();
 }finally{global.document=source;}
});

test('Radarr and Sonarr quality editors stay inside their configuration dialogs',()=>{
 const radarr=html.slice(html.indexOf('id="vision-settings"'),html.indexOf('id="sonarr-settings-title"'));
 const sonarr=html.slice(html.indexOf('id="sonarr-settings-title"'),html.indexOf('id="prowlarr-settings-title"'));
 assert.match(radarr,/class="integration-content"[\s\S]*?id="quality-objectives-input"/);
 assert.match(radarr,/id="library-goal-root"/);
 assert.match(sonarr,/class="integration-content"[\s\S]*?id="sonarr-global-objectives"/);
 for(const id of ['quality-objectives-input','library-goal-root','sonarr-global-objectives']){
  assert.equal(html.split('id="'+id+'"').length-1,1,id+' must remain unique');
 }
 assert.doesNotMatch(html,/◈ Vision ·/);
});
