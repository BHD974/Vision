import {translate as tr} from './i18n.js';
import {apiFetch} from '../api.js';

export function createPortainer(isAuthenticated){
 const el=id=>document.getElementById('portainer-'+id);
 let generation=0,request=0,settingsBusy=false,actionBusy=false;
 const current=g=>generation===g&&isAuthenticated();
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
  el('grace-save').disabled=busy||!el('environment').value;
  for(const button of el('containers').querySelectorAll('button'))button.disabled=busy;
 }
 async function loadSettings(){
  if(!isAuthenticated()||settingsBusy)return;
  const g=generation;
  try{
   const data=await api('/api/settings/portainer');
   if(!current(g)||settingsBusy)return;
   el('url').value=data.url||'';
   configuration(data.configured?tr('portainer.message.portainerConfigured','Portainer configuré.'):tr('integration.unconfigured.portainer','Portainer non configuré.'));
  }catch(error){if(current(g))configuration(error.message);}
 }
 async function submitSettings(save){
  if(!isAuthenticated()||settingsBusy)return;
  const g=generation,url=el('url').value.trim(),api_key=el('key').value.trim();
  if(!url||!api_key){configuration(tr('portainer.message.enterThePortainerAddressAndToken','Renseigne l’adresse et le jeton Portainer.'));return;}
  settingsBusy=true;el('test').disabled=el('save').disabled=true;el('key').value='';
  try{
   const data=await api('/api/settings/portainer'+(save?'':'/test'),{url,api_key});
   if(current(g))configuration(save?tr('portainer.message.settingsSaved','Configuration enregistrée.'):'Connexion réussie · '+data.count+' environnement(s) Docker.');
  }catch(error){if(current(g))configuration(error.message);}
  finally{if(current(g)){settingsBusy=false;el('test').disabled=el('save').disabled=false;}}
 }
 const controls=document.createElement('div'); controls.style.cssText='display:flex;gap:8px;flex-wrap:wrap;margin:12px 0';
 const search=document.createElement('input'); search.placeholder=tr('portainer.message.searchContainersOrImages','Rechercher un conteneur ou une image'); search.setAttribute('aria-label',search.placeholder); search.style.flex='1';
 const layout=node('button',tr('portainer.message.listView','Vue liste')); layout.type='button'; let grid=true;
 const filter=document.createElement('select'); filter.setAttribute('aria-label',tr('portainer.message.containerStatus','État du conteneur')); for(const [v,t] of [['','Tous les états'],['running','Actifs'],['exited',tr('portainer.message.stopped','Arrêtés')],['restarting',tr('portainer.message.restarting','Redémarrage')],['dead','Erreur']]){const o=node('option',t);o.value=v;filter.append(o);}
 controls.append(search,filter,layout);el('containers').before(controls);search.addEventListener('input',render);filter.addEventListener('change',render);layout.addEventListener('click',()=>{grid=!grid;layout.textContent=grid?tr('portainer.message.listView','Vue liste'):tr('portainer.message.gridView','Vue grille');render();});
 function render(){
  const environment=Number(el('environment').value);
  el('containers').style.cssText=grid?'display:grid;grid-template-columns:repeat(auto-fit,minmax(min(100%,260px),1fr));gap:10px':'display:grid;gap:6px';
  el('containers').replaceChildren(...containers.filter(c=>(!filter.value||c.state===filter.value)&&[...(c.names||[]),c.image||''].join(' ').toLowerCase().includes(search.value.toLowerCase())).sort((a,b)=>(a.names?.[0]||a.id).localeCompare(b.names?.[0]||b.id)).map(container=>{
   const name=container.names?.[0]?.replace(/^\//,'')||container.id.slice(0,12);
   const row=document.createElement('article');
   row.className='download-row';row.style.cssText='padding:12px;display:grid;gap:8px;min-width:0';
   const head=document.createElement('div');head.style.cssText='display:flex;justify-content:space-between;gap:8px;align-items:center';const state=node('small',container.state||'Inconnu');state.style.color=container.state==='running'&&!/unhealthy/i.test(container.status||'')?'#4ade80':container.state==='restarting'?'#fbbf24':container.state==='exited'?'#a1a1aa':'#f87171';head.append(node('strong',name),state);const image=node('small',container.image||'Image indisponible');image.style.overflowWrap='anywhere';row.append(head,image,node('small',container.status||container.state));
   const watched=preferences.containers.some(item=>item.environment===environment&&item.id===container.id);
   const watch=node('button',watched?tr('portainer.message.pauseAlerts','Mettre en pause les alertes'):tr('portainer.message.monitorWithGotify','Surveiller avec Gotify'));
   const restart=node('button',tr('portainer.message.restart','Redémarrer'));
   watch.type=restart.type='button';
   watch.disabled=restart.disabled=actionBusy;
   watch.addEventListener('click',()=>updateAlerts({environment,id:container.id,name},watched));
   restart.addEventListener('click',()=>restartContainer(environment,container,name));
   const actions=document.createElement('div');actions.style.cssText='display:flex;gap:6px;flex-wrap:wrap';watch.textContent=watched?'🔔 Alertes actives':'♧ Surveiller';restart.textContent=tr('interface.feedback.restart',"↻ Redémarrer");actions.append(watch,restart);row.append(actions);
   return row;
  }));
  el('grace-save').disabled=actionBusy||!environment;
 }
 async function loadContainers(){
  const environment=el('environment').value;
  const g=generation,id=++request;
  containers=[];render();
  if(!isAuthenticated()||!environment)return;
  try{
   const [result,alerts]=await Promise.all([
    api('/api/portainer/'+environment+'/containers'),
    api('/api/settings/portainer/alerts')
   ]);
   if(!current(g)||id!==request)return;
   containers=result.items;
   preferences=alerts;
   el('grace').value=preferences.grace_seconds;
   status(containers.length+' conteneur(s).');render();
  }catch(error){if(current(g)&&id===request)status(error.message);}
 }
 async function refresh(){
  if(!isAuthenticated()||actionBusy)return;
  const g=generation,id=++request,previous=el('environment').value;
  status('Chargement…');
  try{
   const {items}=await api('/api/portainer/environments');
   if(!current(g)||id!==request)return;
   el('environment').replaceChildren(...items.map(item=>{
    const option=node('option',item.name);option.value=item.id;return option;
   }));
   if(items.some(item=>String(item.id)===previous))el('environment').value=previous;
   if(!items.length)status(tr('portainer.message.noDockerEnvironmentAvailable','Aucun environnement Docker disponible.'));
   await loadContainers();
  }catch(error){if(current(g)&&id===request)status(error.message);}
 }
 async function updateAlerts(container,remove){
  if(actionBusy||!isAuthenticated())return;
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
 async function restartContainer(environment,container,name){
  if(actionBusy||!isAuthenticated()||!window.confirm('Redémarrer '+name+' dans '+el('environment').selectedOptions[0].textContent+' ?'))return;
  const g=generation;
  setBusy(true);
  try{
   const result=await api('/api/portainer/'+environment+'/containers/'+container.id+'/restart',{confirm:true});
   if(!current(g))return;
   if(result.container&&Number(el('environment').value)===environment){
    containers=containers.map(item=>item.id===container.id?result.container:item);
   }
   status(result.container?'Redémarrage demandé · '+(result.container.status||result.container.state):tr('portainer.message.restartRequestedStatusUnavailable','Redémarrage demandé. État de retour indisponible.'));
  }catch(error){if(current(g))status(error.message);}
  finally{if(current(g)){setBusy(false);render();}}
 }
 function clear(){
  generation++;request++;
  settingsBusy=false;actionBusy=false;containers=[];search.value='';filter.value='';
  el('test').disabled=el('save').disabled=false;
  el('url').value=el('key').value='';
  el('environment').replaceChildren();render();status('');
 }
 el('test').addEventListener('click',()=>submitSettings(false));
 el('save').addEventListener('click',()=>submitSettings(true));
 el('refresh').addEventListener('click',refresh);
 el('environment').addEventListener('change',loadContainers);
 el('grace-save').addEventListener('click',()=>updateAlerts());
 return {clear,loadSettings,refresh};
}
