import {translate as tr,currentLocale} from './i18n.js';
import { apiFetch } from '../api.js';
import { playbackRings, historyRow, renderHistory, libraryRow } from './dom.js';
import { sharedMusicArtwork } from './app-music-artwork.js';
import { plexHistoryFallback } from './plex-history-artwork.js';

export async function globalPanel(list,current){
 const panel=document.createElement('section');
 panel.className='dash-service plex-ranking-wide';
 list.prepend(panel);
 const locale=currentLocale(),lang=locale.split('-')[0];
 const t=(fr,en,es,it,de)=>({fr,en,es,it,de}[lang]||en);
 const endpoint='/api/plex/global-index';
 const title=t('Index global Plex','Plex global index','Índice global Plex','Indice globale Plex','Globaler Plex-Index');
 const states={
  disabled:t('Désactivé','Disabled','Desactivado','Disattivato','Deaktiviert'),
  scheduled:t('Planifié','Scheduled','Programado','Pianificato','Geplant'),
  running:t('Collecte en cours','Collecting','Recopilando','Raccolta in corso','Erfassung läuft'),
  backoff:t('Nouvel essai différé','Retry delayed','Reintento aplazado','Nuovo tentativo rinviato','Wiederholung verzögert'),
  paused:t('En pause','Paused','En pausa','In pausa','Pausiert'),
  cancelled:t('Annulé','Cancelled','Cancelado','Annullato','Abgebrochen'),
  finished:t('Parcours terminé · actualisation planifiée','Traversal finished · refresh scheduled','Recorrido terminado · actualización programada','Scansione terminata · aggiornamento pianificato','Durchlauf beendet · Aktualisierung geplant'),
  failed:t('Arrêt sur erreur','Stopped on error','Error','Errore','Fehler')
 };
 const sources={
  movie:t('Films','Movies','Películas','Film','Filme'),
  series:t('Séries','Series','Series','Serie','Serien'),
  episode:t('Épisodes','Episodes','Episodios','Episodi','Folgen'),
  history:t('Historique','History','Historial','Cronologia','Verlauf')
 };
 const coverage={
  pending:t('En attente','Pending','Pendiente','In attesa','Ausstehend'),
  inProgress:t('En cours','In progress','En curso','In corso','In Bearbeitung'),
  covered:t('Parcouru','Scanned','Recorrido','Scansionato','Erfasst'),
  partial:t('Partiel','Partial','Parcial','Parziale','Teilweise'),
  unavailable:t('Indisponible','Unavailable','No disponible','Non disponibile','Nicht verfügbar')
 };
 const errors={
  rateLimited:t('Limite de requêtes Plex atteinte','Plex rate limit reached','Límite de Plex alcanzado','Limite Plex raggiunto','Plex-Anfragelimit erreicht'),
  historyBoundaryChanged:t('Historique modifié, vérifier Plex','History changed, check Plex','Historial modificado, revisa Plex','Cronologia modificata, verifica Plex','Verlauf geändert, Plex prüfen'),
  invalidSections:t('Inventaire incohérent','Inconsistent inventory','Inventario incoherente','Inventario incoerente','Inkonsistentes Inventar'),
  sourceInterrupted:t('Source interrompue','Source interrupted','Fuente interrumpida','Fonte interrotta','Quelle unterbrochen'),
  indexBusy:t('Index occupé','Index busy','Índice ocupado','Indice occupato','Index belegt'),
  connectionChanged:t('Configuration modifiée','Configuration changed','Configuración modificada','Configurazione modificata','Konfiguration geändert')
 };
 const active=()=>current()&&panel.isConnected;
 const element=(tag,text)=>{
  const el=document.createElement(tag);el.textContent=text;panel.append(el);return el;
 };
 const date=value=>value?new Date(value*1000).toLocaleString(locale):'—';
 const number=(label,value,min,max)=>{
  const field=document.createElement('input');
  field.type='number';field.min=String(min);field.max=String(max);field.value=String(value);field.required=true;
  element('label',label+' ').append(field);
  return field;
 };
 let pending=false;
 async function update(command){
  if(pending||!active())return;
  pending=true;
  const buttons=panel.querySelectorAll('button');
  buttons.forEach(b=>b.disabled=true);
  try{
   const options={credentials:'same-origin',cache:'no-store'};
   if(command)Object.assign(options,{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify(command)});
   const response=await apiFetch(endpoint,options);
   const data=await response.json();
   if(!active())return;
   if(!response.ok)throw Error();
   render(data);
  }catch{
   if(active()){
    panel.replaceChildren();element('strong',title);
    element('span',t('Collecte indisponible','Collector unavailable','No disponible','Non disponibile','Nicht verfügbar'));
    refresh();
   }
  }finally{pending=false;}
 }
 function button(label,command){
  const b=element('button',label);b.type='button';b.addEventListener('click',()=>update(command));
  return b;
 }
 function refresh(){button(t('Actualiser','Refresh','Actualizar','Aggiorna','Aktualisieren'));}
 function render(data){
  panel.replaceChildren();
  const p=data.progress||{},phase=data.phase;
  element('strong',title+' · '+(states[phase]||'—'));
  const percent=Number.isFinite(p.progressPercent)?p.progressPercent.toLocaleString(locale,{maximumFractionDigits:1})+' %':t('Estimation indisponible','Estimate unavailable','Sin estimación','Stima non disponibile','Keine Schätzung');
  element('span',percent+' · '+t('Dernier succès','Last success','Último éxito','Ultimo successo','Letzter Erfolg')+' '+date(data.lastSuccessAtUnix));
  if(data.intervalSeconds&&data.pages){
   const interval=t('Intervalle','Interval','Intervalo','Intervallo','Intervall');
   const budget=t('Pages par passe','Pages per pass','Páginas por ciclo','Pagine per ciclo','Seiten pro Lauf');
   element('span',interval+' '+data.intervalSeconds+' s · '+budget+' '+data.pages);
  }
  if(p.lastPageAtUnix)element('span',t('Dernière page','Last page','Última página','Ultima pagina','Letzte Seite')+' · '+date(p.lastPageAtUnix));
  if(data.nextAtUnix)element('span',t('Prochaine passe au plus tôt','Earliest next pass','Próxima ejecución desde','Prossima scansione da','Nächster Lauf ab')+' '+date(data.nextAtUnix));
  if(data.lastError)element('span',t('Dernière erreur','Last error','Último error','Ultimo errore','Letzter Fehler')+' · '+(errors[data.lastError]||t('Vérifier Plex et l’index','Check Plex and index','Revisar Plex e índice','Verifica Plex e indice','Plex und Index prüfen')));
  if(p.coverageComplete===false)element('span',t('Couverture partielle','Partial coverage','Cobertura parcial','Copertura parziale','Unvollständige Abdeckung'));
  for(const source of p.sourceCoverage||[]){
   const library=source.library?' #'+source.library:'';
   element('span',(sources[source.kind]||'—')+library+' · '+(source.rowsScanned??'?')+' / '+(source.reportedTotal??'?')+' · '+(coverage[source.state]||'—'));
  }
  if(['disabled','cancelled'].includes(phase)){
   const seconds=number(t('Intervalle (s)','Interval (s)','Intervalo (s)','Intervallo (s)','Intervall (s)'),data.intervalSeconds||15,5,3600);
   const pages=number(t('Pages par passe','Pages per pass','Páginas por ciclo','Pagine per ciclo','Seiten pro Lauf'),data.pages||8,1,48);
   const start=element('button',t('Démarrer','Start','Iniciar','Avvia','Starten'));start.type='button';
   start.addEventListener('click',()=>{
    if(seconds.reportValidity()&&pages.reportValidity())return update({start:{intervalSeconds:seconds.valueAsNumber,pages:pages.valueAsNumber}});
   });
  }
  if(['scheduled','running','backoff','finished'].includes(phase))button(t('Pause','Pause','Pausa','Pausa','Pause'),'pause');
  if(['paused','failed'].includes(phase))button(t('Reprendre','Resume','Reanudar','Riprendi','Fortsetzen'),'resume');
  if(['scheduled','running','backoff','finished','paused'].includes(phase))button(t('Annuler sans effacer','Cancel and keep data','Cancelar y conservar','Annulla e conserva','Abbrechen und behalten'),'cancel');
  refresh();
 }
 await update();
}

