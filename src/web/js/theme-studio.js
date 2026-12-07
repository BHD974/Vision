import {translate as tr,currentLocale} from './i18n.js';
import { apiFetch } from '../api.js';

const KEY='arrmanager.theme.studio.v1';
export const PALETTES=[
 {id:'cosmic',name:'Cosmic Dark',primary:'#b953fb',secondary:'#dfb1ff',void:'#07050d'},
 {id:'mind',name:'Mind Stone',primary:'#e9b949',secondary:'#ffe8a0',void:'#17130a'},
 {id:'space',name:'Space Stone',primary:'#368cfa',secondary:'#9ed5ff',void:'#081222'},
 {id:'time',name:'Time Stone',primary:'#32c779',secondary:'#a5efbf',void:'#081a13'},
 {id:'reality',name:'Reality Stone',primary:'#e74359',secondary:'#ffa6af',void:'#200b10'},
 {id:'soul',name:'Soul Stone',primary:'#f28c38',secondary:'#ffd0a0',void:'#201309'},
 {id:'infinity',name:'Infinity Dark',primary:'#90909b',secondary:'#eeeeef',void:'#101012'},
 {id:'custom',name:'Personnalisé',primary:'#ca709d',secondary:'#e9cc83',void:'#121020'}
];
export const ARTWORK=[
 {id:'login',name:'Fond de connexion',size:'3840 × 2160'},
 {id:'hero',name:'Bannière de Vision',size:'2560 × 900'},
 {id:'sidebar',name:'Fond du menu latéral',size:'800 × 1600'},
 {id:'footer',name:'Bannière inférieure',size:'2400 × 400'},
 {id:'logo',name:'Logo ArrManager',size:'512 × 512 (transparent)'},
 {id:'favicon',name:'Favicon',size:'64 × 64 (PNG ou ICO)'}
];
const MAX_FILE_BYTES=8*1024*1024;

