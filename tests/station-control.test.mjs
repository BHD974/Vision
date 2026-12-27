import test from 'node:test';
import assert from 'node:assert/strict';
import {downloadRows,stationAction,controlStation} from '../src/web/js/downloads.js';

test('DSM actions require an exact live task and a verified receipt',async t=>{
 const taskRef='a'.repeat(64),title='Demo';
 const rowFor=(status,state='ok')=>downloadRows({downloadStation:{state,items:[{title,taskRef,status}]}},'active')[0];
 const row=rowFor('paused');
 assert.equal(stationAction(row),'resume');
 assert.equal(stationAction(rowFor('waiting')),'pause');
 assert.equal(stationAction(rowFor('downloading','partial')),null);
 assert.equal(stationAction(rowFor('finished')),null);
 const preview={title,taskRef,action:'resume',state:'paused',confirmation:'b'.repeat(32),expiresAt:Date.now()/1000+120};
 const result={taskRef,state:'downloading',verified:true,receiptConfirmed:true};
 let writes=0;
 t.mock.method(globalThis,'fetch',async(url,options)=>{
  if(url.endsWith('/preview'))return Response.json(preview);
  assert.equal(url,'/api/downloads/station/confirm');
  assert.deepEqual(JSON.parse(options.body),{taskRef,action:'resume',confirm:true,confirmation:preview.confirmation});
  writes++;return Response.json(result);
 });
 const run=(answer=true)=>controlStation(row,()=>true,()=>answer);
 assert.equal(await run(false),null);
 preview.title='Changed';
 assert.equal(await run(),'previewError');
 assert.equal(writes,0);
 preview.title=title;
 assert.equal(await run(),'verified');
 result.state='paused';
 assert.equal(await run(),'unknown');
 assert.equal(writes,2);
});

test('manual incident closure never calls the command endpoint',async t=>{
 const taskRef='a'.repeat(64),title='Demo',reviewToken='c'.repeat(32);
 const row={source:'downloadStation',taskRef,title,stationStatus:'finished',reviewRequired:true};
 assert.equal(stationAction(row),'review');
 let closed=0;
 t.mock.method(globalThis,'fetch',async(url,options)=>{
  assert.equal(url,'/api/downloads/station/preview');
  const body=JSON.parse(options.body);
  assert.equal(body.review,true);
  assert.equal(body.action,undefined);
  if(body.close){
   assert.equal(body.close,reviewToken);
   closed++;
   return Response.json({taskRef,closed:true,verified:false,dispatched:false});
  }
  return Response.json({title,taskRef,reviewToken,action:'pause',state:'finished',expiresAt:Date.now()/1000+120});
 });
 assert.equal(await controlStation(row,()=>true,()=>false),null);
 assert.equal(closed,0);
 assert.equal(await controlStation(row,()=>true,()=>true),'closed');
 assert.equal(closed,1);
});