export function createPlex(isAuthenticated){
let plexStatsRequest=0, settingsGeneration=0, retentionGeneration=0;
const settingsCurrent=g=>isAuthenticated()&&g===settingsGeneration;
const collectionSettings=document.getElementById('plex-collection-controls');
const collectionRoot=document.getElementById('plex-collection-content');
const collectionDialog=collectionSettings?.closest('dialog');
let collectionGeneration=0;
function clearCollections(){
 ++collectionGeneration;
 if(collectionSettings)collectionSettings.open=false;
 collectionRoot?.replaceChildren();
}
collectionSettings?.addEventListener('toggle',()=>{
 const g=++collectionGeneration;
 collectionRoot?.replaceChildren();
 const current=()=>isAuthenticated()&&g===collectionGeneration&&collectionSettings.open&&collectionDialog?.open;
 if(!collectionRoot||!current())return;
 void globalPanel(collectionRoot,current);
});
collectionDialog?.addEventListener('close',clearCollections);
async function loadPlexStats(){
 if(!isAuthenticated())return;
 const request=++plexStatsRequest;
 const status=document.getElementById('plex-stats-status'),list=document.getElementById('plex-stats-list');
 status.textContent=tr("monitoring.loading","Chargement…");
 try{
  const res=await apiFetch('/api/plex/statistics',{credentials:'same-origin',cache:'no-store'});
  const data=await res.json();if(!res.ok)throw Error(data.error||'Statistiques indisponibles');
  if(request!==plexStatsRequest||!isAuthenticated())return;
  if(!data.configured){status.textContent=tr("integration.unconfigured.plex","Plex non configuré.");return;}
  document.getElementById('plex-retention-days').value=String(data.retentionDays);
  list.replaceChildren();
  const o=data.observations;
  const date=o.last_sample?new Date(o.last_sample*1000):null;
  status.textContent=date?'Dernière observation : '+date.toLocaleString(currentLocale())+' · Échantillons, pas lectures terminées':tr("plex.display.noObservations","Aucune observation enregistrée.");
  function add(label,value){
   const card=document.createElement('div');card.className='dash-service';
   const title=document.createElement('strong');title.textContent=label;
   const detail=document.createElement('span');detail.textContent=String(value);card.append(title,detail);list.append(card);
  }
  const seconds=Number(o.observed_play_seconds||0);
  add(tr('plex.display.observedPlaybackTimeEstimated',"Durée de lecture observée (estimée)"),Math.floor(seconds/3600)+' h '+Math.floor(seconds%3600/60)+' min');
  add(tr('plex.display.visionStatisticsRetention',"Conservation des statistiques Vision"),String(data.retentionDays)+' jours · remise à zéro par période');
  add(tr('plex.display.successfulCollections',"Collectes réussies"),o.samples.toLocaleString(currentLocale()));
  add(tr('plex.display.observedPlays',"Lectures observées"),o.playing_samples.toLocaleString(currentLocale()));
  list.append(...playbackRings(o));
  for(const [label,counts] of [[tr('plex.display.mostActiveUsers',"Utilisateurs les plus actifs"),o.stable_users],[tr('plex.display.mostWatchedMediaSamples',"Médias les plus regardés (échantillons)"),o.stable_media]]){
   const card=document.createElement('div');card.className='dash-service plex-ranking-wide';
   const title=document.createElement('strong');title.textContent=label;card.append(title);
   const entries=Object.values(counts||{}).filter(v=>Array.isArray(v)&&typeof v[0]==='string'&&Number.isFinite(v[1])).sort((a,b)=>b[1]-a[1]||a[0].localeCompare(b[0])).slice(0,10);
   for(const [name,count] of entries){const line=document.createElement('span');line.textContent=name+' · '+tr("plex.display.observed","{count} lectures observées",{count:count.toLocaleString(currentLocale())});card.append(line);}
   if(!entries.length){const empty=document.createElement('span');empty.textContent=tr("library.feedback.noIndividual","Aucune donnée individuelle.");card.append(empty);}
   list.append(card);
  }
 }catch(e){if(request===plexStatsRequest&&isAuthenticated())status.textContent=e.message||'Statistiques indisponibles';}
}
document.getElementById('plex-stats-refresh').addEventListener('click',loadPlexStats);
document.getElementById('plex-retention-save').addEventListener('click',async()=>{
 if(!isAuthenticated()||document.getElementById('plex-retention-save').disabled)return;
 const g=retentionGeneration;
 const field=document.getElementById('plex-retention-days'),button=document.getElementById('plex-retention-save'),feedback=document.getElementById('plex-retention-feedback');
 const days=Number(field.value);
 if(!Number.isInteger(days)||days<1||days>365){feedback.textContent=tr("library.feedback.retentionRange","Choisir entre 1 et 365 jours.");return;}
 if(!confirm(tr('plex.display.changingRetentionMayResetVisionStatisticsForTheCurrentPeriodContinue',"Modifier la durée peut réinitialiser les statistiques Vision de la période actuelle. Continuer ?")))return;
 button.disabled=true;
 try{const res=await apiFetch('/api/plex/retention',{method:'POST',credentials:'same-origin',headers:{'Content-Type':'application/json'},body:JSON.stringify({days})});if(!res.ok)throw Error('Enregistrement impossible');if(isAuthenticated()&&g===retentionGeneration){feedback.textContent=tr("library.feedback.durationSaved","Durée enregistrée.");loadPlexStats();}}
 catch(e){if(isAuthenticated()&&g===retentionGeneration)feedback.textContent=e.message;}finally{if(g===retentionGeneration)button.disabled=false;}
});
let plexHistoryRequest=0,plexHistoryOffset=0,plexHistoryNext=null,plexHistoryRows=[],plexHistoryExpanded=false;
const historyToggle=document.getElementById('plex-history-more');
function drawPlexHistory(){renderHistory(document.getElementById('plex-history-list'),historyToggle,plexHistoryRows,plexHistoryExpanded);}
historyToggle.addEventListener('click',()=>{plexHistoryExpanded=!plexHistoryExpanded;drawPlexHistory();});
async function loadPlexHistory(offset=0){
 if(!isAuthenticated()||!Number.isSafeInteger(offset)||offset<0)return;
 const request=++plexHistoryRequest;
 const status=document.getElementById('plex-history-status'),list=document.getElementById('plex-history-list');
 const prev=document.getElementById('plex-history-prev'),next=document.getElementById('plex-history-next');
 prev.disabled=true;next.disabled=true;status.textContent=tr('interface.feedback.history',"Chargement de l’historique…");
 try{
  const res=await apiFetch('/api/plex/history/'+offset,{credentials:'same-origin',cache:'no-store'});
  const data=await res.json();if(!res.ok)throw Error(data.error||'Historique indisponible');
  if(request!==plexHistoryRequest||!isAuthenticated())return;
  plexHistoryOffset=offset;plexHistoryNext=data.nextOffset;plexHistoryExpanded=false;
  status.textContent=data.items.length?(offset+1)+'–'+(offset+data.items.length)+(data.total!=null?' / '+data.total:'')+' · Historique fourni par Plex':tr('plex.display.noPlaysOnThisHistoryPage',"Aucune lecture historique sur cette page.");
  plexHistoryRows=data.items.map(item=>{
   const date=Number.isSafeInteger(item.viewedAt)?new Date(item.viewedAt*1000):null;
   const detail=[item.user||tr("monitoring.unknownUser","Utilisateur inconnu"),date&&!Number.isNaN(date.getTime())?date.toLocaleString(currentLocale()):tr("monitoring.unknownDate","Date inconnue")].join(' · ');
   const poster=Number.isSafeInteger(item.posterId)&&item.posterId>0?'/api/plex/poster/'+item.posterId:null;
   return historyRow(item.series||item.title||tr("common.unknownMedia","Média inconnu"),detail,poster,item.series?item.title||'':'',
    plexHistoryFallback(item,sharedMusicArtwork));
  });
  drawPlexHistory();
  prev.disabled=offset===0;next.disabled=!Number.isSafeInteger(data.nextOffset);
 }catch(e){if(request===plexHistoryRequest&&isAuthenticated()){status.textContent=e.message||'Historique indisponible';prev.disabled=plexHistoryOffset===0;next.disabled=!Number.isSafeInteger(plexHistoryNext);}}
}
document.getElementById('plex-history-refresh').addEventListener('click',()=>loadPlexHistory(0));
document.getElementById('plex-history-prev').addEventListener('click',()=>{if(plexHistoryOffset>=50)loadPlexHistory(plexHistoryOffset-50);});
document.getElementById('plex-history-next').addEventListener('click',()=>{if(Number.isSafeInteger(plexHistoryNext))loadPlexHistory(plexHistoryNext);});
let plexSessionsRequest=0;
async function loadPlexSessions(){
 if(!isAuthenticated())return;
 const request=++plexSessionsRequest;
 const status=document.getElementById('plex-sessions-status'),list=document.getElementById('plex-sessions-list');
 status.textContent=tr("library.feedback.checkingPlaybacks","Vérification des lectures…");
 try{
  const res=await apiFetch('/api/plex/sessions',{credentials:'same-origin',cache:'no-store'});
  const data=await res.json();
  if(!res.ok)throw Error(data.error||tr('plex.display.plexSessionsUnavailable',"Sessions Plex indisponibles"));
  if(request!==plexSessionsRequest||!isAuthenticated())return;
  list.replaceChildren();
  if(!data.configured){status.textContent=tr("integration.unconfigured.plex","Plex non configuré.");return;}
  status.textContent=data.sessions.length?data.sessions.length+' session(s) active(s)':'Aucune lecture en cours.';
  for(const session of data.sessions){
   const card=document.createElement('div');card.className='dash-service';
   const title=document.createElement('strong');title.textContent=[session.series,session.title].filter(Boolean).join(' · ')||tr("common.unknownMedia","Média inconnu");
   const detail=document.createElement('span');detail.className='muted';detail.textContent=[session.user,session.player,session.state].filter(Boolean).join(' · ');
   const mode=document.createElement('span');mode.textContent=({direct_play:'Direct Play',direct_stream:'Direct Stream',transcode:tr("monitoring.transcode","Transcodage")})[session.mode]||tr("monitoring.unknownMode","Mode inconnu");
   card.append(title,detail,mode);
   if(Number.isFinite(session.progress)){
    const progress=document.createElement('progress');progress.max=100;progress.value=Math.max(0,Math.min(100,session.progress));progress.setAttribute('aria-label',tr('plex.display.playbackProgress',"Progression de lecture"));
    const label=document.createElement('span');label.textContent=Math.round(progress.value)+' %';card.append(progress,label);
   }
   list.append(card);
  }
 }catch(e){if(request===plexSessionsRequest&&isAuthenticated())status.textContent=e.message||tr('plex.display.plexSessionsUnavailable',"Sessions Plex indisponibles");}
}
document.getElementById('plex-sessions-refresh').addEventListener('click',loadPlexSessions);
let plexInventoryRequest=0,plexInventorySelection=null;
async function loadPlexInventory(id,title,offset,children=false,parent=null){
 if(!isAuthenticated()||!/^\d+$/.test(String(id))||!Number.isSafeInteger(offset)||offset<0)return;
 const request=++plexInventoryRequest;
 const panel=document.getElementById('plex-inventory'),status=document.getElementById('plex-inventory-status'),items=document.getElementById('plex-inventory-items');
 const prev=document.getElementById('plex-inventory-prev'),next=document.getElementById('plex-inventory-next');
 panel.hidden=false;document.getElementById('plex-inventory-title').textContent=title||tr('plex.display.plexLibrary',"Bibliothèque Plex");
 items.replaceChildren();status.textContent=tr("monitoring.loading","Chargement…");prev.disabled=true;next.disabled=true;
 try{
  const res=await apiFetch((children?'/api/plex/children/':'/api/plex/matches/')+encodeURIComponent(id)+'/'+offset,{credentials:'same-origin',cache:'no-store'});
  const data=await res.json();if(!res.ok)throw Error(data.error||'Inventaire indisponible');
  if(request!==plexInventoryRequest||!isAuthenticated())return;
  plexInventorySelection={id,title,offset,next:data.nextOffset,children,parent};
  if(parent){const back=document.createElement('button');back.type='button';back.textContent=tr('interface.feedback.back',"Retour");back.addEventListener('click',()=>loadPlexInventory(parent.id,parent.title,parent.offset,parent.children,parent.parent));items.append(back);}
  status.textContent=data.items.length?(offset+1)+'–'+(offset+data.items.length)+(data.total!=null?' / '+data.total:''):tr("plex.display.noMedia","Aucun média sur cette page.");
  for(const item of data.items){
   const card=document.createElement('div');card.className='dash-service';
   const name=document.createElement('strong');name.textContent=(item.title||tr("common.unknownMedia","Média inconnu"))+(item.year?' ('+item.year+')':'');card.append(name);
   const info=document.createElement('span');info.className='muted';info.textContent=tr('plex.viewCount',"Visionnages : {views}",{views:item.viewCount??tr('common.unknown','Inconnu')});card.append(info);
   for(const m of item.media||[]){
    const line=document.createElement('span');line.textContent=[m.resolution,m.videoCodec,m.audioCodec,m.container].filter(Boolean).join(' · ')||'Format inconnu';card.append(line);
   }
   const association=item.association;
   if(association){
    const line=document.createElement('span');
    const labels={matched:tr('plex.display.matched',"Associé"),ambiguous:tr('plex.display.ambiguousMatch',"Association ambiguë"),unmatched:tr('plex.display.unmatched',"Non associé"),unavailable:tr('plex.display.serviceUnavailable',"Service indisponible"),unsupported:tr('plex.display.unsupportedType',"Type non pris en charge")};
    const source=({radarr:'Radarr',sonarr:'Sonarr'})[association.source]||'';
    line.textContent=[source,labels[association.status]||tr("dashboard.unknownStatus","État inconnu")].filter(Boolean).join(' · ');
    if(association.status==='matched'&&Number.isSafeInteger(association.id))line.textContent+=' (#'+association.id+')';
    card.append(line);
   }
   if(item.summary){const summary=document.createElement('details'),label=document.createElement('summary'),body=document.createElement('p');label.textContent=tr('interface.feedback.summary',"Résumé");body.textContent=item.summary;summary.append(label,body);card.append(summary);}
   if(['show','season'].includes(item.type)&&/^\d+$/.test(String(item.id))){
    const open=document.createElement('button');open.type='button';open.textContent=item.type==='show'?'Saisons':tr("retention.episodes","Épisodes");
    open.addEventListener('click',()=>loadPlexInventory(item.id,item.title,0,true,{id,title,offset,children,parent}));card.append(open);
   }
   items.append(card);
  }
  prev.disabled=offset===0;next.disabled=!Number.isSafeInteger(data.nextOffset);
 }catch(e){if(request===plexInventoryRequest&&isAuthenticated())status.textContent=e.message||'Inventaire indisponible';}
}
document.getElementById('plex-inventory-prev').addEventListener('click',()=>{const s=plexInventorySelection;if(s&&s.offset>=50)loadPlexInventory(s.id,s.title,s.offset-50,s.children,s.parent);});
document.getElementById('plex-inventory-next').addEventListener('click',()=>{const s=plexInventorySelection;if(s&&Number.isSafeInteger(s.next))loadPlexInventory(s.id,s.title,s.next,s.children,s.parent);});
let plexOverviewRequest=0;
async function loadPlexOverview(){
 if(!isAuthenticated())return;
 const request=++plexOverviewRequest;
 const status=document.getElementById('plex-overview-status'),list=document.getElementById('plex-overview-libraries');
 status.textContent=tr('interface.feedback.checkPlex',"Vérification Plex…");
 try{
  const res=await apiFetch('/api/plex/overview',{credentials:'same-origin',cache:'no-store'});
  const data=await res.json();
  if(!res.ok)throw Error(data.error||tr('plex.display.plexUnreachable',"Plex inaccessible"));
  if(request!==plexOverviewRequest||!isAuthenticated())return;
  if(!data.configured){list.replaceChildren();status.textContent=tr("integration.unconfigured.plex","Plex non configuré.");return;}
  ++plexInventoryRequest;plexInventorySelection=null;document.getElementById('plex-inventory').hidden=true;list.replaceChildren();
  status.textContent=tr('plex.connectedServer',"Connecté · {server} · {version} · {count} bibliothèque(s)",{server:data.server.name||'Plex',version:data.server.version||tr('common.unknown','Inconnu'),count:data.libraries.length});
  const counts=[];
  for(const lib of data.libraries){
   const card=document.createElement('div');card.className='dash-service';
   const type=({movie:'Films',show:'Séries',artist:'Musique',photo:'Photos'})[lib.type]||lib.type||tr('plex.display.unknownType',"Type inconnu");
   const kind=lib.type||'other';
   const info=libraryRow(lib.title||'Bibliothèque '+lib.id,type+' · nombre indisponible',kind);
   counts.push({lib,info,type,kind});
   const open=document.createElement('button');open.type='button';open.textContent=tr("library.feedback.viewMedia","Voir les médias");open.addEventListener('click',()=>loadPlexInventory(lib.id,lib.title,0));card.append(info,open);list.append(card);
  }
  for(const {lib,info,type,kind} of counts){
   if(request!==plexOverviewRequest||!isAuthenticated())return;
   if(!/^\d+$/.test(String(lib.id)))continue;
   try{
    const response=await apiFetch('/api/plex/libraries/'+lib.id+'/0',{cache:'no-store'});
    if(!response.ok)continue;
    const page=await response.json();
    if(request!==plexOverviewRequest||!isAuthenticated())return;
    if(Number.isSafeInteger(page.total)&&page.total>=0)info.replaceWith(libraryRow(lib.title||'Bibliothèque '+lib.id,type+' · '+page.total.toLocaleString(currentLocale())+' éléments',kind));
   }catch{/* Individual count unavailable; keep library visible. */}
  }
 }catch(e){if(request===plexOverviewRequest&&isAuthenticated())status.textContent=e.message||tr('plex.display.plexUnreachable',"Plex inaccessible");}
}
document.getElementById('plex-overview-refresh').addEventListener('click',loadPlexOverview);
async function loadPlexSettingsStatus(){
 if(!isAuthenticated()||document.getElementById('plex-save').disabled)return;
 const g=++settingsGeneration;
 const feedback=document.getElementById('plex-feedback');
 try{
  const res=await apiFetch('/api/settings/plex',{credentials:'same-origin',cache:'no-store'});
  const data=await res.json();
  if(!res.ok)throw Error(tr('plex.display.plexStatusUnavailable',"Statut Plex indisponible"));
  if(!settingsCurrent(g))return;
  document.getElementById('plex-url').value=data.url||'';
  feedback.textContent=data.configured?tr('plex.display.plexConfiguredTokenStoredOnTheServer',"Plex configuré. Token conservé côté serveur."):tr("integration.unconfigured.plex","Plex non configuré.");
 }catch{if(settingsCurrent(g))feedback.textContent=tr("library.feedback.plexStatus","Statut Plex indisponible.");}
}
async function plexSettingsRequest(save){
 if(!isAuthenticated()||document.getElementById('plex-save').disabled)return;
 const feedback=document.getElementById('plex-feedback');
 const urlInput=document.getElementById('plex-url'),tokenInput=document.getElementById('plex-api');
 const url=urlInput.value.trim(),api_key=tokenInput.value.trim();
 if(!isAuthenticated()||!url||!api_key){feedback.textContent=tr('interface.feedback.plexToken',"Renseigne l’adresse et le token Plex.");return;}
 const controls=[urlInput,tokenInput,document.getElementById('plex-test'),document.getElementById('plex-save')];
 const g=++settingsGeneration;
 tokenInput.value='';
 controls.forEach(el=>el.disabled=true);
 feedback.textContent=tr("integrationSettings.connecting","Connexion en cours…");
 try{
  const res=await apiFetch(save?'/api/settings/plex':'/api/settings/plex/test',{method:'POST',credentials:'same-origin',cache:'no-store',headers:{'Content-Type':'application/json'},body:JSON.stringify({url,api_key})});
  const data=await res.json();
  if(!res.ok)throw Error(data.error||tr('plex.display.connectionRefused',"Connexion refusée"));
  if(!settingsCurrent(g))return;
  if(save){loadPlexOverview();loadPlexSessions();}
  feedback.textContent=save?tr('plex.display.plexSettingsSavedAndEncrypted',"Plex enregistré et chiffré."):tr('plex.display.connectedToPlex',"Connexion Plex réussie : ")+(data.name||tr('plex.display.plexServer',"Serveur Plex"))+(data.version?' · '+data.version:'');
 }catch(e){if(settingsCurrent(g))feedback.textContent=e.message||'Connexion impossible';}
 finally{if(settingsCurrent(g))controls.forEach(el=>el.disabled=false);}
}
document.getElementById('plex-test').addEventListener('click',()=>plexSettingsRequest(false));
document.getElementById('plex-save').addEventListener('click',()=>plexSettingsRequest(true));


function clearPlexPrivateData(){
 clearCollections();
 ++settingsGeneration;++retentionGeneration;
 for(const id of ['plex-url','plex-api','plex-test','plex-save','plex-retention-save'])document.getElementById(id).disabled=false;
 document.getElementById('plex-retention-feedback').textContent='';
 ++plexStatsRequest;++plexHistoryRequest;++plexSessionsRequest;++plexInventoryRequest;++plexOverviewRequest;
 plexInventorySelection=null;
 for(const id of ["plex-overview-libraries","plex-inventory-items","plex-inventory-title","plex-feedback","plex-overview-status","plex-inventory-status","plex-sessions-status","plex-sessions-list","plex-history-status","plex-history-list","plex-stats-status","plex-stats-list"]){const el=document.getElementById(id);if(el)el.replaceChildren();}
 const inventory=document.getElementById('plex-inventory');if(inventory)inventory.hidden=true;
 for(const id of ['plex-api','plex-url']){const field=document.getElementById(id);if(field)field.value='';}
 plexHistoryOffset=0;plexHistoryNext=null;plexHistoryRows=[];plexHistoryExpanded=false;drawPlexHistory();
}
return { clearPlexPrivateData, loadPlexStats, loadPlexSessions, loadPlexHistory, loadPlexOverview, loadPlexSettingsStatus };
}
