const {test}=require('node:test');
const assert=require('node:assert/strict');
const {createRadarrDetails}=require('../src/web/js/radarr-details.js');
test('logout invalidates movie detail callbacks and prevents reopening while signed out',()=>{
 const previous=global.document;
 const node=()=>({setAttribute(key,value){this[key]=value;},hidden:false,append(){},replaceChildren(){},scrollIntoView(){}});
 const panel=node();let authenticated=true,current;
 global.document={getElementById:()=>panel,createElement:node};
 try{
  const details=createRadarrDetails(()=>{},()=>{},()=>{},(_movie,guard)=>{current=guard;return node();},()=>authenticated);
  details.showMovieDetails({id:1});
  assert.equal(current(),true);
  details.clearMovieDetails();
  assert.equal(current(),false);
  assert.equal(panel.hidden,true);
  authenticated=false;
  details.showMovieDetails({id:2});
  assert.equal(panel.hidden,true);
 }finally{global.document=previous;}
});