export function validColor(value){return typeof value==='string'&&/^#[a-f0-9]{6}$/i.test(value);}
export function normalizeTheme(saved){
 const preset=PALETTES.find(p=>p.id===saved?.id)||PALETTES[0];
 const opacity=saved?.opacity===undefined?100:Number(saved.opacity);
 return {
  id:preset.id,
  primary:validColor(saved?.primary)?saved.primary:preset.primary,
  secondary:validColor(saved?.secondary)?saved.secondary:preset.secondary,
  void:validColor(saved?.void)?saved.void:preset.void,
  opacity:Number.isFinite(opacity)?Math.max(20,Math.min(100,opacity)):100
 };
}
export function applyTheme(theme){
 const root=document.documentElement;
 root.style.setProperty('--theme-primary',theme.primary);
 root.style.setProperty('--theme-secondary',theme.secondary);
 root.style.setProperty('--theme-glow',theme.primary+'55');
 root.style.setProperty('--theme-void',theme.void);
 root.style.setProperty('--theme-artwork-opacity',String(theme.opacity/100));
}
function storedTheme(){
 try{return JSON.parse(localStorage.getItem(KEY)||'{}');}
 catch{return {};}
}
function assetUrl(kind,revision){return '/theme-assets/'+kind+'?v='+revision;}
function setArtworkUrls(revision,uploaded){
 const root=document.documentElement;
 for(const kind of ['login','hero','sidebar','footer','logo']){
  root.style.setProperty('--theme-'+kind+'-image','url("'+assetUrl(kind,revision)+'")');
 }
 const logo=document.querySelector('.brand .logo img');
 if(logo)logo.src=assetUrl('logo',revision);
 const icon=document.querySelector('link[rel="icon"]');
 if(icon){icon.href=assetUrl('favicon',revision);icon.removeAttribute('type');}
}

// A mutation invalidates every earlier status read, including failed reads.
export function createArtworkReadGuard(){
 let revision=0;
 return {begin:()=>++revision,invalidate:()=>{revision++;},current:ticket=>ticket===revision};
}
export function mountThemeStudio(){
 const presets=document.getElementById('theme-presets');
 if(!presets)return;
 const status=document.getElementById('theme-status');
 const primary=document.getElementById('theme-primary');
 const secondary=document.getElementById('theme-secondary');
 const backdrop=document.getElementById('theme-void');
 const opacity=document.getElementById('theme-opacity');
 const artwork=document.getElementById('theme-artwork');
 let theme=normalizeTheme(storedTheme());
 let revision=0;
 let uploaded={};
 let busy=false;
 const reads=createArtworkReadGuard();
 const rows=new Map();
 const presetLabels=new Map();
 applyTheme(theme);
 setArtworkUrls(revision,uploaded);
 function render(){
  primary.value=theme.primary;secondary.value=theme.secondary;backdrop.value=theme.void;
  opacity.value=String(theme.opacity);
  document.getElementById('theme-opacity-value').textContent=new Intl.NumberFormat(currentLocale(),{style:'percent',maximumFractionDigits:0}).format(theme.opacity/100);
  for(const button of presets.querySelectorAll('button[data-preset]')){
   button.setAttribute('aria-pressed',String(button.dataset.preset===theme.id));
  }
 }
 function save(){
  applyTheme(theme);
  try{localStorage.setItem(KEY,JSON.stringify(theme));status.textContent=tr("theme.studio.paletteSaved","Palette enregistrée dans ce navigateur.");}
  catch{status.textContent=tr("theme.studio.paletteSaveFailed","Palette appliquée, mais sauvegarde indisponible.");}
  render();
 }
 for(const preset of PALETTES){
  const button=document.createElement('button');button.type='button';
  button.className='theme-preset';button.dataset.preset=preset.id;
  const swatch=document.createElement('span');swatch.className='theme-swatch';
  for(const color of [preset.void,preset.primary,preset.secondary]){
   const segment=document.createElement('span');segment.style.backgroundColor=color;swatch.append(segment);
  }
  const name=document.createElement('strong');presetLabels.set(preset.id,name);name.textContent=preset.id==='custom'?tr("theme.studio.customPalette","Personnalisé"):preset.name;
  button.append(swatch,name);
  button.addEventListener('click',()=>{
   theme=normalizeTheme(preset.id==='custom'?{...theme,id:'custom'}:{...preset,opacity:theme.opacity});
   save();
  });
  presets.append(button);
 }
 for(const [input,field] of [[primary,'primary'],[secondary,'secondary'],[backdrop,'void']]){
  input.addEventListener('input',()=>{
   if(!validColor(input.value))return;
   theme={...theme,id:'custom',[field]:input.value};save();
  });
 }
 opacity.addEventListener('input',()=>{theme={...theme,opacity:Number(opacity.value)};save();});
 document.getElementById('theme-reset').addEventListener('click',()=>{
  theme=normalizeTheme(null);save();
 });
 render();
 function refreshPreviews(){
  revision++;
  setArtworkUrls(revision,uploaded);
  for(const [kind,row] of rows){
   row.preview.hidden=false;
   row.preview.src=assetUrl(kind,revision);
   row.reset.disabled=uploaded[kind]!==true;
   row.info.textContent=uploaded[kind]?tr("theme.studio.customArtwork","Personnalisée · stockée dans /config"):tr("theme.studio.defaultArtwork","Illustration d’origine");
  }
 }
 async function refreshStatus(){
  if(busy)return;
  const ticket=reads.begin();
  try{
   const response=await apiFetch('/api/theme/assets',{credentials:'same-origin',cache:'no-store'});
   if(!response.ok)throw Error('État des illustrations indisponible');
   const data=await response.json();
   if(!reads.current(ticket)||busy)return;
   uploaded=data.assets&&typeof data.assets==='object'?data.assets:{};
   refreshPreviews();
  }catch{if(reads.current(ticket)&&!busy)status.textContent=tr("theme.studio.checkFailed","Impossible de vérifier les images personnalisées. Vérifie ta session.");}
 }
 function fileSupported(file,kind){
  const supported=['image/png','image/jpeg','image/webp'];
  if(kind==='favicon')supported.push('image/x-icon','image/vnd.microsoft.icon');
  return file&&file.size>0&&file.size<=MAX_FILE_BYTES&&
   (supported.includes(file.type)||(kind==='favicon'&&!file.type&&/\.ico$/i.test(file.name)));
 }
 async function uploadFile(kind,file,picker){
  if(!fileSupported(file,kind)){
   status.textContent=tr("theme.studio.fileInvalid","Format non accepté : PNG, JPG, WebP (ICO pour favicon), 8 Mio maximum.");
   picker.value='';return;
  }
  if(busy){status.textContent=tr("theme.studio.busy","Une modification est déjà en cours.");picker.value='';return;}
  busy=true;reads.invalidate();
  status.textContent=tr('theme-studio.savingAsset',"Enregistrement de {kind}…",{kind});
  try{
   const response=await apiFetch('/api/theme/assets/'+kind,{
    method:'POST',credentials:'same-origin',
    headers:{'Content-Type':file.type||(kind==='favicon'?'image/x-icon':'application/octet-stream')},body:file
   });
   if(!response.ok)throw Error('Enregistrement refusé (HTTP '+response.status+').');
   uploaded[kind]=true;refreshPreviews();
   status.textContent=tr("theme.studio.saved","Illustration enregistrée durablement dans /config.");
  }catch(err){status.textContent=err.message||tr("theme.studio.uploadFailed","Impossible de téléverser le fichier.");}
  finally{busy=false;picker.value='';}
 }
 for(const asset of ARTWORK){
  const row=document.createElement('div');row.className='theme-asset';
  const label=document.createElement('label');
  const title=document.createElement('strong');title.textContent=tr('theme.studio.asset.'+asset.id,asset.name);
  const hint=document.createElement('small');hint.textContent=tr('theme-studio.recommendedSize',"Conseillé : {size}",{size:asset.size});
  const picker=document.createElement('input');picker.type='file';
  picker.accept=asset.id==='favicon'?'image/png,image/webp,image/x-icon,.ico':'image/png,image/jpeg,image/webp';
  picker.setAttribute('aria-label','Importer '+title.textContent);
  label.append(title,hint,picker);
  const preview=document.createElement('img');preview.alt='Aperçu : '+title.textContent;preview.loading='lazy';
  const reset=document.createElement('button');reset.type='button';reset.textContent=tr("theme.studio.restore","Restaurer");
  reset.disabled=true;
  const info=document.createElement('small');info.textContent=tr("theme.studio.defaultArtwork","Illustration d’origine");
  picker.addEventListener('change',()=>{const file=picker.files?.[0];if(file)void uploadFile(asset.id,file,picker);});
  row.addEventListener('dragover',event=>event.preventDefault());
  row.addEventListener('drop',event=>{
   event.preventDefault();
   const file=event.dataTransfer?.files?.[0];
   if(file)void uploadFile(asset.id,file,picker);
  });
  reset.addEventListener('click',async()=>{
   if(busy)return;
   busy=true;reads.invalidate();
   try{
    const response=await apiFetch('/api/theme/assets/'+asset.id,{method:'DELETE',credentials:'same-origin'});
    if(!response.ok)throw Error('Restauration refusée (HTTP '+response.status+').');
    uploaded[asset.id]=false;refreshPreviews();
    status.textContent=tr("theme.studio.restored","Illustration d’origine restaurée.");
   }catch(err){status.textContent=err.message||tr("theme.studio.restoreFailed","Impossible de restaurer cette image.");}
   finally{busy=false;}
  });
  row.append(label,preview,info,reset);
  artwork.append(row);rows.set(asset.id,{preview,reset,info,title});
 }
 document.addEventListener('vision:language',()=>{
  render();
  presetLabels.get('custom').textContent=tr('theme.studio.customPalette','Personnalisé');
  for(const asset of ARTWORK){
   const {title,info,reset}=rows.get(asset.id);
   title.textContent=tr('theme.studio.asset.'+asset.id,asset.name);
   info.textContent=uploaded[asset.id]
    ?tr('theme.studio.customArtwork','Personnalisée · stockée dans /config')
    :tr('theme.studio.defaultArtwork','Illustration d’origine');
   reset.textContent=tr('theme.studio.restore','Restaurer');
  }
 });
 if(location.hash==='#options')void refreshStatus();
 window.addEventListener('hashchange',()=>{
  if(location.hash==='#options'&&!document.body.classList.contains('auth-gate'))void refreshStatus();
 });
 return refreshStatus;
}
