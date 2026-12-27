import {currentLocale} from './i18n.js';
import {historyRow} from './dom.js';

const sources=new Map([['plex','Plex'],['quven','Quven'],['jellyfin','Jellyfin']]);

function timestamp(item,unknown){
 const stamp=item.endedUtc??item.viewedAt;
 const millis=Number.isSafeInteger(stamp)&&stamp>=0?stamp*1000:
  typeof stamp==='string'&&/(Z|\+00:00)$/.test(stamp)?Date.parse(stamp):NaN;
 const date=new Date(millis);
 return Number.isFinite(date.getTime())?date.toLocaleString(currentLocale()):unknown;
}

export function mountTimeline(form,request,allowed){
 if(!form?.after)return ()=>{};
 const lang=currentLocale().split('-')[0];
 const t=(fr,en,es,it,de)=>({fr,en,es,it,de}[lang]||en);
 const unknown=t('Inconnu','Unknown','Desconocido','Sconosciuto','Unbekannt');
 const unavailable=t('Indisponible','Unavailable','No disponible','Non disponibile','Nicht verfügbar');
 const warning=t('Historique partiel. Doublons possibles. Jellyfin fournit des instantanés.',
  'Partial history. Observations may overlap. Jellyfin provides snapshots.',
  'Historial parcial. Puede haber duplicados. Jellyfin ofrece instantáneas.',
  'Cronologia parziale. Possibili duplicati. Jellyfin fornisce istantanee.',
  'Unvollständiger Verlauf. Duplikate möglich. Jellyfin liefert Momentaufnahmen.');
 const panel=document.createElement('section');
 panel.className='vision-form';
 const status=document.createElement('p');
 status.setAttribute('role','status');
 const summary=document.createElement('div');
 const rows=document.createElement('div');
 const nav=document.createElement('div');
 let revision=0,busy=false;
 const active=()=>allowed()&&location.hash==='#jarvis'&&!document.body.classList.contains('auth-gate');
 function button(label,page){
  const node=document.createElement('button');
  node.type='button';
  node.textContent=label;
  node.addEventListener('click',()=>show(page));
  return node;
 }
 const open=button(t('Chronologie','Timeline','Cronología','Cronologia','Zeitverlauf'),0);
 function dateField(label){
  const field=document.createElement('label');
  field.textContent=label+' (UTC)';
  const input=document.createElement('input');
  input.type='date';
  input.addEventListener('input',()=>clear(false));
  field.append(input);
  panel.append(field);
  return input;
 }
 const after=dateField(t('Du','From','Desde','Dal','Von'));
 const before=dateField(t('Au','To','Hasta','Al','Bis'));
 panel.append(open,status,summary,rows,nav);
 form.after(panel);
 function clear(reset=true){
  if(reset){after.value='';before.value='';}
  summary.replaceChildren();
  revision++;
  busy=false;
  open.disabled=false;
  status.textContent='';
  rows.replaceChildren();
  nav.replaceChildren();
 }
 function observation(item){
  const title=[item.seriesTitle,item.title].filter(v=>typeof v==='string'&&v.trim()).join(' · ')||unknown;
  const completion=item.completion==='completed'?t('Terminé','Completed','Terminado','Completato','Abgeschlossen'):
   item.completion==='notMarkedComplete'?t('Non marqué terminé','Not marked complete','Sin marcar como terminado','Non segnato come finito','Nicht als beendet markiert'):
   t('Fin inconnue','Completion unknown','Final desconocido','Fine ignota','Abschluss unbekannt');
  return historyRow(title,completion,null,[sources.get(item.source)||unknown,timestamp(item,unknown)].join(' · '));
 }
 function statistics(stats){
  if(!stats?.totals)return;
  const totals=stats.totals;
  const count=totals.observations;
  const heading=document.createElement('p');
  heading.textContent=[
   t('Observations','Observations','Observaciones','Osservazioni','Beobachtungen')+' '+count,
   t('Fins confirmées','Confirmed completions','Finales confirmados','Completamenti confermati','Bestätigte Abschlüsse')+' '+totals.completed,
   t('Sans marque de fin','Not marked complete','Sin marcar como terminado','Non segnato come finito','Nicht als beendet markiert')+' '+totals.notMarkedComplete,
   t('Fin inconnue','Completion unknown','Final desconocido','Fine ignota','Abschluss unbekannt')+' '+totals.unknownCompletion
  ].join(' · ');
  summary.append(heading);
  if(!count)return;
  if(stats.topGenres?.length){
   const genres=chart(t('Genres observés','Observed genres','Géneros observados','Generi osservati','Beobachtete Genres'));
   for(const entry of stats.topGenres)point(genres,entry.genre,entry.observations,count);
  }
  const activity=stats.activityUtc;
  if(!activity)return;
  const note=document.createElement('p');
  note.textContent=t('Sans date','Undated','Sin fecha','Senza data','Ohne Datum')+' · '+activity.unknownDate;
  summary.append(note);
  if(!activity.months.length)return;
  const months=chart(t('Mois observés','Observed months','Meses observados','Mesi osservati','Beobachtete Monate')+' · UTC');
  const dated=count-activity.unknownDate;
  for(const entry of activity.months){
   const names=entry.topGenres.map(g=>g.genre+' × '+g.observations);
   const completed=t('Fins confirmées','Confirmed completions','Finales confirmados','Completamenti confermati','Bestätigte Abschlüsse');
   point(months,entry.month,entry.observations,dated,[completed+' '+entry.completed,...names].join(' · '));
  }
  if(activity.earlierMonthsOmitted){
   const older=document.createElement('p');
   older.textContent=t('Mois antérieurs masqués','Earlier months omitted','Meses anteriores ocultos','Mesi precedenti nascosti','Frühere Monate ausgeblendet');
   months.append(older);
  }
  const hours=chart(t('Heure des observations','Observation time','Hora de observación','Ora di osservazione','Beobachtungszeit')+' · UTC');
  activity.hours.forEach((value,i)=>point(hours,String(i).padStart(2,'0')+':00',value,dated));
 }
 function chart(name){
  const block=document.createElement('details');
  const title=document.createElement('summary');
  title.textContent=name;
  block.append(title);
  summary.append(block);
  return block;
 }
 function point(block,name,value,total,detail){
  const label=document.createElement('label');
  label.textContent=name+' · '+value+' / '+total+' ';
  const bar=document.createElement('meter');
  bar.max=total;
  bar.value=value;
  bar.title=label.textContent;
  label.append(bar);
  const line=document.createElement('div');
  line.append(label);
  if(detail){
   const note=document.createElement('small');
   note.textContent=' '+detail;
   line.append(note);
  }
  block.append(line);
 }
 async function show(page){
  if(busy||!active())return;
  clear(false);
  const query=new URLSearchParams({page});
  if(after.value)query.set('after',after.value);
  if(before.value)query.set('before',before.value);
  if(after.value&&before.value&&after.value>before.value){
   status.textContent=t('Dates invalides','Invalid dates','Fechas no válidas','Date non valide','Ungültiger Zeitraum');
   return;
  }
  const ticket=revision;
  busy=true;
  open.disabled=true;
  status.textContent=t('Chargement…','Loading…','Cargando…','Caricamento…','Laden…');
  try{
   const data=await request('/api/settings/gateway/personal-timeline?'+query);
   if(ticket!==revision||!active())return;
   statistics(data.matchedStatistics);
   const coverage=(data.sourceCoverage||[]).map(row=>{
    const count=row.status==='indexed'&&Number.isSafeInteger(row.events)?row.events:unavailable;
    const age=row.updatedAt>0?' · '+timestamp({viewedAt:row.updatedAt},unknown):'';
    return (sources.get(row.source)||unknown)+' '+count+age;
   });
   status.textContent=[warning,...coverage].join(' · ');
   if(!data.items?.length)rows.textContent=t('Aucune observation disponible','No observations available','Sin observaciones disponibles','Nessuna osservazione disponibile','Keine Beobachtungen verfügbar');
   else rows.replaceChildren(...data.items.map(observation));
   if(page>0)nav.append(button(t('Précédent','Previous','Anterior','Precedente','Zurück'),page-1));
   if(data.nextPage===page+1)nav.append(button(t('Suivant','Next','Siguiente','Avanti','Weiter'),page+1));
  }catch{
   if(ticket===revision&&active())status.textContent=unavailable;
  }finally{
   if(ticket===revision){
    if(!active())clear();
    busy=false;
    open.disabled=false;
   }
  }
 }
 return clear;
}
