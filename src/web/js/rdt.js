import {translate as tr,currentLocale} from './i18n.js';
import { apiFetch } from '../api.js';

export function createRdt(isAuthenticated, service='rdt', label='RDT-Client') {
 const path='/api/settings/'+service;
 const destinations=service==='download-station'?document.getElementById(service+'-destinations'):null;
 const el = id => document.getElementById(service+'-'+id);
 let generation = 0, settingsRequest = 0;
 const current = g => isAuthenticated() && generation === g;
 async function read(path, options = {}) {
  const response = await apiFetch(path, {credentials:'same-origin',cache:'no-store',...options});
  const data = await response.json().catch(() => ({}));
  if (!response.ok) throw Error(data.error || label+' indisponible');
  return data;
 }
 function clearRdtPrivateData() {
  ++generation; ++settingsRequest;
  for (const id of ['url','user','password']) el(id).value = '';
  if(destinations)destinations.value='';
  el('feedback').textContent = '';
  el('test').disabled = false;
  el('save').disabled = false;
 }
 async function loadRdtSettingsStatus() {
  if (!isAuthenticated() || el('save').disabled) return;
  const g = generation, request = ++settingsRequest;
  try {
   const data = await read(path);
   if (!current(g) || request !== settingsRequest) return;
   el('url').value = data.url || '';
   if(destinations)destinations.value=Array.isArray(data.destinations)?data.destinations.join('\n'):'';
   el('feedback').textContent = data.configured
    ? label+' configuré. Identifiants conservés côté serveur.'
    : tr("integration.feedback.unconfigured","{service} non configuré.",{service:label});
  } catch {
   if (current(g) && request === settingsRequest) el('feedback').textContent = tr('rdt.configUnavailable',"Configuration {service} indisponible.",{service:label});
  }
 }
 async function submit(save) {
  if (!isAuthenticated() || el('save').disabled) return;
  const g = generation;
  const url = el('url').value.trim();
  const username = el('user').value.trim();
  const password = el('password').value;
  const credentialsValid=service==='transmission'?Boolean(username)===Boolean(password):Boolean(username&&password);
  if (!url || !credentialsValid) {
   el('feedback').textContent = service==='transmission'?'Renseigne l’adresse et les deux identifiants si l’authentification est activée.':'Renseigne l’adresse, l’identifiant et le mot de passe.';
   return;
  }
  ++settingsRequest;
  el('password').value = '';
  el('test').disabled = true;
  el('save').disabled = true;
  el('feedback').textContent = tr("integrationSettings.connecting","Connexion en cours…");
  try {
   const data = await read(path + (save ? '' : '/test'), {
    method:'POST',
    headers:{'Content-Type':'application/json'},
    body:JSON.stringify({url,username,password,...(destinations?{destinations:[...new Set(destinations.value.split('\n').map(path=>path.trim()).filter(Boolean))]}:{})}),
   });
   if (!current(g)) return;
   el('feedback').textContent = data.saved
    ? label+' enregistré. Identifiants chiffrés côté serveur.'
    : tr("integration.feedback.transfers","Connexion réussie · {count} transferts accessibles.",{count:data.count.toLocaleString(currentLocale())});
   // The submitted URL is already displayed; do not race a redundant status read.
  } catch (error) {
   if (current(g)) el('feedback').textContent = error.message;
  } finally {
   if (current(g)) {
    el('test').disabled = false;
    el('save').disabled = false;
   }
  }
 }
 el('test').addEventListener('click', () => submit(false));
 el('save').addEventListener('click', () => submit(true));
 return { clearRdtPrivateData, loadRdtSettingsStatus };
}
