import {translate as tr,currentLocale} from './i18n.js';
import { apiFetch } from '/web/api.js';
import {mountMemory,memoryLabel} from './memory.js';
import {mountTimeline} from './timeline.js';
import {mountAgents} from './agents.js';
import {mountHomeAssistant} from './home-assistant.js';
const LABELS = {"status":"Version et capacités","integrations":"État des intégrations","libraries":"Films et séries","intelligence":"Analyses Vision","activity":"Activité des bibliothèques",
 "downloads":"Files de téléchargement","trends":"Tendances","preview":"Simulation de propositions","playback":"Lectures Plex et Quven","storage":"Stockage",
 "tdarr":"Supervision Tdarr","requests":"Demandes Seerr","objectives":"Objectifs de qualité","context":"Contexte Vision","propose":"Soumettre des propositions",
 "portainer":"Lire les conteneurs Portainer","mcp":"Accès MCP","web":"Recherche Web en lecture seule"};
Object.assign(LABELS,{
 execute_portainer_start:"Démarrer un conteneur préautorisé après confirmation",
 execute_portainer_restart:"Redémarrer un conteneur préautorisé après confirmation",
 execute_arr_grab:"Télécharger une release ARR après confirmation explicite",
 execute_arr_override:"Accepter un rejet de score ARR confirmé (nécessite le droit de téléchargement)"
});
const confirmDelegation=()=>confirm(tr('gateway.delegation.confirm','This assistant may execute the selected operations without a separate Vision approval. Continue?'));
const scopeName=scope=>scope==='memory_read'?memoryLabel():tr('gateway.scope.'+scope,LABELS[scope]||scope);
export function mountGateway(){
 const enabled=document.getElementById('gateway-enabled');
 if(!enabled)return;
 const mcp=document.getElementById('gateway-mcp-enabled');
 const status=document.getElementById('gateway-status');
 const scopeBox=document.getElementById('gateway-scopes');
 const label=document.getElementById('gateway-key-label');
 const keys=document.getElementById('gateway-keys');
 const events=document.getElementById('gateway-activity');
 const metrics=document.getElementById('gateway-metrics');
 const created=document.getElementById('gateway-created-key');
 const create=document.getElementById('gateway-create-key');
 const personal=document.getElementById('gateway-personal-form');
 const plex=document.getElementById('gateway-plex-account');
 const jellyfin=document.getElementById('gateway-jellyfin-user');
 const personalSave=document.getElementById('gateway-personal-save');
 const personalFeedback=document.getElementById('gateway-personal-feedback');
 let personalDirty=false,personalLoaded=false;
 let schedule;
 async function loadSchedule(epoch){
  if(!personal||schedule||typeof personal.after!=='function')return;
  const url='/api/settings/gateway/personal-schedule';
  const lang=currentLocale().split('-')[0];
  const t=(fr,en,es,it,de)=>({fr,en,es,it,de}[lang]||en);
  const form=document.createElement('form');schedule=form;personal.after(form);
  const note=document.createElement('span');note.setAttribute('role','status');
  const failure=t('Planification indisponible','Schedule unavailable','Planificación no disponible','Pianificazione non disponibile','Zeitplan nicht verfügbar');
  const active=()=>generation===epoch&&schedule===form&&!document.body.classList.contains('auth-gate');
  function field(text,type,value,min,max){
   const label=document.createElement('label'),input=document.createElement('input');
   label.textContent=text+' ';input.type=type;
   if(type==='checkbox')input.checked=value;
   else Object.assign(input,{required:true,min,max,step:1,value});
   label.append(input);form.append(label);return input;
  }
  try{
   const data=await request(url);
   if(!active())return;
   const on=field(t('Collecte personnelle','Personal collection','Recogida personal','Raccolta personale','Persönliche Erfassung'),'checkbox',data.enabled);
   const seconds=field(t('Intervalle (s)','Interval (s)','Intervalo (s)','Intervallo (s)','Intervall (s)'),'number',data.intervalSeconds,60,86400);
   const pages=field(t('Pages par passage','Pages per pass','Páginas por ciclo','Pagine per ciclo','Seiten pro Lauf'),'number',data.pages,1,4);
   const save=document.createElement('button');save.type='submit';
   save.textContent=t('Enregistrer la cadence','Save schedule','Guardar intervalo','Salva intervallo','Intervall speichern');
   form.append(save,note);
   form.addEventListener('submit',async event=>{
    event.preventDefault();if(!active()||save.disabled||!form.reportValidity())return;
    const body=JSON.stringify({enabled:on.checked,intervalSeconds:seconds.valueAsNumber,pages:pages.valueAsNumber});
    save.disabled=on.disabled=seconds.disabled=pages.disabled=true;note.textContent='';
    try{
     await request(url,{method:'POST',headers:{'Content-Type':'application/json'},body});
     if(active())note.textContent=t('Cadence enregistrée','Schedule saved','Intervalo guardado','Intervallo salvato','Intervall gespeichert');
    }catch{if(active())note.textContent=failure;}
    finally{if(active())save.disabled=on.disabled=seconds.disabled=pages.disabled=false;}
   });
  }catch{if(active()){note.textContent=failure;form.append(note);}}
 }
 let busy=false;
 function setBusy(value){
  busy=value;enabled.disabled=value;create.disabled=value;
  if(mcp)mcp.disabled=value;
  if(personal)plex.disabled=personalSave.disabled=value||!personalLoaded;
  if(jellyfin)jellyfin.disabled=value||!personalLoaded;
  for(const button of keys.querySelectorAll('button'))button.disabled=value;
 }
 let lastRefresh=0,generation=0,readRevision=0;
 const allowed=()=>!busy&&!personalDirty,resetMemory=mountMemory(personal,request,allowed),resetTimeline=mountTimeline(personal,request,allowed);
 const resetAgents=mountAgents(status,request,allowed),resetHome=mountHomeAssistant(status,request,allowed),clearAgents=()=>{resetAgents();resetHome();},clearTimeline=()=>{resetMemory();resetTimeline();};
 function clear(){
  clearTimeline();clearAgents();
  generation++;setBusy(false);lastRefresh=0;
  schedule?.remove();schedule=null;
  personalDirty=false;personalLoaded=false;
  personal?.reset();
  availableScopes=[];
  for(const input of [plex,jellyfin])input?.replaceChildren();
  if(personal){plex.disabled=personalSave.disabled=true;personalFeedback.textContent='';}
  if(jellyfin)jellyfin.disabled=true;
  created.replaceChildren();keys.replaceChildren();events.replaceChildren();metrics?.replaceChildren();scopeBox.replaceChildren();
  if(mcp){mcp.checked=false;mcp.disabled=false;}
  enabled.checked=false;enabled.disabled=false;create.disabled=false;label.value='';
  tell(tr('security.ui.19',"Connecte-toi pour gérer la Gateway."));
 }
 function tell(message){status.textContent=message;}
 async function request(url,options={}){
  const response=await apiFetch(url,{credentials:'same-origin',cache:'no-store',...options});
  if(!response.ok)throw Error('HTTP '+response.status);
  return response.json();
 }
 function showKey(token){
  created.replaceChildren();
   if(location.hash!=='#jarvis'){tell(tr('gateway.i18n.keyElsewhere',"Clé créée hors de cet onglet : révoque-la si elle n’a pas été copiée."));return;}
   const text=document.createElement('code');text.textContent=token;
   const copy=document.createElement('button');copy.type='button';copy.textContent=tr('security.ui.36',"Copier la clé");
   copy.addEventListener('click',async()=>{
    try{await navigator.clipboard.writeText(token);tell(tr('security.ui.37',"Clé copiée."));}
    catch{tell(tr('gateway.i18n.clipboard',"Copie automatique indisponible : sélectionne la clé manuellement."));}
   });
   const hide=document.createElement('button');hide.type='button';hide.textContent=tr('security.ui.38',"Masquer définitivement");
   hide.addEventListener('click',()=>created.replaceChildren());
   const explanation=document.createElement('p');
   explanation.textContent=tr('security.ui.39',"Copie cette clé maintenant : elle ne sera plus affichée.");
   created.append(explanation,text,copy,hide);
 }
 let availableScopes=[];
 function renderKeys(rows){
  keys.replaceChildren();
  if(!rows.length){keys.textContent=tr('security.ui.20',"Aucune clé active.");return;}
  for(const entry of rows){
   const row=document.createElement('div');row.className='gateway-key-row';
   const description=document.createElement('span');
   description.textContent=entry.label+' · '+entry.scopes.map(scope=>scopeName(scope)).join(', ');
   const revoke=document.createElement('button');revoke.type='button';revoke.textContent=tr('security.ui.21',"Révoquer");revoke.disabled=busy;
   revoke.addEventListener('click',async()=>{
    if(busy||!confirm(tr('security.ui.22',"Révoquer définitivement cette clé Gateway ?")))return;
    setBusy(true);readRevision++;revoke.disabled=true;
    const epoch=generation;
    try{
     const updated=await request('/api/settings/gateway/keys/'+encodeURIComponent(entry.id),
      {method:'DELETE'});
     if(epoch!==generation)return;
     renderKeys(updated.keys||[]);
     tell(tr('security.ui.23',"Clé révoquée : elle ne peut plus accéder à la Gateway."));
    }catch{if(epoch===generation)tell(tr('security.ui.24',"Impossible de révoquer cette clé."));}
    finally{if(epoch===generation){setBusy(false);revoke.disabled=false;}}
   });
   const edit=document.createElement('button');edit.type='button';edit.textContent=tr('gateway.manage.edit','Edit');edit.disabled=busy;
   const rotate=document.createElement('button');rotate.type='button';rotate.textContent=tr('gateway.manage.rotate','Rotate key');rotate.disabled=busy;
   edit.addEventListener('click',()=>{
    if(busy||row.querySelector('form'))return;
    const form=document.createElement('form');form.className='vision-form';
    const name=document.createElement('input');name.value=entry.label;name.required=true;name.maxLength=60;
    name.setAttribute('aria-label',tr('gateway.manage.name','Assistant name'));
    form.append(name);
    for(const scope of availableScopes){
     const wrapper=document.createElement('label');
     const checkbox=document.createElement('input');checkbox.type='checkbox';checkbox.value=scope;checkbox.checked=entry.scopes.includes(scope);
     wrapper.append(checkbox,document.createTextNode(' '+scopeName(scope)));form.append(wrapper);
    }
    const save=document.createElement('button');save.type='submit';save.textContent=tr('common.save','Save');
    const cancel=document.createElement('button');cancel.type='button';cancel.textContent=tr('gateway.manage.cancel','Cancel');
    cancel.addEventListener('click',()=>form.remove());form.append(save,cancel);
    form.addEventListener('submit',async event=>{
     event.preventDefault();
     if(busy)return;
     const scopes=[...form.querySelectorAll('input:checked')].map(input=>input.value);
     if(!name.value.trim()||!scopes.length)return;
     if(scopes.some(scope=>scope.startsWith('execute_')&&!entry.scopes.includes(scope))&&!confirmDelegation())return;
     setBusy(true);readRevision++;const epoch=generation;
     try{
      const data=await request('/api/settings/gateway/keys/'+encodeURIComponent(entry.id),{method:'PATCH',headers:{'Content-Type':'application/json'},body:JSON.stringify({label:name.value.trim(),scopes})});
      if(epoch===generation){renderKeys(data.keys||[]);tell(tr('gateway.manage.saved','Assistant updated'));}
     }catch{if(epoch===generation)tell(tr('gateway.manage.failure','Assistant update failed'));}
     finally{if(epoch===generation)setBusy(false);}
    });
    row.append(form);
   });
   rotate.addEventListener('click',async()=>{
    if(busy||!confirm(tr('gateway.manage.confirm','Rotate this key? The old key will stop working.')))return;
    setBusy(true);readRevision++;created.replaceChildren();const epoch=generation;
    try{
     const data=await request('/api/settings/gateway/keys/'+encodeURIComponent(entry.id)+'/rotate',{method:'POST'});
     if(epoch===generation){renderKeys(data.settings.keys||[]);showKey(data.key);}
    }catch{if(epoch===generation)tell(tr('gateway.manage.failure','Assistant update failed'));}
    finally{if(epoch===generation)setBusy(false);}
   });
   row.append(description,edit,rotate,revoke);keys.append(row);
  }
 }
 function renderEvents(rows){
  events.replaceChildren();
  if(!rows.length){events.textContent=tr('security.ui.25',"Aucune requête récente.");return;}
  for(const event of rows.slice(0,20)){
   const row=document.createElement('div');row.className='gateway-event';
   const date=new Date(Number(event.at)*1000);
   row.textContent=(Number.isFinite(date.getTime())?date.toLocaleString(currentLocale()):tr('security.ui.6',"Date inconnue"))+
    ' · '+event.key_id+' · '+(scopeName(event.scope));
   events.append(row);
  }
 }
 function renderDiagnostics(data,assistants){
  if(!metrics||!data)return;
  const label=key=>tr('gateway.mcpDiag.'+key,'—');
  const date=value=>value?new Date(value*1000).toLocaleString(currentLocale()):'—';
  const add=(tag,text)=>{
   const element=document.createElement(tag);
   element.textContent=text;
   metrics.append(element);
  };
  add('h5',label('title'));
  add('p',label('supported')+' · '+data.supported.join(', '));
  if(!data.attempts.length)add('p',label('empty'));
  for(const entry of data.attempts){
   const assistant=assistants.find(item=>item.id===entry.assistantId);
   if(!assistant)continue;
   const client=[entry.client||label('unknown'),entry.version].filter(Boolean).join(' ');
   add('strong',[assistant.label,client,label(entry.outcome)].join(' · '));
   add('p',[
    label('requested')+' '+(entry.requested||'—'),
    label('offered')+' '+(entry.offered||'—'),
    label('tools')+' '+entry.tools
   ].join(' · '));
   add('p',[label('attempt')+' '+date(entry.attemptedAt),label('success')+' '+date(entry.matchedAt)].join(' · '));
  }
 }
 function renderMetrics(data,assistants){
  if(!metrics)return;
  metrics.replaceChildren();
  const samples=Array.isArray(data?.samples)?data.samples:[];
  const format=new Intl.NumberFormat(currentLocale(),{maximumFractionDigits:1});
  const total=samples.length;
  const sum=key=>samples.reduce((n,s)=>n+(Number(s[key])||0),0);
  const errors=samples.filter(s=>s.failed===true).length;
  const summary=document.createElement('p');
  summary.textContent=[
   tr('gateway.metrics.calls','Calls')+': '+format.format(total),
   tr('gateway.metrics.duration','Average processing')+': '+(total?format.format(sum('elapsedMs')/total)+' ms':'—'),
   tr('gateway.metrics.payload','Payload')+': '+format.format(sum('payloadBytes')/1024)+' KiB',
   tr('gateway.metrics.errors','Protocol errors')+': '+(total?format.format(errors*100/total)+' %':'—')
  ].join(' · ');
  metrics.append(summary);
  const names=new Map(assistants.map(a=>[a.id,a.label]));
  for(const [field,title] of [['tool','gateway.metrics.tools'],['assistantId','gateway.metrics.assistants']]){
   const counts=new Map();
   for(const sample of samples){
    const key=String(sample[field]||'—');
    counts.set(key,(counts.get(key)||0)+1);
   }
   if(!counts.size)continue;
   const heading=document.createElement('h5');heading.textContent=tr(title,title);metrics.append(heading);
   for(const [key,count] of [...counts].sort((a,b)=>b[1]-a[1]).slice(0,10)){
    const row=document.createElement('div');row.className='gateway-event';
    const label=document.createElement('span');
    label.textContent=(field==='assistantId'?(names.get(key)||key):key)+' · '+format.format(count)+' ';
    const bar=document.createElement('progress');bar.max=total;bar.value=count;
    bar.setAttribute('aria-label',label.textContent);
    row.append(label,bar);metrics.append(row);
   }
  }
 }
 function renderScopes(scopes){
  scopeBox.replaceChildren();
  for(const scope of scopes){
   const wrapper=document.createElement('label');
   const checkbox=document.createElement('input');checkbox.type='checkbox';checkbox.value=scope;
   checkbox.checked=scope==='status'||scope==='integrations';
   wrapper.append(checkbox,document.createTextNode(' '+(scopeName(scope))));
   scopeBox.append(wrapper);
  }
 }
 async function refresh(){
  if(busy||document.body.classList.contains('auth-gate'))return;
  const epoch=generation,ticket=++readRevision;
  const valid=()=>epoch===generation&&ticket===readRevision&&!busy;
  try{
   const [settings,activity]=await Promise.all([
    request('/api/settings/gateway'),request('/api/settings/gateway/activity')
   ]);
   if(!valid())return;
   enabled.checked=settings.enabled===true;
   if(mcp)mcp.checked=settings.mcpEnabled===true;
   availableScopes=settings.scopes||[];
   if(!keys.querySelector('form'))renderKeys(settings.keys||[]);
   if(!scopeBox.childElementCount)renderScopes(settings.scopes||[]);
   renderEvents(activity.events||[]);
   renderMetrics(activity.metrics,settings.keys||[]);
   renderDiagnostics(activity.mcp,settings.keys||[]);
   tell(settings.enabled?tr('security.ui.26',"Gateway active · accès par clés uniquement."):tr('security.ui.27',"Gateway désactivée par défaut."));
   lastRefresh=Date.now();
   void loadSchedule(epoch);
   if(personal&&!personalDirty&&!personalLoaded){
    try{
     const [identity,profiles]=await Promise.all([
      request('/api/settings/gateway/personal-identity'),
      request('/api/settings/gateway/personal-profiles').catch(()=>({}))
     ]);
     if(!valid()||personalDirty)return;
     for(const [source,input,selected] of [['plex',plex,identity.plexAccountId],['jellyfin',jellyfin,identity.jellyfinUserId]]){
      const provider=profiles[source]||{};
      input.replaceChildren();
      const add=(id,name)=>{
       const option=document.createElement('option');option.value=id;option.textContent=name;input.append(option);
      };
      add('',tr('gateway.personal.none','Not selected'));
      const rows=Array.isArray(provider.items)?provider.items:[];
      const counts=new Map();
      for(const row of rows)counts.set(String(row.name),(counts.get(String(row.name))||0)+1);
      const seen=new Set();
      for(const row of rows){
       if(row.id==null||!row.name)continue;
       const id=String(row.id),name=String(row.name);
       if(!id||seen.has(id))continue;
       seen.add(id);add(id,counts.get(name)>1?name+' ('+id+')':name);
      }
      if(selected!=null&&!seen.has(String(selected)))add(String(selected),tr('gateway.personal.retained','Saved profile (not listed)')+' ('+selected+')');
      input.value=selected==null?'':String(selected);
      if(provider.partial||provider.availability==='unavailable'||!Array.isArray(provider.items)){
       const note=document.createElement('option');note.disabled=true;note.textContent=tr('gateway.personal.partial','Profile list incomplete or unavailable');input.append(note);
      }
     }
     personalLoaded=true;
     jellyfin.disabled=false;
     plex.disabled=personalSave.disabled=false;
    }catch{if(valid())personalFeedback.textContent=tr('gateway.personal.error','Historique personnel indisponible.');}
   }
  }catch{if(valid())tell(tr('security.ui.28',"État Gateway indisponible : vérifie la connexion administrateur."));}
 }
 enabled.addEventListener('change',async()=>{
  if(busy)return;
  setBusy(true);readRevision++;
  const requested=enabled.checked;enabled.disabled=true;
  const epoch=generation;
  try{
   const updated=await request('/api/settings/gateway',{
    method:'POST',headers:{'Content-Type':'application/json'},
    body:JSON.stringify({enabled:requested})
   });
   if(epoch!==generation)return;
   enabled.checked=updated.enabled===true;
   tell(updated.enabled?tr('security.ui.29',"Gateway activée."):tr('security.ui.30',"Gateway désactivée."));
  }catch{if(epoch===generation){enabled.checked=!requested;tell(tr('security.ui.31',"Modification refusée."));}}
  finally{if(epoch===generation){setBusy(false);enabled.disabled=false;}}
 });
 mcp?.addEventListener('change',async()=>{
  if(busy)return;
  const requested=mcp.checked,epoch=generation;
  if(requested&&!confirm(tr('security.ui.32',"Activer le pont MCP pour les clés autorisées ?"))){mcp.checked=false;return;}
  setBusy(true);readRevision++;mcp.disabled=true;enabled.disabled=true;
  try{
   const updated=await request('/api/settings/gateway',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({enabled:enabled.checked,mcp_enabled:requested})});
   if(epoch===generation){mcp.checked=updated.mcpEnabled===true;tell(mcp.checked?tr('security.ui.33',"MCP activé."):tr('security.ui.34',"MCP désactivé."));}
  }catch{if(epoch===generation){mcp.checked=!requested;tell(tr('security.ui.35',"Modification MCP refusée."));}}
  finally{if(epoch===generation){setBusy(false);mcp.disabled=false;enabled.disabled=false;}}
 });
 create.addEventListener('click',async()=>{
  if(busy)return;
  const scopes=[...scopeBox.querySelectorAll('input:checked')].map(input=>input.value);
  const name=label.value.trim();
  if(!name||!scopes.length){tell(tr('gateway.i18n.permission',"Indique un nom et au moins une permission."));return;}
  if(scopes.some(scope=>scope.startsWith('execute_'))&&!confirmDelegation())return;
  setBusy(true);readRevision++;create.disabled=true;created.replaceChildren();
  const epoch=generation;
  try{
   const data=await request('/api/settings/gateway/keys',{
    method:'POST',headers:{'Content-Type':'application/json'},
    body:JSON.stringify({label:name,scopes})
   });
   if(epoch!==generation)return;
   renderKeys(data.settings.keys||[]);
   showKey(data.key);
   label.value='';tell(tr('security.ui.40',"Clé créée. Ne la partage pas dans un ticket ou une capture."));
  }catch{if(epoch===generation)tell(tr('gateway.i18n.creationFailure',"Création de clé refusée. Vérifie le nom, les permissions ou la limite."));}
  finally{if(epoch===generation){setBusy(false);create.disabled=false;}}
 });
 personal?.addEventListener('input',()=>{clearTimeline();personalDirty=true;});
 personal?.addEventListener('submit',async event=>{
  event.preventDefault();
  if(busy||!personalLoaded||document.body.classList.contains('auth-gate'))return;
  const raw=plex.value,id=raw?Number(raw):null;
  if(raw&&(!Number.isSafeInteger(id)||id<=0)){
   personalFeedback.textContent=tr('gateway.personal.error','Historique personnel indisponible.');return;
  }
  if(!confirm(tr('gateway.personal.confirm','Changer de compte efface les index personnels. Continuer ?')))return;
  const epoch=generation;
  setBusy(true);readRevision++;
  plex.disabled=personalSave.disabled=true;
  try{
   await request('/api/settings/gateway/personal-identity',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({plexAccountId:id,quvenViewerId:null,jellyfinUserId:jellyfin.value||null})});
   if(epoch===generation){personalDirty=false;personalFeedback.textContent=tr('gateway.personal.saved','Identité personnelle enregistrée.');}
  }catch{if(epoch===generation)personalFeedback.textContent=tr('gateway.personal.error','Historique personnel indisponible.');}
  finally{if(epoch===generation){setBusy(false);plex.disabled=personalSave.disabled=false;}}
 });
 const maybeRefresh=()=>{
  if(location.hash==='#jarvis'&&!document.body.classList.contains('auth-gate')
      &&Date.now()-lastRefresh>10000)void refresh();
 };
 window.addEventListener('hashchange',()=>{
  if(location.hash!=='#jarvis'){clearTimeline();clearAgents();created.replaceChildren();}
  maybeRefresh();
 });
 if(location.hash==='#jarvis')maybeRefresh();
 return {refresh,clear};
}
