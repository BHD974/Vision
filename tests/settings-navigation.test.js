const {test}=require('node:test');
const assert=require('node:assert/strict');
const {settingsTabForHash,isPageVisible,shouldReturnToDashboard}=require('../src/web/js/account.js');

test('settings deep links select their intended tab',()=>{
 assert.equal(settingsTabForHash('#parametres'),'integrations');
 assert.equal(settingsTabForHash('#integrations'),'integrations');
 assert.equal(settingsTabForHash('#compte'),'compte');
 assert.equal(settingsTabForHash('#dashboard',true),'compte');
 assert.equal(settingsTabForHash('#integrations',true),'compte');
});
test('only the selected settings group is shown',()=>{
 for(const page of ['parametres','integrations','compte']){
  assert.equal(isPageVisible('parametres',page,settingsTabForHash('#'+page)),true);
 }
 assert.equal(isPageVisible('integrations','compte','compte'),false);
 assert.equal(isPageVisible('compte','integrations','integrations'),false);
 assert.equal(isPageVisible('integrations','parametres','integrations'),true);
 assert.equal(isPageVisible('compte','parametres','integrations'),false);
 assert.equal(isPageVisible('compte','compte','compte'),true);
 assert.equal(isPageVisible('integrations','dashboard','integrations'),false);
 assert.equal(isPageVisible('dashboard','dashboard','integrations'),true);
});

test('account deep link survives an existing login session',()=>{
 assert.equal(shouldReturnToDashboard('/api/account/status','#compte',true),false);
 assert.equal(shouldReturnToDashboard('/api/account/login','#compte',true),true);
 assert.equal(shouldReturnToDashboard('/api/account/register','#compte',true),true);
 assert.equal(shouldReturnToDashboard('/api/account/login','#parametres',true),false);
 assert.equal(shouldReturnToDashboard('/api/account/login','#compte',false),false);
 assert.equal(shouldReturnToDashboard('/api/account/password','#compte',true),false);
});

test('visiting account must not trigger integrations refresh',()=>{
 const {shouldRefreshSettings}=require('../src/web/js/account.js');
 assert.equal(shouldRefreshSettings('#compte'),false);
 assert.equal(shouldRefreshSettings('#compte',true),false);
 assert.equal(shouldRefreshSettings('#integrations'),true);
 assert.equal(shouldRefreshSettings('#parametres'),true);
 assert.equal(shouldRefreshSettings('#integrations',true),false);
});

test('options is a separate settings tab and does not refresh integrations',()=>{
 assert.equal(settingsTabForHash('#options'),'options');
 assert.equal(settingsTabForHash('#options',true),'compte');
 assert.equal(isPageVisible('parametres','options','options'),true);
 assert.equal(isPageVisible('options','options','options'),true);
 assert.equal(isPageVisible('integrations','options','options'),false);
 assert.equal(isPageVisible('options','compte','compte'),false);
 assert.equal(require('../src/web/js/account.js').shouldRefreshSettings('#options'),false);
});

test('options controls are separate from account and integrations',()=>{
 const html=require('node:fs').readFileSync('src/dashboard.html','utf8');
 assert.match(html,/id="settings-tab-options" href="#options"/);
 assert.match(html,/data-page="options" hidden/);
 assert.match(html,/id="sidebar-brand-logo"/);
 assert.match(html,/id="sidebar-brand-name" hidden/);
 assert.match(html,/id="sidebar-order-options"/);
});

test('console is a separate authenticated settings tab',()=>{
 assert.equal(settingsTabForHash('#console'),'console');
 assert.equal(settingsTabForHash('#console',true),'compte');
 assert.equal(isPageVisible('console','console','console'),true);
 assert.equal(isPageVisible('console','compte','compte'),false);
 assert.equal(isPageVisible('parametres','console','console'),true);
 const html=require('node:fs').readFileSync('src/dashboard.html','utf8');
 assert.match(html,/id="settings-tab-console"/);
 assert.match(html,/data-page="console" hidden/);
});

test('modules visibility is a separate authenticated settings tab',()=>{
 assert.equal(settingsTabForHash('#modules'),'modules');
 assert.equal(settingsTabForHash('#modules',true),'compte');
 assert.equal(isPageVisible('modules','modules','modules'),true);
 assert.equal(isPageVisible('options','modules','modules'),false);
 assert.equal(isPageVisible('parametres','modules','modules'),true);
 assert.equal(require('../src/web/js/account.js').shouldRefreshSettings('#modules'),false);
});
