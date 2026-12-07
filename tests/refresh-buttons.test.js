const {test}=require('node:test');
const assert=require('node:assert/strict');
const {enhanceRefreshButtons,setRefreshLoading}=require('../src/web/js/dom.js');
test('refresh icons preserve accessible name and are idempotent',()=>{
 const button={textContent:'Actualiser',dataset:{},classList:{add(name){this.name=name;}},
  setAttribute(name,value){this[name]=value;},replaceChildren(...children){this.children=children;}};
 const original=global.document;
 global.document={getElementById:id=>id==='monitoring-refresh'?button:null,
  createElementNS:(_,name)=>({name,attrs:{},setAttribute(key,value){this.attrs[key]=value;},append(child){this.child=child;}})};
 try{
  enhanceRefreshButtons();
  assert.equal(button['aria-label'],'Actualiser');
  assert.equal(button.title,'Actualiser');
  assert.equal(button.classList.name,'refresh-icon-button');
  assert.equal(button.children[0].attrs['aria-hidden'],'true');
  const svg=button.children[0];
  enhanceRefreshButtons();
  assert.equal(button.children[0],svg);
 }finally{global.document=original;}
});

test('refresh loading keeps accessible icon and reports busy state',()=>{
 const attrs={};const button={
  disabled:false,
  setAttribute(k,v){attrs[k]=v;},
  removeAttribute(k){delete attrs[k];}
 };
 setRefreshLoading(button,true);
 assert.equal(button.disabled,true);
 assert.equal(attrs['aria-busy'],'true');
 setRefreshLoading(button,false);
 assert.equal(button.disabled,false);
 assert.equal(attrs['aria-busy'],undefined);
 setRefreshLoading(null,true);
});
