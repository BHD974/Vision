import {translate as tr,currentLocale} from './i18n.js';
import { apiFetch } from '../api.js';
import { setRefreshLoading } from './dom.js';

const GROUPS = [
 {name:'Serveur',fields:[
  ['Version','version'],['État','ready'],['Nodes enregistrés','nodes'],
  ['CPU serveur','cpu'],['RAM utilisée','ramUsed'],['RAM totale','ramTotal'],
  ['Mémoire Tdarr','processMemory']]},
 {name:'Statistiques globales',fields:[
  ['Fichiers','totals.files'],['Transcodages','totals.transcodes'],
  ['Contrôles d’intégrité','totals.healthChecks'],['Espace économisé','totals.spaceSaved']]},
 {name:'Activité',fields:[['Fichiers en staging','live.staged']]}
];

export function formatTdarrNumber(value, decimals = 1) {
 return typeof value === 'number' && Number.isFinite(value)
  ? value.toLocaleString(currentLocale(),{maximumFractionDigits:decimals}) : 'Indisponible';
}

export function formatTdarrMetric(metric) {
 if (!metric || metric.status !== 'ok' || !Number.isFinite(metric.value)) return 'Indisponible';
 const unit = String(metric.unit || '').trim();
 const value = metric.value;
 const terabytes = n => n.toLocaleString(currentLocale(),{minimumFractionDigits:2,maximumFractionDigits:2}) + ' To';
 if (unit === 'bytes' || unit === 'B') {
  if (value >= 1e12) return terabytes(value / 1e12);
  if (value >= 1e9) return formatTdarrNumber(value / 1e9, 2) + ' Go';
  if (value >= 1e6) return formatTdarrNumber(value / 1e6, 1) + ' Mo';
  return formatTdarrNumber(value, 0) + ' octets';
 }
 if (unit.toLowerCase() === 'gb') return value >= 1000 ? terabytes(value / 1000) : formatTdarrNumber(value, 2) + ' Go';
 if (unit.toLowerCase() === 'tb') return terabytes(value);
 if (unit === 'count' || !unit) return formatTdarrNumber(value, 0);
 return formatTdarrNumber(value, 2) + ' ' + unit;
}

function valueFor(field, data) {
 if (field === 'version') return data.server?.version ? 'v' + data.server.version : 'Indisponible';
 if (field === 'ready') return typeof data.ready?.ready === 'boolean' ? (data.ready.ready ? 'Prêt' : 'Non prêt') : 'Indisponible';
 if (field === 'nodes') return formatTdarrNumber(data.nodes?.registeredNodes, 0);
 const os = data.resources?.os, process = data.resources?.process;
 if (field === 'cpu') return formatTdarrNumber(os?.cpuPerc, 1) + (Number.isFinite(os?.cpuPerc) ? ' %' : '');
 if (field === 'ramUsed') return formatTdarrNumber(os?.memUsedGB, 1) + (Number.isFinite(os?.memUsedGB) ? ' Go' : '');
 if (field === 'ramTotal') return formatTdarrNumber(os?.memTotalGB, 1) + (Number.isFinite(os?.memTotalGB) ? ' Go' : '');
 if (field === 'processMemory') return formatTdarrNumber(process?.heapUsedMB, 0) + (Number.isFinite(process?.heapUsedMB) ? ' Mo' : '');
 return formatTdarrMetric(data.metrics.find(metric => metric.id === field));
}

