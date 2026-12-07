import test from 'node:test';
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {fileURLToPath} from 'node:url';
import {resolve,dirname} from 'node:path';

const root=resolve(dirname(fileURLToPath(import.meta.url)),'..');
const languages=['fr','en','it','de','es'];
const dictionaries=Object.fromEntries(languages.map(language=>[
 language,JSON.parse(readFileSync(resolve(root,'src/i18n',language+'.json'),'utf8'))
]));
const keys=Object.keys(dictionaries.fr).sort();
test('all locale catalogs contain identical keys and nonempty translations',()=>{
 assert.ok(keys.length>100);
 for(const language of languages){
  assert.deepEqual(Object.keys(dictionaries[language]).sort(),keys,language);
  assert.ok(Object.values(dictionaries[language]).every(text=>typeof text==='string'&&text.trim()),language);
 }
});
test('all locales preserve named placeholders',()=>{
 const variables=text=>[...text.matchAll(/\{([A-Za-z0-9_]+)\}/g)].map(match=>match[1]).sort();
 for(const key of keys){
  for(const language of languages)
   assert.deepEqual(variables(dictionaries[language][key]),variables(dictionaries.fr[key]),language+' '+key);
 }
});
test('notification edition names remain data, never dictionary entries',()=>{
 for(const language of languages){
  assert.ok(dictionaries[language]['notification.movie.edition']);
  assert.ok(!Object.keys(dictionaries[language]).some(key=>key.includes('Tartampion')||key.includes('IMAX')));
 }
});

test('download center has translations for every transfer state and availability',()=>{
 const states=['queued','processing','waiting_for_files','downloading','finished','uploading',
  'error','unknown','completed','paused','warning','importPending','importBlocked',
  'importing','downloadFolderImported','grabbed'];
 const availability=['ok','partial','unconfigured','unavailable'];
 for(const language of languages){
  for(const state of states)assert.ok(dictionaries[language]['downloads.state.'+state],language+' '+state);
  for(const status of availability)assert.ok(dictionaries[language]['downloads.availability.'+status],language+' '+status);
  assert.ok(dictionaries[language]['downloads.pagination'].includes('{page}'));
  assert.ok(dictionaries[language]['downloads.pagination'].includes('{pages}'));
  assert.ok(dictionaries[language]['downloads.pagination'].includes('{count}'));
 }
});

test('all static translation markers reference existing keys in every locale',()=>{
 const html=readFileSync(resolve(root,'src/dashboard.html'),'utf8');
 const markers=[...html.matchAll(/data-i18n="([A-Za-z0-9._-]+)"/g)].map(match=>match[1]);
 assert.ok(markers.length>200);
 for(const language of languages){
  for(const key of markers)assert.ok(Object.hasOwn(dictionaries[language],key),language+' missing '+key);
 }
});
test('Gotify confirmation, monitoring and diagnostic keys are present',()=>{
 for(const language of languages){
  for(const key of ['gotify.pref.confirm','gotify.test.confirm','monitoring.state.available',
   'monitoring.state.unavailable','monitoring.state.unconfigured','console.confirmTest',
   'graph.instructions','notification.movie.edition'])
   assert.ok(dictionaries[language][key],language+' missing '+key);
 }
});

test('static French labels match their reference dictionary keys',()=>{
 const html=readFileSync(resolve(root,'src/dashboard.html'),'utf8');
 const labels=[...html.matchAll(/data-i18n="([A-Za-z0-9._-]+)"[^>]*>([^<>]+)<\/[a-z][\w-]*>/g)];
 assert.ok(labels.length>300);
 for(const [,key,htmlText] of labels){
  const source=htmlText.replaceAll('&amp;','&').replaceAll('&quot;','"');
  assert.equal(dictionaries.fr[key],source,'French source differs from '+key);
 }
});

test('storage and discovery runtime labels are translated for every supported locale',()=>{
 const paths=['src/web/js/storage.js','src/web/js/discovery.js'];
 for(const path of paths){
  const source=readFileSync(resolve(root,path),'utf8');
  const keys=[...source.matchAll(/tr\('([A-Za-z0-9._-]+)'/g)].map(match=>match[1]);
  assert.ok(keys.length>20,path+' should use reusable translations');
  for(const language of languages)
   for(const key of keys)assert.ok(Object.hasOwn(dictionaries[language],key),language+' missing '+key+' in '+path);
 }
});

test('Doctor and predictive runtime translations cover every supported locale',()=>{
 for(const language of languages){
  for(const key of ['doctor.dynamic.summary','doctor.dynamic.watchFailure',
   'doctor.runtime.4','doctor.runtime.12','predictive.dynamic.coverage',
   'predictive.runtime.4','predictive.runtime.12','predictive.runtime.availability'])
   assert.ok(dictionaries[language][key],language+' missing '+key);
 }
});
