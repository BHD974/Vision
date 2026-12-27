const {test}=require('node:test');
const assert=require('node:assert/strict');
const fs=require('node:fs');
const path=require('node:path');
const html=fs.readFileSync(path.resolve(__dirname,'../src/dashboard.html'),'utf8');

test('sidebar exposes one settings destination and two deep-linked tabs',()=>{
 const nav=html.match(/<div class="links">([\s\S]*?)<\/div>/);
 assert.ok(nav,'navigation must exist');
 assert.equal((nav[1].match(/href="#parametres"/g)||[]).length,1);
 assert.doesNotMatch(nav[1],/href="#(?:integrations|compte)"/);
 assert.match(html,/id="settings-tabs"[^>]+data-page="parametres"/);
 assert.match(html,/id="settings-tab-integrations" href="#integrations"/);
 assert.match(html,/id="settings-tab-compte" href="#compte"/);
});
test('authentication and connection forms remain reachable',()=>{
 assert.match(html,/data-page="compte" id="compte"/);
 assert.match(html,/id="account-login"/);
 assert.match(html,/id="account-register"/);
 assert.match(html,/id="account-reset"/);
 assert.match(html,/id="account-password-form"/);
 assert.match(html,/id="integrations" data-page="integrations"/);
});

test('module visibility is an independent settings section',()=>{
 assert.match(html,/id="settings-tab-modules" href="#modules"/);
 assert.match(html,/data-page="modules" hidden/);
 assert.match(html,/id="module-visibility-options"/);
 assert.match(html,/id="module-visibility-all"/);
 assert.match(html,/id="module-visibility-none"/);
});

test('notification preferences have their own settings page',()=>{
 assert.match(html,/id="settings-tab-notifications" href="#notifications"/);
 const panel=html.match(/<section class="panel" data-page="notifications" hidden>[\s\S]*?<\/section>/);
 assert.ok(panel);
 assert.match(panel[0],/id="gotify-pref-save"/);
 assert.doesNotMatch(panel[0],/id="gotify-api"/);
});
