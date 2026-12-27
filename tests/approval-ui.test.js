const {test}=require('node:test');
const assert=require('node:assert/strict');
const fs=require('node:fs');
test('approval decisions prevent overlapping submissions and refresh races',()=>{
 const js=fs.readFileSync('src/web/js/approvals.js','utf8');
 assert.match(js,/decisionPending \|\| !el\('approval-list'\)/);
 assert.match(js,/!valid\(\) \|\| decisionPending \|\| decisionUncertain \|\| !confirm/);
 assert.match(js,/decisionPending=true/);
 assert.match(js,/if \(current\(g\)\) \{ decisionPending=false; decisionUncertain=true; await loadApprovals\(\); \}/);
 assert.match(js,/if \(current\(g\)\) \{\s*decisionPending=false;\s*decisionUncertain=true;/);
 assert.match(js,/const recovered=await loadApprovals\(\)/);
 assert.match(js,/decisionUncertain=false;\s*return true;/);
 assert.match(js,/!valid\(\) \|\| decisionPending \|\| decisionUncertain \|\| !confirm/);
 assert.match(js,/generation\+\+; approvalRevision\+\+; decisionPending=false; decisionUncertain=false/);
});

test('approval history uses serialized camelCase fields and distinguishes execution outcomes',()=>{
 const js=fs.readFileSync('src/web/js/approvals.js','utf8');
 for(const field of ['createdAt','expiresAt','executionAttemptedAt','executionRequestId','mediaType','externalId']) assert.ok(js.includes(field));
 for(const key of ['submitted','uncertain','notExecuted']) assert.ok(js.includes('approvals.i18n.'+key));
});

test('approved Seerr proposals use separate dispatch through existing confirmation dialog',()=>{
 const approvals=fs.readFileSync('src/web/js/approvals.js','utf8');
 const seerr=fs.readFileSync('src/web/js/seerr.js','utf8');
 assert.ok(approvals.includes("item.input.kind === 'seerr_request'"));
 assert.ok(seerr.includes('/execute-seerr'));
 assert.ok(seerr.includes('pending.stillCurrent()'));
});

test('approval refresh failure keeps stale decision buttons locked',()=>{
 const js=fs.readFileSync('src/web/js/approvals.js','utf8');
 assert.match(js,/decisionUncertain=true;[\s\S]*?const recovered=await loadApprovals\(\)/);
 assert.match(js,/if \(!valid\(\) \|\| decisionPending \|\| decisionUncertain\) return/);
 assert.match(js,/catch \(error\) \{ if \(valid\(\)\) feedback\.textContent=error\.message; return false; \}/);
});

test('approved Seerr dispatch uses authenticated read-only preflight tied to exact target',()=>{
 const js=fs.readFileSync('src/web/js/seerr.js','utf8');
 assert.ok(js.includes("'/preflight-seerr'"));
 assert.ok(js.includes('check.readyForHumanConfirmation!==true'));
 assert.ok(js.includes('check.humanSessionRequired!==true'));
 assert.ok(js.includes('check.gatewayExecutionAllowed!==false'));
 assert.ok(js.includes('target.externalId!==chosen.intent.mediaId'));
 assert.ok(js.includes("'/execute-seerr'"));
});

test('human inbox preflights before opening Seerr preview and rechecks exact identity and expiry',async t=>{
 const {createApprovals}=await import('../src/web/js/approvals.js');
 const id='a'.repeat(32),nodes=new Map();
 function element(tag){
  return {tag,children:[],events:{},disabled:false,textContent:'',value:'',
   append(...children){this.children.push(...children);},
   replaceChildren(...children){this.children=children;},
   setAttribute(){},focus(){},addEventListener(name,fn){this.events[name]=fn;}};
 }
 function get(key){if(!nodes.has(key))nodes.set(key,element('div'));return nodes.get(key);}
 const row={id,status:'approved',origin:'fixture',createdAt:900,decidedAt:950,expiresAt:1010,
  input:{kind:'seerr_request',title:'Synthetic',target:{source:'tmdb',mediaType:'movie',externalId:42}}};
 const check={proposalId:id,readyForHumanConfirmation:true,humanSessionRequired:true,
  gatewayExecutionAllowed:false,reviewPhase:'approved_not_executed',target:row.input.target};
 let tick=100,reply=check,delay=false,release;
 const calls=[],previews=[];
 const globals={
  document:{getElementById:get,createElement:element,addEventListener(){}},
  location:{search:'?approval='+id,hash:'#approbations'},
  performance:{now:()=>tick},
  Option:class{constructor(label,value){this.label=label;this.value=value;}},
  fetch:async(path,options)=>{
   calls.push({path,method:options.method??'GET'});
   if(path==='/api/approvals')return Response.json({snapshotAt:1000,proposals:[row]});
   assert.equal(path,'/api/approvals/'+id+'/preflight-seerr');
   if(delay)return new Promise(resolve=>{release=()=>resolve(Response.json(reply));});
   return Response.json(reply);
  }
 };
 for(const [key,value] of Object.entries(globals)){
  const previous=Object.getOwnPropertyDescriptor(globalThis,key);
  t.after(()=>previous?Object.defineProperty(globalThis,key,previous):delete globalThis[key]);
  Object.defineProperty(globalThis,key,{configurable:true,writable:true,value});
 }
 const ui=createApprovals(()=>true,async(item,feedback,active)=>{previews.push({item,active});});
 try{
  assert.equal(await ui.loadApprovals(),true);
  const buttons=get('approval-list').children.flatMap(node=>node.children).filter(node=>node.tag==='button');
  const prepare=buttons.find(node=>node.textContent==='Prepare Seerr request');
  assert.ok(prepare);
  for(const changed of [{proposalId:'other'},{target:{...row.input.target,externalId:43}},
   {readyForHumanConfirmation:false},{humanSessionRequired:false},{gatewayExecutionAllowed:true},
   {reviewPhase:'expired'}]){
   reply={...check,...changed};
   await prepare.events.click();
   assert.equal(previews.length,0);
   assert.equal(prepare.disabled,false);
  }
  reply=check;
  await prepare.events.click();
  assert.equal(previews.length,1);
  assert.equal(previews[0].item.id,id);
  assert.equal(previews[0].active(),true);
  delay=true;
  const pending=prepare.events.click();
  assert.equal(prepare.disabled,true);
  const count=calls.length;
  await prepare.events.click();
  assert.equal(calls.length,count);
  tick=10100;
  release();
  await pending;
  assert.equal(previews.length,1);
  assert.equal(previews[0].active(),false);
  await prepare.events.click();
  assert.equal(calls.length,count);
  assert.ok(calls.every(call=>call.method==='GET'));
 }finally{ui.clearApprovals();}
});

test('universal human confirmation deep-link is selection only and cannot authorize actions',async()=>{
 const {requestedApprovalId,displayedProposals}=await import('../src/web/js/approval-link.js');
 const id='0123456789abcdef0123456789abcdef';
 assert.equal(requestedApprovalId('?approval='+id),id);
 for(const search of ['?approval=other','?approval='+id.toUpperCase(),'?token=secret','?approval='+id+'%2Fexecute'])assert.equal(requestedApprovalId(search),null);
 const records=Array.from({length:105},(_,i)=>({id:i===104?id:String(i),status:i<60?'pending':'approved'}));
 const selected=displayedProposals(records,id);
 assert.equal(selected.found,true);
 assert.equal(selected.items.length,100);
 assert.equal(selected.items[0].id,id);
 assert.equal(displayedProposals(records,'missing').found,false);
 assert.equal(displayedProposals(records,null).items.length,100);
 const js=fs.readFileSync('src/web/js/approvals.js','utf8');
 assert.ok(js.includes("row.id='approval-selected'"));
 assert.ok(js.includes("row.setAttribute('tabindex','-1')"));
 assert.ok(js.includes("'/preflight-seerr'"));
});

test('approved ARR proposals expose authenticated inspection and separate dispatch',()=>{
 const js=fs.readFileSync('src/web/js/approvals.js','utf8');
 assert.ok(js.includes("['film_add','series_add'].includes(item.input.kind)"));
 assert.ok(js.includes("'/preflight-arr'"));
 for(const fragment of ['check.readOnly!==true','check.executionAllowed!==false','check.gatewayExecutionAllowed!==false','check.readyForHumanConfirmation!==false','check.target?.externalId!==t.externalId'])
  assert.ok(js.includes(fragment),fragment);
 const app=fs.readFileSync('src/app.rs','utf8');
 assert.ok(app.includes('get(gateway::approvals::preflight_arr)'));
 assert.ok(app.includes('post(gateway::approvals::execute_arr)'));
 assert.ok(js.includes("'/execute-arr'"));
});

test('ARR preflight displays service-provided roots and profiles without writes',()=>{
 const js=fs.readFileSync('src/web/js/approvals.js','utf8');
 assert.ok(js.includes("check.availability==='absent_from_local_catalog'"));
 assert.ok(js.includes('check.rootFolders'));
 assert.ok(js.includes('check.qualityProfiles'));
 assert.ok(js.includes("'/preflight-arr'"));
 assert.ok(js.includes("'/execute-arr'"));
});

test('ARR human root/profile choices remain local draft until confirmation',()=>{
 const js=fs.readFileSync('src/web/js/approvals.js','utf8');
 for(const fragment of ["new Option(option.name,String(option.id))","new Set(entries.map(x=>x.id)).size!==entries.length","root.addEventListener('change',update)","profile.addEventListener('change',update)","choices.dataset.arrChoices='true'","row.append(choices)","Aucun ajout exécuté."])
  assert.ok(js.includes(fragment),fragment);
 assert.ok(js.includes("'/execute-arr'"));
 assert.ok(!js.includes("'/add-arr'"));
});

test('human ARR draft validation is authenticated, exact and never dispatches',()=>{
 const js=fs.readFileSync('src/web/js/approvals.js','utf8');
 const app=fs.readFileSync('src/app.rs','utf8');
 assert.ok(app.includes('post(gateway::approvals::validate_arr_draft)'));
 for(const fragment of ["'/validate-arr-draft'","rootFolderId:rootId","qualityProfileId:profileId","result.executionAllowed!==false","result.readyForHumanConfirmation!==false","result.selectedRootFolder?.id!==rootId","result.selectedQualityProfile?.id!==profileId"])
  assert.ok(js.includes(fragment),fragment);
 assert.ok(app.includes('post(gateway::approvals::execute_arr)'));
 assert.ok(js.includes("'/execute-arr'"));
});

test('ARR preflight drops old selections and ignores stale draft replies',()=>{
 const js=fs.readFileSync('src/web/js/approvals.js','utf8');
 for(const guard of [
  'const checkId=++checkRevision',
  "row.querySelector('[data-arr-choices]')?.remove();",
  'checkId!==checkRevision',
  'const draftRevision=selectionRevision',
  '!choices.isConnected',
  'draftRevision!==selectionRevision',
  "result.reviewPhase!=='approved_not_executed'",
  "result.availability!=='absent_from_local_catalog'",
  'result.selectedRootFolder?.name!==roots.find(x=>x.id===rootId)?.name',
  'result.selectedQualityProfile?.name!==profiles.find(x=>x.id===profileId)?.name'
 ]) assert.ok(js.includes(guard),guard);
 assert.ok(js.includes('/[\\x00-\\x1f\\x7f]/.test(x.name)'));
 assert.ok(!js.includes('/[\\\\x00-\\\\x1f\\\\x7f]/.test(x.name)'));
});

test('ARR dispatch requires a fresh verified draft and explicit human confirmation',()=>{
 const js=fs.readFileSync('src/web/js/approvals.js','utf8');
 for(const fragment of ['!verified || execute.hidden','if (!confirm(', 'decisionPending=true;', 'confirmed:true','invalidate();','await loadApprovals()','rootName:result.selectedRootFolder.name','profileName:result.selectedQualityProfile.name']) assert.ok(js.includes(fragment),fragment);
});

test('uncertain attempts are prioritized and every inbox record remains reachable',async()=>{
 const {displayedProposals,approvalSummary,operationOutcome}=await import('../src/web/js/approval-link.js');
 const rows=Array.from({length:250},(_,i)=>({id:String(i),status:i<200?'approved':'pending'}));
 rows[3].executionRequestId=42;
 rows[100].executionAttemptedAt=10;
 rows[100].input={kind:'lidarr_artist'};
 rows[205].executionAttemptedAt=20;
 rows[205].releaseAttempt={submitted:false};
 rows[205].status='approved';
 assert.deepEqual(approvalSummary(rows),{pending:49,uncertain:2,submitted:1});
 assert.equal(displayedProposals(rows,null).items[0].id,'100');
 const pages=Array.from({length:3},(_,i)=>displayedProposals(rows,'249',i));
 assert.equal(pages[0].items[0].id,'249');
 assert.equal(new Set(pages.flatMap(p=>p.items.map(x=>x.id))).size,250);
 assert.equal(pages[2].items.length,50);
 assert.equal(displayedProposals(rows,null,99).page,2);
 assert.deepEqual(displayedProposals(rows,null,0,'uncertain').items.map(x=>x.id),['100','205']);
 assert.equal(displayedProposals(rows,null,0,'submitted').total,1);
 assert.equal(operationOutcome({tracking:{execution:{state:'outcome_unknown'}},executionRequestId:42}),'outcome_unknown');
 assert.equal(operationOutcome({releaseAttempt:{submitted:true,queueObserved:null}}),'submitted');
 assert.equal(operationOutcome({executionRequestId:0}),'outcome_unknown');
});

test('reviewed unknown outcomes remain uncertain but no longer lead the review queue',async()=>{
 const {displayedProposals,needsAdministratorReview,operationOutcome}=await import('../src/web/js/approval-link.js');
 const reviewed={id:'reviewed',executionAttemptedAt:1,tracking:{administratorReview:{source:'vision_session',reviewedAt:2,retryAllowed:false}}};
 const unknown={id:'unknown',executionAttemptedAt:1};
 assert.equal(needsAdministratorReview(reviewed),false);
 assert.equal(operationOutcome(reviewed),'outcome_unknown');
 assert.equal(needsAdministratorReview(unknown),true);
 assert.equal(displayedProposals([reviewed,unknown],null).items[0].id,'unknown');
 assert.equal(displayedProposals([reviewed,unknown],null,0,'needs_review').total,1);
 assert.equal(displayedProposals([reviewed,unknown],null,0,'uncertain').total,2);
});

test('Portainer approval review is exact, non-authorizing and session-only',async()=>{
 const {portainerReviewMatches,needsAdministratorReview,operationOutcome}=await import('../src/web/js/approval-link.js');
 const id='a'.repeat(64),ref='b'.repeat(64);
 const item={id:'proposal',input:{kind:'portainer_restart',target:{source:'portainer',externalId:2,mediaType:'container:'+id}}};
 const result={proposalId:item.id,reviewRef:ref,executionAllowed:false,reviewEligible:true,humanSessionRequired:true,
  requiresSeparateExecutionAuthorization:true,dispatchSupported:true,gatewayExecutionAllowed:false,target:item.input.target,
  observation:{availability:'confirmed',environment:2,container:{id},running:true,stateConflict:false,
   restartPreflight:{reviewEligible:true},startedAt:'2026-01-02T03:04:05.000000000Z'}};
 assert.equal(portainerReviewMatches(item,result,false),false);
 for(const changed of [{gatewayExecutionAllowed:true},{reviewRef:'bad'},{proposalId:'other'},
  {observation:{...result.observation,environment:3}},{observation:{...result.observation,stateConflict:true}}])
  assert.equal(portainerReviewMatches(item,{...result,...changed},false),false);
 const closing={...result,resolved:false,retryAllowed:false,causationVerified:false};
 assert.equal(portainerReviewMatches(item,closing,true),false);
 assert.equal(portainerReviewMatches(item,{...closing,resolved:true},true),false);
 item.executionAttemptedAt=10;
 item.portainerRecord={receipt:{command:'accepted'}};
 assert.equal(portainerReviewMatches(item,closing,true),true);
 assert.equal(portainerReviewMatches(item,{...closing,resolved:true},true),false);
 assert.equal(operationOutcome(item),'submitted');
 assert.equal(needsAdministratorReview(item),true);
 item.portainerRecord.resolution={reviewedAt:12};
 assert.equal(needsAdministratorReview(item),false);
});

test('conflicting tracking evidence stays visible and cannot become pending again',async()=>{
 const {operationOutcome,displayedProposals,approvalSummary}=await import('../src/web/js/approval-link.js');
 const rows=[
  {id:'a',status:'pending',tracking:{execution:{state:'not_executed'}},executionAttemptedAt:2},
  {id:'b',status:'pending',tracking:{execution:{state:'unexpected'}},executionRequestId:8},
  {id:'c',status:'pending',tracking:{execution:{state:'outcome_unknown'}},releaseAttempt:{submitted:true}}
 ];
 for(const item of rows)assert.equal(operationOutcome(item),'outcome_unknown');
 assert.equal(displayedProposals(rows,null,0,'pending').total,0);
 assert.equal(displayedProposals(rows,null,0,'needs_review').total,3);
 assert.deepEqual(approvalSummary(rows),{pending:0,submitted:0,uncertain:3});
});

test('pending queue, history and page counts partition the same server snapshot',async()=>{
 const {approvalQueueFilter,displayedProposals,approvalSummary}=await import('../src/web/js/approval-link.js');
 const rows=Array.from({length:101},(_,id)=>({id:String(id),status:'pending'}));
 rows.push({id:'a',status:'expired'},{id:'b',status:'refused'},{id:'c',status:'pending',executionAttemptedAt:7});
 const filter=approvalQueueFilter('');
 assert.equal(filter,'pending');
 assert.equal(approvalQueueFilter('?approval=invalid'),'pending');
 assert.equal(approvalQueueFilter('?approval='+'a'.repeat(32)),'all');
 const first=displayedProposals(rows,null,0,filter),last=displayedProposals(rows,null,1,filter);
 assert.equal(first.total,approvalSummary(rows).pending);
 assert.equal(first.pages,2);
 assert.equal(first.items.length,100);
 assert.equal(last.items.length,1);
 const history=displayedProposals(rows,null,0,'history');
 assert.deepEqual(history.items.map(row=>row.id).sort(),['a','b','c']);
 assert.equal(history.total+first.total,rows.length);
 rows[100].status='expired';
 assert.equal(displayedProposals(rows,null,1,filter).page,0);
});

test('server-timed expiry removes stale decisions without rewriting execution evidence',async()=>{
 const {approvalClock,approvalFresh,approvalSnapshot,nextApprovalExpiry,approvalSummary,displayedProposals}=await import('../src/web/js/approval-link.js');
 let tick=200;
 const clock=approvalClock(1000,100,()=>tick);
 const pending={id:'a',status:'pending',expiresAt:1003};
 const attempt={id:'b',status:'pending',expiresAt:1002,executionAttemptedAt:1000};
 const approved={id:'c',status:'approved',expiresAt:1005};
 const rows=[pending,attempt,approved];
 assert.equal(approvalFresh(pending,clock()),true);
 assert.equal(nextApprovalExpiry(rows,clock()),1003);
 tick=2100;
 const projected=approvalSnapshot(rows,clock());
 assert.equal(projected[0].status,'expired');
 assert.equal(projected[1],attempt);
 assert.equal(projected[2],approved);
 assert.equal(pending.status,'pending');
 assert.equal(approvalSummary(projected).pending,0);
 assert.equal(approvalSummary(projected).uncertain,1);
 assert.equal(displayedProposals(projected,null,0,'pending').total,0);
 assert.equal(nextApprovalExpiry(projected,clock()),1005);
 assert.equal(approvalFresh(pending,approvalClock(null,100)()),false);
 assert.equal(approvalSnapshot([pending],Infinity)[0].status,'unknown');
});