export function createTdarr(isAuthenticated) {
 const el = id => document.getElementById(id);
 let generation = 0, refreshGeneration = 0, settingsRequest = 0;
 const current = g => isAuthenticated() && g === generation;
 async function read(path, options = {}) {
  const response = await apiFetch(path, {credentials:'same-origin',cache:'no-store',...options});
  if (!response.ok) throw Error('Tdarr indisponible (' + response.status + ')');
  return response.json();
 }
 function clearTdarrPrivateData() {
  ++generation; ++settingsRequest;
  ++refreshGeneration;
  for(const id of ['tdarr-status','tdarr-feedback','tdarr-metrics']) el(id).replaceChildren();
  for(const id of ['tdarr-url','tdarr-api']) el(id).value = '';
  setRefreshLoading(el('tdarr-refresh'),false);
  for(const id of ['tdarr-test','tdarr-save']) el(id).disabled = false;
 }
 function metricRow(label, value) {
  const item = document.createElement('div'), name = document.createElement('span'), detail = document.createElement('strong');
  item.className = 'dash-line';
  name.textContent = label;
  detail.textContent = value;
  item.append(name, detail);
  return item;
 }
 function render(data) {
  const container = el('tdarr-metrics');
  container.replaceChildren();
  for(const group of GROUPS) {
   const section = document.createElement('section'), heading = document.createElement('h4');
   section.className = 'tdarr-group';heading.textContent = group.name;section.append(heading);
   for(const [label,field] of group.fields) section.append(metricRow(label,valueFor(field,data)));
   container.append(section);
  }
  if(data.diagnostics?.pieEntries > 0) {
   const section=document.createElement('section'),heading=document.createElement('h4');
   section.className='tdarr-group';
   heading.textContent=tr('interface.feedback.distribution',"Répartition");
   section.append(heading,metricRow('Catégories disponibles',formatTdarrNumber(data.diagnostics.pieEntries,0)));
   container.append(section);
  }
 }
 async function refresh(force = false) {
  if (!isAuthenticated() || (force !== true && el('tdarr-refresh').disabled)) return;
  const g = generation, request = ++refreshGeneration;
  const active = () => current(g) && request === refreshGeneration;
  setRefreshLoading(el('tdarr-refresh'),true);
  el('tdarr-status').textContent = tr('monitoring.loading',"Chargement…");
  try {
   const names=['server','nodes','statistics','readiness','resources','diagnostics'];
   const results=await Promise.allSettled(names.map(name=>read('/api/tdarr/'+name)));
   if (!active()) return;
   const resolved=Object.fromEntries(names.map((name,i)=>[name,results[i].status==='fulfilled'?results[i].value:null]));
   const data={server:resolved.server,nodes:resolved.nodes,ready:resolved.readiness,
    resources:resolved.resources,diagnostics:resolved.diagnostics,
    metrics:Array.isArray(resolved.statistics)?resolved.statistics:[]};
   el('tdarr-status').textContent = resolved.server?.version ? tr("integration.feedback.version","Connexion à {service} réussie · v{version}",{service:'Tdarr',version:resolved.server.version}) : 'Serveur indisponible';
   render(data);
  } catch {
   if(active()) el('tdarr-status').textContent = tr('interface.feedback.tdarrUnavailable',"Supervision Tdarr indisponible.");
  } finally { if (active()) setRefreshLoading(el('tdarr-refresh'),false); }
 }
 async function loadTdarrSettingsStatus() {
  if (!isAuthenticated() || el('tdarr-save').disabled) return;
  const g = generation, request = ++settingsRequest;
  try {
   const data = await read('/api/settings/tdarr');
   if (!current(g) || request !== settingsRequest) return;
   el('tdarr-url').value = data.url || '';
   el('tdarr-feedback').textContent = data.configured ? tr("integration.feedback.keyConfigured","{service} configuré. Clé conservée côté serveur.",{service:'Tdarr'}) : tr("integration.unconfigured.tdarr","Tdarr non configuré.");
  } catch { if (current(g) && request === settingsRequest) el('tdarr-feedback').textContent = tr("integration.feedback.configUnavailable","Configuration de {service} indisponible",{service:'Tdarr'}); }
 }
 async function submit(save) {
  if (!isAuthenticated() || el('tdarr-save').disabled) return;
  const g = generation, url = el('tdarr-url').value.trim(), api_key = el('tdarr-api').value.trim();
  if (!url || !api_key) { el('tdarr-feedback').textContent = tr("integration.feedback.apiRequired","Renseigne l’adresse et la clé API de {service}.",{service:'Tdarr'}); return; }
  ++settingsRequest;
  el('tdarr-api').value = '';
  el('tdarr-test').disabled = el('tdarr-save').disabled = true;
  try {
   const data = await read('/api/settings/tdarr' + (save ? '' : '/test'), {
    method:'POST', headers:{'Content-Type':'application/json'}, body:JSON.stringify({url,api_key})
   });
   if (!current(g)) return;
   el('tdarr-feedback').textContent = save ? tr("integrationSettings.saved","Configuration enregistrée et chiffrée.") : tr("integration.feedback.version","Connexion à {service} réussie · v{version}",{service:'Tdarr',version:data.version});
   if (save) refresh(true);
  } catch (error) { if (current(g)) el('tdarr-feedback').textContent = error.message; }
  finally { if (current(g)) el('tdarr-test').disabled = el('tdarr-save').disabled = false; }
 }
 el('tdarr-refresh').addEventListener('click', () => refresh());
 el('tdarr-test').addEventListener('click', () => submit(false));
 el('tdarr-save').addEventListener('click', () => submit(true));
 return {clearTdarrPrivateData,loadTdarrSettingsStatus,refreshTdarr:refresh};
}
