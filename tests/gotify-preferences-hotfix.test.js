const {test}=require('node:test');
const assert=require('node:assert/strict');
const fs=require('node:fs');
test('Gotify preferences use aligned labels and support one-minute checks',()=>{
 const html=fs.readFileSync('src/dashboard.html','utf8');
 const rust=fs.readFileSync('src/integrations/gotify/preferences.rs','utf8');
 const css=fs.readFileSync('src/dashboard.css','utf8');
 assert.match(rust,/const MIN_INTERVAL_MINUTES: u32 = 1;/);
 assert.match(rust,/const DEFAULT_INTERVAL_MINUTES: u32 = 1;/);
 assert.match(html,/value="1" data-i18n="[^"]+">1 minute/);
 assert.match(html,/class="gotify-preference-toggle" for="gotify-pref-enabled"/);
 assert.match(html,/class="gotify-preference-toggle" for="gotify-pref-delivery"/);
 assert.match(html,/class="gotify-preference-toggle" for="gotify-pref-group"/);
 assert.match(css,/\.gotify-preferences \.gotify-preference-toggle/);
 assert.match(html,/id="gotify-pref-summary-row" hidden/);
});

test('ARR source switches and priority are exposed with optional music collection disabled by default',()=>{
 const html=fs.readFileSync('src/dashboard.html','utf8');
 const js=fs.readFileSync('src/web/js/gotify.js','utf8');
 for(const source of ['radarr','sonarr','lidarr','upgrades','priority']) assert.ok(html.includes('id="gotify-pref-'+source+'"'));
 const lidarr=html.match(/<input\b(?=[^>]*\sid="gotify-pref-lidarr"(?:\s|\/?>))[^>]*>/)?.[0];
 assert.ok(lidarr,'Lidarr input must exist');
 assert.match(lidarr,/\stype="checkbox"(?:\s|\/?>)/);
 assert.match(lidarr,/\srole="switch"(?:\s|\/?>)/);
 assert.doesNotMatch(lidarr,/\schecked(?=\s|=|\/?>)/);
 assert.match(js,/lidarr:el\('gotify-pref-lidarr'\).checked/);
 assert.match(js,/\['radarr','sonarr','lidarr','upgrades'\].*\.checked = false/);
 assert.match(js,/notifyUpgrades:el\('gotify-pref-upgrades'\).checked/);
 assert.match(js,/priority:Number\(el\('gotify-pref-priority'\).value\)/);
});
