import { apiFetch } from '../api.js';
import { historyRow, renderHistory } from './dom.js';

const REASONS=new Set(['low_resolution','redundant_version','missing_audio','missing_subtitles']);
const UUID=/^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$/i;
const PAGE_SIZE=50;
const REASON_LABELS={low_resolution:'Résolution faible',redundant_version:'Versions redondantes',missing_audio:'Audio absent',missing_subtitles:'Sous-titres absents'};

export function improvementRows(page){
 if(!page||!Array.isArray(page.items))return [];
 return page.items.filter(x=>x&&typeof x.title==='string'&&typeof x.kind==='string'&&
  Array.isArray(x.findings)).map(x=>{
  const details=x.findings.filter(f=>f&&typeof f.reason==='string'&&
   Number.isSafeInteger(f.count)&&f.count>=0).map(f=>
    (Object.hasOwn(REASON_LABELS,f.reason)?REASON_LABELS[f.reason]:'Critère inconnu')+' : '+f.count+
    (typeof f.quality==='string'&&f.quality?' · '+f.quality:''));
  return {title:x.title,subtitle:x.kind+(Number.isInteger(x.year)?' · '+x.year:''),
   detail:details.join(' · ')||'Observation Quven',poster:x.posterUrl};
 });
}

export function createQuvenImprovable(isAuthenticated){
 const el=id=>document.getElementById(id);
 const library=el('quven-improvable-library'),reason=el('quven-improvable-reason'),
  language=el('quven-improvable-language'),status=el('quven-improvable-status'),
  list=el('quven-improvable-list'),more=el('quven-improvable-more'),
  button=el('quven-improvable-refresh'),prev=el('quven-improvable-prev'),
  next=el('quven-improvable-next');
 let generation=0,busy=false,items=[],expanded=false,currentPage=0,total=0;
 const valid=ticket=>isAuthenticated()&&ticket===generation;
 const read=async path=>{
  const response=await apiFetch(path,{credentials:'same-origin',cache:'no-store'});
  const data=await response.json().catch(()=>({}));
  if(!response.ok)throw Error(data.error||'Quven indisponible');
  return data;
 };
 function draw(){
  renderHistory(list,more,items,expanded,x=>historyRow(x.title,x.detail,x.poster,x.subtitle));
  if(!items.length)list.textContent='Aucun média pour ce critère et cette page.';
 }
 function setNavigation(){
  prev.disabled=busy||currentPage<=1;
  next.disabled=busy||currentPage*PAGE_SIZE>=total;
 }
 function clearQuvenImprovable(){
  generation++;busy=false;expanded=false;items=[];currentPage=0;total=0;
  library.replaceChildren(new Option('Choisir une bibliothèque…',''));
  list.replaceChildren();more.hidden=true;
  button.disabled=false;setNavigation();
  status.textContent='Sélectionne une bibliothèque Quven avant l’analyse.';
 }
 async function loadPage(page){
  if(!isAuthenticated()||busy)return;
  const id=library.value,chosen=reason.value;
  if(!UUID.test(id)||!REASONS.has(chosen)){status.textContent='Choisis une bibliothèque et un critère valides.';return;}
  if(!Number.isSafeInteger(page)||page<1||page>200)return;
  const needsLanguage=chosen==='missing_audio'||chosen==='missing_subtitles';
  if(needsLanguage&&!['fr','en'].includes(language.value)){status.textContent='Choisis la langue.';return;}
  const suffix=needsLanguage?'?language='+encodeURIComponent(language.value):'';
  const ticket=++generation;busy=true;button.disabled=true;setNavigation();
  status.textContent='Analyse des recommandations Quven…';
  try{
   const data=await read('/api/quven/improvable/'+id+'/'+chosen+'/'+page+suffix);
   if(!valid(ticket))return;
   if(!Array.isArray(data.items)||data.items.length>PAGE_SIZE||
    data.page!==page||data.pageSize!==PAGE_SIZE||
    !Number.isSafeInteger(data.totalCount)||data.totalCount<0)
    throw Error('Pagination Quven incohérente');
   items=improvementRows(data);expanded=false;currentPage=page;total=data.totalCount;
   draw();
   status.textContent=items.length+' média(s) sur cette page · '+total+
    ' recommandation(s) déclarée(s) par Quven · lecture seule'+
    (data.subtitleFilesUnread===true?' · certains sous-titres externes non lus':'');
  }catch(error){if(valid(ticket))status.textContent=error.message;}
  finally{if(valid(ticket)){busy=false;button.disabled=false;setNavigation();}}
 }
 async function start(){
  if(!isAuthenticated()||busy)return;
  if(!UUID.test(library.value)){
   const ticket=++generation;busy=true;button.disabled=true;
   status.textContent='Chargement des bibliothèques Quven…';
   try{
    const data=await read('/api/quven/libraries');
    if(!valid(ticket))return;
    if(!Array.isArray(data.items))throw Error('Bibliothèques Quven invalides');
    const seen=new Set();
    library.replaceChildren(new Option('Choisir une bibliothèque…',''));
    for(const entry of data.items){
     if(!UUID.test(entry.id)||typeof entry.name!=='string'||seen.has(entry.id))continue;
     seen.add(entry.id);library.add(new Option(entry.name+' · '+entry.kind,entry.id));
    }
    status.textContent=seen.size?'Choisis une bibliothèque puis lance l’analyse.':'Aucune bibliothèque Quven disponible.';
   }catch(error){if(valid(ticket))status.textContent=error.message;}
   finally{if(valid(ticket)){busy=false;button.disabled=false;setNavigation();}}
   return;
  }
  await loadPage(1);
 }
 button.addEventListener('click',start);
 prev.addEventListener('click',()=>void loadPage(currentPage-1));
 next.addEventListener('click',()=>void loadPage(currentPage+1));
 more.addEventListener('click',()=>{if(!isAuthenticated())return;expanded=!expanded;draw();});
 function invalidateSelection(){
  generation++;busy=false;button.disabled=false;
  expanded=false;items=[];currentPage=0;total=0;
  list.replaceChildren();more.hidden=true;
  status.textContent='Critère modifié : relance l’analyse pour obtenir les résultats correspondants.';
  setNavigation();
 }
 library.addEventListener('change',invalidateSelection);
 reason.addEventListener('change',invalidateSelection);
 language.addEventListener('change',invalidateSelection);
 return {clearQuvenImprovable};
}
