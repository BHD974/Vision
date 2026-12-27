import {currentLocale} from './i18n.js';

const endpoint='/api/settings/home-assistant';
const t=(fr,en,es,it,de)=>({fr,en,es,it,de}[currentLocale().split('-')[0]]||en);
const lightId=id=>typeof id==='string'&&id.length<=128&&/^light\.[a-z0-9_]+$/.test(id);
const validLights=ids=>Array.isArray(ids)&&ids.length<=32&&ids.every(lightId)&&new Set(ids).size===ids.length;
const post=body=>({method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify(body)});
function node(tag,text){const el=document.createElement(tag);if(text!==undefined)el.textContent=text;return el;}
function button(name,text,action){
 const el=node('button',text);el.type='button';el.name=name;el.addEventListener('click',action);return el;
}
function field(parent,title,props){
 const label=node('label',title),input=node('input');Object.assign(input,props);label.append(input);parent.append(label);return input;
}

export function mountHomeAssistant(anchor,request,allowed){
 if(!anchor?.after)return ()=>{};
 const panel=node('section');panel.className='vision-form';
 const notice=node('p');notice.setAttribute('role','status');
 const body=node('div');
 const open=button('loadHomeAssistant','Home Assistant',()=>load());
 panel.append(open,notice,body);anchor.after(panel);
 const active=()=>allowed()&&location.hash==='#jarvis'&&!document.body.classList.contains('auth-gate');
 let generation=0,busy=false,dirty=false,permissionsDirty=false,revision=null,secret=null,pending=null;
 const wipe=()=>{if(secret)secret.value='';};
 function clear(){
  generation++;pending=null;wipe();secret=null;revision=null;busy=false;dirty=false;permissionsDirty=false;
  open.disabled=false;body.replaceChildren();notice.textContent='';
 }
 function disable(value){
  busy=value;open.disabled=value;
  for(const tag of ['button','input'])for(const el of body.querySelectorAll(tag))el.disabled=value;
 }
 async function perform(path,options,render,execution=false){
  if(busy||!active())return;
  const epoch=generation;disable(true);notice.textContent='';
  try{
   const data=await request(path,options);
   if(epoch===generation&&active())render(data);
  }catch{
   if(epoch===generation&&active()){
    pending=null;wipe();body.replaceChildren();secret=null;revision=null;dirty=false;permissionsDirty=false;
    notice.textContent=execution?t('Résultat inconnu. Vérifie l’équipement avant toute nouvelle commande.',
     'Outcome unknown. Check the device before any new command.','Resultado desconocido. Comprueba el dispositivo antes de otra orden.',
     'Esito sconosciuto. Verifica il dispositivo prima di un nuovo comando.','Ergebnis unbekannt. Gerät vor einem neuen Befehl prüfen.'):
     t('Requête refusée ou indisponible. Recharge la configuration.',
     'Request refused or unavailable. Reload configuration.','Solicitud rechazada o no disponible. Recarga la configuración.',
     'Richiesta rifiutata o non disponibile. Ricarica la configurazione.','Anfrage abgelehnt oder nicht verfügbar. Konfiguration neu laden.');
   }
  }finally{if(epoch===generation){wipe();disable(false);}}
 }
 function load(){
  if(!active()||busy)return;
  if((dirty||permissionsDirty)&&!confirm(t('Abandonner les modifications ?','Discard changes?','¿Descartar cambios?','Annullare le modifiche?','Änderungen verwerfen?')))return;
  clear();return perform(endpoint,undefined,render);
 }
 function render(data){
  if(typeof data?.configured!=='boolean'||typeof data.revision!=='string'||!/^[a-f0-9]{32}$/.test(data.revision))throw Error('invalid settings');
  const lights=data.allowedLights;
  if(!validLights(lights)||typeof data.commandsEnabled!=='boolean')throw Error('invalid light permissions');
  pending=null;wipe();body.replaceChildren();revision=data.revision;dirty=false;
  const epoch=generation,reviewed=data.revision,enabled=data.commandsEnabled;
  const current=()=>epoch===generation&&active()&&revision===reviewed;
  const ready=()=>current()&&!busy&&!dirty&&!permissionsDirty;
  body.append(node('p',t('Données privées. Aucun envoi aux IA externes.',
   'Private data. Never sent to external AI.','Datos privados. Sin envío a IA externas.',
   'Dati privati. Nessun invio a IA esterne.','Private Daten. Keine Weitergabe an externe KI.')));
  body.append(node('p',data.configured?t('Configuré','Configured','Configurado','Configurato','Konfiguriert'):
   t('Désactivé','Disabled','Desactivado','Disattivato','Deaktiviert')));
  const url=field(body,'URL',{type:'text',value:data.url||'',maxLength:2048,autocomplete:'off'});
  secret=field(body,t('Jeton d’accès','Access token','Token de acceso','Token di accesso','Zugriffstoken'),
   {type:'password',value:'',maxLength:4096,autocomplete:'new-password'});
  const output=node('div'),previewOutput=node('div');
  const invalidate=()=>{pending=null;previewOutput.replaceChildren();};
  for(const el of [url,secret])el.addEventListener('input',()=>{dirty=true;output.replaceChildren();invalidate();});
  body.append(button('saveHomeAssistant',t('Vérifier et enregistrer','Verify and save','Verificar y guardar','Verifica e salva','Prüfen und speichern'),()=>{
   if(busy||!current()||!url.value.trim()||!secret.value)return;
   if(!confirm(t('Remplacer la connexion ?','Replace connection?','¿Reemplazar conexión?','Sostituire la connessione?','Verbindung ersetzen?')))return;
   invalidate();return perform(endpoint,post({confirm:true,revision,change:{action:'replace',url:url.value.trim(),token:secret.value}}),render);
  }));
  if(!data.configured)return;
  body.append(button('disableHomeAssistant',t('Désactiver','Disable','Desactivar','Disattiva','Deaktivieren'),()=>{
   if(busy||!current())return;
   if(!confirm(t('Supprimer la connexion enregistrée ?','Remove stored connection?','¿Eliminar la conexión guardada?',
    'Rimuovere la connessione salvata?','Gespeicherte Verbindung entfernen?')))return;
   invalidate();return perform(endpoint,post({confirm:true,revision,change:{action:'disable'}}),render);
  }));
  const permissions=node('fieldset');
  permissions.append(node('legend',t('Éclairages autorisés','Allowed lights','Luces autorizadas','Luci autorizzate','Erlaubte Leuchten')));
  permissions.append(node('p',enabled?t('Commandes activées : confirmation individuelle obligatoire.',
   'Commands enabled: individual confirmation required.','Comandos activados: confirmación individual obligatoria.',
   'Comandi attivi: conferma individuale obbligatoria.','Befehle aktiv: Einzelbestätigung erforderlich.'):
   t('Aperçu uniquement : commandes désactivées. Activation à renouveler après redémarrage.','Preview only: commands disabled. Enable again after restart.',
   'Solo vista previa: comandos desactivados. Reactivar tras reiniciar.','Solo anteprima: comandi disattivati. Riattivare dopo il riavvio.','Nur Vorschau: Befehle deaktiviert. Nach Neustart erneut aktivieren.')));
  if(lights.length||enabled)permissions.append(button('toggleHomeExecution',enabled?
   t('Désactiver les commandes','Disable commands','Desactivar comandos','Disattiva comandi','Befehle deaktivieren'):
   t('Activer les commandes','Enable commands','Activar comandos','Attiva comandi','Befehle aktivieren'),()=>{
    if(!current()||busy||(!enabled&&(dirty||permissionsDirty)))return;
    const message=enabled?t('Désactiver toutes les commandes ?','Disable all commands?','¿Desactivar todos los comandos?',
     'Disattivare tutti i comandi?','Alle Befehle deaktivieren?'):
     t('Autoriser les commandes sur ces éclairages ? Un groupe ou une automatisation Home Assistant peut avoir des effets indirects.',
      'Enable commands for these lights? Home Assistant groups or automations may have indirect effects.',
      '¿Activar comandos para estas luces? Los grupos o automatizaciones pueden tener efectos indirectos.',
      'Attivare i comandi per queste luci? Gruppi o automazioni possono avere effetti indiretti.',
      'Befehle für diese Leuchten aktivieren? Gruppen oder Automatisierungen können indirekte Folgen haben.');
    if(!confirm(message+'\n'+lights.join(', ')))return;
    invalidate();return perform(endpoint,post({confirm:true,revision,change:{action:'execution',enabled:!enabled}}),render);
   }));
  const ids=field(permissions,t('Identifiants exacts, séparés par des virgules','Exact entity IDs, separated by commas',
   'Identificadores exactos separados por comas','Identificatori esatti separati da virgole','Exakte Entitäts-IDs, durch Kommas getrennt'),
   {type:'text',name:'homeLightIds',value:lights.join(', '),maxLength:4160,autocomplete:'off'});
  permissionsDirty=false;
  ids.addEventListener('input',()=>{permissionsDirty=true;invalidate();});
  const saveLights=entityIds=>{
   if(busy||dirty||!current())return;
   if(!validLights(entityIds)){
    notice.textContent=t('Liste invalide (32 éclairages maximum).','Invalid list (32 lights maximum).',
     'Lista no válida (máximo 32 luces).','Elenco non valido (massimo 32 luci).','Ungültige Liste (maximal 32 Leuchten).');
    return;
   }
   const message=t('Remplacer les autorisations par cette liste ?','Replace permissions with this list?',
    '¿Reemplazar los permisos por esta lista?','Sostituire le autorizzazioni con questo elenco?','Berechtigungen durch diese Liste ersetzen?');
   if(!confirm(message+'\n'+(entityIds.join(', ')||'∅')))return;
   invalidate();return perform(endpoint,post({confirm:true,revision,change:{action:'allowLights',entityIds}}),render);
  };
  permissions.append(button('saveHomeLights',t('Enregistrer les autorisations','Save permissions','Guardar permisos',
   'Salva autorizzazioni','Berechtigungen speichern'),()=>saveLights(ids.value.trim()?ids.value.split(',').map(id=>id.trim()):[])));
  permissions.append(button('revokeHomeLights',t('Révoquer toutes les autorisations','Revoke all permissions','Revocar todos los permisos',
   'Revoca tutte le autorizzazioni','Alle Berechtigungen widerrufen'),()=>saveLights([])));
  function preview(entityId,action){
   if(!ready()||!lights.includes(entityId))return;
   const desired=action==='turnOn'?'on':'off',service=action==='turnOn'?'turn_on':'turn_off';
   invalidate();
   return perform(endpoint+'/commands/preview',post({confirm:true,revision,entityId,action}),result=>{
    if(result?.private!==true||result.previewOnly!==true||result.dispatched!==false||result.executionAllowed!==false||
       result.entityId!==entityId||result.revision!==revision||result.domain!=='light'||result.service!==service||
       result.desiredState!==desired||!['on','off'].includes(result.currentState)||
       result.alreadySatisfied!==(result.currentState===desired))throw Error('invalid preview');
    previewOutput.append(node('p',entityId+' : '+result.currentState+' → '+result.desiredState));
    previewOutput.append(node('p',t('Aucune commande envoyée.','No command sent.','No se ha enviado ningún comando.',
     'Nessun comando inviato.','Kein Befehl gesendet.')));
   });
  }
  function prepare(entityId,action){
   if(!enabled||!ready()||!lights.includes(entityId))return;
   const desired=action==='turnOn'?'on':'off';
   invalidate();
   const started=Date.now();
   return perform(endpoint+'/commands/prepare',post({confirm:true,revision,entityId,action}),result=>{
    if(result?.private!==true||result.dispatched!==false)throw Error('invalid preparation');
    if(result.alreadySatisfied===true&&!('ticket' in result)){
     previewOutput.append(node('p',t('État souhaité déjà atteint. Rien envoyé.','Desired state already reached. Nothing sent.',
      'Estado deseado ya alcanzado. Nada enviado.','Stato desiderato già raggiunto. Nulla inviato.','Zielzustand bereits erreicht. Nichts gesendet.')));
     return;
    }
    if(result.alreadySatisfied!==false||result.confirmationRequired!==true||result.entityId!==entityId||
       result.revision!==revision||result.desiredState!==desired||!['on','off'].includes(result.currentState)||
       result.currentState===desired||result.expiresInSeconds!==60||
       typeof result.ticket!=='string'||!/^[a-f0-9]{32}$/.test(result.ticket))throw Error('invalid ticket');
    const ticket={id:result.ticket,expires:started+60000};pending=ticket;
    previewOutput.append(node('p',entityId+' : '+result.currentState+' → '+desired));
    previewOutput.append(node('p',t('Action réelle, confirmation valable 60 secondes maximum.',
     'Real action, confirmation valid for at most 60 seconds.','Acción real, confirmación válida hasta 60 segundos.',
     'Azione reale, conferma valida al massimo 60 secondi.','Reale Aktion, Bestätigung höchstens 60 Sekunden gültig.')));
    previewOutput.append(button('confirmHomeExecution',t('Confirmer l’exécution','Confirm execution','Confirmar ejecución',
     'Conferma esecuzione','Ausführung bestätigen'),()=>{
      if(!ready()||pending!==ticket)return;
      if(Date.now()>=ticket.expires){invalidate();notice.textContent=t('Confirmation expirée.','Confirmation expired.',
       'Confirmación caducada.','Conferma scaduta.','Bestätigung abgelaufen.');return;}
      const message=t('Envoyer cette commande réelle ?','Send this real command?','¿Enviar este comando real?',
       'Inviare questo comando reale?','Diesen realen Befehl senden?');
      if(!confirm(message+'\n'+entityId+' : '+result.currentState+' → '+desired)){invalidate();return;}
      if(!ready()||pending!==ticket||Date.now()>=ticket.expires){invalidate();return;}
      invalidate();
      return perform(endpoint+'/commands/execute',post({confirm:true,ticket:ticket.id}),outcome=>{
       if(outcome?.private!==true||outcome.dispatchAttempted!==true||outcome.physicalStateVerified!==false||
          outcome.retryAllowed!==false||!['accepted','uncertain'].includes(outcome.outcome))throw Error('invalid outcome');
       previewOutput.append(node('p',outcome.outcome==='accepted'?
        t('Commande acceptée par Home Assistant. État physique non vérifié.',
         'Command accepted by Home Assistant. Physical state not verified.','Comando aceptado. Estado físico no verificado.',
         'Comando accettato. Stato fisico non verificato.','Befehl angenommen. Physischer Zustand nicht geprüft.'):
        t('Résultat incertain. Vérifie l’équipement ; aucune relance automatique.',
         'Uncertain outcome. Check the device; no automatic retry.','Resultado incierto. Comprueba el dispositivo; sin reintento automático.',
         'Esito incerto. Verifica il dispositivo; nessun tentativo automatico.','Ergebnis unklar. Gerät prüfen; keine automatische Wiederholung.')));
      },true);
     }),button('cancelHomeExecution',t('Annuler','Cancel','Cancelar','Annulla','Abbrechen'),()=>{
      if(current()&&pending===ticket)invalidate();
     }));
   });
  }
  for(const id of lights){
   const row=node('div');row.append(node('p',id));
   row.append(button('previewHomeOn',t('Aperçu : allumer','Preview: turn on','Vista previa: encender',
    'Anteprima: accendi','Vorschau: einschalten'),()=>preview(id,'turnOn')),
    button('previewHomeOff',t('Aperçu : éteindre','Preview: turn off','Vista previa: apagar',
     'Anteprima: spegni','Vorschau: ausschalten'),()=>preview(id,'turnOff')));
   if(enabled)row.append(button('prepareHomeOn',t('Préparer : allumer','Prepare: turn on','Preparar: encender',
    'Prepara: accendi','Vorbereiten: einschalten'),()=>prepare(id,'turnOn')),
    button('prepareHomeOff',t('Préparer : éteindre','Prepare: turn off','Preparar: apagar',
     'Prepara: spegni','Vorbereiten: ausschalten'),()=>prepare(id,'turnOff')));
   permissions.append(row);
  }
  permissions.append(previewOutput);body.append(permissions);
  function list(offset){
   if(busy||dirty||!current())return;
   invalidate();output.replaceChildren();
   return perform(endpoint+'/entities',post({confirm:true,revision,offset}),result=>{
    if(result?.private!==true||result.readOnly!==true||!Array.isArray(result.entities)||result.entities.length>100||
       result.offset!==offset||!Number.isSafeInteger(result.total)||result.total<0||result.total>4096||
       !Number.isSafeInteger(result.omitted)||result.omitted<0)throw Error('invalid catalogue');
    output.append(node('p',t('Entités visibles','Visible entities','Entidades visibles','Entità visibili','Sichtbare Entitäten')+
     ': '+result.total+' · '+t('Exclues','Excluded','Excluidas','Escluse','Ausgeschlossen')+': '+result.omitted));
    output.append(node('p',t('États actualisés à chaque page.','Fresh states on every page.','Estados actualizados en cada página.',
     'Stati aggiornati a ogni pagina.','Aktuelle Zustände auf jeder Seite.')));
    for(const entry of result.entities){
     if(typeof entry?.entityId!=='string'||entry.entityId.length>128)throw Error('invalid entity');
     const state=entry.stateSupported===true&&(typeof entry.state==='string'||typeof entry.state==='number')?
      String(entry.state)+(typeof entry.unit==='string'?' '+entry.unit:''):
      t('État non pris en charge','Unsupported state','Estado no admitido','Stato non supportato','Nicht unterstützter Zustand');
     output.append(node('p',entry.entityId+' — '+state));
     if(lightId(entry.entityId)&&['on','off'].includes(entry.state)&&entry.stateSupported===true){
      output.append(button('selectHomeLight',t('Ajouter à la liste à enregistrer','Add to list to save',
       'Añadir a la lista para guardar','Aggiungi alla lista da salvare','Zur zu speichernden Liste hinzufügen'),()=>{
       if(busy||dirty||!current())return;
       const next=ids.value.trim()?ids.value.split(',').map(id=>id.trim()):[];
       if(next.includes(entry.entityId)||!validLights([...next,entry.entityId]))return;
       ids.value=[...next,entry.entityId].join(', ');permissionsDirty=true;invalidate();
      }));
     }
    }
    if(offset>0)output.append(button('previousHomeEntities',t('Précédent','Previous','Anterior','Precedente','Zurück'),()=>list(Math.max(0,offset-100))));
    if(Number.isSafeInteger(result.nextOffset)&&result.nextOffset>offset&&result.nextOffset<result.total)
     output.append(button('nextHomeEntities',t('Suivant','Next','Siguiente','Avanti','Weiter'),()=>list(result.nextOffset)));
   });
  }
  body.append(button('readHomeEntities',t('Consulter les entités','Read entities','Consultar entidades','Leggi entità','Entitäten lesen'),()=>list(0)),output);
 }
 return clear;
}
