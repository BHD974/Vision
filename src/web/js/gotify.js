import { apiFetch } from '../api.js';
import { sendGotifyTest } from './console.js';
import {translate as tr,currentLocale} from './i18n.js';

export function createGotify(isAuthenticated) {
 const el = id => document.getElementById(id);
 let generation = 0, settingsRequest = 0, preferencesRequest = 0;
 let configured = false;
 let deliveryWasEnabled = false;
 let storedPreferences = null;
 const categoryNames = ['movies','series','anime','music'];
 let categoryRevision = 0;
 const categoryForm = el('notification-categories');
 const categoryStatus = el('notification-categories-status');
 let codecPanel = null;
 function showCodecWait(policy, configured) {
  codecPanel?.remove();
  codecPanel = null;
  if (!configured) return;
  const panel = document.createElement('fieldset');
  panel.className = 'codec-options';
  const legend = document.createElement('legend');
  legend.textContent = tr('gotify.wait.title');
  panel.append(legend);
  function checkbox(name, value, text, checked) {
   const label = document.createElement('label');
   const input = document.createElement('input');
   input.type = 'checkbox';
   input.name = name;
   if (name !== 'allowedCodec') input.role = 'switch';
   input.value = value;
   input.checked = checked;
   const caption = document.createElement('span');
   caption.textContent = text;
   label.append(input, caption);
   panel.append(label);
  }
  function select(name, labelKey, options, selected) {
   const label = document.createElement('label');
   const input = document.createElement('select');
   input.name = name;
   for (const [value, text] of options) input.add(new Option(text, value));
   input.value = String(selected);
   label.append(tr(labelKey)+' ', input);
   panel.append(label);
  }
  checkbox('waitCodec','1',tr('gotify.wait.enable'),policy?.enabled === true);
  const codecs = {AV1:'AV1',H265:'HEVC / H.265',H264:'AVC / H.264',VP9:'VP9','MPEG-2':'MPEG-2','VC-1':'VC-1'};
  for (const [value,label] of Object.entries(codecs)) {
   checkbox('allowedCodec',value,label,policy?.codecs?.includes(value) === true);
  }
  const hours = [1,6,12,24,48,72].map(n=>[String(n),n+' h']);
  hours.push(['',tr('gotify.wait.unlimited')]);
  select('waitHours','gotify.wait.hours',hours,policy?.hours ?? '');
  select('waitExpiry','gotify.wait.expiry',[
   ['send',tr('gotify.wait.send')],['warn',tr('gotify.wait.warn')],['wait',tr('gotify.wait.keep')]
  ],policy?.expiry ?? 'wait');
  checkbox('waitSeason','1',tr('gotify.wait.group'),policy?.groupSeason === true);
  el('notification-categories-save').before(panel);
  codecPanel = panel;
 }
 function enableCategories(enabled) {
  for(const control of categoryForm.elements) control.disabled = !enabled;
 }
 async function loadCategories() {
  const g = generation, revision = ++categoryRevision;
  enableCategories(false);
  try {
   const [data,tdarr] = await Promise.all([
    request('/api/settings/notifications/categories'),
    request('/api/settings/tdarr').catch(()=>null)
   ]);
   if(!current(g) || revision !== categoryRevision) return;
   for(const name of categoryNames) {
    el('notification-'+name+'-enabled').checked = data[name].enabled !== false;
    el('notification-'+name+'-delay').value = String(data[name].delayMinutes);
    el('notification-'+name+'-priority').value = data[name].priority ?? '';
   }
   showCodecWait(data.tdarr,tdarr?.configured === true);
   categoryForm.dataset.loaded = '1';
   enableCategories(true);
  } catch(error) {
   if(current(g) && revision === categoryRevision) categoryStatus.textContent = error.message;
  }
 }
 categoryForm.addEventListener('submit',async event=>{
  event.preventDefault();
  if(!isAuthenticated() || el('notification-categories-save').disabled || !categoryForm.reportValidity()) return;
  const g = generation;
  const data = Object.fromEntries(categoryNames.map(name=>{
   const priority = el('notification-'+name+'-priority').value;
   return [name,{enabled:el('notification-'+name+'-enabled').checked,delayMinutes:Number(el('notification-'+name+'-delay').value),priority:priority===''?null:Number(priority)}];
  }));
  if (codecPanel) {
   const form = new FormData(categoryForm);
   const hours = form.get('waitHours');
   data.tdarr = {enabled:form.has('waitCodec'),codecs:form.getAll('allowedCodec'),
    hours:hours ? Number(hours) : null, expiry:form.get('waitExpiry'),groupSeason:form.has('waitSeason')};
   if (data.tdarr.enabled && !data.tdarr.codecs.length) {
    categoryStatus.textContent = tr('gotify.wait.required');
    return;
   }
  }
  enableCategories(false);
  try {
   await request('/api/settings/notifications/categories',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify(data)});
   if(current(g)) categoryStatus.textContent = tr('gotify.pref.saved','Préférences enregistrées.');
  } catch(error) {
   if(current(g)) categoryStatus.textContent = error.message;
  } finally { if(current(g)) enableCategories(true); }
 });
 const current = request => isAuthenticated() && generation === request;
 const tests = ['gotify-send-test','gotify-test-movie','gotify-test-series','gotify-test-anime'];
 const controls = ['gotify-test','gotify-save',...tests];
 const syncTests = () => tests.forEach(id => { if(el(id)) el(id).disabled = !configured; });
 const prefControls = ['gotify-pref-save'];
 async function request(path, options = {}) {
  const response = await apiFetch(path, {credentials:'same-origin',cache:'no-store',...options});
  const data = await response.json().catch(() => ({}));
  if (!response.ok) throw Error(data.error || tr('gotify.error','Gotify indisponible'));
  return data;
 }
 function syncGroup() {
  el('gotify-pref-summary-row').hidden = !el('gotify-pref-group').checked;
 }
 function clearGotifyPrivateData() {
  generation++; settingsRequest++; preferencesRequest++; categoryRevision++;
  showCodecWait(null,false);
  categoryForm.reset(); delete categoryForm.dataset.loaded; enableCategories(false); categoryStatus.textContent = '';
  configured = false;
  el('gotify-url').value = '';
  el('gotify-api').value = '';
  el('gotify-feedback').textContent = '';
  el('gotify-plex-feedback').textContent = '';
  el('gotify-plex-scan').disabled = false;
  controls.forEach(id => { if(el(id)) el(id).disabled = tests.includes(id); });
  prefControls.forEach(id => { el(id).disabled = false; });
  el('gotify-pref-enabled').checked = false;
  deliveryWasEnabled = false;
  storedPreferences = null;
  for (const source of ['radarr','sonarr','lidarr','upgrades']) el('gotify-pref-'+source).checked = false;
  el('gotify-pref-artwork').checked = true;
  el('gotify-pref-sentinel').checked = false;
  el('gotify-pref-priority').value = '5';
  el('gotify-pref-delivery').checked = false;
  el('gotify-pref-interval').querySelector?.('[data-gotify-custom]')?.remove();
  el('gotify-pref-interval').value = '1';
  el('gotify-pref-group').checked = false;
  el('gotify-pref-summary').value = '10';
  el('gotify-pref-summary-row').hidden = true;
  el('gotify-pref-feedback').textContent = '';
  el('gotify-delivery-feedback').textContent = '';
  el('gotify-collector-sources')?.replaceChildren();
 }
 async function loadGotifySettingsStatus() {
  if (!isAuthenticated() || el('gotify-save').disabled) return;
  const g = generation, revision = ++settingsRequest;
  try {
   const data = await request('/api/settings/gotify');
   if (!current(g) || revision !== settingsRequest) return;
   configured = Boolean(data.configured);
   el('gotify-url').value = data.url || '';
   syncTests();
   el('gotify-feedback').textContent = data.configured
    ? tr('gotify.configured','Gotify configuré. Token chiffré ; envois contrôlés par les préférences.')
    : tr('gotify.unconfigured','Gotify non configuré. Aucun envoi automatique.');
  } catch (error) {
   if (current(g) && revision === settingsRequest) el('gotify-feedback').textContent = error.message;
  }
 }
 async function loadDeliveryStatus() {
  if (!isAuthenticated()) return;
  const g = generation;
  try {
   const status = await request('/api/gotify/deliveries');
   if (!current(g)) return;
   const names = ['pending','sending','confirmed','failed','uncertain'];
   const labels = names.map(name=>tr('gotify.delivery.'+name,name));
   const counts = names.map((name,i) => labels[i] + ' : ' + Number(status[name] || 0));
   const sources = status.sources || {};
   const ready = Object.entries(sources).filter(([,value]) => value).map(([name]) => name);
   const baseline = ready.length ? tr('gotify.baselineSources','Références ARR : '+ready.join(', '),{sources:ready.join(', ')}) : tr('gotify.baselineQuiet','Premier relevé ARR silencieux');
   el('gotify-delivery-feedback').textContent = baseline + ' · ' + counts.join(' · ');
   const target=el('gotify-collector-sources');
   if(target){
    target.replaceChildren();
    const labels={completed:'Opérationnel',error:'Erreur de collecte',disabled:'Désactivé',unconfigured:'Non configuré',not_started:'En attente',unavailable:'Indisponible'};
    const date=n=>Number.isFinite(n)&&n>0?new Date(n*1000).toLocaleString(currentLocale()):'—';
    for(const name of ['radarr','sonarr','lidarr']){
     const entry=status.collectorSources?.[name]||{};
     const card=document.createElement('div');card.className='dash-service';
     const title=document.createElement('strong');title.textContent=name[0].toUpperCase()+name.slice(1);
     card.append(title);
     for(const line of [tr('gotify.collector.'+entry.status,labels[entry.status]||tr('gotify.collector.unknown','État inconnu')),tr('gotify.collector.attempt','Dernière tentative : '+date(entry.lastAttemptUnix),{value:date(entry.lastAttemptUnix)}),tr('gotify.collector.success','Dernière réussite : '+date(entry.lastSuccessUnix),{value:date(entry.lastSuccessUnix)}),tr('gotify.collector.errors','Erreurs consécutives : '+Number(entry.consecutiveErrors||0),{count:Number(entry.consecutiveErrors||0).toLocaleString(currentLocale())}),entry.lastError?tr('gotify.collector.lastError','Dernière erreur : '+entry.lastError,{value:entry.lastError}):'']){
      if(!line)continue;
      const p=document.createElement('p');p.className='muted';p.textContent=line;card.append(p);
     }
     target.append(card);
    }
   }
  } catch (error) {
   if (current(g)) { el('gotify-delivery-feedback').textContent = error.message; el('gotify-collector-sources')?.replaceChildren(); }
  }
 }
 async function loadPreferences() {
  if (!isAuthenticated() || el('gotify-pref-save').disabled) return;
  if (!el('notification-categories-save').disabled || !categoryForm.dataset.loaded) {
   void loadCategories();
  }
  const g = generation, revision = ++preferencesRequest;
  try {
   const data = await request('/api/gotify/preferences');
   if (!current(g) || revision !== preferencesRequest) return;
   storedPreferences = data;
   for (const source of ['radarr','sonarr','lidarr']) el('gotify-pref-'+source).checked = Boolean(data.sources?.[source]);
   el('gotify-pref-upgrades').checked = Boolean(data.notifyUpgrades);
   el('gotify-pref-sentinel').checked = data.sentinelAlerts === true;
   el('gotify-pref-artwork').checked = data.includeArtwork !== false;
   el('gotify-pref-priority').value = String(data.priority ?? 5);
   el('gotify-pref-enabled').checked = Boolean(data.enabled);
   deliveryWasEnabled = Boolean(data.deliveryEnabled);
   el('gotify-pref-delivery').checked = Boolean(data.deliveryEnabled);
   const interval = el('gotify-pref-interval');
   interval.querySelector?.('[data-gotify-custom]')?.remove();
   if (!Array.from(interval.options||[]).some(option => option.value===String(data.intervalMinutes))) {
    const option=document.createElement('option');
    option.value=String(data.intervalMinutes);
    option.textContent=tr('gotify.intervalRetained',data.intervalMinutes+' minutes (préférence conservée)',{count:data.intervalMinutes});
    option.dataset.gotifyCustom='1';
    interval.append(option);
   }
   interval.value = String(data.intervalMinutes);
   el('gotify-pref-group').checked = Boolean(data.groupNotifications);
   syncGroup();
   el('gotify-pref-summary').value = String(data.summaryItems);
   el('gotify-pref-feedback').textContent = data.deliveryEnabled
    ? tr('gotify.pref.automatic','Notifications automatiques activées pour les sources sélectionnées.')
    : data.enabled ? tr('gotify.pref.active','Surveillance active, envois désactivés.')
    : tr('gotify.pref.disabled','Surveillance désactivée. Aucun envoi automatique.');
  } catch (error) {
   if (current(g) && revision === preferencesRequest) el('gotify-pref-feedback').textContent = error.message;
  }
 }
 async function savePreferences() {
  if (!isAuthenticated()) return;
  const g = generation, button = el('gotify-pref-save');
  if (!storedPreferences) { await loadPreferences(); return; }
  if (button.disabled) return;
  ++preferencesRequest;
  button.disabled = true;
  if (el('gotify-pref-delivery').checked && !deliveryWasEnabled &&
      !confirm(tr('gotify.pref.confirm','Activer les notifications automatiques Gotify pour les sources sélectionnées ?'))) {
   button.disabled = false;
   await loadPreferences();
   return;
  }
  if (el('gotify-pref-sentinel').checked && storedPreferences.sentinelAlerts !== true &&
      !confirm(tr('sentinel.settings.confirm','Activer les alertes Sentinel via Gotify ? Aucune correction automatique ne sera effectuée.'))) {
   button.disabled = false;
   await loadPreferences();
   return;
  }
  try {
   await request('/api/gotify/preferences', {
    method:'POST', headers:{'Content-Type':'application/json'},
    body:JSON.stringify({
     ...storedPreferences,
     sources:{...storedPreferences.sources,radarr:el('gotify-pref-radarr').checked,sonarr:el('gotify-pref-sonarr').checked,lidarr:el('gotify-pref-lidarr').checked},
     notifyUpgrades:el('gotify-pref-upgrades').checked,
     sentinelAlerts:el('gotify-pref-sentinel').checked,
     includeArtwork:el('gotify-pref-artwork').checked,
     priority:Number(el('gotify-pref-priority').value),
     enabled:el('gotify-pref-enabled').checked,
     deliveryEnabled:el('gotify-pref-delivery').checked,
     intervalMinutes:Number(el('gotify-pref-interval').value),
     groupNotifications:el('gotify-pref-group').checked,
     summaryItems:Number(el('gotify-pref-summary').value)
    })
   });
   if (current(g)) el('gotify-pref-feedback').textContent = tr('gotify.pref.saved','Préférences enregistrées.');
  } catch (error) {
   if (current(g)) el('gotify-pref-feedback').textContent = error.message;
  } finally {
   if (current(g)) { button.disabled = false; await loadPreferences(); await loadDeliveryStatus(); }
  }
 }
 async function submit(save) {
  if (!isAuthenticated() || el('gotify-save').disabled) return;
  const g = generation;
  const url = el('gotify-url').value.trim();
  const api_key = el('gotify-api').value.trim();
  if (!url || !api_key) {
   el('gotify-feedback').textContent = tr('gotify.missingCredentials','Renseigne l’adresse et le token d’application Gotify.');
   return;
  }
  ++settingsRequest;
  el('gotify-api').value = '';
  controls.forEach(id => { if(el(id)) el(id).disabled = true; });
  try {
   const data = await request('/api/settings/gotify' + (save ? '' : '/test'), {
    method:'POST', headers:{'Content-Type':'application/json'},
    body:JSON.stringify({url,api_key})
   });
   if (!current(g)) return;
   el('gotify-feedback').textContent = save
    ? tr('gotify.settings.saved','Configuration enregistrée et chiffrée. Le token sera validé uniquement lors d’un envoi de test.')
    : tr('gotify.settings.reachable','Serveur Gotify accessible. Le token n’a pas encore été vérifié.');
   if (save) configured = true;
  } catch (error) {
   if (current(g)) el('gotify-feedback').textContent = error.message;
  } finally {
   if (current(g)) {
    el('gotify-test').disabled = false;
    el('gotify-save').disabled = false;
    syncTests();
   }
  }
 }
 async function sendTest(kind = null) {
  if (!isAuthenticated() || el('gotify-send-test').disabled) return;
  if (!confirm(tr('gotify.test.confirm','Envoyer une notification de test sur Gotify maintenant ?'))) return;
  const g = generation;
  ++settingsRequest;
  controls.forEach(id => { if(el(id)) el(id).disabled = true; });
  el('gotify-feedback').textContent = tr('gotify.test.sending','Envoi de la notification de test…');
  const controller=new AbortController();
  const timer=setTimeout(()=>controller.abort(),120000);
  try {
   await sendGotifyTest(kind,controller.signal);
   if (current(g)) el('gotify-feedback').textContent = tr('gotify.test.sent','Notification de test envoyée à Gotify.');
  } catch (error) {
   if (current(g)) el('gotify-feedback').textContent = error.name==='AbortError'?tr('gotify.test.timeout','Recherche expirée. Vérifier Gotify avant de réessayer.'):error.message;
  } finally {
   clearTimeout(timer);
   if (current(g)) {
    syncTests();
    el('gotify-test').disabled = false;
    el('gotify-save').disabled = false;
   }
  }
 }
 async function scanPlex() {
  if (!isAuthenticated()) return;
  const g = generation, button = el('gotify-plex-scan');
  if (button.disabled) return;
  button.disabled = true;
  el('gotify-plex-feedback').textContent = tr('gotify.plex.scanning','Relevé des ajouts Plex…');
  try {
   const data = await request('/api/gotify/plex-scan', {method:'POST'});
   if (!current(g)) return;
   const items = Array.isArray(data.newItems) ? data.newItems : [];
   const names = items.slice(0, 10).map(x => String(x.title || tr('gotify.plex.media','Média')));
   const extra = items.length > 10 ? tr('gotify.plex.extra',' et '+(items.length-10)+' autre(s)',{count:items.length-10}) : '';
   el('gotify-plex-feedback').textContent = data.baselineCreated
    ? tr('gotify.plex.baseline','Première analyse mémorisée : '+data.trackedCount+' média(s). Aucune notification envoyée.',{count:data.trackedCount})
    : items.length
     ? tr('gotify.plex.new',items.length+' nouveauté(s) depuis le dernier relevé : '+names.join(' · ')+extra+'. Aucun envoi.',{count:items.length,names:names.join(' · '),extra})
     : tr('gotify.plex.none','Aucun nouvel ajout Plex depuis le dernier relevé. Aucun envoi.');
  } catch (error) {
   if (current(g)) el('gotify-plex-feedback').textContent = error.message;
  } finally {
   if (current(g)) { button.disabled = false; await loadDeliveryStatus(); }
  }
 }
 el('gotify-pref-group').addEventListener('change', syncGroup);
 el('gotify-plex-scan').addEventListener('click', scanPlex);
 el('gotify-pref-save').addEventListener('click', savePreferences);
 el('gotify-test').addEventListener('click', () => submit(false));
 el('gotify-save').addEventListener('click', () => submit(true));
 el('gotify-send-test').addEventListener('click', () => sendTest());
 for(const kind of ['movie','series','anime']) el('gotify-test-'+kind)?.addEventListener('click',()=>sendTest(kind));
 return {clearGotifyPrivateData,loadGotifySettingsStatus,loadPreferences,loadDeliveryStatus};
}
