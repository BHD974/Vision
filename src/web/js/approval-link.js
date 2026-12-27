// Advisory navigation helpers. Only authenticated Vision endpoints decide or dispatch.
const PAGE_SIZE = 100;

export function requestedApprovalId(search) {
 const value = new URLSearchParams(search).get('approval');
 return value && /^[0-9a-f]{32}$/.test(value) ? value : null;
}

// A submission is not proof of completed download, import or availability.
export function operationOutcome(item) {
 const state=item.tracking?.execution?.state;
 const attempted=item.executionAttemptedAt!=null||item.releaseAttempt!=null||item.executionRequestId!=null||item.portainerRecord?.receipt!=null;
 if(state==='not_executed'&&attempted)return 'outcome_unknown';
 if(state!=null)return ['submitted','not_executed'].includes(state)?state:'outcome_unknown';
 if(item.portainerRecord?.receipt?.command==='accepted'||item.releaseAttempt?.submitted===true || Number.isSafeInteger(item.executionRequestId)&&item.executionRequestId>0)return 'submitted';
 return attempted ? 'outcome_unknown' : 'not_executed';
}
// Use server time plus monotonic elapsed time, not the browser wall clock.
export function approvalClock(snapshotAt,started,monotonic=()=>performance.now()){
 if(!Number.isSafeInteger(snapshotAt)||snapshotAt<=0||!Number.isFinite(started))return ()=>Infinity;
 return ()=>snapshotAt+1+Math.max(0,monotonic()-started)/1000;
}
export function approvalFresh(item,now){
 return Number.isSafeInteger(item.expiresAt)&&Number.isFinite(now)&&item.expiresAt>now;
}
// Project only unattempted pending records; never rewrite execution evidence.
export function approvalSnapshot(items,now){
 return items.map(item=>item.status==='pending'&&operationOutcome(item)==='not_executed'&&!approvalFresh(item,now)
  ? {...item,status:Number.isSafeInteger(item.expiresAt)&&Number.isFinite(now)?'expired':'unknown'}:item);
}
export function nextApprovalExpiry(items,now){
 const times=items.filter(item=>['pending','approved'].includes(item.status)&&operationOutcome(item)==='not_executed'&&approvalFresh(item,now))
  .map(item=>item.expiresAt);
 return times.length?Math.min(...times):null;
}
export function approvalQueueFilter(search) {
 return requestedApprovalId(search)?'all':'pending';
}
export function awaitingDecision(item) {
 return item.input?.kind!=='portainer_restart'&&item.status==='pending'&&operationOutcome(item)==='not_executed';
}
export function approvalSummary(items) {
 return items.reduce((counts,item)=>{
  const outcome=operationOutcome(item);
  if(outcome==='outcome_unknown')counts.uncertain++;
  else if(outcome==='submitted')counts.submitted++;
  else if(awaitingDecision(item))counts.pending++;
  return counts;
 },{pending:0,uncertain:0,submitted:0});
}
export function needsAdministratorReview(item) {
 if(item.input?.kind==='portainer_restart')return operationOutcome(item)!=='not_executed'&&!item.portainerRecord?.resolution;
 const review=item.tracking?.administratorReview;
 return operationOutcome(item)==='outcome_unknown'&&!(review?.source==='vision_session'&&Number.isFinite(review.reviewedAt)&&review.retryAllowed===false);
}
export function displayedProposals(items, requestedId, page=0, filter='all') {
 const rank=item=>needsAdministratorReview(item)?0:item.status==='pending'?1:2;
 const ordered=items.filter(item=>{
  if(filter==='uncertain')return operationOutcome(item)==='outcome_unknown';
  if(filter==='needs_review')return needsAdministratorReview(item);
  if(filter==='submitted')return operationOutcome(item)==='submitted';
  if(filter==='pending')return awaitingDecision(item);
  if(filter==='history')return !awaitingDecision(item);
  return true;
 }).sort((a,b)=>rank(a)-rank(b));
 const selected=requestedId&&ordered.find(x=>x.id===requestedId);
 if(selected){ordered.splice(ordered.indexOf(selected),1);ordered.unshift(selected);}
 const pages=Math.max(1,Math.ceil(ordered.length/PAGE_SIZE));
 const index=Math.max(0,Math.min(Number.isSafeInteger(page)?page:0,pages-1));
 return {items:ordered.slice(index*PAGE_SIZE,(index+1)*PAGE_SIZE),found:!requestedId||!!selected,page:index,pages,total:ordered.length};
}

