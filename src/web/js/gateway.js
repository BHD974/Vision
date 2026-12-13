import {translate as tr,currentLocale} from './i18n.js';
import { apiFetch } from '/web/api.js';

const LABELS = {"status":"Version et capacités","integrations":"État des intégrations","libraries":"Films et séries","intelligence":"Analyses Vision","activity":"Activité des bibliothèques","downloads":"Files de téléchargement","trends":"Tendances","preview":"Simulation de propositions","playback":"Lectures Plex et Quven","storage":"Stockage","tdarr":"Supervision Tdarr","requests":"Demandes Seerr","objectives":"Objectifs de qualité","context":"Contexte Vision","propose":"Soumettre des propositions","portainer":"Lire les conteneurs Portainer","mcp":"Accès MCP","web":"Recherche Web en lecture seule"};
const scopeName=scope=>tr('gateway.scope.'+scope,LABELS[scope]||scope);

export function mountGateway(){
 const enabled=document.getElementById('gateway-enabled');
 if(!enabled)return;
 const mcp=document.getElementById('gateway-mcp-enabled');
 const status=document.getElementById('gateway-status');
 const scopeBox=document.getElementById('gateway-scopes');
 const label=document.getElementById('gateway-key-label');
 const keys=document.getElementById('gateway-keys');
 const events=document.getElementById('gateway-activity');
 const created=document.getElementById('gateway-created-key');
 const create=document.getElementById('gateway-create-key');
 let busy=false;
 function setBusy(value){
  busy=value;enabled.disabled=value;create.disabled=value;
  if(mcp)mcp.disabled=value;
  for(const button of keys.querySelectorAll('button'))button.disabled=value;
 }
 let lastRefresh=0;
 let generation=0,readRevision=0;
 function clear(){
  generation++;setBusy(false);lastRefresh=0;
  created.replaceChildren();keys.replaceChildren();events.replaceChildren();scopeBox.replaceChildren();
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
   row.append(description,revoke);keys.append(row);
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
   renderKeys(settings.keys||[]);
   if(!scopeBox.childElementCount)renderScopes(settings.scopes||[]);
   renderEvents(activity.events||[]);
   tell(settings.enabled?tr('security.ui.26',"Gateway active · accès par clés uniquement."):tr('security.ui.27',"Gateway désactivée par défaut."));
   lastRefresh=Date.now();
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
  setBusy(true);readRevision++;create.disabled=true;created.replaceChildren();
  const epoch=generation;
  try{
   const data=await request('/api/settings/gateway/keys',{
    method:'POST',headers:{'Content-Type':'application/json'},
    body:JSON.stringify({label:name,scopes})
   });
   if(epoch!==generation)return;
   renderKeys(data.settings.keys||[]);
   if(location.hash!=='#options'){tell(tr('gateway.i18n.keyElsewhere',"Clé créée hors de cet onglet : révoque-la si elle n’a pas été copiée."));return;}
   const text=document.createElement('code');text.textContent=data.key;
   const copy=document.createElement('button');copy.type='button';copy.textContent=tr('security.ui.36',"Copier la clé");
   copy.addEventListener('click',async()=>{
    try{await navigator.clipboard.writeText(data.key);tell(tr('security.ui.37',"Clé copiée."));}
    catch{tell(tr('gateway.i18n.clipboard',"Copie automatique indisponible : sélectionne la clé manuellement."));}
   });
   const hide=document.createElement('button');hide.type='button';hide.textContent=tr('security.ui.38',"Masquer définitivement");
   hide.addEventListener('click',()=>created.replaceChildren());
   const explanation=document.createElement('p');
   explanation.textContent=tr('security.ui.39',"Copie cette clé maintenant : elle ne sera plus affichée.");
   created.append(explanation,text,copy,hide);
   label.value='';tell(tr('security.ui.40',"Clé créée. Ne la partage pas dans un ticket ou une capture."));
  }catch{if(epoch===generation)tell(tr('gateway.i18n.creationFailure',"Création de clé refusée. Vérifie le nom, les permissions ou la limite."));}
  finally{if(epoch===generation){setBusy(false);create.disabled=false;}}
 });
 const maybeRefresh=()=>{
  if(location.hash==='#options'&&!document.body.classList.contains('auth-gate')
      &&Date.now()-lastRefresh>10000)void refresh();
 };
 window.addEventListener('hashchange',()=>{
  if(location.hash!=='#options')created.replaceChildren();
  maybeRefresh();
 });
 if(location.hash==='#options')maybeRefresh();
 return {refresh,clear};
}
