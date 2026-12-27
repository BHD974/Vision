import {currentLocale} from './i18n.js';

const endpoint='/api/settings/gateway/memory';

function t(fr,en,es,it,de){
 return {fr,en,es,it,de}[currentLocale().split('-')[0]]||en;
}

export function memoryLabel(){
 return t('Lire la mémoire partagée','Read shared memory','Leer memoria compartida','Leggere la memoria condivisa','Gemeinsames Gedächtnis lesen');
}

function button(name,label,action){
 const el=document.createElement('button');
 el.type='button';
 el.name=name;
 el.textContent=label;
 el.addEventListener('click',action);
 return el;
}

function choice(parent,title,options,value){
 const label=document.createElement('label');
 label.textContent=title;
 const input=document.createElement('select');
 for(const [key,text] of options){
  const option=document.createElement('option');
  option.textContent=text;
  option.value=key;
  input.append(option);
 }
 input.value=value||'';
 label.append(input);
 parent.append(label);
 return input;
}

function fields(body,entry){
 const none=['',t('Non défini','Unspecified','Sin definir','Non specificato','Nicht festgelegt')];
 const language=choice(body,t('Langue audio','Audio language','Idioma del audio','Lingua audio','Audiosprache'),
  [none,['fr','Français'],['en','English'],['es','Español'],['it','Italiano'],['de','Deutsch']],entry?.audioLanguage);
 const seasons=choice(body,t('Décision sur les saisons','Season decision','Decisión sobre temporadas','Decisione sulle stagioni','Staffelentscheidung'),
  [none,['completeOnly',t('Saisons complètes','Full seasons','Temporadas completas','Stagioni complete','Vollständige Staffeln')],
   ['allowPartial',t('Saisons partielles acceptées','Partial seasons allowed','Aceptar temporadas parciales','Accetta stagioni parziali','Teilweise erlaubt')]],entry?.seasonPolicy);
 const genres=[
  ['crime',t('Policier','Crime','Crimen','Crimine','Krimi')],
  ['documentary',t('Documentaire','Documentary','Documental','Documentario','Dokumentarfilm')],
  ['drama',t('Drame','Drama','Drama','Drammatico','Drama')],
  ['comedy',t('Comédie','Comedy','Comedia','Commedia','Komödie')],
  ['horror',t('Horreur','Horror','Terror','Orrore','Horror')],
  ['adventure',t('Aventure','Adventure','Aventura','Avventura','Abenteuer')],
  ['fantasy',t('Fantastique','Fantasy','Fantasía','Fantasy','Fantasy')],
  ['isekai','Isekai'],
  ['ecchi','Ecchi'],
  ['vrmmo','VRMMO'],
  ['scienceFiction',t('Science-fiction','Science fiction','Ciencia ficción','Fantascienza','Science-Fiction')]
 ];
 const values=genres.map(([key,title])=>{
  const selected=entry?.preferredGenres?.includes(key)?'prefer':entry?.avoidedGenres?.includes(key)?'avoid':'';
  return [key,choice(body,title,[none,['prefer',t('Privilégier','Prefer','Preferir','Preferire','Bevorzugen')],
   ['avoid',t('Éviter','Avoid','Evitar','Evitare','Meiden')]],selected)];
 });
 const list=mode=>values.filter(([,input])=>input.value===mode).map(([key])=>key);
 return ()=>({audioLanguage:language.value||null,seasonPolicy:seasons.value||null,preferredGenres:list('prefer'),avoidedGenres:list('avoid')});
}

export function mountMemory(form,request,allowed){
 if(!form?.after)return ()=>{};
 const panel=document.createElement('section');
 panel.className='vision-form';
 const note=document.createElement('p');
 note.setAttribute('role','status');
 const body=document.createElement('div');
 const open=button('readMemory',t('Mémoire','Memory','Memoria','Memoria','Gedächtnis'),()=>load());
 panel.append(open,note,body);
 form.after(panel);
 const active=()=>allowed()&&location.hash==='#jarvis'&&!document.body.classList.contains('auth-gate');
 let generation=0;
 function clear(){
  generation++;
  body.replaceChildren();
  note.textContent='';
  open.disabled=false;
 }
 function render(data){
  body.replaceChildren();
  note.textContent=t('Déclaré par l’administrateur. Partage avec les clés autorisées. Aucune action autorisée.',
   'Administrator input. Shared with authorized keys. Grants no actions.',
   'Datos del administrador. Solo claves autorizadas. No permite acciones.',
   'Dati amministratore. Solo chiavi autorizzate. Nessuna azione consentita.',
   'Angaben der Administration. Nur für berechtigte Schlüssel. Keine Aktionsfreigabe.');
  if(data.profileChanged){
   note.textContent+=' '+t('Autre profil. Enregistrer remplacera sa mémoire.','Different profile. Saving replaces its memory.',
    'Otro perfil. Guardar sustituye su memoria.','Altro profilo. Il salvataggio sostituisce la memoria.','Anderes Profil. Speichern ersetzt dessen Gedächtnis.');
  }else if(data.updatedAt){
   note.textContent+=' '+new Date(data.updatedAt*1000).toLocaleString(currentLocale());
  }
  const evidence=document.createElement('p');
  evidence.textContent=t('Un statut vu/non vu de Plex ne crée ni lecture, ni préférence mémorisée.',
   'A Plex watched/unwatched flag creates neither a play event nor a stored preference.',
   'Un estado visto/no visto de Plex no crea una reproducción ni una preferencia guardada.',
   'Uno stato visto/non visto di Plex non crea una riproduzione né una preferenza salvata.',
   'Ein Plex-Gesehen-Status erzeugt weder ein Wiedergabeereignis noch eine gespeicherte Vorliebe.');
  body.append(evidence);
  const read=fields(body,data.entry);
  const apply=entry=>{
   if(!active()||open.disabled)return;
   if((entry===null||data.profileChanged)&&!confirm(t('Effacer la mémoire précédente ?','Clear previous memory?',
    '¿Borrar la memoria anterior?','Cancellare la memoria precedente?','Vorheriges Gedächtnis löschen?')))return;
   return load({method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({revision:data.revision,profileRevision:data.profileRevision,entry})});
  };
  body.append(button('saveMemory',t('Enregistrer','Save','Guardar','Salva','Speichern'),()=>apply(read())));
  if(data.entry||data.profileChanged)body.append(button('eraseMemory',t('Effacer','Erase','Borrar','Cancella','Löschen'),()=>apply(null)));
 }
 async function load(options){
  if(open.disabled||!active())return;
  clear();
  const ticket=generation;
  open.disabled=true;
  try{
   const data=await request(endpoint,options);
   if(ticket===generation&&active())render(data);
  }catch{
   if(ticket===generation&&active())note.textContent=t('Mémoire indisponible ou modifiée. Relire avant de réessayer.',
    'Memory unavailable or changed. Reload before retrying.','Memoria no disponible o modificada. Volver a leer.',
    'Memoria non disponibile o modificata. Ricaricare.','Gedächtnis nicht verfügbar oder geändert. Neu laden.');
  }finally{if(ticket===generation)open.disabled=false;}
 }
 return clear;
}
