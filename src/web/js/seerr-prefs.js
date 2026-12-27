// Advisory choices only. Never submit a media request from this editor.
export function mountPreferences(anchor,post,authenticated){
 if(!anchor?.after)return ()=>{};
 const make=(tag,text)=>{
  const node=document.createElement(tag);
  node.textContent=text;
  if(tag==='button')node.type='button';
  return node;
 };
 const panel=make('details','');
 const fields=make('div','');
 fields.className='vision-form';
 const select=(title,choices)=>{
  const label=make('label',title);
  const control=make('select','');
  for(const [value,name] of choices)control.add(new Option(name,value));
  label.append(control);
  fields.append(label);
  return control;
 };
 const kind=select('Catégorie',[
  ['movie','Film'],['tv','Série'],['movie-anime','Film animé japonais'],['tv-anime','Série anime']
 ]);
 const format=select('Format',[['standard','Standard'],['4k','4K']]);
 const load=make('button','Charger les destinations');
 const status=make('p','');
 status.setAttribute('role','status');
 fields.append(load,status);
 const destination=select('Dossier habituel',[]);
 const save=make('button','Enregistrer la préférence');
 const clear=make('button','Supprimer la préférence');
 fields.append(save,clear);
 panel.append(make('summary','Préférences Seerr de Jarvis'),
  make('p','Le choix explicite reste prioritaire. En cas de doute sur la catégorie, Jarvis doit demander la destination.'),fields);
 anchor.after(panel);
 let revision=0;
 function reset(){
  revision++;
  destination.replaceChildren();
  status.textContent='';
  destination.disabled=save.disabled=clear.disabled=true;
  load.disabled=kind.disabled=format.disabled=false;
 }
 async function run(change){
  const [mediaType,category='regular']=kind.value.split('-');
  const options={mediaType,category,is4k:format.value==='4k'};
  reset();
  const ticket=revision;
  load.disabled=kind.disabled=format.disabled=true;
  status.textContent='Vérification en cours…';
  try{
   const data=await post('/api/settings/seerr/preferences',{options,change});
   if(ticket!==revision||!authenticated())return;
   destination.add(new Option('Choisir un dossier',''));
   for(const item of data.choices)destination.add(new Option('#'+item.serverId+' · '+item.label,item.token));
   destination.value=data.selected||'';
   destination.disabled=!data.choices.length;
   save.disabled=!destination.value;
   clear.disabled=!data.selected&&!data.stale;
   const note=data.stale?'Préférence obsolète':data.selected?'Préférence enregistrée':'Aucune préférence';
   status.textContent='Compte Seerr #'+data.accountId+' · '+(data.choices.length?note:'Aucune destination disponible');
  }catch{
   if(ticket===revision)status.textContent='Vérification impossible. Recharge les destinations.';
  }finally{
   if(ticket===revision)load.disabled=kind.disabled=format.disabled=false;
  }
 }
 kind.addEventListener('change',reset);
 format.addEventListener('change',reset);
 destination.addEventListener('change',()=>{save.disabled=!destination.value;});
 load.addEventListener('click',()=>run({action:'read'}));
 save.addEventListener('click',()=>run({action:'save',token:destination.value}));
 clear.addEventListener('click',()=>run({action:'clear'}));
 reset();
 return ()=>{reset();panel.open=false;};
}
