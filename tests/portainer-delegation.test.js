const {test}=require('node:test');
const assert=require('node:assert/strict');

test('legacy Portainer proposals cannot display execution controls',async()=>{
 const {appendPortainerApproval,portainerReviewMatches}=await import('../src/web/js/approval-link.js');
 const id='a'.repeat(64);
 const item={id:'legacy',status:'approved',expiresAt:Date.now()/1000+60,
  input:{kind:'portainer_restart',target:{source:'portainer',externalId:2,mediaType:'container:'+id}},
  portainerRecord:{binding:'old'}};
 const observation={availability:'confirmed',environment:2,container:{id},running:true,
  stateConflict:false,restartPreflight:{reviewEligible:true},startedAt:'2026-01-01T00:00:00Z'};
 const former={proposalId:item.id,reviewRef:'b'.repeat(64),observation,executionAllowed:false,
  target:item.input.target,reviewEligible:true,humanSessionRequired:true,
  requiresSeparateExecutionAuthorization:true,dispatchSupported:true,gatewayExecutionAllowed:false};
 assert.equal(portainerReviewMatches(item,former,false),false);
 assert.doesNotThrow(()=>appendPortainerApproval(null,item));
 const closure={proposalId:item.id,reviewRef:former.reviewRef,observation,executionAllowed:false,
  resolved:false,retryAllowed:false,causationVerified:false};
 assert.equal(portainerReviewMatches(item,closure,true),false);
 item.executionAttemptedAt=10;
 assert.equal(portainerReviewMatches(item,closure,true),true);
 for(const changed of [{retryAllowed:true},{executionAllowed:true},{causationVerified:true},
  {proposalId:'other'},{observation:{...observation,environment:4}},{resolved:true}]){
  assert.equal(portainerReviewMatches(item,{...closure,...changed},true),false);
 }
 item.portainerRecord.resolution={reviewedAt:15};
 assert.equal(portainerReviewMatches(item,closure,true),false);
 assert.doesNotThrow(()=>appendPortainerApproval(null,item));
});

test('retired Portainer proposals never count as pending human decisions',async()=>{
 const {awaitingDecision,approvalSummary,displayedProposals}=await import('../src/web/js/approval-link.js');
 const legacy={id:'legacy',status:'pending',input:{kind:'portainer_restart'}};
 const ordinary={id:'ordinary',status:'pending',input:{kind:'quality_review'}};
 assert.equal(awaitingDecision(legacy),false);
 assert.equal(approvalSummary([legacy,ordinary]).pending,1);
 assert.deepEqual(displayedProposals([legacy,ordinary],null,0,'pending').items,[ordinary]);
 assert.deepEqual(displayedProposals([legacy,ordinary],null,0,'history').items,[legacy]);
 assert.equal(displayedProposals([legacy,ordinary],'legacy',0,'all').items[0],legacy);
});
