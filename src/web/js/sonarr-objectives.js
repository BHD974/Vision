import {translate as tr} from './i18n.js';
import { apiFetch } from '../api.js';
import { parseQualityObjectives } from './quality.js';
import { effectiveSonarrGroups } from './sonarr-analysis.js';

export function createSonarrObjectives(isAuthenticated){
// Null means unknown inheritance, not an empty set of objectives.
const sonarrObjectiveState={value:null,busy:false,onChange:null};
async function loadSonarrGlobalObjectives(){
 if(!isAuthenticated())return;
 const host=document.getElementById('sonarr-global-objectives'),feedback=document.getElementById('sonarr-global-feedback');
 if(host.dataset.loading==='true')return;
 host.dataset.loading='true';feedback.textContent=tr('monitoring.loading',"Chargement…");
 try{
  const res=await apiFetch('/api/sonarr/objectives',{credentials:'same-origin',cache:'no-store'});
  const data=await res.json();if(!res.ok)throw Error(data.error||'Chargement impossible');
  if(!isAuthenticated())return;
  const settings=sonarrObjectiveState;if(!settings.busy){settings.value=data;settings.onChange?.();}
  host.replaceChildren(sonarrObjectiveEditor('Objectifs globaux Sonarr',{scope:'global'},'global',{},null,null,settings));
  feedback.textContent='';
 }catch(e){feedback.textContent=e.message||'Chargement impossible';}
 finally{host.dataset.loading='false';}
}
function sonarrObjectiveEditor(label,payload,key,series,season,episode,settings){
 const box=document.createElement('details');box.className='panel';
 const heading=document.createElement('summary');heading.textContent=label;box.append(heading);
 const mode=document.createElement('select');mode.setAttribute('aria-label','Mode '+label);
 const global=key==='global';
 for(const [value,name] of (global?[['replace',tr('library.search.globalTargets',"Objectifs globaux")]]:[['inherit',tr('library.search.inherit',"Héritage")],['add',tr('library.search.add',"Complément")],['replace',tr('library.search.replace',"Remplacement")]])){const o=document.createElement('option');o.value=value;o.textContent=name;mode.append(o);}
 const input=document.createElement('textarea');input.rows=3;input.setAttribute('aria-label',label);input.placeholder='Un objectif par ligne, alternatives séparées par |';
 const save=document.createElement('button');save.type='button';save.textContent=tr('common.save',"Enregistrer");
 const feedback=document.createElement('p');feedback.setAttribute('role','status');
 const preview=document.createElement('p');
 let busy=false;
 const format=g=>g===null?'Indéterminés':g.map(x=>x.join(' | ')).join(' · ')||'Aucun';
 function refresh(){
  const current=global?{groups:settings.value?.groups}:settings.value?.profiles?.[key];
  mode.value=global?'replace':current?(current.additive?'add':'replace'):'inherit';
  input.value=(current?.groups||[]).map(g=>g.join(' | ')).join('\n');
  preview.textContent=tr('sonarr-objectives.effectiveTargets',"Objectifs effectifs : {targets}",{targets:format(global?(settings.value?.groups??null):effectiveSonarrGroups(settings.value,series,season,episode))});
  mode.disabled=busy||!settings.value;input.disabled=busy||!settings.value||mode.value==='inherit';save.disabled=busy||!settings.value;
 }
 mode.onchange=()=>{input.disabled=mode.value==='inherit';};
 save.onclick=async()=>{
  if(settings.busy){feedback.textContent=tr('library.search.saving',"Une sauvegarde est déjà en cours.");return;}
  const groups=mode.value==='inherit'?[]:parseQualityObjectives(input.value);
  if(groups.length>20||groups.some(g=>g.length>12||g.some(t=>t.length>128))){feedback.textContent=tr('interface.feedback.targetsTooLong',"Objectifs trop nombreux ou trop longs.");return;}
  const draft=input.value,draftMode=mode.value;let saved=false;
  settings.busy=true;busy=true;save.disabled=true;mode.disabled=true;input.disabled=true;
  try{
   const res=await apiFetch('/api/sonarr/objectives',{method:'POST',credentials:'same-origin',headers:{'Content-Type':'application/json'},body:JSON.stringify({...payload,inherit:mode.value==='inherit',additive:mode.value==='add',groups})});
   const data=await res.json();if(!res.ok)throw Error(data.error||'Enregistrement impossible');
   settings.value=data;saved=true;settings.onChange?.();feedback.textContent=tr('library.search.savedEditors',"Enregistré. Rouvre les autres éditeurs pour actualiser leurs objectifs.");
  }catch(e){feedback.textContent=e.message||'Enregistrement impossible';}
  finally{settings.busy=false;busy=false;refresh();if(!saved){mode.value=draftMode;input.value=draft;input.disabled=draftMode==='inherit'||!settings.value;}}
 };
 box.addEventListener('toggle',()=>{if(box.open&&!busy)refresh();});
 box.append(mode,input,save,preview,feedback);refresh();return box;
}

return {sonarrObjectiveState,loadSonarrGlobalObjectives,sonarrObjectiveEditor};
}
