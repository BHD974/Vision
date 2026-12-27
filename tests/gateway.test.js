const {test}=require('node:test');
const assert=require('node:assert/strict');
const fs=require('node:fs');
const path=require('node:path');
const read=file=>fs.readFileSync(path.resolve(__dirname,'..',file),'utf8');

test('Gateway is separate from admin session and defaults disabled',()=>{
 const mod=read('src/gateway/mod.rs'),auth=read('src/gateway/auth.rs');
 const app=read('src/app.rs');
 assert.match(mod,/enabled: bool/);
 assert.match(mod,/GatewaySettings::default/);
 assert.match(auth,/strip_prefix\("Bearer "\)/);
 assert.match(auth,/constant_time_eq/);
 assert.match(auth,/TOO_MANY_REQUESTS/);
 assert.match(app,/gateway::routes\(config.clone\(\)\)/);
 assert.doesNotMatch(mod,/\/actions\/execute/);
});

test('API keys never leave server after creation and cannot enable execution',()=>{
 const admin=read('src/gateway/admin.rs'),context=read('src/gateway/context.rs');
 assert.match(admin,/token_sha256/);
 assert.match(admin,/pub\(crate\) async fn revoke_key/);
 assert.match(context,/executionAllowed":false/);
 assert.match(context,/requiresHumanApproval":true/);
 assert.doesNotMatch(context,/tokio::fs::remove_file/);
});

test('Options mounts safely in the existing browser frontend',()=>{
 const html=read('src/dashboard.html'),entry=read('src/web/entry.js'),js=read('src/web/js/gateway.js');
 for(const id of ['gateway-enabled','gateway-status','gateway-key-label','gateway-scopes','gateway-create-key','gateway-keys','gateway-activity']){
  assert.ok(html.includes('id="'+id+'"'),id);
 }
 assert.match(entry,/mountGateway\(\)/);
 assert.match(js,/apiFetch/);
 assert.doesNotMatch(js,/(?:innerHTML|outerHTML|insertAdjacentHTML)/);
 assert.match(js,/confirm\(/);
 assert.match(js,/return \{refresh,clear\}/);
 assert.match(entry,/gateway\?\.clear\(\)/);
 assert.match(read('src/app.rs'),/app_security::\{check_origin, check_session, security_headers\}/);
 assert.match(read('src/app_security.rs'),/CACHE_CONTROL/);
 assert.match(read('src/app_security.rs'),/HeaderValue::from_static\("no-store"\)/);
});

test('Gateway locks all mutation controls during any mutation',()=>{
 const js=read('src/web/js/gateway.js');
 assert.match(js,/function setBusy\(value\)/);
 assert.match(js,/enabled\.disabled=value;create\.disabled=value/);
 assert.match(js,/if\(mcp\)mcp\.disabled=value/);
 assert.match(js,/keys\.querySelectorAll\('button'\)/);
 assert.equal((js.match(/setBusy\(true\);readRevision\+\+/g)||[]).length,7);
 assert.match(js,/method:'PATCH'/);
 assert.match(js,/\+'\/rotate',\{method:'POST'\}/);
 assert.match(js,/rotate\.disabled=busy/);
 assert.match(js,/edit\.disabled=busy/);
 assert.match(js,/if\(personal\)plex\.disabled=personalSave\.disabled=value\|\|!personalLoaded/);
 assert.match(js,/revoke\.disabled=busy/);
});

test('Personal history settings require a loaded identity and clear on logout',()=>{
 const js=read('src/web/js/gateway.js'),html=read('src/dashboard.html');
 assert.match(html,/id="gateway-personal-form"/);
 assert.match(js,/personalDirty=false;personalLoaded=false;/);
 assert.match(js,/personal\?\.reset\(\)/);
 assert.match(js,/if\(busy\|\|!personalLoaded/);
 assert.match(js,/\/api\/settings\/gateway\/personal-identity/);
});

test('Execution grants are opt-in and require explicit confirmation',()=>{
 const js=read('src/web/js/gateway.js');
 assert.match(js,/checkbox.checked=scope==='status'\|\|scope==='integrations'/);
 assert.match(js,/scope.startsWith\('execute_'\)&&!entry.scopes.includes\(scope\)/);
 assert.match(js,/scopes.some\(scope=>scope.startsWith\('execute_'\)\)&&!confirmDelegation\(\)/);
 for(const locale of ['fr','en','de','es','it']){
  assert.ok(JSON.parse(read('src/i18n/'+locale+'.json'))['gateway.delegation.confirm']);
 }
});
