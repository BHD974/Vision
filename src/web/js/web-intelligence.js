import {translate as tr} from './i18n.js';
import {apiFetch} from '/web/api.js';

const endpoint='/api/settings/web-intelligence';

export function mountWebIntelligence(){
 const form=document.getElementById('webint-form');
 if(!form)return;
 const ids=['wikipedia','wikidata','tmdb','tvdb','tmdb-token','tvdb-key','tvdb-pin','clear-tmdb','clear-tvdb-key','clear-tvdb-pin'];
 const fields=Object.fromEntries(ids.map(id=>[id,document.getElementById('webint-'+id)]));
 const feedback=document.getElementById('webint-feedback');
 const tmdbStatus=document.getElementById('webint-tmdb-status');
 const tvdbStatus=document.getElementById('webint-tvdb-status');
 const pinStatus=document.getElementById('webint-tvdb-pin-status');
 let generation=0,busy=false;
 const secrets=['tmdb-token','tvdb-key','tvdb-pin'];
 const clears=['clear-tmdb','clear-tvdb-key','clear-tvdb-pin'];

 function setBusy(value){
  busy=value;
  for(const field of form.querySelectorAll('input,button'))field.disabled=value;
 }
 function resetSecrets(){
  for(const field of secrets)fields[field].value='';
  for(const field of clears)fields[field].checked=false;
 }
 function configured(element,value){
  element.textContent=value?tr('web.configured','Identifiant enregistré'):
   tr('web.notConfigured','Aucun identifiant enregistré');
 }
 function show(settings){
  fields.wikipedia.checked=settings.wikipediaEnabled===true;
  fields.wikidata.checked=settings.wikidataEnabled===true;
  fields.tmdb.checked=settings.tmdbEnabled===true;
  fields.tvdb.checked=settings.tvdbEnabled===true;
  configured(tmdbStatus,settings.tmdbConfigured===true);
  configured(tvdbStatus,settings.tvdbConfigured===true);
  configured(pinStatus,settings.tvdbPinConfigured===true);
 }
 function clear(){
  generation++;setBusy(false);resetSecrets();
  for(const field of ['wikipedia','wikidata','tmdb','tvdb'])fields[field].checked=false;
  tmdbStatus.textContent='';tvdbStatus.textContent='';pinStatus.textContent='';
  feedback.textContent=tr('web.loginRequired','Connectez-vous pour gérer Web Intelligence.');
 }
 async function request(options){
  const response=await apiFetch(endpoint,{credentials:'same-origin',cache:'no-store',...options});
  if(!response.ok)throw Error('HTTP '+response.status);
  return response.json();
 }
 async function refresh(){
  if(busy||document.body.classList.contains('auth-gate'))return;
  const epoch=++generation;
  try{
   const settings=await request();
   if(epoch!==generation||busy)return;
   show(settings);resetSecrets();
   feedback.textContent='';
  }catch{
   if(epoch===generation&&!busy)feedback.textContent=tr('web.loadFailure','Impossible de charger Web Intelligence.');
  }
 }
 form.addEventListener('submit',async event=>{
  event.preventDefault();
  if(busy)return;
  const payload={
   wikipediaEnabled:fields.wikipedia.checked,
   wikidataEnabled:fields.wikidata.checked,
   tmdbEnabled:fields.tmdb.checked,
   tvdbEnabled:fields.tvdb.checked,
   clearTmdbToken:fields['clear-tmdb'].checked,
   clearTvdbKey:fields['clear-tvdb-key'].checked,
   clearTvdbPin:fields['clear-tvdb-pin'].checked
  };
  if(fields['tmdb-token'].value.trim())payload.tmdbToken=fields['tmdb-token'].value.trim();
  if(fields['tvdb-key'].value.trim())payload.tvdbKey=fields['tvdb-key'].value.trim();
  if(fields['tvdb-pin'].value.trim())payload.tvdbPin=fields['tvdb-pin'].value.trim();
  const epoch=++generation;
  setBusy(true);
  try{
   const settings=await request({method:'POST',
    headers:{'Content-Type':'application/json'},body:JSON.stringify(payload)});
   if(epoch!==generation)return;
   show(settings);resetSecrets();
   feedback.textContent=tr('web.saved','Web Intelligence enregistrée.');
  }catch{
   if(epoch===generation)feedback.textContent=
    tr('web.saveFailure','Enregistrement refusé : vérifiez les clés et les autorisations.');
  }finally{if(epoch===generation)setBusy(false);}
 });
 const onPage=()=>{if(location.hash==='#options')void refresh();else resetSecrets();};
 window.addEventListener('hashchange',onPage);
 if(location.hash==='#options')void refresh();
 return {refresh,clear};
}
