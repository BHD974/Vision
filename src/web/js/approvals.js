import { approvalClock,approvalFresh,approvalSnapshot,nextApprovalExpiry,approvalQueueFilter,awaitingDecision,requestedApprovalId,displayedProposals,approvalSummary,operationOutcome,appendProviderObservation,needsAdministratorReview,appendPortainerApproval,portainerOutcomeText } from './approval-link.js';
import {translate as tr,currentLocale} from './i18n.js';
import { readApiJson } from '../api.js';

// Decisions are inert; a separate human confirmation is required for dispatch.
export function createApprovals(isAuthenticated, previewApprovedMedia) {
 const el = id => document.getElementById(id);
 let generation = 0, approvalRevision = 0, decisionPending = false, decisionUncertain = false;
 let page=0, filter=null, expiryTimer;
 const current = token => isAuthenticated() && generation === token;
 const request = (path, options = {}) => readApiJson(path, options, () => tr('approvals.i18n.unavailable','Centre d’approbation inaccessible'));
 function clearApprovals() {
  generation++; approvalRevision++; decisionPending=false; decisionUncertain=false;
  page=0;filter=null;clearTimeout(expiryTimer);
  el('approval-list')?.replaceChildren();
  if (el('approval-feedback')) el('approval-feedback').textContent = '';
 }
 async function loadApprovals() {
  if (!isAuthenticated() || decisionPending || !el('approval-list')) return false;
  clearTimeout(expiryTimer);const started=performance.now(),g = generation, revision = ++approvalRevision;
  const valid = () => current(g) && revision === approvalRevision;
  const target = el('approval-list'), feedback = el('approval-feedback');
  const labels = {
    pending:tr('security.ui.0',"En attente"),
    approved:tr('security.ui.1',"Approuvée"),
    refused:tr('security.ui.2',"Refusée"),
    expired:tr('security.ui.3',"Expirée"),
    cancelled:tr('security.ui.4',"Annulée"),
    attested:tr('approvals.i18n.attested','Attestation conversationnelle')};
  try {
   const data = await request('/api/approvals');
   if (!valid()) return false;
   const clock=approvalClock(data.snapshotAt,started),now=clock();
   const items=approvalSnapshot(Array.isArray(data.proposals)?data.proposals.map(item=>({...item,tracking:data.tracking?.[item.id]})):[],now);
   const expires=nextApprovalExpiry(items,now);
   if(expires!==null)expiryTimer=setTimeout(()=>{if(valid()&&!decisionPending&&location.hash==='#approbations')void loadApprovals();},Math.min(2147483647,Math.max(1000,(expires-now+1)*1000)));
   target.replaceChildren();
   filter??=approvalQueueFilter(location.search);
   const selectedId = filter==='all'?requestedApprovalId(location.search):null;
   const view = displayedProposals(items,selectedId,page,filter);
   const {items:visible,found}=view;
   page=view.page;
   feedback.textContent=view.total?tr('approvals.i18n.count','{count} proposition(s)',{count:view.total}):tr('approvals.i18n.none','Aucune proposition.');
   if (selectedId && !found) feedback.textContent = tr('approvals.i18n.notFound','Proposition introuvable ou indisponible.');
   const counts=approvalSummary(items);
   const controls=document.createElement('div');controls.className='vision-actions';
   const scope=document.createElement('select');
   scope.setAttribute('aria-label',tr('approvals.i18n.filter','Filtrer les opérations'));
   for(const [key,label] of [['history',tr('nav.history','Historique')],['all',tr('common.all','Tous')],['uncertain',tr('approvals.i18n.uncertainCount','Résultats incertains ({count})',{count:counts.uncertain})],
    ['needs_review',tr('approvals.observe.needsReview','À examiner ({count})',{count:items.filter(needsAdministratorReview).length})],
    ['pending',tr('approvals.i18n.pendingCount','En attente ({count})',{count:counts.pending})],['submitted',tr('approvals.i18n.submittedCount','Envoyées ({count})',{count:counts.submitted})]]){
    scope.append(new Option(label,key));
   }
   scope.value=filter;
   scope.addEventListener('change',()=>{if(!valid()||decisionPending)return;filter=scope.value;page=0;void loadApprovals();});
   controls.append(scope);
   for(const [delta,label] of [[-1,tr('common.previous','Précédent')],[1,tr('common.next','Suivant')]]){
    const button=document.createElement('button');button.type='button';button.textContent=label;
    button.disabled=page+delta<0||page+delta>=view.pages;
    button.addEventListener('click',()=>{if(!valid()||decisionPending||button.disabled)return;page+=delta;void loadApprovals();});
    controls.append(button);
   }
   const pagination=document.createElement('span');
   pagination.textContent=tr('downloads.pagination','{page} / {pages} · {count} éléments',{page:page+1,pages:view.pages,count:view.total});
   controls.append(pagination);target.append(controls);
   for (const item of visible) {
    const row = document.createElement('div'); row.className = 'vision-form';
    if (item.id === selectedId) {
     row.id='approval-selected';
     row.setAttribute('tabindex','-1');
     row.setAttribute('aria-label',tr('approvals.i18n.selected','Proposition sélectionnée'));
    }
    const title = document.createElement('strong'); title.textContent = item.input.title;
    title.dir='auto';
    row.append(title);
    if (item.input?.target) {
     const info = document.createElement('p');
     const t = item.input.target;
     info.textContent = tr('approvals.i18n.target','Cible : {type} · {source} #{id}',{type:t.mediaType,source:t.source,id:t.externalId});
     if(Array.isArray(item.input.seasons))info.textContent+=' · '+item.input.seasons.map(number=>tr('library.sonarr.seasonNumber','Saison {number}',{number})).join(', ');
     row.append(info);
    }
    for (const value of [labels[item.status] || tr('security.ui.5',"État inconnu"),
     tr('approvals.i18n.origin','Origine : {value}',{value:item.origin}),
     tr('approvals.i18n.created','Création : {value}',{value:Number.isFinite(item.createdAt)?new Date(item.createdAt*1000).toLocaleString(currentLocale()):tr('security.ui.6',"Date inconnue")}),
     tr('approvals.i18n.expires','Expiration : {value}',{value:Number.isFinite(item.expiresAt)?new Date(item.expiresAt*1000).toLocaleString(currentLocale()):tr('security.ui.6',"Date inconnue")}),
     tr('approvals.i18n.justification','Justification : {value}',{value:item.input.justification}),
     tr('approvals.i18n.consequences','Conséquences : {value}',{value:item.input.consequences})]) {
     const p = document.createElement('p'); p.textContent = value; row.append(p);
    }
    const outcome=operationOutcome(item);
    if (outcome!=='not_executed') {
     const state = document.createElement('p');
     state.setAttribute('role','status');
     if(item.input.kind==='portainer_restart'){
      state.textContent=portainerOutcomeText(item,tr,currentLocale);
     } else if(item.input.release){
      state.textContent=outcome==='submitted'&&item.releaseAttempt?.submitted===true
       ? item.releaseAttempt.queueObserved===true
        ? tr('approvals.release.queued','Envoi confirmé et téléchargement observé dans la file ARR.')
        : tr('approvals.release.sent','Release envoyée. Présence dans la file non confirmée.')
       : tr('approvals.i18n.arrUncertain','Résultat incertain. Vérifiez Radarr/Sonarr avant toute autre action.');
     } else {
      const sent=outcome==='submitted';
      const provider={film_add:'Radarr',series_add:'Sonarr',lidarr_artist:'Lidarr',seerr_request:'Seerr',portainer_restart:'Portainer'}[item.input.kind];
      if(item.input.kind==='seerr_request')state.textContent=sent
       ? tr('approvals.i18n.submitted','Demande envoyée à Seerr · #{id}',{id:item.executionRequestId})
       : tr('approvals.i18n.uncertain','Résultat incertain. Vérifiez Seerr avant toute autre action.');
      else if(['film_add','series_add'].includes(item.input.kind)&&sent)state.textContent=tr('approvals.i18n.arrSubmitted','Média ajouté : #{id}',{id:item.executionRequestId});
      else state.textContent=sent
       ? tr('approvals.i18n.providerSubmitted','{provider} : envoi confirmé, reçu #{id}',{provider:provider||tr('common.unknown','Inconnu'),id:item.executionRequestId})
       : tr('approvals.i18n.providerUncertain','Résultat incertain. Vérifiez {provider}. Ne relancez pas automatiquement.',{provider:provider||tr('common.unknown','Inconnu')});
     }
     row.append(state);
     if(item.input.kind!=='portainer_restart')appendProviderObservation(row,item,request,()=>valid()&&!decisionPending&&!decisionUncertain,tr,currentLocale);
     if(Number.isFinite(item.executionAttemptedAt)){
      const time=document.createElement('p');
      time.textContent=tr('approvals.i18n.attempted','Tentative : {value}',{value:new Date(item.executionAttemptedAt*1000).toLocaleString(currentLocale())});
      row.append(time);
     }
    } else if (item.status === 'approved'||item.input.kind==='portainer_restart') {
     const state = document.createElement('p');
     state.textContent = item.input.kind==='portainer_restart'?tr('portainer.approval.retired','Ancienne proposition Portainer : fonction retirée. Aucune commande envoyée.'):tr('approvals.i18n.notExecuted','Approuvée. Aucune action exécutée.');
     row.append(state);
    }
    appendPortainerApproval(row,item,request,()=>valid()&&!decisionPending&&!decisionUncertain,async(path,body)=>{
     if(!valid()||decisionPending||decisionUncertain)return;
     decisionPending=true;
     let failure='';
     try{await request(path,{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify(body)});}
     catch(error){failure=error.message;}
     finally{if(current(g)){
      decisionPending=false;decisionUncertain=true;
      const refreshed=await loadApprovals();
      if(current(g)&&(!refreshed||failure))feedback.textContent=failure||tr('approvals.i18n.verifyDecision','Actualisez les propositions.');
     }}
    },tr);
    target.append(row);
    if(outcome!=='not_executed')continue;
    const t = item.input?.target, fresh=()=>approvalFresh(item,clock());
    if (item.status === 'approved' && item.executionAttemptedAt == null &&
        item.executionRequestId == null && item.input.kind === 'seerr_request' &&
        t?.source === 'tmdb' &&
        ['movie','series'].includes(t.mediaType) && Number.isSafeInteger(t.externalId) &&
        t.externalId > 0 && Number.isFinite(item.createdAt) &&
        Number.isFinite(item.decidedAt) && Number.isFinite(item.expiresAt) &&
        item.decidedAt >= item.createdAt && item.decidedAt <= item.expiresAt &&
        fresh()) {
     const button = document.createElement('button'); button.type='button';
     button.textContent=tr('approvals.i18n.executeSeerr','Prepare Seerr request');
     button.addEventListener('click',async()=>{
      if (!valid() || decisionPending || decisionUncertain || button.disabled || !fresh()) return;
      button.disabled=true;
      try {
       const check=await request('/api/approvals/'+encodeURIComponent(item.id)+'/preflight-seerr');
       if (!valid() || decisionPending || decisionUncertain) return;
       if (check.proposalId!==item.id || check.readyForHumanConfirmation!==true ||
           check.humanSessionRequired!==true || check.gatewayExecutionAllowed!==false ||
           check.reviewPhase!=='approved_not_executed' || check.target?.source!==t.source ||
           JSON.stringify(check.seasons??null)!==JSON.stringify(item.input.seasons??null)||
           check.target?.mediaType!==t.mediaType || check.target?.externalId!==t.externalId) {
        feedback.textContent=tr('approvals.i18n.notExecutable','Cette proposition ne peut pas être exécutée.');
        return;
       }
       if(fresh())await previewApprovedMedia(item,feedback,()=>valid()&&fresh());
      } catch (error) {
       if (valid()) feedback.textContent=error.message;
      } finally {
       if (valid()) button.disabled=false;
      }
     });
     row.append(button);
    }
    if (item.status === 'approved' && item.executionAttemptedAt == null &&
        item.executionRequestId == null && ['film_add','series_add'].includes(item.input.kind) && fresh()) {
     const button = document.createElement('button'); button.type='button';
     button.textContent=tr('approvals.i18n.inspectArr','Vérifier dans Radarr/Sonarr (lecture seule)');
     let checkRevision=0;
     button.addEventListener('click',async()=>{
      if (!valid() || decisionPending || decisionUncertain || button.disabled || !fresh()) return;
      const checkId=++checkRevision;
      row.querySelector('[data-arr-choices]')?.remove();
      button.disabled=true;
      try {
       const check=await request('/api/approvals/'+encodeURIComponent(item.id)+'/preflight-arr');
       if (checkId!==checkRevision) return;
       if (!valid() || decisionPending || decisionUncertain) return;
       const t=item.input.target;
       if (check.proposalId!==item.id || check.reviewPhase!=='approved_not_executed' ||
           check.readOnly!==true || check.executionAllowed!==false ||
           check.gatewayExecutionAllowed!==false || check.readyForHumanConfirmation!==false ||
           check.humanSessionRequired!==true || !t ||
           check.target?.mediaType!==t.mediaType || check.target?.source!==t.source ||
           check.target?.externalId!==t.externalId) {
        feedback.textContent=tr('approvals.i18n.arrUnavailable','Vérification ARR indisponible.');
        return;
       }
       const labels={
        already_in_local_catalog:tr('approvals.i18n.arrPresent','Ce média existe déjà dans la bibliothèque ARR.'),
        absent_from_local_catalog:tr('approvals.i18n.arrAbsent','Aucun média correspondant trouvé dans le catalogue local. Aucune action exécutée.'),
        ambiguous_local_identity:tr('approvals.i18n.arrAmbiguous','Plusieurs identités locales correspondent. Vérification manuelle nécessaire.'),
        unverified_catalog:tr('approvals.i18n.arrUnverified','Catalogue local non vérifiable.')
       };
       feedback.textContent=labels[check.availability] || tr('approvals.i18n.arrUnavailable','Vérification ARR indisponible.');
       if (check.availability==='absent_from_local_catalog' &&
           Array.isArray(check.rootFolders) && Array.isArray(check.qualityProfiles)) {
        // Human-selected choices remain inert until explicit confirmation.
        const options=entries=>{
         if (!entries.length || entries.length>200 || entries.some(x=>!Number.isSafeInteger(x.id)||x.id<=0||typeof x.name!=='string'||!x.name.trim()||x.name.length>1024||/[\x00-\x1f\x7f]/.test(x.name)) ||
             new Set(entries.map(x=>x.id)).size!==entries.length) return [];
         return entries;
        };
        const roots=options(check.rootFolders),profiles=options(check.qualityProfiles);
        if (!roots.length || !profiles.length) {
         feedback.textContent+=' '+tr('approvals.i18n.arrOptionsUnavailable','Options ARR indisponibles ou invalides. Aucun ajout possible.');
        } else {
         const choices=document.createElement('div'); choices.className='vision-form';
         const makeChoice=(label,items)=>{
          const field=document.createElement('label');
          field.textContent=label;
          const select=document.createElement('select');
          select.append(new Option(tr('approvals.i18n.choose','Choisir…'),''));
          for (const option of items) select.append(new Option(option.name,String(option.id)));
          field.append(select); choices.append(field);
          return select;
         };
         const root=makeChoice(tr('approvals.i18n.arrRoot','Dossier de destination'),roots);
         const profile=makeChoice(tr('approvals.i18n.arrProfile','Profil qualité'),profiles);
         const summary=document.createElement('p'); choices.append(summary);
         const update=()=>{
          if (!valid()) return;
          const selectedRoot=roots.find(x=>String(x.id)===root.value);
          const selectedProfile=profiles.find(x=>String(x.id)===profile.value);
          summary.textContent=selectedRoot&&selectedProfile
           ? tr('approvals.i18n.arrDraft','Choix provisoires : {root} · {profile}. Aucun ajout exécuté.',{root:selectedRoot.name,profile:selectedProfile.name})
           : tr('approvals.i18n.arrChooseBoth','Sélectionnez un dossier et un profil. Aucun ajout exécuté.');
         };
         root.addEventListener('change',update);
         profile.addEventListener('change',update);
         const validate=document.createElement('button'); validate.type='button';
         validate.textContent=tr('approvals.i18n.arrValidate','Vérifier ces choix (sans ajout)');
         let selectionRevision=0;
         const execute=document.createElement('button'); execute.type='button';
         execute.textContent=tr('approvals.i18n.arrExecute','Confirmer et ajouter');
         execute.hidden=true;
         let verified=null;
         const invalidate=()=>{verified=null;execute.hidden=true;};
         root.addEventListener('change',invalidate);
         profile.addEventListener('change',invalidate);
         root.addEventListener('change',()=>{selectionRevision++;});
         profile.addEventListener('change',()=>{selectionRevision++;});
         validate.addEventListener('click',async()=>{
          if (!valid() || decisionPending || decisionUncertain || validate.disabled || !choices.isConnected || !fresh()) return;
          invalidate();
          const draftRevision=selectionRevision;
          const rootId=Number(root.value),profileId=Number(profile.value);
          if (!roots.some(x=>x.id===rootId) || !profiles.some(x=>x.id===profileId)) {
           summary.textContent=tr('approvals.i18n.arrChooseBoth','Sélectionnez un dossier et un profil. Aucun ajout exécuté.');
           return;
          }
          validate.disabled=true;
          try {
           const result=await request('/api/approvals/'+encodeURIComponent(item.id)+'/validate-arr-draft',{
            method:'POST',headers:{'Content-Type':'application/json'},
            body:JSON.stringify({rootFolderId:rootId,qualityProfileId:profileId})
           });
           if (!valid() || decisionPending || decisionUncertain || !choices.isConnected ||
               draftRevision!==selectionRevision) return;
           if (Number(root.value)!==rootId || Number(profile.value)!==profileId) return;
           if (result.proposalId!==item.id || result.reviewPhase!=='approved_not_executed' ||
               result.availability!=='absent_from_local_catalog' || result.validated!==true ||
               result.readOnly!==true || result.executionAllowed!==false ||
               result.gatewayExecutionAllowed!==false || result.humanSessionRequired!==true ||
               result.readyForHumanConfirmation!==false ||
               result.target?.mediaType!==t.mediaType || result.target?.source!==t.source ||
               result.target?.externalId!==t.externalId ||
               result.selectedRootFolder?.id!==rootId ||
               result.selectedRootFolder?.name!==roots.find(x=>x.id===rootId)?.name ||
               result.selectedQualityProfile?.id!==profileId ||
               result.selectedQualityProfile?.name!==profiles.find(x=>x.id===profileId)?.name) {
            summary.textContent=tr('approvals.i18n.arrValidationFailed','Impossible de vérifier les choix ARR.');
            return;
           }
           if (typeof result.verifiedTitle!=='string' || !result.verifiedTitle.trim()) return;
           verified={rootFolderId:rootId,qualityProfileId:profileId,externalId:t.externalId,
            verifiedTitle:result.verifiedTitle,rootName:result.selectedRootFolder.name,
            profileName:result.selectedQualityProfile.name};
           summary.textContent=tr('approvals.i18n.arrValidated','Choix confirmés par ARR. Aucun ajout effectué.')+' '+verified.verifiedTitle;
           execute.hidden=false;
          } catch(error) {
           if (valid()) summary.textContent=error.message;
          } finally {if (valid()) validate.disabled=false;}
         });
         execute.addEventListener('click',async()=>{
          if (!valid() || decisionPending || decisionUncertain || !choices.isConnected || !verified || execute.hidden || !fresh()) return;
          const intent=verified;
          if (!confirm(tr('approvals.i18n.arrConfirm','Ajouter {title} dans {root} avec le profil {profile}, sans recherche immédiate ?',{
           title:intent.verifiedTitle,root:intent.rootName,profile:intent.profileName
          }))) return;
          if(!valid()||!fresh())return;decisionPending=true;
          invalidate();
          let failure=null;
          try {
           await request('/api/approvals/'+encodeURIComponent(item.id)+'/execute-arr',{
            method:'POST',headers:{'Content-Type':'application/json'},
            body:JSON.stringify({...intent,confirmed:true})
           });
          } catch(error) {
           failure=error.message;
          } finally {
           if (current(g)) {
            decisionPending=false;
            decisionUncertain=true;
            await loadApprovals();
            if (current(g) && failure) feedback.textContent=failure;
           }
          }
         });
         choices.append(validate,execute);
         choices.dataset.arrChoices='true';
         row.append(choices);
         update();
        }
       }

      } catch(error) {
       if (valid()) feedback.textContent=error.message;
      } finally {if (valid()) button.disabled=false;}
     });
     row.append(button);
    }
    const selectionRef=item.input.release?.selectionRef;
    if(item.status==='approved'&&item.input.kind==='quality_review'&&item.executionAttemptedAt==null&&
       /^[a-f0-9]{64}$/.test(selectionRef)&&fresh()){
     const grab=document.createElement('button');
     grab.type='button';
     grab.textContent=tr('approvals.release.grab','Télécharger cette release');
     grab.addEventListener('click',async()=>{
      if(!valid()||decisionPending||decisionUncertain||grab.disabled||!fresh())return;
      const prompt=tr('approvals.release.confirm','Lancer le téléchargement de « {title} » via ARR ?',{title:item.input.title});
      if(!confirm(prompt)||!valid()||!fresh())return;
      grab.disabled=true;decisionPending=true;
      let message='';
      try{
       await request('/api/approvals/'+encodeURIComponent(item.id)+'/grab',{
        method:'POST',headers:{'Content-Type':'application/json'},
        body:JSON.stringify({confirm:true,selectionRef})
       });
      }catch{
       message=tr('approvals.release.check','Envoi non confirmé. Vérifiez la sélection et la file ARR avant toute autre action.');
      }finally{
       if(current(g)){
        decisionPending=false;decisionUncertain=true;
        const refreshed=await loadApprovals();
        if(current(g)&&(!refreshed||message))feedback.textContent=message||tr('approvals.i18n.verifyDecision','Actualisez les propositions.');
       }
      }
     });
     row.append(grab);
    }
    if (awaitingDecision(item)) {
     const actions = document.createElement('div'); actions.className = 'vision-actions';
     for (const [status,label] of [['approved',tr('approvals.i18n.approve','Approuver')],['refused',tr('approvals.i18n.refuse','Refuser')],['cancelled',tr('approvals.i18n.cancel','Annuler')]]) {
      const button = document.createElement('button'); button.type='button'; button.textContent=label;
      button.addEventListener('click', async () => {
       if(!fresh())return;
       if (!valid() || decisionPending || decisionUncertain || !confirm(tr('approvals.i18n.confirm','{action} cette proposition ? Aucune action ne sera exécutée.',{action:label}))) return;
       if(!valid()||!fresh())return;decisionPending=true;
       for (const child of actions.children) child.disabled=true;
       try {
        await request('/api/approvals/'+encodeURIComponent(item.id)+'/decision', {method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({status})});
        if (current(g)) { decisionPending=false; decisionUncertain=true; await loadApprovals(); }
       } catch (error) {
        if (current(g)) {
         decisionPending=false;
         decisionUncertain=true;
         // The server might have committed this decision before the response failed.
         // Keep old action buttons locked until a successful inbox refresh.
         const recovered=await loadApprovals();
         if (current(g) && !recovered) feedback.textContent=tr('approvals.i18n.verifyDecision','Actualise les propositions avant de réessayer.')+' '+error.message;
        }
       }
      });
      actions.append(button);
     }
     row.append(actions);
    }
   }
   if (selectedId && found && page===0) el('approval-selected')?.focus();
   decisionUncertain=false;
   return true;
  } catch (error) { if (valid()) feedback.textContent=error.message; return false; }
 }

 document.addEventListener?.('vision:language',()=>{if(isAuthenticated()&&!decisionPending)void loadApprovals();});
 document.addEventListener?.('vision:approval-executed',loadApprovals);
 el('approval-refresh')?.addEventListener('click', loadApprovals);
 return {clearApprovals,loadApprovals};
}
