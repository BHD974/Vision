const { test } = require('node:test');
const assert = require('node:assert/strict');
const { readFileSync } = require('node:fs');
const { createGotify } = require('../src/web/js/gotify.js');

test('binary settings use native switches and destructive selections remain checkboxes', () => {
 const html = readFileSync('src/dashboard.html', 'utf8');
 const boxes = [...html.matchAll(/<input\b[^>]*type="checkbox"[^>]*>/g)].map(([tag]) => tag);
 assert.equal(boxes.length, 30);
 for (const id of ['nas-monitor-dsm','nas-monitor-unraid','nas-monitor-truenas','nas-monitor-alerts']) {
  const tag = boxes.find(tag => tag.includes('id="'+id+'"'));
  assert.ok(tag);
  assert.match(tag, /role="switch"/);
  assert.match(tag, /\bdisabled\b/);
  assert.doesNotMatch(tag, /\bchecked\b/);
 }
 for (const tag of boxes) {
  const selection = /id="(?:admin-remember|webint-clear-)/.test(tag);
  assert.equal(tag.includes('role="switch"'), !selection, tag);
  assert.doesNotMatch(tag, /aria-checked|tabindex="-1"/);
 }
});


test('shared switches remain separate from legacy checkbox rules and keep accessible focus', () => {
 const base = readFileSync('src/dashboard.css', 'utf8');
 const theme = readFileSync('src/theme-studio.css', 'utf8');
 assert.match(base, /\.gotify-preferences \.gotify-preference-toggle input\[type=checkbox\]:not\(\[role="switch"\]\)/);
 assert.match(theme, /input\[name="allowedCodec"\]\s*\{\s*flex:0 0 auto;width:18px;height:18px/);
 assert.match(theme, /input\[role="switch"\]:focus-visible\s*\{\s*outline:3px solid #fff;outline-offset:3px;box-shadow:0 0 0 3px #141414/);
 assert.match(theme, /@media \(forced-colors:active\)[\s\S]*?input\[role="switch"\]:focus-visible\s*\{\s*outline:3px solid Highlight/);
 assert.match(theme, /@media \(prefers-reduced-motion:reduce\)[\s\S]*?transition:none/);
});

test('category controls round-trip both states and keep multi-codec selection', async t => {
 const ids = new Map();
 function element(tag) {
  return {
   tag, children: [], dataset: {}, listeners: {}, add() {},
   append(...children) { this.children.push(...children); },
   before(child) { this.panel = child; },
   remove() {},
   reportValidity() { return true; },
   addEventListener(type, handler) { this.listeners[type] = handler; }
  };
 }
 function get(id) {
  if (!ids.has(id)) ids.set(id, element('div'));
  return ids.get(id);
 }
 const form = get('notification-categories');
 form.elements = [get('notification-categories-save')];
 get('gotify-pref-interval').options = [{value:'5'}];
 const categories = ['movies','series','anime','music'];
 let stored = Object.fromEntries(categories.map(name => [name, {
  enabled:true, delayMinutes:12, priority:null
 }]));
 stored.tdarr = {enabled:true, codecs:['AV1','H265'], hours:6, expiry:'wait', groupSeason:false};
 const controls = () => get('notification-categories-save').panel.children
  .flatMap(row => row.children).filter(item => item.name);
 const fixture = {
  document:{getElementById:get, createElement:element},
  Option:class {},
  FormData:class {
   get(name) { return controls().find(input => input.name === name)?.value; }
   getAll(name) { return controls().filter(input => input.name === name && input.checked).map(input => input.value); }
   has(name) { return this.getAll(name).length > 0; }
  },
  fetch:async (path, options) => {
   if (path === '/api/settings/notifications/categories') {
    if (options.method === 'POST') stored = JSON.parse(options.body);
    return Response.json(stored);
   }
   if (path === '/api/settings/tdarr') return Response.json({configured:true});
   if (path === '/api/gotify/preferences') return Response.json({intervalMinutes:5});
   throw Error('Unexpected request');
  }
 };
 for (const [key, value] of Object.entries(fixture)) {
  const original = Object.getOwnPropertyDescriptor(globalThis, key);
  t.after(() => original ? Object.defineProperty(globalThis, key, original) : delete globalThis[key]);
  Object.defineProperty(globalThis, key, {value, configurable:true, writable:true});
 }
 const ui = createGotify(() => true);
 async function reload() {
  await ui.loadPreferences();
  await new Promise(resolve => setImmediate(resolve));
  assert.equal(form.dataset.loaded, '1');
 }
 await reload();
 for (const enabled of [false,true]) {
  for (const [index, name] of categories.entries()) {
   get('notification-'+name+'-enabled').checked = enabled;
   get('notification-'+name+'-delay').value = String(12 + index);
   get('notification-'+name+'-priority').value = enabled ? String(index + 1) : '';
  }
  for (const input of controls().filter(item => item.type === 'checkbox')) {
   assert.equal(input.role, input.name === 'allowedCodec' ? undefined : 'switch');
   if (input.name === 'waitSeason') input.checked = enabled;
  }
  await form.listeners.submit({preventDefault() {}});
  for (const [index, name] of categories.entries()) {
   assert.equal(stored[name].enabled, enabled);
   assert.equal(stored[name].delayMinutes, 12 + index);
   assert.equal(stored[name].priority, enabled ? index + 1 : null);
   get('notification-'+name+'-enabled').checked = !enabled;
  }
  assert.equal(stored.tdarr.groupSeason, enabled);
  assert.deepEqual(stored.tdarr.codecs, ['AV1','H265']);
  await reload();
  for (const name of categories) {
   assert.equal(get('notification-'+name+'-enabled').checked, enabled);
  }
 }
});
