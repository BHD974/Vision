import {currentLocale} from './i18n.js';

const endpoint='/api/settings/gateway/agents';
const nvidiaOrigin='https://integrate.api.nvidia.com/';
const topics=['av1Compatibility','mediaMetadata'];
const maxModels=4;
const t=(fr,en,es,it,de)=>({fr,en,es,it,de}[currentLocale().split('-')[0]]||en);
const topicLabel=topic=>topic==='av1Compatibility'?'AV1':
 t('Métadonnées publiques','Public metadata','Metadatos públicos','Metadati pubblici','Öffentliche Metadaten');

function element(tag,text){
 const node=document.createElement(tag);
 if(text!==undefined)node.textContent=text;
 return node;
}
function button(name,text,action){
 const node=element('button',text);
 node.type='button';node.name=name;node.addEventListener('click',action);
 return node;
}
function field(parent,title,tag,properties){
 const label=element('label',title);
 const input=element(tag);Object.assign(input,properties);label.append(input);parent.append(label);
 return input;
}
function option(select,value,text){
 const node=element('option',text);node.value=value;select.append(node);
}
const post=body=>({method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify(body)});

export function mountAgents(anchor,request,allowed){
 if(!anchor?.after)return ()=>{};
 const panel=element('section');panel.className='vision-form';
 const notice=element('p');notice.setAttribute('role','status');
 const body=element('div');
 const load=button('loadAgents',t('Modèles IA','AI models','Modelos IA','Modelli IA','KI-Modelle'),()=>reload());
 panel.append(load,notice,body);anchor.after(panel);
 const active=()=>allowed()&&location.hash==='#jarvis'&&!document.body.classList.contains('auth-gate');
 let generation=0,busy=false,rows=[],saved=[],dirty=false,revision=null;
 function wipe(){for(const row of rows)row.key.value='';}
 function clear(){
  generation++;wipe();rows=[];saved=[];dirty=false;busy=false;revision=null;
  load.disabled=false;body.replaceChildren();notice.textContent='';
 }
 function disable(value){
  busy=value;load.disabled=value;
  for(const tag of ['button','input','select'])
   for(const node of body.querySelectorAll(tag))node.disabled=value;
 }
 async function perform(path,options,onSuccess){
  if(busy||!active())return;
  const epoch=generation;disable(true);notice.textContent='';
  try{
   const data=await request(path,options);
   if(epoch===generation&&active())onSuccess(data);
  }catch{
   if(epoch===generation&&active())notice.textContent=t(
    'Requête refusée ou indisponible. Relire avant une nouvelle demande. Aucun nouvel appel automatique.',
    'Request refused or unavailable. Reload before a new request. No automatic retry.',
    'Solicitud rechazada o no disponible. Recarga antes de otra solicitud. Sin reintento automático.',
    'Richiesta rifiutata o non disponibile. Ricaricare prima di una nuova richiesta. Nessun nuovo tentativo automatico.',
    'Anfrage abgelehnt oder nicht verfügbar. Vor einer neuen Anfrage neu laden. Keine automatische Wiederholung.');
  }finally{if(epoch===generation){wipe();disable(false);}}
 }
 function reload(){
  if(!active()||busy)return;
  if(dirty&&!confirm(t('Abandonner les modifications ?','Discard changes?','¿Descartar cambios?','Annullare le modifiche?','Änderungen verwerfen?')))return;
  clear();return perform(endpoint,undefined,render);
 }
 function addRow(parent,entry={}){
  const group=element('fieldset');
  group.append(element('legend',t('Modèle','Model','Modelo','Modello','Modell')));
  const id=field(group,'ID','input',{value:entry.id||'',maxLength:32,autocomplete:'off'});
  const adapter=field(group,t('Fournisseur','Provider','Proveedor','Fornitore','Anbieter'),'select',{});
  option(adapter,'nvidia','NVIDIA NIM');option(adapter,'ollama','Ollama');
  adapter.value=entry.adapter||'nvidia';
  const origin=field(group,'URL','input',{value:entry.origin||nvidiaOrigin,maxLength:2048,autocomplete:'off'});
  const model=field(group,t('Modèle','Model','Modelo','Modello','Modell'),'input',{value:entry.model||'',maxLength:128,autocomplete:'off'});
  const key=field(group,t('Clé API (vide = conserver si modèle identique)','API key (blank = keep if model unchanged)','Clave API (vacía = conservar si no cambia el modelo)','Chiave API (vuota = conserva se il modello non cambia)','API-Schlüssel (leer = bei gleichem Modell behalten)'),
   'input',{type:'password',maxLength:512,autocomplete:'new-password',value:''});
  const checks=topics.map(topic=>[topic,field(group,topicLabel(topic),'input',{type:'checkbox',checked:entry.advisoryTopics?.includes(topic)===true})]);
  const delegated=field(group,t('Autoriser la délégation','Allow delegation','Permitir delegación','Consenti delega','Delegation erlauben'),
   'input',{type:'checkbox',checked:entry.delegatedAdvisory===true});
  const row={key,read:()=>{
   const result={id:id.value.trim(),adapter:adapter.value,origin:adapter.value==='nvidia'?nvidiaOrigin:origin.value.trim(),
    model:model.value.trim(),advisoryTopics:checks.filter(([,node])=>node.checked).map(([topic])=>topic),
    delegatedAdvisory:delegated.checked};
   if(result.adapter==='nvidia'&&key.value)result.apiKey=key.value;
   return result;
  }};
  adapter.addEventListener('change',()=>{
   origin.value=adapter.value==='nvidia'?nvidiaOrigin:'http://ollama:11434/';
   key.value='';dirty=true;
  });
  group.addEventListener('input',()=>{dirty=true;});
  group.append(button('removeAgent',t('Retirer','Remove','Quitar','Rimuovi','Entfernen'),()=>{
   if(busy||!active())return;
   key.value='';rows=rows.filter(item=>item!==row);group.remove();dirty=true;
  }));
  rows.push(row);parent.append(group);
 }
 function render(data){
  if(!Array.isArray(data.models)||data.models.length>maxModels||data.models.some(model=>!model||typeof model.id!=='string')||
     typeof data.revision!=='string'||!/^[a-f0-9]{64}$/.test(data.revision))throw Error('invalid registry');
  wipe();body.replaceChildren();rows=[];saved=data.models;dirty=false;revision=data.revision;
  body.append(element('p',t(
   'Sujets publics uniquement. Aucune donnée personnelle ou confidentielle. Une clé vide conserve la clé existante uniquement pour le modèle identique.',
   'Public topics only. No personal or confidential data. A blank key retains the existing key only for the identical model.',
   'Solo temas públicos. Sin datos personales ni confidenciales. Una clave vacía conserva la existente solo para el modelo idéntico.',
   'Solo argomenti pubblici. Nessun dato personale o riservato. Una chiave vuota conserva quella esistente solo per il modello identico.',
   'Nur öffentliche Themen. Keine persönlichen oder vertraulichen Daten. Ein leerer Schlüssel behält den vorhandenen nur beim identischen Modell.')));
  const config=element('div');body.append(config);
  for(const model of saved)addRow(config,model);
  body.append(button('addAgent',t('Ajouter un modèle','Add model','Añadir modelo','Aggiungi modello','Modell hinzufügen'),()=>{
   if(!busy&&active()&&rows.length<maxModels){addRow(config);dirty=true;}
  }));
  body.append(button('saveAgents',t('Enregistrer les modèles','Save models','Guardar modelos','Salva modelli','Modelle speichern'),()=>{
   if(busy||!active())return;
   const models=rows.map(row=>row.read());
   if(models.some(model=>!model.id||!model.model||!model.origin||
      (model.adapter==='nvidia'&&!model.apiKey&&!saved.some(old=>old.credentialConfigured&&old.id===model.id&&
       old.adapter===model.adapter&&old.origin===model.origin&&old.model===model.model))||
      (model.delegatedAdvisory&&!model.advisoryTopics.length))){
    notice.textContent=t('Champs incomplets ou délégation sans sujet.','Missing fields or delegation without topic.',
     'Campos incompletos o delegación sin tema.','Campi mancanti o delega senza argomento.','Fehlende Felder oder Delegation ohne Thema.');
    return;
   }
   if(!confirm(t('Remplacer la configuration des modèles ?','Replace model configuration?','¿Reemplazar configuración?','Sostituire la configurazione?','Modellkonfiguration ersetzen?')))return;
   return perform(endpoint,post({revision,models}),render);
  }));
  if(!saved.length)return;
  const first=field(body,t('Premier modèle','First model','Primer modelo','Primo modello','Erstes Modell'),'select',{});
  const second=field(body,t('Second modèle (facultatif)','Second model (optional)','Segundo modelo (opcional)','Secondo modello (facoltativo)','Zweites Modell (optional)'),'select',{});
  option(second,'',t('Aucun','None','Ninguno','Nessuno','Keines'));
  for(const model of saved){option(first,model.id,model.id);option(second,model.id,model.id);}
  first.value=saved[0].id;second.value='';
  const topic=field(body,t('Sujet public','Public topic','Tema público','Argomento pubblico','Öffentliches Thema'),'select',{});
  for(const value of topics)option(topic,value,topicLabel(value));
  topic.value=topics[0];
  const output=element('div');
  function run(advisory){
   if(busy||dirty||!active()||!first.value||first.value===second.value)return;
   const ids=[first.value,...(second.value?[second.value]:[])];
   if(advisory&&!ids.every(id=>saved.find(model=>model.id===id)?.advisoryTopics?.includes(topic.value)))return;
   if(!confirm(t('Envoyer uniquement la demande publique prédéfinie ?','Send only the predefined public request?',
     '¿Enviar solo la solicitud pública predefinida?','Inviare solo la richiesta pubblica predefinita?','Nur die vordefinierte öffentliche Anfrage senden?')))return;
   const payload={confirm:true,revision,...(ids.length===2?{modelIds:ids}:{modelId:ids[0]})};
   if(advisory){
    payload.topic=topic.value;
    payload.requestId=Array.from(crypto.getRandomValues(new Uint8Array(16)),b=>b.toString(16).padStart(2,'0')).join('');
   }
   output.replaceChildren();
   return perform(endpoint+(advisory?'/advisory':'/probe'),post(payload),data=>{
    const results=Array.isArray(data.results)?data.results:[data];
    if(results.length!==ids.length||results.some((result,index)=>result.modelId!==ids[index]))throw Error('unexpected advice');
    for(const result of results){
     output.append(element('h4',result.modelId));
     if(result.syntheticProbeVerified===true)output.append(element('p',t('Sonde réussie','Probe passed','Sonda correcta','Sonda riuscita','Sonde erfolgreich')));
     else if(result.advisoryOnly===true&&result.verifiedFacts===false&&result.executionAllowed===false&&typeof result.advice==='string')
      output.append(element('p',t('Conseil non vérifié : ','Unverified advice: ','Consejo no verificado: ','Consiglio non verificato: ','Ungeprüfter Rat: ')+result.advice));
     else output.append(element('p',t('Indisponible','Unavailable','No disponible','Non disponibile','Nicht verfügbar')));
    }
   });
  }
  body.append(button('probeAgents',t('Tester','Probe','Probar','Testa','Testen'),()=>run(false)));
  body.append(button('adviseAgents',t('Conseil public','Public advice','Consejo público','Consiglio pubblico','Öffentliche Beratung'),()=>run(true)),output);
 }
 return clear;
}
