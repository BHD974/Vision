import {translate as tr,currentLocale} from './i18n.js';
import { apiFetch } from '../api.js';

import { historyRow, renderHistory, libraryRow, setRefreshLoading, monitoringSession, monitoringHistory } from './dom.js';
const HISTORY_PAGE_SIZE = 50;

export function createQuven(isAuthenticated) {
 let overviewRequest = 0, sessionsRequest = 0, historyRequest = 0, historyOffset = 0, historyNext = false, historyExpanded = false, historyRows = [];

 let settingsRequest = 0, mcpRequest = 0;
 const settingsCurrent = request => isAuthenticated() && request === settingsRequest;

 function text(id, value) {
  document.getElementById(id).textContent = value;
 }
 async function read(path, options = {}) {
  const response = await apiFetch(path, { credentials: 'same-origin', cache: 'no-store', ...options });
  const data = await response.json().catch(() => ({}));
  if (!response.ok) throw Error(data.error || tr('quven.review.unavailable',"Quven indisponible"));
  return data;
 }
 function addRow(target, title, detail, posterUrl = null) {
  target.append(historyRow(title, detail, posterUrl));
 }
 function drawHistory() {
  renderHistory(document.getElementById('quven-history-list'),
   document.getElementById('quven-history-more'), historyRows, historyExpanded);
 }
 function clearQuvenPrivateData() {
  ++settingsRequest; ++mcpRequest;
  document.getElementById('quven-mcp-key').value = '';
  document.getElementById('quven-mcp-url').value = '';
  document.getElementById('quven-mcp-feedback').textContent = tr('security.ui.34',"MCP désactivé.");
  for (const id of ['quven-mcp-test','quven-mcp-save','quven-mcp-disable']) document.getElementById(id).disabled = false;
  for (const id of ['quven-test', 'quven-save']) document.getElementById(id).disabled = false;
  ++overviewRequest;
  ++sessionsRequest;
  ++historyRequest;
  historyOffset = 0;
  historyNext = false;
  historyExpanded = false; historyRows = [];
  for (const id of ['quven-server-status', 'quven-overview-libraries', 'quven-overview-sessions', 'quven-sessions-status', 'quven-history-status', 'quven-history-list', 'quven-feedback']) {
   document.getElementById(id).replaceChildren();
  }
  for (const id of ['quven-url', 'quven-api']) document.getElementById(id).value = '';
  setRefreshLoading(document.getElementById('quven-sessions-refresh'),false);
  setRefreshLoading(document.getElementById('quven-overview-refresh'),false);
  document.getElementById('quven-history-more').hidden = true;
  document.getElementById('quven-history-prev').disabled = true;
  document.getElementById('quven-history-next').disabled = true;
 }

 async function loadQuvenOverview() {
  if (!isAuthenticated()) return;
  const button = document.getElementById('quven-overview-refresh');
  if (button.disabled) return;
  const request = ++overviewRequest;
  setRefreshLoading(button,true);
  text('quven-server-status', tr('quven.display.loadingQuven',"Chargement Quven…"));
  try {
   const [server, statistics, libraries] = await Promise.all([
    read('/api/quven/server'), read('/api/quven/statistics'),
    read('/api/quven/libraries')
   ]);
   if (!isAuthenticated() || request !== overviewRequest) return;
   const format = n => Number(n).toLocaleString(currentLocale());
   const librariesList = document.getElementById('quven-overview-libraries');
   librariesList.replaceChildren();
   text('quven-server-status', (server.name || 'Quven') + ' · v' + (server.version || '?') +
    ' · ' + tr('quven.display.libraryTotals',"{movies} films · {shows} séries · {episodes} épisodes · {storage} To",{movies:format(statistics.movieCount),shows:format(statistics.showCount),episodes:format(statistics.episodeCount),storage:(Number(statistics.totalStorageBytes)/1e12).toLocaleString(currentLocale(),{maximumFractionDigits:2})}));
   for (const library of Array.isArray(libraries.items) ? libraries.items : []) {
    librariesList.append(libraryRow(library.name || 'Bibliothèque',
     tr('quven.display.fileCount',"{count} fichiers",{count:format(library.fileCount)}), library.kind));
   }
  } catch (error) {
   if (isAuthenticated() && request === overviewRequest) text('quven-server-status', error.message);
  } finally {
   if (request === overviewRequest) setRefreshLoading(button,false);
  }
 }

 async function loadQuvenSessions() {
  if (!isAuthenticated()) return;
  const button = document.getElementById('quven-sessions-refresh');
  const sessionsList = document.getElementById('quven-overview-sessions');
  if (button.disabled) return;
  const request = ++sessionsRequest;
  setRefreshLoading(button,true);
  text('quven-sessions-status', 'Chargement…');
  try {
   const sessions = await read('/api/quven/sessions');
   if (!isAuthenticated() || request !== sessionsRequest) return;
   const active = Array.isArray(sessions.items) ? sessions.items : [];
   sessionsList.replaceChildren();
   for (const session of active) {
    const progress = session.durationSeconds > 0 ?
     Math.round(100 * session.positionSeconds / session.durationSeconds) + ' %' : 'progression inconnue';
    const view=monitoringSession('quven',session);
    const mode=({direct_play:'Direct Play',direct_stream:'Direct Stream',transcode:'Transcodage',
     direct_or_stream:'Direct ou flux direct',unknown:'Mode inconnu'})[view.mode];
    const details=[session.seriesTitle,progress,mode,view.user,view.player,
     view.bandwidthKbps===null?null:view.bandwidthKbps+' kbit/s'];
    addRow(sessionsList, view.title,details.filter(Boolean).join(' · '),view.poster);
   }
   text('quven-sessions-status', active.length ? active.length + ' lecture(s) en cours' : 'Aucune lecture en cours.');
  } catch (error) {
   if (isAuthenticated() && request === sessionsRequest) text('quven-sessions-status', error.message);
  } finally {
   if (request === sessionsRequest) setRefreshLoading(button,false);
  }
 }

 async function loadQuvenHistory(offset = 0) {
  if (!isAuthenticated()) return;
  const request = ++historyRequest;
  text('quven-history-status', 'Chargement de l’historique…');
  try {
   const page = await read('/api/quven/history/' + offset);
   if (request !== historyRequest || !isAuthenticated()) return;
   const list = document.getElementById('quven-history-list');
   list.replaceChildren();
   const items = Array.isArray(page.items) ? page.items : [];
   historyExpanded = false;
   historyRows = items.map(item => {
    const ended = new Date(item.endedUtc);
    const date = Number.isFinite(ended.getTime()) ? ended.toLocaleString(currentLocale()) : 'Date inconnue';
    const view=monitoringHistory('quven',item);
    const mode=({direct_play:'Direct Play',direct_stream:'Direct Stream',transcode:'Transcodage'})[view.mode];
    const details=[date,view.completion,mode,view.user,view.player,
     view.bitrateKbps===null?null:view.bitrateKbps+' kbit/s'];
    return historyRow(view.title,details.filter(Boolean).join(' · '),view.poster);
   });
   drawHistory();
   historyOffset = offset;
   historyNext = offset + items.length < Number(page.totalCount) && items.length === HISTORY_PAGE_SIZE;
   document.getElementById('quven-history-prev').disabled = offset === 0;
   document.getElementById('quven-history-next').disabled = !historyNext;
   text('quven-history-status', tr('quven.display.historyCount',"{count} lecture(s) · {total} au total",{count:items.length,total:Number(page.totalCount).toLocaleString(currentLocale())}));
  } catch (error) {
   if (request === historyRequest && isAuthenticated()) text('quven-history-status', error.message);
  }
 }

 async function loadMcpStatus() {
  if (!isAuthenticated()) return;
  const ticket = ++mcpRequest;
  try {
   const data = await read('/api/settings/quven/mcp');
   if (!isAuthenticated() || ticket !== mcpRequest) return;
   document.getElementById('quven-mcp-url').value = data.url || '';
   text('quven-mcp-feedback', data.migrationRequired ?
    tr('quven.display.legacyMcpConfigurationDisabledEnterTheAddressAndAQvaKey',"Ancienne configuration MCP désactivée : renseigne l’adresse et une clé qva_.") :
    !data.configured ? tr('quven.display.mcpDisabledKeyNotSaved',"MCP désactivé. Clé non enregistrée.") :
    data.enabled ? 'MCP activé · outils : '+(data.tools||[]).join(', ')+' · aucune exécution.' :
    tr('quven.display.mcpDisabledEncryptedKeyRetained',"MCP désactivé · clé conservée chiffrée."));
  } catch {
   if (isAuthenticated() && ticket === mcpRequest) text('quven-mcp-feedback','Statut MCP indisponible.');
  }
 }
 async function submitMcp(mode) {
  if (!isAuthenticated()) return;
  const keyInput = document.getElementById('quven-mcp-key');
  const url = document.getElementById('quven-mcp-url').value.trim();
  const key = keyInput.value.trim();
  if(mode!=='disable') {
   try {
    const parsed=new URL(url);
    if(!['http:','https:'].includes(parsed.protocol)||parsed.pathname!=='/mcp'||
      parsed.username||parsed.password||parsed.search||parsed.hash)throw Error();
   }catch {text('quven-mcp-feedback',tr('quven.display.invalidMcpAddressItMustEndInMcp',"Adresse MCP complète invalide (terminaison /mcp requise)."));return;}
  }
  if (mode!=='disable'&&!/^qva_[A-Za-z0-9_-]{8,252}$/.test(key)) {
   text('quven-mcp-feedback',tr('quven.display.invalidQuvenQvaAssistantKey',"Clé assistant Quven qva_ invalide."));return;
  }
  const ticket = ++mcpRequest;
  const buttons = ['quven-mcp-test','quven-mcp-save','quven-mcp-disable'].map(id=>document.getElementById(id));
  buttons.forEach(button=>button.disabled=true);
  keyInput.value='';
  text('quven-mcp-feedback',mode==='disable'?tr('quven.display.disablingMcp',"Désactivation MCP…"):tr('quven.display.discoveringReadOnlyMcpTools',"Découverte MCP en lecture seule…"));
  try {
   const endpoint=mode==='disable'?'/api/settings/quven/mcp/disable':
    mode==='test'?'/api/settings/quven/mcp/test':'/api/settings/quven/mcp';
   const result=await read(endpoint,{method:'POST',
    ...(mode==='disable'?{}:{headers:{'Content-Type':'application/json'},
     body:JSON.stringify({apiKey:key,url,enabled:true})})});
   if (!isAuthenticated() || ticket!==mcpRequest) return;
   text('quven-mcp-feedback',mode==='disable'?'MCP désactivé.':
    (mode==='save'?tr('quven.display.mcpSavedAndEnabled',"MCP enregistré et activé. "):tr('quven.display.mcpAuthenticationAndDiscoveryConfirmed',"Authentification et découverte MCP confirmées. "))+
    ((result.discovery?.tools||result.tools||[]).join(', ')||tr('quven.display.noReadOnlyToolsAvailable',"Aucun outil de lecture disponible"))+
    tr('quven.display.WriteToolsExcludedExecutionDisabled'," · outils d’écriture exclus · exécution interdite."));
  } catch(error) {
   if (isAuthenticated() && ticket===mcpRequest) text('quven-mcp-feedback',error.message);
  } finally {
   if (ticket===mcpRequest) buttons.forEach(button=>button.disabled=false);
  }
 }
 async function loadQuvenSettingsStatus() {
  if (!isAuthenticated()) return;
  if (document.getElementById('quven-save').disabled) return;
  const request = ++settingsRequest;
  try {
   const data = await read('/api/settings/quven');
   if (!settingsCurrent(request)) return;
   document.getElementById('quven-url').value = data.url || '';
   text('quven-feedback', data.configured ? tr('quven.display.quvenConfiguredKeyEncryptedOnTheServer',"Quven configuré. Clé chiffrée côté serveur.") : 'Quven non configuré.');
  } catch { if (settingsCurrent(request)) text('quven-feedback', 'Statut Quven indisponible.'); }
  if(settingsCurrent(request))void loadMcpStatus();
 }

 async function submitSettings(save) {
  if (!isAuthenticated() || document.getElementById('quven-save').disabled) return;
  const urlInput = document.getElementById('quven-url');
  const keyInput = document.getElementById('quven-api');
  const url = urlInput.value.trim(), api_key = keyInput.value.trim();
  if (!isAuthenticated() || !url || !api_key) {
   text('quven-feedback', tr('quven.display.enterTheQuvenAddressAndIntegrationKey',"Renseigne l’adresse et une clé d’intégration Quven."));
   return;
  }
  const buttons = [document.getElementById('quven-test'), document.getElementById('quven-save')];
  const request = ++settingsRequest;
  keyInput.value = '';
  buttons.forEach(button => { button.disabled = true; });
  text('quven-feedback', tr('quven.display.checkingConnection',"Vérification de la connexion…"));
  try {
   const data = await read(save ? '/api/settings/quven' : '/api/settings/quven/test', {
    method: 'POST', headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ url, api_key })
   });
   if (!settingsCurrent(request)) return;
   text('quven-feedback', save ? tr('quven.display.quvenSettingsSavedAndEncrypted',"Quven enregistré et chiffré.") :
    'Connexion réussie : ' + (data.name || 'Quven') + ' · ' + (data.version || tr('quven.display.unknownVersion',"version inconnue")));
   if (save) { loadQuvenOverview(); loadQuvenSessions(); loadQuvenHistory(); }
  } catch (error) {
   if (settingsCurrent(request)) text('quven-feedback', error.message);
  } finally {
   if (settingsCurrent(request)) buttons.forEach(button => { button.disabled = false; });
  }
 }

 document.getElementById('quven-overview-refresh').addEventListener('click', loadQuvenOverview);
 document.getElementById('quven-sessions-refresh').addEventListener('click', loadQuvenSessions);
 document.getElementById('quven-history-more').addEventListener('click', () => {
  if (!isAuthenticated()) return;
  historyExpanded = !historyExpanded; drawHistory();
 });
 document.getElementById('quven-history-refresh').addEventListener('click', () => loadQuvenHistory(0));
 document.getElementById('quven-history-prev').addEventListener('click', () =>
  loadQuvenHistory(Math.max(0, historyOffset - HISTORY_PAGE_SIZE)));
 document.getElementById('quven-history-next').addEventListener('click', () => {
  if (historyNext) loadQuvenHistory(historyOffset + HISTORY_PAGE_SIZE);
 });
 document.getElementById('quven-test').addEventListener('click', () => submitSettings(false));
 document.getElementById('quven-save').addEventListener('click', () => submitSettings(true));
 document.getElementById('quven-mcp-test').addEventListener('click', () => submitMcp('test'));
 document.getElementById('quven-mcp-save').addEventListener('click', () => submitMcp('save'));
 document.getElementById('quven-mcp-disable').addEventListener('click', () => submitMcp('disable'));

 return { clearQuvenPrivateData, loadQuvenOverview, loadQuvenSessions, loadQuvenHistory, loadQuvenSettingsStatus };
}
