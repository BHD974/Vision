const {test}=require('node:test');
const assert=require('node:assert/strict');
const fs=require('node:fs');
test('approval decisions prevent overlapping submissions and refresh races',()=>{
 const js=fs.readFileSync('src/web/js/approvals.js','utf8');
 assert.match(js,/decisionPending \|\| !el\('approval-list'\)/);
 assert.match(js,/!valid\(\) \|\| decisionPending \|\| !confirm/);
 assert.match(js,/decisionPending=true/);
 assert.match(js,/if \(current\(g\)\) \{ decisionPending=false; await loadApprovals\(\); \}/);
 assert.match(js,/if \(current\(g\)\) decisionPending=false/);
 assert.match(js,/generation\+\+; approvalRevision\+\+; decisionPending=false/);
});