export function appendProviderObservation(row,item,request,active,tr,currentLocale) {
 const inspect=document.createElement('button');inspect.type='button';
 inspect.textContent=tr('approvals.observe.check','Vérifier le fournisseur (lecture seule)');
 const review=document.createElement('button');review.type='button';review.hidden=true;
 review.textContent=tr('approvals.observe.review','Enregistrer la revue administrative');
 const evidence=document.createElement('p');evidence.setAttribute('role','status');
 const labels={observed:tr('approvals.observe.observed','Correspondance observée dans le service actuel.'),
  import_observed:tr('approvals.observe.imported','Import correspondant observé dans l’historique ARR.'),
  not_observed:tr('approvals.observe.missing','Correspondance non observée dans la lecture actuelle.'),
  ambiguous:tr('approvals.observe.ambiguous','Identité ou résultat ambigu.'),unverified:tr('approvals.observe.unverified','Preuve insuffisante.')};
 const caution=tr('approvals.observe.caution','Ni l’origine ni la réussite de la commande ne sont prouvées. Ne relancez pas automatiquement.');
 const path='/api/approvals/'+encodeURIComponent(item.id)+'/observe';
 let observed=null,busy=false;
 const showSaved=saved=>{
  if(saved?.source!=='vision_session'||!Number.isFinite(saved.reviewedAt))return;
  evidence.textContent=tr('approvals.observe.reviewed','Revue enregistrée : {value}',{value:new Date(saved.reviewedAt*1000).toLocaleString(currentLocale())})
   +' '+(labels[saved.observation]||labels.unverified)+' '+caution;
 };
 showSaved(item.tracking?.administratorReview);
 const validResult=result=>result.proposalId===item.id&&result.readOnly===true&&result.retryAllowed===false&&result.causationVerified===false&&result.completionVerified===false;
 const run=async(save)=>{
  if(!active()||busy||save&&!observed)return;
  if(save&&!confirm(tr('approvals.observe.confirmReview','Confirmer la revue après une nouvelle lecture ? La tentative reste bloquée contre toute relance.')))return;
  if(!active())return;
  busy=true;inspect.disabled=true;review.disabled=true;review.hidden=true;
  const previous=observed;observed=null;
  evidence.textContent=tr('common.loading','Chargement…');
  try{
   const result=await request(path,save?{method:'POST',headers:{'Content-Type':'application/json'},
    body:JSON.stringify({confirmed:true,reviewRef:previous.reviewRef,expected:previous.observation})}:{});
   if(!active())return;
   if(!validResult(result))throw Error(tr('approvals.i18n.unavailable','Centre d’approbation inaccessible'));
   if(save){
    if(result.administratorReview?.source!=='vision_session')throw Error(tr('approvals.i18n.unavailable','Centre d’approbation inaccessible'));
    showSaved(result.administratorReview);
   }else{
    evidence.textContent=(labels[result.observation]||labels.unverified)+' '+caution;
    if(Object.hasOwn(labels,result.observation)&&typeof result.reviewRef==='string'&&/^[a-f0-9]{64}$/.test(result.reviewRef)){
     observed=result;review.hidden=false;
    }
   }
  }catch(error){if(active())evidence.textContent=error.message;}finally{
   busy=false;if(active()){inspect.disabled=false;review.disabled=false;}
  }
 };
 inspect.addEventListener('click',()=>run(false));
 review.addEventListener('click',()=>run(true));
 row.append(inspect,review,evidence);
}

/** Exact provider identity and immutable reference must match before human confirmation. */
export function portainerReviewMatches(item,result,closing){
 const target=item.input?.target;
 if(item.input?.kind!=='portainer_restart'||target?.source!=='portainer'||
    !Number.isSafeInteger(target.externalId)||target.externalId<=0||
    !/^container:[a-f0-9]{64}$/.test(target.mediaType)||result?.proposalId!==item.id||
    typeof result.reviewRef!=='string'||!/^[a-f0-9]{64}$/.test(result.reviewRef)||
    result.executionAllowed!==false)return false;
 const view=result.observation;
 if(view?.availability!=='confirmed'||view.environment!==target.externalId||
    view.container?.id!==target.mediaType.slice(10)||view.running!==true||
    view.stateConflict!==false||view.restartPreflight?.reviewEligible!==true||
    typeof view.startedAt!=='string')return false;
 return closing===true&&Number.isFinite(item.executionAttemptedAt)&&!item.portainerRecord?.resolution&&
  result.resolved===false&&result.retryAllowed===false&&result.causationVerified===false;
}

