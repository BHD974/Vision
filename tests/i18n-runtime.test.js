import test from 'node:test';
import assert from 'node:assert/strict';
import {createI18n,normalizeLanguage,activateI18n,translate,currentLocale} from '../src/web/js/i18n.js';

const catalogs={
 fr:{'message':'Bonjour {name}','count.one':'{count} élément','count.other':'{count} éléments'},
 en:{'message':'Hello {name}','count.one':'{count} item','count.other':'{count} items'}
};
test('browser locale normalization defaults to French',()=>{
 assert.equal(normalizeLanguage('en-US'),'en');
 assert.equal(normalizeLanguage('it-IT'),'it');
 assert.equal(normalizeLanguage('de-DE'),'de');
 assert.equal(normalizeLanguage('es-ES'),'es');
 assert.equal(normalizeLanguage('pt-BR'),'fr');
 assert.equal(normalizeLanguage(null),'fr');
});
test('switches locale without rebuilding state and keeps interpolation',()=>{
 const engine=createI18n(catalogs,'fr');
 const changes=[];
 const unsubscribe=engine.subscribe(language=>changes.push(language));
 assert.equal(engine.t('message',{name:'Vision'}),'Bonjour Vision');
 engine.setLanguage('en-GB');
 assert.equal(engine.t('message',{name:'Vision'}),'Hello Vision');
 assert.equal(engine.t('count',{count:1}),'1 item');
 assert.equal(engine.t('count',{count:3}),'3 items');
 assert.deepEqual(changes,['en']);
 engine.setLanguage('en');
 assert.deepEqual(changes,['en']);
 unsubscribe();
 engine.setLanguage('fr');
 assert.deepEqual(changes,['en']);
 assert.equal(engine.t('count',{count:2}),'2 éléments');
});
test('fallback uses French only for missing translations',()=>{
 const engine=createI18n({fr:{title:'En français'},en:{}},'en');
 assert.equal(engine.t('title'),'En français');
 assert.equal(engine.t('unknown.key'),'unknown.key');
 activateI18n(engine);
 assert.equal(translate('title','default'),'En français');
 assert.equal(translate('unknown.key','default'),'default');
 assert.equal(currentLocale(),'en');
});
