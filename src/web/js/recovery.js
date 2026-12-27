import {readApiJson} from '../api.js';
import {translate as tr} from './i18n.js';
import {setRefreshLoading} from './dom.js';

const sources=['arrSettings','mediaSettings','personalMemory','personalHistory','globalPlayback','nasSettings','truenasSettings'];
const destinations=['local','sftp','s3'];
const fullId=value=>typeof value==='string'&&/^[a-f0-9]{64}$/.test(value);
const label=(key,fallback)=>tr('recovery.'+key,fallback);
const node=(tag,text='')=>Object.assign(document.createElement(tag),{textContent:text});
const sourceName=id=>id==='truenasSettings'?'TrueNAS':label(id,id);
const destinationName=id=>id==='local'?label('local','Local'):destinations.includes(id)?id.toUpperCase():'—';
const valueLine=(key,fallback,value)=>node('p',label(key,fallback)+' : '+String(value??'—'));
const sourceNames=items=>Array.isArray(items)?items.map(item=>sourceName(typeof item==='string'?item:item.id)).join(' · '):'—';
const yesNo=value=>value===true?label('yes','Oui'):value===false?label('no','Non'):'—';
function evidence(parent,job){
 parent.append(valueLine('destination','Destination',destinationName(job.destination)),
  valueLine('selection','Sources',sourceNames(job.sources)),
  valueLine('phase','État',label('phase.'+job.phase,job.phase)));
 const proof=job.receipt??job.dispatch;
 if(proof){
  parent.append(valueLine('repositoryId','Identifiant du dépôt',proof.repositoryId),
   valueLine('digest','Empreinte SHA-256',proof.sha256),valueLine('bytes','Octets',proof.bytes));
  if(job.receipt)parent.append(valueLine('snapshotId','Snapshot',proof.snapshotId));
 }
 if(job.closure)parent.append(valueLine('closure','Motif de clôture',label('reason.'+job.closure.reason,job.closure.reason)));
}
function rawDetails(value){
 const details=node('details');
 details.append(node('summary',label('technical','Détails techniques')),node('pre',JSON.stringify(value,null,2)));
 return details;
}
function retentionEvidence(parent,value){
 parent.append(node('p',label('advisory','Consultatif uniquement : aucun snapshot ne sera supprimé.')),
  valueLine('repositoryId','Identifiant du dépôt',value.repositoryId),
  valueLine('inventory','Inventaire filtré',value.inventoryCount),
  valueLine('eligible','Éligibles',value.eligibleCount),
  valueLine('excluded','Exclus',value.excludedCount));
 for(const [key,fallback,ids] of [['keep','À conserver',value.keepIds],['outside','Hors politique',value.outsidePolicyIds]]){
  const list=node('details');
  list.append(node('summary',label(key,fallback)+' · '+String(ids.length)));
  for(const id of ids)list.append(node('p',id));
  parent.append(list);
 }
}
const post=body=>({method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify(body)});
const read=(path,body)=>readApiJson('/api/recovery/'+path,body===undefined?{}:post(body),()=>label('unavailable','Indisponible'));
export function recoveryBinding(probe,destination){
 return probe?.destination===destination&&probe.repositoryVerified===true&&fullId(probe.identity?.repositoryId)
  ?probe.identity.repositoryId:null;
}
export function recoveryPolicy(values){
 if(!Array.isArray(values)||values.length!==3||values.some(v=>!Number.isInteger(v)||v<1||v>365))return null;
 return {daily:values[0],weekly:values[1],monthly:values[2]};
}
export function recoveryDrillAllowed(report,job){
 return report?.restoreDrillEnabled===true&&report.executionEnabled===true&&report.jobActive===false
  &&report.reconciliationRequired===false&&report.jobs?.includes(job)&&job?.phase==='verified'
  &&/^[a-f0-9]{32}$/.test(job.id)&&report.restoreDrillEligibleIds?.includes(job.id)
  &&report.destinations?.some(d=>d.id===job.destination&&d.runnerAvailable===true)
  &&fullId(job.receipt?.repositoryId)&&fullId(job.receipt?.snapshotId);
}
function drillEvidence(parent,value){
 const proof=value.evidence;
 parent.append(node('p',label('drillBoundary','Test isolé uniquement : aucune restauration persistante ou active.')),
  valueLine('repositoryId','Identifiant du dépôt',value.repositoryId),
  valueLine('snapshotId','Snapshot',value.snapshotId),
  valueLine('members','Membres',proof.members.join(' · ')),
  valueLine('bytes','Octets',proof.bytes),
  valueLine('drillPlayback','SQLite Global Playback vérifié',yesNo(proof.playbackValidated)),
  valueLine('drillUnverified','Connexions historiques non vérifiées',proof.unverifiedHistoryConnections.join(' · ')||'—'),
  valueLine('drillReadback','Relecture isolée vérifiée',yesNo(proof.isolatedReadbackVerified)));
}
function validDrill(value,job){
 const proof=value?.evidence;
 return value?.requestId===job.id&&value.repositoryId===job.receipt.repositoryId
  &&value.snapshotId===job.receipt.snapshotId&&value.persistentRestore===false
  &&proof?.isolatedReadbackVerified===true&&proof.liveRestoreAllowed===false
  &&Array.isArray(proof.members)&&proof.members.length>0&&Number.isSafeInteger(proof.bytes)&&proof.bytes>0
  &&typeof proof.playbackValidated==='boolean'&&Array.isArray(proof.unverifiedHistoryConnections);
}
export function mountRecovery(anchor,isAuthenticated){
 if(!anchor?.before)return ()=>{};
 const panel=node('details');panel.className='panel';
 const controls=node('div'),result=node('div'),status=node('p'),jobs=node('div');
 status.setAttribute('role','status');
 const buttons=[],inputs=[];
 let jobControls=[];
 const button=(text,action)=>{
  const b=node('button',text);b.type='button';b.addEventListener('click',action);buttons.push(b);return b;
 };
 const field=(title,input)=>{
  const wrapper=node('label',title+' ');wrapper.append(input);inputs.push(input);return wrapper;
 };
 const select=node('select'),bindingStatus=node('p');
 for(const id of destinations){const o=node('option',id==='local'?label('local','Local'):id.toUpperCase());o.value=id;select.append(o);}
 const checks=sources.map(id=>{const box=node('input');box.type='checkbox';return [id,box];});
 const sourceLabels=[label('arrSettings','Réglages ARR'),label('mediaSettings','Réglages média'),label('personalMemory','Mémoire personnelle'),label('personalHistory','Historique personnel'),label('globalPlayback','Global Playback'),label('nasSettings','Réglages NAS'),'TrueNAS'];
 const counts=[7,4,12].map(value=>{const i=node('input');i.type='number';i.min='1';i.max='365';i.value=String(value);return i;});
 let epoch=0,busy=false,binding=null,report=null,plan=null,pendingId=null,retentionShown=false;
 const active=()=>panel.isConnected&&panel.open&&isAuthenticated()&&location.hash==='#storage';
 const selected=()=>checks.filter(([,b])=>b.checked).map(([id])=>id);
 const ready=(destination=select.value)=>report?.executionEnabled===true&&report?.destinations?.some(d=>d.id===destination&&d.runnerAvailable===true);
 const idle=()=>report?.jobActive===false;
 const canStart=()=>active()&&!busy&&!pendingId&&ready()&&idle()&&binding&&plan===JSON.stringify(selected())
  &&report?.reconciliationRequired===false&&report?.journalFull===false
  &&globalThis.isSecureContext===true&&typeof globalThis.crypto?.getRandomValues==='function';
 const canReview=job=>active()&&!busy&&idle()&&report?.executionEnabled===true
  &&report?.jobs?.includes(job)&&job.phase==='uncertain';
 const canReconcile=job=>canReview(job)&&ready(job.destination)&&fullId(job.dispatch?.repositoryId);
 const outcome=()=>pendingId?label('pending','Demande à retrouver dans le journal ; ne pas relancer :')+' '+pendingId
  :label('done','Réponse reçue ; consulter le journal pour la preuve.');
 function sync(){
  bindingStatus.textContent=label('repositoryId','Identifiant du dépôt')+' : '+(binding??label('notProbed','Non vérifié'));
  for(const b of buttons)setRefreshLoading(b,busy);
  for(const i of inputs)i.disabled=busy;
  probe.disabled=busy||!ready()||!idle();preview.disabled=busy||!selected().length;
  start.disabled=!canStart();
  retention.disabled=busy||!binding||!ready()||!recoveryPolicy(counts.map(i=>i.valueAsNumber))||!idle();
  for(const {job,snapshot,reconcile,reason,close,drill} of jobControls){
   if(drill){drill.disabled=busy||!active()||!recoveryDrillAllowed(report,job);continue;}
   snapshot.disabled=reconcile.disabled=!canReconcile(job);
   reason.disabled=close.disabled=!canReview(job);
  }
 }
 function invalidate(){
  binding=null;plan=null;retentionShown=false;result.replaceChildren();sync();
 }
 async function run(action){
  if(busy||!active())return;
  const ticket=++epoch;busy=true;sync();status.textContent=label('loading','Chargement…');
  const current=()=>ticket===epoch&&active();
  try{await action(current);if(current())status.textContent=outcome();}
  catch{if(current()){binding=null;plan=null;report=null;result.replaceChildren();jobs.replaceChildren();jobControls=[];retentionShown=false;status.textContent=pendingId?outcome():label('uncertain','Résultat indisponible ou incertain. Actualiser le journal ; ne pas relancer automatiquement.');}}
  finally{if(current()){busy=false;sync();}}
 }
 function show(title,value,isRetention=false){
  retentionShown=isRetention;
  const block=node('details');block.open=true;block.append(node('summary',title));
  if(isRetention)retentionEvidence(block,value);
  else if(value?.evidence?.isolatedReadbackVerified===true)drillEvidence(block,value);
  else if(value?.identity)block.append(valueLine('destination','Destination',destinationName(value.destination)),
   valueLine('repositoryId','Identifiant du dépôt',value.identity.repositoryId),
   node('p',label('probeBoundary','Identité du dépôt vérifiée ; aucune sauvegarde créée.')));
  else if(value?.mode==='previewOnly')block.append(valueLine('selection','Sources',sourceNames(value.sources)),
   valueLine('members','Membres',value.memberIds?.join(' · ')),
   valueLine('originalKey','Clé de déploiement d’origine requise',yesNo(value.requiresOriginalDeploymentKey)),
   node('p',label('previewBoundary','Prévisualisation uniquement ; aucune capture effectuée.')));
  else if(value?.discovery){
   block.append(valueLine('discovery','Recherche',label('discovery.'+value.discovery.status,value.discovery.status)));
   if(value.job)evidence(block,value.job);
  }else if(value?.id)evidence(block,value);
  block.append(rawDetails(value));result.replaceChildren(block);
 }
 function drawJobs(){
  jobs.replaceChildren();jobControls=[];
  const records=Array.isArray(report?.jobs)?report.jobs:[];
  jobs.append(node('p',label('journal','Journal')+' · '+String(report?.journalUsed??'—')+'/'+String(report?.journalCapacity??'—')),
   valueLine('enabled','Exécution activée',yesNo(report?.executionEnabled)),
   valueLine('active','Opération en cours',yesNo(report?.jobActive)),
   valueLine('blocked','Réconciliation requise',yesNo(report?.reconciliationRequired)),
   valueLine('full','Journal saturé',yesNo(report?.journalFull)),
   valueLine('drillEnabled','Test de restauration activé',yesNo(report?.restoreDrillEnabled)));
  for(const dest of report?.destinations??[])jobs.append(node('p',destinationName(dest.id)+' · '+
   label('runner','Runner accessible')+' : '+yesNo(dest.runnerAvailable)+' · '+label('notProbed','Non vérifié')));
  for(const job of [...records].reverse()){
   const row=node('details');
   row.append(node('summary',String(job.id)+' · '+label('phase.'+job.phase,job.phase)));
   evidence(row,job);row.append(rawDetails(job));
   if(job.phase==='uncertain'&&/^[a-f0-9]{32}$/.test(job.id)){
    const snapshot=node('input');snapshot.type='text';snapshot.maxLength=64;
    const reconcile=node('button',label('reconcile','Réconcilier'));reconcile.type='button';
    reconcile.addEventListener('click',()=>{
     if(!canReconcile(job))return;
     const id=snapshot.value.trim();if(id&&!fullId(id))return;
     if(!id&&job.dispatch?.requestTagged!==true)return;
     if(!globalThis.confirm(label('confirmReconcile','Vérifier cette sauvegarde sans relancer le transfert ?')))return;
     void run(async current=>{
      const answer=await read('jobs/reconcile',{requestId:job.id,snapshotId:id||null,confirm:true});
      if(current()){show(label('reconcile','Réconcilier'),answer);await refresh(current);}
     });
    });
    const reason=node('select');
    for(const id of ['snapshotUnavailable','evidenceMismatch','repositoryUnavailable','operatorAbandoned']){
     const o=node('option',label('reason.'+id,id));o.value=id;reason.append(o);
    }
    const close=node('button',label('close','Clôturer sans preuve'));close.type='button';
    close.addEventListener('click',()=>{
     if(!canReview(job))return;
     if(!globalThis.confirm(label('confirmClose','Clôturer sans déclarer la sauvegarde réussie ?')))return;
     void run(async current=>{
      const answer=await read('jobs/close',{requestId:job.id,reason:reason.value,confirm:true});
      if(current()){show(label('close','Clôturer sans preuve'),answer);await refresh(current);}
     });
    });
    const snapshotLabel=node('label',label('snapshot','Identifiant du snapshot (facultatif)')+' ');snapshotLabel.append(snapshot);
    row.append(snapshotLabel,reconcile,reason,close);
    jobControls.push({job,snapshot,reconcile,reason,close});
   }
   if(job.phase==='verified'&&/^[a-f0-9]{32}$/.test(job.id)){
    const drill=node('button',label('drill','Tester la restauration'));drill.type='button';
    const canDrill=()=>active()&&!busy&&recoveryDrillAllowed(report,job);
    drill.addEventListener('click',()=>{
     if(!canDrill())return;
     if(!globalThis.confirm(label('confirmDrill','Tester cette sauvegarde en isolation, sans restaurer les données actives ?')))return;
     if(!canDrill())return;
     void run(async current=>{
      result.replaceChildren();
      const answer=await read('jobs/drill',{requestId:job.id,confirm:true});
      if(current()){if(!validDrill(answer,job))throw Error();show(label('drill','Tester la restauration'),answer);await refresh(current);}
     });
    });
    row.append(drill);jobControls.push({job,drill});
   }
   jobs.append(row);
  }
 }
 async function refresh(current){
  const next=await read('jobs');
  if(current()){
   if(!Array.isArray(next?.jobs)||!Array.isArray(next?.destinations))throw Error();
   report=next;if(pendingId&&next.jobs.some(job=>job.id===pendingId))pendingId=null;
   drawJobs();sync();
  }
 }
 const refreshButton=button(label('refresh','Actualiser le journal'),()=>run(async current=>{invalidate();await refresh(current);}));
 const probe=button(label('probe','Vérifier le dépôt'),()=>run(async current=>{
  binding=null;const destination=select.value;
  if(!ready()||!idle())return;
  const answer=await read('destinations/probe',{destination});
  if(current()){binding=recoveryBinding(answer,destination);if(!binding)throw Error();show(label('repository','Dépôt vérifié'),answer);}
 }));
 const preview=button(label('preview','Prévisualiser la sélection'),()=>run(async current=>{
  plan=null;const selection=selected();const answer=await read('plan',{sources:selection});
  if(current()){
   const exact=Array.isArray(answer?.sources)&&JSON.stringify(answer.sources.map(source=>source.id))===JSON.stringify(selection);
   plan=exact&&answer.mode==='previewOnly'&&answer.executionAllowed===false&&answer.backupCreated===false?JSON.stringify(selection):null;
   if(!plan)throw Error();show(label('preview','Prévisualiser la sélection'),answer);
  }
 }));
 const start=button(label('backup','Créer une sauvegarde'),()=>{
  if(!canStart())return;
  if(!globalThis.confirm(label('confirmBackup','Créer une sauvegarde chiffrée dans le dépôt vérifié ?')+'\n'+select.value+' · '+binding+'\n'+selected().join(', ')))return;
  if(!canStart())return;
  const requestId=Array.from(globalThis.crypto.getRandomValues(new Uint8Array(16)),b=>b.toString(16).padStart(2,'0')).join('');
  const body={requestId,sources:selected(),destination:select.value,expectedRepositoryId:binding,confirm:true};
  void run(async current=>{
   pendingId=requestId;binding=null;plan=null;const answer=await read('jobs',body);
   if(current()){if(answer?.id!==requestId)throw Error();show(label('journal','Journal'),answer);await refresh(current);}
  });
 });
 const retention=button(label('retention','Aperçu de rétention'),()=>run(async current=>{
  const policy=recoveryPolicy(counts.map(i=>i.valueAsNumber));
  if(!policy||!binding||!ready()||!idle())return;
  const repositoryId=binding,destination=select.value;
  const answer=await read('retention/preview',{destination:select.value,expectedRepositoryId:binding,policy});
  if(current()){
   if(answer?.advisoryOnly!==true||answer.deletionAllowed!==false||answer.destination!==destination
    ||answer.preview?.repositoryId!==repositoryId||Object.keys(policy).some(key=>answer.preview[key]!==policy[key])
    ||!Array.isArray(answer.preview.keepIds)||!Array.isArray(answer.preview.outsidePolicyIds))throw Error();
   show(label('retention','Aperçu de rétention'),answer.preview,true);
  }
 }));
 select.addEventListener('change',invalidate);
 checks.forEach(([,b])=>b.addEventListener('change',()=>{plan=null;result.replaceChildren();sync();}));
 counts.forEach(i=>i.addEventListener('input',()=>{if(retentionShown){retentionShown=false;result.replaceChildren();}sync();}));
 const destinationField=field(label('destination','Destination'),select);destinationField.append(bindingStatus);
 controls.append(destinationField,probe);
 checks.forEach(([,b],i)=>controls.append(field(sourceLabels[i],b)));
 controls.append(preview,start);
 counts.forEach((i,n)=>controls.append(field([label('daily','Jours'),label('weekly','Semaines'),label('monthly','Mois')][n],i)));
 controls.append(retention,refreshButton);
 panel.append(node('summary',label('title','Recovery Center')),node('p',label('boundary','Sauvegardes Vision uniquement. Rétention consultative, aucune suppression ni restauration active.')),controls,status,result,jobs);
 anchor.before(panel);
 function clear(){
  ++epoch;busy=false;binding=null;report=null;plan=null;retentionShown=false;result.replaceChildren();jobs.replaceChildren();jobControls=[];status.textContent='';sync();
 }
 panel.addEventListener('toggle',()=>{if(panel.open&&active())void run(refresh);else clear();});
 const leave=()=>{clear();panel.open=false;};
 globalThis.addEventListener?.('hashchange',leave);
 globalThis.addEventListener?.('pagehide',leave);
 sync();
 return ()=>{leave();pendingId=null;globalThis.removeEventListener?.('hashchange',leave);globalThis.removeEventListener?.('pagehide',leave);panel.remove();};
}
