export const supportedLanguages = Object.freeze(['fr', 'en', 'it', 'de', 'es']);
export function normalizeLanguage(value) {
 const code = typeof value === 'string' ? value.toLowerCase().split('-')[0] : '';
 return supportedLanguages.includes(code) ? code : 'fr';
}
export function createI18n(catalogs, initial = 'fr') {
 let language = normalizeLanguage(initial);
 const listeners = new Set();
 function lookup(key) {
  return catalogs[language]?.[key] ?? catalogs.fr?.[key];
 }
 function t(key, variables = {}) {
  const category = typeof variables.count === 'number'
   ? new Intl.PluralRules(language).select(variables.count) : null;
  const template = (category ? lookup(key + '.' + category) : undefined) ?? lookup(key) ?? key;
  return String(template).replace(/\{([a-zA-Z0-9_]+)\}/g,
   (match, name) => Object.hasOwn(variables, name) ? String(variables[name]) : match);
 }
 return {
  t,
  get language() { return language; },
  setLanguage(value) {
   const next = normalizeLanguage(value);
   if (next === language) return;
   language = next;
   for (const listener of listeners) listener(language);
  },
  subscribe(listener) {
   listeners.add(listener);
   return () => listeners.delete(listener);
  },
  number(value, options) { return new Intl.NumberFormat(language, options).format(value); },
  date(value, options) { return new Intl.DateTimeFormat(language, options).format(value); }
 };
}

let activeEngine=null;
export function activateI18n(engine){activeEngine=engine;}
export function translate(key,fallback,variables={}){const value=activeEngine?.t(key,variables);
 return value===undefined||value===key?String(fallback??key).replace(/\{([a-zA-Z0-9_]+)\}/g,(match,name)=>Object.hasOwn(variables,name)?String(variables[name]):match):value;}
export function currentLocale(){return activeEngine?.language??'fr-FR';}

export function setTranslatedLabel(element,key,fallback){
 element.setAttribute('data-i18n',key);
 element.textContent=translate(key,fallback);
}
