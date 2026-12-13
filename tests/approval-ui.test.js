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

test('human inbox preflights before opening Seerr preview and rechecks the exact identity',()=>{
 const js=fs.readFileSync('src/web/js/approvals.js','utf8');
 const block=js.slice(js.indexOf("button.addEventListener('click',async()=>{"));
 const check=block.indexOf("'/preflight-seerr'");
 const preview=block.indexOf('await previewApprovedMedia(item,feedback,valid)');
 assert.ok(check>=0 && preview>check);
 assert.ok(block.includes('check.readyForHumanConfirmation!==true'));
 assert.ok(block.includes("check.reviewPhase!=='approved_not_executed'"));
 assert.ok(block.includes('check.target?.externalId!==t.externalId'));
 assert.ok(block.includes('if (!valid() || decisionPending || decisionUncertain) return;'));
 assert.ok(block.includes('button.disabled=true'));
 assert.ok(block.includes('if (valid()) button.disabled=false'));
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