function healthLabel(value,tr){
 return {healthy:tr('portainer.approval.healthy','Sain'),unhealthy:tr('portainer.approval.unhealthy','Dégradé'),
  starting:tr('portainer.approval.starting','Démarrage'),unknown:tr('common.unknown','Inconnu')}[value]||tr('common.unknown','Inconnu');
}

/** A receipt, new runtime and administrative closure are separate evidence. */
export function portainerOutcomeText(item,tr,currentLocale){
 const record=item.portainerRecord;
 const receipt=record?.receipt;
 const command=receipt?.command==='accepted'?tr('portainer.approval.accepted','Commande acceptée.'):
  receipt?.command==='not_sent'?tr('portainer.approval.notSent','Commande non envoyée.'):
  tr('portainer.approval.uncertain','Résultat incertain. Ne relancez pas automatiquement.');
 const restart=item.tracking?.execution?.restartObserved===true?
  tr('portainer.approval.observed','Nouveau démarrage Docker observé, sans preuve de causalité.'):
  tr('portainer.approval.notObserved','Redémarrage non vérifié.');
 const health=record?.resolution?.health??receipt?.health;
 const parts=[command,restart,tr('portainer.approval.health','Santé : {value}',{value:healthLabel(health,tr)})];
 if(Number.isFinite(record?.resolution?.reviewedAt))parts.push(
  tr('portainer.approval.closed','Revue clôturée : {value}',{value:new Date(record.resolution.reviewedAt*1000).toLocaleString(currentLocale())}));
 return parts.join(' ');
}

/** Inspection is inert; dispatch and closure use separate explicit confirmations. */
export function appendPortainerApproval(row,item,request,active,mutate,tr){
 if(item.input?.kind!=='portainer_restart'||!item.portainerRecord)return;
 if(!Number.isFinite(item.executionAttemptedAt)||item.portainerRecord.resolution!=null)return;
 const inspect=document.createElement('button');inspect.type='button';
 inspect.textContent=tr('portainer.approval.inspect','Inspecter le conteneur');
 const action=document.createElement('button');action.type='button';action.hidden=true;
 action.textContent=tr('portainer.approval.close','Clôturer la revue');
 const evidence=document.createElement('p');evidence.setAttribute('role','status');
 const path='/api/approvals/'+encodeURIComponent(item.id);
 let preview=null,busy=false;
 inspect.addEventListener('click',async()=>{
  if(!active()||busy)return;
  preview=null;action.hidden=true;busy=true;inspect.disabled=true;
  evidence.textContent=tr('common.loading','Chargement…');
  try{
   const result=await request(path+'/review-portainer');
   if(!active())return;
   if(!portainerReviewMatches(item,result,true))throw Error(tr('portainer.approval.blocked','Inspection indisponible ou cible non éligible.'));
   preview=result;
   evidence.textContent=tr('portainer.approval.preview','Conteneur {name} · démarré à {date} · santé : {health}',{
    name:result.observation.container.names?.[0]||result.observation.container.id,
    date:result.observation.startedAt,health:healthLabel(result.observation.container.health,tr)});
   action.hidden=false;
  }catch(error){if(active())evidence.textContent=error.message;}
  finally{busy=false;if(active())inspect.disabled=false;}
 });
 action.addEventListener('click',()=>{
  if(!active()||busy||!preview||action.hidden)return;
  const message=tr('portainer.approval.confirmClose','Clôturer après contrôle manuel et nouvelle lecture ? Aucun redémarrage ne sera envoyé.');
  if(!confirm(message)||!active())return;
  const reviewRef=preview.reviewRef;preview=null;action.hidden=true;inspect.disabled=true;
  void mutate(path+'/review-portainer',{confirm:true,reviewRef});
 });
 row.append(inspect,action,evidence);
}
