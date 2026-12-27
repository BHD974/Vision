import {translate as tr,currentLocale} from './i18n.js';
import {apiFetch} from '../api.js';
export function createPortainer(isAuthenticated){
 const el=id=>document.getElementById('portainer-'+id);
 let generation=0,request=0,settingsBusy=false,actionBusy=false,settingsUnverified=false;
 const current=g=>generation===g&&isAuthenticated();
 let installation=null;
 let containers=[],preferences={grace_seconds:120,containers:[]};
 const node=(tag,text)=>Object.assign(document.createElement(tag),{textContent:text});
 async function api(path,body){
  const options={cache:'no-store'};
  if(body!==undefined)Object.assign(options,{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify(body)});
  const response=await apiFetch(path,options);
  const data=await response.json();
  if(!response.ok)throw Error(data.error||tr('portainer.message.portainerUnavailable','Portainer indisponible.'));
  return data;
 }
 function status(message){el('status').textContent=message;}
 function configuration(message){el('settings-feedback').textContent=message;}
 function setBusy(busy){
  actionBusy=busy;
  el('environment').disabled=el('refresh').disabled=busy;
  el('save').disabled=el('test').disabled=busy||settingsBusy;
  el('grace-save').disabled=busy||settingsUnverified||!el('environment').value;
  for(const button of el('containers').querySelectorAll('button'))button.disabled=busy||settingsUnverified;
 }
 async function loadSettings(){
  if(!isAuthenticated()||settingsBusy||actionBusy)return;
  const g=generation;
  try{
   const data=await api('/api/settings/portainer');
   if(!current(g)||settingsBusy)return;
   el('url').value=data.url||'';
   configuration(data.configured?tr('portainer.message.portainerConfigured','Portainer configuré.'):tr('integration.unconfigured.portainer','Portainer non configuré.'));
  }catch(error){if(current(g))configuration(error.message);}
 }
 async function submitSettings(save){
  if(!isAuthenticated()||settingsBusy||actionBusy)return;
  const g=generation,url=el('url').value.trim(),api_key=el('key').value.trim();
  if(!url||!api_key){configuration(tr('portainer.message.enterThePortainerAddressAndToken','Renseigne l’adresse et le jeton Portainer.'));return;}
  settingsBusy=true;el('test').disabled=el('save').disabled=true;el('key').value='';
  if(save){resetMap();request++;settingsUnverified=true;setBusy(true);}
  try{
   const data=await api('/api/settings/portainer'+(save?'':'/test'),{url,api_key});
   if(current(g)){
    configuration(save?tr('portainer.message.settingsSaved','Configuration enregistrée.'):'Connexion réussie · '+data.count+' environnement(s) Docker.');
    if(save){setBusy(false);await refresh();}
   }
  }catch(error){if(current(g)){
   if(save){settingsUnverified=true;status('Dernier inventaire affiché · Rechargez l’inventaire avant toute action.');}
   configuration(error.message);
  }}
  finally{if(current(g)){settingsBusy=false;if(save){setBusy(false);render();}else el('test').disabled=el('save').disabled=false;}}
 }
 const controls=document.createElement('div'); controls.style.cssText='display:flex;gap:8px;flex-wrap:wrap;margin:12px 0';
 const search=document.createElement('input'); search.placeholder=tr('portainer.message.searchContainersOrImages','Rechercher un conteneur ou une image'); search.setAttribute('aria-label',search.placeholder); search.style.flex='1';
 const layout=node('button',tr('portainer.message.listView','Vue liste')); layout.type='button'; let grid=true;
 const filter=document.createElement('select'); filter.setAttribute('aria-label',tr('portainer.message.containerStatus','État du conteneur'));
 for(const [v,t] of [['','Tous les états'],['running','Actifs'],['exited',tr('portainer.message.stopped','Arrêtés')],['restarting',tr('portainer.message.restarting','Redémarrage')],['dead','Erreur']]){const o=node('option',t);o.value=v;filter.append(o);}
 controls.append(search,filter,layout);el('containers').before(controls);search.addEventListener('input',render);filter.addEventListener('change',render);
 layout.addEventListener('click',()=>{grid=!grid;layout.textContent=grid?tr('portainer.message.listView','Vue liste'):tr('portainer.message.gridView','Vue grille');render();});
 const resetMap=mountMap(el('containers'),()=>Number(el('environment').value),api,
  ()=>isAuthenticated()&&!settingsUnverified&&!actionBusy);
 function render(){
  const environment=Number(el('environment').value);
  el('containers').style.cssText=grid?'display:grid;grid-template-columns:repeat(auto-fit,minmax(min(100%,260px),1fr));gap:10px':'display:grid;gap:6px';
  el('containers').replaceChildren(...containers.filter(c=>(!filter.value||c.state===filter.value)&&[...(c.names||[]),c.image||''].join(' ').toLowerCase().includes(search.value.toLowerCase())).sort((a,b)=>(a.names?.[0]||a.id).localeCompare(b.names?.[0]||b.id)).map(container=>{
   const name=container.names?.[0]?.replace(/^\//,'')||container.id.slice(0,12);
   const row=document.createElement('article');
   row.className='download-row';row.style.cssText='padding:12px;display:grid;gap:8px;min-width:0';
   const head=document.createElement('div');head.style.cssText='display:flex;justify-content:space-between;gap:8px;align-items:center';
   const state=node('small',container.state||'Inconnu');state.style.color=container.state==='running'&&!/unhealthy/i.test(container.status||'')?'#4ade80':container.state==='restarting'?'#fbbf24':container.state==='exited'?'#a1a1aa':'#f87171';
   head.append(node('strong',name),state);const image=node('small',container.image||'Image indisponible');image.style.overflowWrap='anywhere';row.append(head,image,node('small',container.status||container.state));
   const watched=preferences.containers.some(item=>item.environment===environment&&item.id===container.id);
   const watch=node('button',watched?tr('portainer.message.pauseAlerts','Mettre en pause les alertes'):tr('portainer.message.monitorWithGotify','Surveiller avec Gotify'));
   const start=['created','exited'].includes(container.state);
   const restart=node('button',start?'▶ Démarrer':tr('interface.feedback.restart',"↻ Redémarrer"));
   watch.type=restart.type='button';
   watch.disabled=restart.disabled=actionBusy||settingsUnverified;
   watch.addEventListener('click',()=>updateAlerts({environment,id:container.id,name},watched));
   restart.addEventListener('click',()=>controlContainer(environment,container,name,start));
   const actions=document.createElement('div');actions.style.cssText='display:flex;gap:6px;flex-wrap:wrap';watch.textContent=watched?'🔔 Alertes actives':'♧ Surveiller';actions.append(watch);
   if(installation&&(start||container.state==='running')&&/^[a-f0-9]{64}$/.test(container.id))actions.append(restart);
   row.append(actions);
   return row;
  }));
  el('grace-save').disabled=actionBusy||settingsUnverified||!environment;
 }
 async function loadContainers(reconcile=false){
  if(settingsBusy&&actionBusy)return;
  const environment=el('environment').value;
  const g=generation,id=++request;
  resetMap();containers=[];installation=null;render();
  if(!isAuthenticated())return;
  if(!environment)return;
  try{
   const [result,alerts]=await Promise.all([
    api('/api/portainer/'+environment+'/containers'),
    api('/api/settings/portainer/alerts'),
   ]);
   if(!current(g)||id!==request)return;
   containers=result.items;
   installation=result.installation;
   preferences=alerts;
   el('grace').value=preferences.grace_seconds;
   if(reconcile===true)settingsUnverified=false;
   status(containers.length+' conteneur(s).');render();
  }catch(error){if(current(g)&&id===request)status(error.message);}
 }
 async function refresh(){
  if(!isAuthenticated()||actionBusy)return;
  const g=generation,id=++request,previous=el('environment').value;
  resetMap();containers=[];installation=null;render();
  status('Chargement…');
  try{
   const {items}=await api('/api/portainer/environments');
   if(!current(g)||id!==request)return;
   el('environment').replaceChildren(...items.map(item=>{
    const option=node('option',item.name);option.value=item.id;return option;
   }));
   if(items.some(item=>String(item.id)===previous))el('environment').value=previous;
   if(!items.length)status(tr('portainer.message.noDockerEnvironmentAvailable','Aucun environnement Docker disponible.'));
   await loadContainers(true);
  }catch(error){if(current(g)&&id===request)status(error.message);}
 }
 async function updateAlerts(container,remove){
  if(actionBusy||settingsUnverified||!isAuthenticated())return;
  const g=generation;
  setBusy(true);
  try{
   const latest=await api('/api/settings/portainer/alerts');
   if(!current(g))return;
   const watched=container?latest.containers.filter(item=>item.environment!==container.environment||item.id!==container.id):latest.containers;
   if(container&&!remove)watched.push(container);
   const grace=Number(el('grace').value);
   if(!Number.isInteger(grace)||grace<120||grace>3600)throw Error(tr('portainer.message.gotifyDelayMustBeBetween120And3600Seconds','Délai Gotify : entre 120 et 3600 secondes.'));
   const next={grace_seconds:grace,containers:watched};
   await api('/api/settings/portainer/alerts',next);
   if(!current(g))return;
   preferences=next;
   status(tr('portainer.message.gotifyPreferencesSaved','Préférences Gotify enregistrées.'));
  }catch(error){if(current(g))status(error.message);}
  finally{if(current(g)){setBusy(false);render();}}
 }
 async function controlContainer(environment,container,name,start){
  const label=start?'Démarrer ':'Redémarrer ';
  const message=start?'Démarrage demandé':'Redémarrage demandé';
  if(actionBusy||settingsUnverified||!isAuthenticated()||!window.confirm(label+name+' ('+container.id.slice(0,12)+')'+' dans '+el('environment').selectedOptions[0].textContent+' ?'))return;
  const g=generation;
  setBusy(true);
  try{
   const result=await api('/api/portainer/'+environment+'/containers/'+container.id+(start?'/start':'/restart'),{confirm:true,installation});
   if(!current(g))return;
   if(result.container&&Number(el('environment').value)===environment){
    containers=containers.map(item=>item.id===container.id?result.container:item);
   }
   const observed=result.container?.status||result.container?.state||'État de retour indisponible';
   status(message+' · '+observed);
  }catch(error){if(current(g))status(error.message);}
  finally{if(current(g)){setBusy(false);render();}}
 }
 function clear(){
  resetMap();generation++;request++;
  settingsBusy=false;actionBusy=false;settingsUnverified=false;containers=[];installation=null;search.value='';filter.value='';
  el('test').disabled=el('save').disabled=false;
  el('url').value=el('key').value='';
  setBusy(false);
  el('environment').replaceChildren();render();status('');
 }
 el('test').addEventListener('click',()=>submitSettings(false));
 el('save').addEventListener('click',()=>submitSettings(true));
 el('refresh').addEventListener('click',refresh);
 el('environment').addEventListener('change',loadContainers);
 el('grace-save').addEventListener('click',()=>updateAlerts());
 document.addEventListener('vision:language',()=>{if(isAuthenticated())render();});
 return {clear,loadSettings,refresh};
}

function mountMap(anchor,environment,api,active){
 const t=(fr,en,es,it,de)=>({fr,en,es,it,de}[currentLocale().split('-')[0]]||en);
 const node=(tag,text='')=>Object.assign(document.createElement(tag),{textContent:text});
 const panel=node('section'),toolbar=node('div'),viewport=node('div'),details=node('div'),note=node('p'),pages=node('div');
 panel.className='infra-map';viewport.className='infra-scroll';
 toolbar.className=pages.className='infra-controls';
 note.setAttribute('role','status');
 let ticket=0,busy=false,data=null,zoom=1;
 const button=(name,label,fn)=>{
  const b=node('button',label);
  b.name=name;b.type='button';b.addEventListener('click',fn);
  return b;
 };
 const open=button('mapOpen',t('Carte','Map','Mapa','Mappa','Karte'),()=>load(0));
 const search=node('input');
 search.type='search';
 search.placeholder=t('Filtrer cette page','Filter this page','Filtrar página','Filtra pagina','Seite filtern');
 search.setAttribute('aria-label',search.placeholder);
 search.addEventListener('input',draw);
 const scale=delta=>{zoom=Math.max(.5,Math.min(2,zoom+delta));draw();};
 const close=button('mapClose',t('Fermer','Close','Cerrar','Chiudi','Schließen'),clear);
 toolbar.append(search,button('mapZoomOut','−',()=>scale(-.25)),button('mapZoomIn','+',()=>scale(.25)),close);
 panel.append(open,toolbar,note,viewport,details,pages);
 anchor.before(panel);
 function clear(){
  ticket++;busy=false;open.disabled=false;data=null;zoom=1;search.value='';
  toolbar.hidden=true;note.textContent='';
  viewport.replaceChildren();details.replaceChildren();pages.replaceChildren();
 }
 clear();
 async function load(offset){
  const env=environment();
  if(busy||!active()||!env)return;
  clear();
  const id=ticket;
  busy=open.disabled=true;
  note.textContent=t('Chargement…','Loading…','Cargando…','Caricamento…','Laden…');
  const error=t('Carte indisponible','Map unavailable','Mapa no disponible','Mappa non disponibile','Karte nicht verfügbar');
  try{
   const result=await api('/api/portainer/'+env+'/topology?offset='+offset);
   if(id!==ticket||!active()||env!==environment())return;
   if(result.environment!==env||result.offset!==offset||result.readOnly!==true||result.executionAllowed!==false||!Array.isArray(result.items))throw Error(error);
   data=result;toolbar.hidden=false;
   const page=t('Inventaire partiel','Partial inventory','Inventario parcial','Inventario parziale','Teilbestand');
   const key=t('Trait plein confirmé · pointillé déclaré','Solid confirmed · dashed declared','Continuo confirmado · discontinuo declarado','Continuo confermato · tratteggio dichiarato','Durchgezogen bestätigt · gestrichelt deklariert');
   const signals=t('! Signal · ? Impact possible','! Signal · ? Possible impact','! Señal · ? Posible impacto','! Segnale · ? Possibile impatto','! Signal · ? Mögliche Auswirkung');
   const dotted=t('Points fins · hypothèse','Dotted · hypothesis','Puntos · hipótesis','Puntini · ipotesi','Gepunktet · Hypothese');
   note.textContent=[page,result.items.length+'/'+result.total,new Date(result.observedAt*1000).toLocaleString(currentLocale()),key,dotted,signals].join(' · ');
   if(offset>0)pages.append(button('mapPrevious',t('Précédent','Previous','Anterior','Precedente','Zurück'),()=>load(Math.max(0,offset-50))));
   if(result.nextOffset===offset+50)pages.append(button('mapNext',t('Suivant','Next','Siguiente','Avanti','Weiter'),()=>load(result.nextOffset)));
   draw();
  }catch{if(id===ticket){clear();note.textContent=error;}}
  finally{if(id===ticket){busy=open.disabled=false;if(!active()||env!==environment())clear();}}
 }
 function svg(tag,attrs,text){
  const n=document.createElementNS('http://www.w3.org/2000/svg',tag);
  for(const [key,value] of Object.entries(attrs))n.setAttribute(key,String(value));
  if(text)n.textContent=text;
  return n;
 }
 const words={
  running:t('En marche','Running','En marcha','Attivo','Aktiv'),
  created:t('Créé','Created','Creado','Creato','Erstellt'),
  paused:t('En pause','Paused','Pausado','In pausa','Pausiert'),
  restarting:t('Redémarrage','Restarting','Reiniciando','Riavvio','Neustart'),
  removing:t('Suppression','Removing','Eliminando','Rimozione','Entfernung'),
  exited:t('Arrêté','Stopped','Detenido','Arrestato','Gestoppt'),
  dead:t('En erreur','Dead','Error','Errore','Fehler'),
  unknown:t('Inconnu','Unknown','Desconocido','Ignoto','Unbekannt'),
  healthy:t('Sain','Healthy','Sano','Sano','Gesund'),
  unhealthy:t('Échec du contrôle','Unhealthy','Control fallido','Controllo fallito','Fehlerhaft'),
  starting:t('Démarrage','Starting','Iniciando','Avvio','Startet'),
  confirmed:t('Confirmé','Confirmed','Confirmado','Confermato','Bestätigt'),
  declared:t('Déclaré','Declared','Declarado','Dichiarato','Deklariert'),
  hypothesis:t('Hypothèse','Hypothesis','Hipótesis','Ipotesi','Hypothese'),
  manualLabel:t('Déclaration manuelle','Manual declaration','Declaración manual','Dichiarazione manuale','Manuelle Angabe'),
  possibleDependencyLabel:t('Étiquette indicative','Hint label','Etiqueta indicativa','Etichetta indicativa','Hinweislabel'),
  composeServiceLabel:t('Service Compose','Compose service','Servicio Compose','Servizio Compose','Compose-Dienst'),
  composeDependsOnLabel:'Compose depends_on',
  dockerNetworkSettings:'Docker NetworkSettings',
  dockerVolumeMount:'Docker Mounts'
 };
 const word=value=>Object.hasOwn(words,value)?words[value]:words.unknown;
 const runtime=row=>word(row.state)+' · '+word(row.health);
 function evidence(detail,row){
  const risk=row.possibleImpact;
  if(risk?.causeVerified===false){
   const label=t('Impact possible, cause non vérifiée','Possible impact, cause unverified','Posible impacto, causa sin verificar','Possibile impatto, causa non verificata','Mögliche Auswirkung, Ursache ungeprüft');
   const hops=t('Distance','Distance','Distancia','Distanza','Entfernung');
   detail.append(node('p',label+' · '+risk.source+' · '+hops+' '+risk.hops));
  }
  if(row.incidentSignal){
   const stop=t('Arrêt, intention inconnue','Stopped, intent unknown','Parado, intención desconocida','Arrestato, intenzione ignota','Gestoppt, Absicht unbekannt');
   detail.append(node('p',row.incidentSignal==='stopped'?stop:word(row.incidentSignal==='runningUnhealthy'?'unhealthy':row.incidentSignal)));
  }
  if(row.replicaEvidenceMixed)detail.append(node('p',t('États divergents des répliques','Replica states differ','Estados diferentes entre réplicas','Stati diversi tra repliche','Abweichende Replikatzustände')));
  if(row.monitoring?.exactWatch&&row.monitoring.alertDelivered){
   detail.append(node('p',t('Alerte envoyée lors d’un contrôle précédent','Alert sent on previous scan','Alerta enviada en un control anterior','Avviso inviato a un controllo precedente','Warnung bei früherer Prüfung gesendet')));
  }
 }
 function marker(row){
  return row.incidentSignal?'! ':row.possibleImpact?'? ':'';
 }
 function draw(){
  if(!data)return;
  viewport.replaceChildren();details.replaceChildren();
  const name=row=>row.names?.[0]?.replace(/^\//,'')||row.id.slice(0,12);
  const term=search.value.trim().toLowerCase();
  const rows=data.items.filter(r=>[name(r),runtime(r),r.state,r.health,r.id].join(' ').toLowerCase().includes(term));
  if(!rows.length){viewport.append(node('p',t('Aucun résultat','No results','Sin resultados','Nessun risultato','Keine Treffer')));return;}
  const labels={network:t('Réseau','Network','Red','Rete','Netz'),volume:t('Volume','Volume','Volumen','Volume','Volume'),service:t('Service','Service','Servicio','Servizio','Dienst')};
  const targets=new Map();
  const edges=[];
  let y=0;
  for(const row of rows){
   const links=row.links||[];
   const center=y+Math.max(32,links.length*16);
   const detail=node('details');
   detail.append(node('summary',marker(row)+name(row)+' · '+runtime(row)));
   evidence(detail,row);
   for(const link of links){
    const type=link.kind==='dependsOn'?'service':link.kind;
    const label=labels[type]+' '+link.target.split('/').pop();
    if(!targets.has(link.target))targets.set(link.target,{y:y+20,label});
    const dep=link.kind==='dependsOn';
    const prefix=link.evidence==='hypothesis'?word('hypothesis')+' → ':dep?t('Dépend de','Depends on','Depende de','Dipende da','Abhängig von')+' → ':'';
    detail.append(node('p',[prefix+label,word(link.evidence),link.source&&word(link.source)].filter(Boolean).join(' · ')));
    edges.push({from:center,to:targets.get(link.target).y,evidence:link.evidence,dep});
    y+=32;
   }
   if(!row.networksKnown||!row.mountsKnown||row.hiddenMounts||row.unresolvedDependencies||row.linksTruncated){
    detail.append(node('p',t('Liens partiels ou masqués','Partial or hidden links','Enlaces parciales u ocultos','Collegamenti parziali o nascosti','Unvollständige oder verborgene Verbindungen')));
   }
   details.append(detail);
   row.center=center;
   y+=Math.max(16,72-links.length*32);
  }
  const graph=svg('svg',{width:Math.round(680*zoom),height:Math.round(y*zoom),viewBox:'0 0 680 '+y,'aria-hidden':true});
  for(const e of edges){
   graph.append(svg('path',{d:'M218 '+e.from+' C335 '+e.from+' 345 '+e.to+' 466 '+e.to,fill:'none',stroke:'currentColor','stroke-width':1.5,'stroke-dasharray':e.evidence==='confirmed'?'none':e.evidence==='hypothesis'?'1 5':'6 5',opacity:.65}));
   if(e.dep)graph.append(svg('polygon',{points:'456,'+(e.to-5)+' 466,'+e.to+' 456,'+(e.to+5),fill:'currentColor'}));
  }
  for(const r of rows){
   graph.append(svg('rect',{x:2,y:r.center-26,width:216,height:52,rx:9,fill:'currentColor',opacity:.09}));
   graph.append(svg('text',{x:12,y:r.center-4},marker(r)+name(r).slice(0,22)),svg('text',{x:12,y:r.center+15,'font-size':11},runtime(r).slice(0,32)));
  }
  for(const target of targets.values()){
   graph.append(svg('circle',{cx:471,cy:target.y,r:4,fill:'currentColor'}),svg('text',{x:485,y:target.y+5},target.label));
  }
  viewport.append(graph);
 }
 return clear;
}
