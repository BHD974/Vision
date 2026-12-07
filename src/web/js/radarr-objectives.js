import {setTranslatedLabel,translate as tr} from './i18n.js';
import { apiFetch } from '../api.js';
import { combineMovieGroups, qualityAssessment, parseQualityObjectives } from './quality.js';

export function createRadarrObjectives(state, renderLibrary, renderDashboard){
let qualityObjectives=[],qualityObjectivesLoaded=false;
let movieObjectives={},movieObjectivesLoaded=false;
let libraryObjectives={},libraryObjectivesLoaded=false;
const qualityInput=document.getElementById('quality-objectives-input');
const qualityFeedback=document.getElementById('quality-objectives-feedback');
const qualitySave=document.getElementById('quality-objectives-save');
function inheritedMovieGroups(movie){
 const base=qualityObjectivesLoaded?qualityObjectives:null;
 const root=movie.rootFolderPath;
 const inherited=libraryObjectivesLoaded&&(root||!Object.keys(libraryObjectives).length)?combineMovieGroups(base,root&&Object.hasOwn(libraryObjectives,root)?libraryObjectives[root]:undefined):null;
 return inherited;
}
function effectiveMovieGroups(movie){
 if(!movieObjectivesLoaded)return null;
 return combineMovieGroups(inheritedMovieGroups(movie),movieObjectives[String(movie.id)]);
}
function assessMovie(movie){
 const groups=effectiveMovieGroups(movie);
 return groups===null?{status:'unknown',missing:[],unknown:['Objectifs indisponibles']}:qualityAssessment(movie,groups,true);
}
async function loadLibraryObjectives(){
 try{const res=await apiFetch('/api/settings/radarr/library-objectives',{credentials:'same-origin',cache:'no-store'});if(!res.ok)throw Error('Objectifs bibliothèques indisponibles');const data=await res.json();libraryObjectives=data.libraries||{};libraryObjectivesLoaded=true;}catch(e){libraryObjectivesLoaded=false;}
 refreshLibraryGoalRoots();loadLibraryGoalEditor();if(state().radarrLoaded)renderLibrary();renderDashboard();
}
function refreshLibraryGoalRoots(){
 const root=document.getElementById('library-goal-root'),previous=root.value;
 const roots=[...new Set([...state().libraryRoots,...state().libraryMovies.map(m=>m.rootFolderPath).filter(v=>typeof v==='string'&&v),...Object.keys(libraryObjectives)])].sort();
 root.replaceChildren();for(const value of roots){const o=document.createElement('option');o.value=value;o.textContent=value;root.append(o);}if(roots.includes(previous))root.value=previous;
 if(root.value!==previous||!root.dataset.initialized){root.dataset.initialized='1';loadLibraryGoalEditor();}
}
function loadLibraryGoalEditor(){
 const root=document.getElementById('library-goal-root'),mode=document.getElementById('library-goal-mode'),input=document.getElementById('library-goal-input');
 const current=Object.hasOwn(libraryObjectives,root.value)?libraryObjectives[root.value]:undefined;mode.value=current?(current.additive?'add':'replace'):'inherit';input.value=(current?.groups||[]).map(g=>g.join(' | ')).join('\n');input.disabled=mode.value==='inherit';
 document.getElementById('library-goal-save').disabled=!libraryObjectivesLoaded||!root.value;
}
function bindLibraryGoalEditor(){
document.getElementById('library-goal-root').onchange=loadLibraryGoalEditor;
document.getElementById('library-goal-mode').onchange=()=>{document.getElementById('library-goal-input').disabled=document.getElementById('library-goal-mode').value==='inherit';};
document.getElementById('library-goal-save').onclick=async()=>{
 const root=document.getElementById('library-goal-root'),mode=document.getElementById('library-goal-mode'),input=document.getElementById('library-goal-input'),save=document.getElementById('library-goal-save'),feedback=document.getElementById('library-goal-feedback');
 if(!libraryObjectivesLoaded||!root.value)return;save.disabled=true;root.disabled=true;mode.disabled=true;input.disabled=true;
 try{const res=await apiFetch('/api/settings/radarr/library-objectives',{method:'POST',credentials:'same-origin',headers:{'Content-Type':'application/json'},body:JSON.stringify({root:root.value,inherit:mode.value==='inherit',additive:mode.value==='add',groups:mode.value==='inherit'?[]:parseQualityObjectives(input.value)})});const data=await res.json();if(!res.ok)throw Error(data.error||'Enregistrement impossible');const key=root.value;if(Object.hasOwn(data.libraries||{},key))Object.defineProperty(libraryObjectives,key,{value:data.libraries[key],writable:true,enumerable:true,configurable:true});else delete libraryObjectives[key];feedback.textContent=tr('interface.feedback.targetsSaved',"Objectifs enregistrés.");renderLibrary();renderDashboard();}catch(e){feedback.textContent=e.message;}finally{root.disabled=false;mode.disabled=false;loadLibraryGoalEditor();}
};
}
async function loadMovieObjectives(){
 try{const res=await apiFetch('/api/settings/radarr/movie-objectives',{credentials:'same-origin',cache:'no-store'});if(!res.ok)throw Error('Objectifs individuels indisponibles');const data=await res.json();movieObjectives=data.movies||{};movieObjectivesLoaded=true;}catch(e){movieObjectivesLoaded=false;}
 if(state().radarrLoaded)renderLibrary();renderDashboard();
}
function movieObjectivesEditor(movie,isCurrent){
 const box=document.createElement('section');box.className='panel';
 const title=document.createElement('h4');title.textContent=tr('interface.feedback.filmTargets',"Objectifs Vision du film");
 const label=document.createElement('label');label.textContent=tr('interface.feedback.targetMode',"Mode des objectifs ");
 const mode=document.createElement('select');
 for(const [value,name] of [['inherit','Hériter des objectifs hérités'],['add','Compléter les objectifs globaux'],['replace','Remplacer les objectifs globaux']]){const o=document.createElement('option');o.value=value;o.textContent=name;mode.append(o);}label.append(mode);
 const input=document.createElement('textarea');input.rows=4;input.setAttribute('aria-label','Objectifs personnalisés du film');input.placeholder='Un objectif par ligne, alternatives séparées par |';
 const save=document.createElement('button');save.type='button';setTranslatedLabel(save,'common.saveObjectives',"Enregistrer les objectifs");
 const feedback=document.createElement('p');feedback.setAttribute('role','status');
 const preview=document.createElement('p');
 const current=movieObjectives[String(movie.id)];mode.value=current?(current.additive?'add':'replace'):'inherit';
 const drafts={add:current?.additive?current.groups.map(g=>g.join(' | ')).join('\n'):'',replace:current&&!current.additive?current.groups.map(g=>g.join(' | ')).join('\n'):(inheritedMovieGroups(movie)||[]).map(g=>g.join(' | ')).join('\n')};
 let previous=mode.value;let busy=false;
 input.value=mode.value==='inherit'?'':drafts[mode.value];
 const sync=()=>{input.disabled=busy||mode.value==='inherit'||!movieObjectivesLoaded;mode.disabled=busy||!movieObjectivesLoaded;save.disabled=busy||!movieObjectivesLoaded;const inherited=inheritedMovieGroups(movie);preview.textContent=tr('radarr.targets.inherited',"Bibliothèque : {library} · Objectifs hérités : {targets}",{library:movie.rootFolderPath||tr('common.unknown','Inconnu'),targets:inherited?inherited.map(g=>g.join(' | ')).join(' · ')||tr('radarr.targets.none',"aucun"):tr('radarr.targets.unavailable',"indisponibles")});};
 mode.onchange=()=>{if(previous!=='inherit')drafts[previous]=input.value;previous=mode.value;input.value=mode.value==='inherit'?'':drafts[mode.value];sync();};sync();
 if(!movieObjectivesLoaded)feedback.textContent=tr('interface.feedback.targetsUnavailable',"Objectifs indisponibles : actualise la page.");
 save.onclick=async()=>{const groups=mode.value==='inherit'?[]:parseQualityObjectives(input.value);busy=true;sync();
 try{const res=await apiFetch('/api/settings/radarr/movie-objectives/'+encodeURIComponent(movie.id),{method:'POST',credentials:'same-origin',headers:{'Content-Type':'application/json'},body:JSON.stringify({inherit:mode.value==='inherit',additive:mode.value==='add',groups}),cache:'no-store'});const data=await res.json();if(!res.ok)throw Error(data.error||'Enregistrement impossible');const key=String(movie.id);if(Object.hasOwn(data.movies||{},key))movieObjectives[key]=data.movies[key];else delete movieObjectives[key];movieObjectivesLoaded=true;renderLibrary();renderDashboard();if(isCurrent())feedback.textContent=tr('interface.feedback.targetsSaved',"Objectifs enregistrés.");}catch(e){if(isCurrent())feedback.textContent=e.message;}finally{busy=false;sync();}};
 box.append(title,label,preview,input,save,feedback);return box;
}
bindLibraryGoalEditor();
async function loadQualityObjectives(){
 if(!state().adminAuthenticated)return;
 try{
  const response=await apiFetch('/api/settings/radarr/quality-objectives',{credentials:'same-origin',cache:'no-store'});
  const data=await response.json();
  if(!response.ok)throw Error(data.error||'Chargement impossible');
  qualityObjectives=Array.isArray(data.groups)?data.groups:[];qualityObjectivesLoaded=true;
  qualityInput.value=qualityObjectives.map(group=>group.join(' | ')).join('\n');
  qualityFeedback.textContent=qualityObjectives.length?qualityObjectives.length+' objectif(s) enregistré(s).':'Aucun objectif configuré. Ajoute tes propres termes.';
  if(state().radarrLoaded)renderLibrary();
  renderDashboard();
 }catch(error){qualityObjectivesLoaded=false;qualityFeedback.textContent=error.message||'Chargement impossible';renderDashboard();}
}
qualitySave.addEventListener('click',async()=>{
 if(!state().adminAuthenticated){qualityFeedback.textContent=tr('interface.feedback.signIn',"Connexion nécessaire.");return;}
 const groups=parseQualityObjectives(qualityInput.value);
 if(groups.length>20||groups.some(g=>g.length>12||g.some(t=>t.length>128))){qualityFeedback.textContent=tr('interface.feedback.targetLimit',"Maximum : 20 lignes, 12 termes par ligne et 128 caractères par terme.");return;}
 qualitySave.disabled=true;qualityFeedback.textContent=tr('interface.feedback.saving',"Enregistrement…");
 try{
  const response=await apiFetch('/api/settings/radarr/quality-objectives',{method:'POST',credentials:'same-origin',headers:{'Content-Type':'application/json'},body:JSON.stringify({groups}),cache:'no-store'});
  const data=await response.json();if(!response.ok)throw Error(data.error||'Enregistrement impossible');
  qualityObjectives=data.groups;qualityObjectivesLoaded=true;
  qualityFeedback.textContent=tr('interface.feedback.recalculated',"Objectifs enregistrés. Analyse recalculée sur les films chargés.");
  if(state().radarrLoaded)renderLibrary();
  renderDashboard();
 }catch(error){qualityFeedback.textContent=error.message||'Enregistrement impossible';}
 finally{qualitySave.disabled=false;}
});
return { effectiveMovieGroups, assessMovie, loadLibraryObjectives, refreshLibraryGoalRoots, loadMovieObjectives, movieObjectivesEditor, loadQualityObjectives, readObjectives:()=>({qualityObjectives,qualityObjectivesLoaded,movieObjectives,movieObjectivesLoaded}) };
}
