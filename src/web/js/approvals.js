import { requestedApprovalId,displayedProposals } from './approval-link.js';
import {translate as tr,currentLocale} from './i18n.js';
import { readApiJson } from '../api.js';

// Decisions are inert; a separate human confirmation is required for dispatch.
export function createApprovals(isAuthenticated, previewApprovedMedia) {
 const el = id => document.getElementById(id);
 let generation = 0, approvalRevision = 0, decisionPending = false, decisionUncertain = false;
 const current = token => isAuthenticated() && generation === token;
 const request = (path, options = {}) => readApiJson(path, options, () => tr('approvals.i18n.unavailable','Centre d’approbation inaccessible'));
 function clearApprovals() {
  generation++; approvalRevision++; decisionPending=false; decisionUncertain=false;
  el('approval-list')?.replaceChildren();
  if (el('approval-feedback')) el('approval-feedback').textContent = '';
 }
 async function loadApprovals() {
  if (!isAuthenticated() || decisionPending || !el('approval-list')) return false;
  const g = generation, revision = ++approvalRevision;
  const valid = () => current(g) && revision === approvalRevision;
  const target = el('approval-list'), feedback = el('approval-feedback');
  const labels = {pending:tr('security.ui.0',"En attente"),approved:tr('security.ui.1',"Approuvée"),refused:tr('security.ui.2',"Refusée"),expired:tr('security.ui.3',"Expirée"),cancelled:tr('security.ui.4',"Annulée")};
  try {
   const data = await request('/api/approvals');
   if (!valid()) return false;
   const items = Array.isArray(data.proposals) ? data.proposals : [];
   target.replaceChildren();
   feedback.textContent = items.length ? tr('approvals.i18n.count','{count} proposition(s)',{count:items.length}) : tr('approvals.i18n.none','Aucune proposition.');
   const selectedId = requestedApprovalId(location.search);
   const {items:visible,found} = displayedProposals(items,selectedId);
   if (selectedId && !found) feedback.textContent = tr('approvals.i18n.notFound','Proposition introuvable ou indisponible.');
   for (const item of visible) {
    const row = document.createElement('div'); row.className = 'vision-form';
    if (item.id === selectedId) {
     row.id='approval-selected';
     row.setAttribute('tabindex','-1');
     row.setAttribute('aria-label',tr('approvals.i18n.selected','Proposition sélectionnée'));
    }
    const title = document.createElement('strong'); title.textContent = item.input.title;
    row.append(title);
    if (item.input?.target) {
     const info = document.createElement('p');
     const t = item.input.target;
     info.textContent = tr('approvals.i18n.target','Cible : {type} · {source} #{id}',{type:t.mediaType,source:t.source,id:t.externalId});
     row.append(info);
    }
    for (const value of [labels[item.status] || tr('security.ui.5',"État inconnu"), tr('approvals.i18n.origin','Origine : {value}',{value:item.origin}), tr('approvals.i18n.created','Création : {value}',{value:Number.isFinite(item.createdAt)?new Date(item.createdAt*1000).toLocaleString(currentLocale()):tr('security.ui.6',"Date inconnue")}), tr('approvals.i18n.expires','Expiration : {value}',{value:Number.isFinite(item.expiresAt)?new Date(item.expiresAt*1000).toLocaleString(currentLocale()):tr('security.ui.6',"Date inconnue")}), tr('approvals.i18n.justification','Justification : {value}',{value:item.input.justification}), tr('approvals.i18n.consequences','Conséquences : {value}',{value:item.input.consequences})]) {
     const p = document.createElement('p'); p.textContent = value; row.append(p);
    }
    if (item.executionAttemptedAt != null || item.executionRequestId != null) {
     const state = document.createElement('p');
     state.textContent = ['film_add','series_add'].includes(item.input.kind)
      ? (item.executionRequestId != null ? tr('approvals.i18n.arrSubmitted','Média ajouté : #{id}',{id:item.executionRequestId}) : tr('approvals.i18n.arrUncertain','Résultat incertain. Vérifiez Radarr/Sonarr avant toute autre action.'))
      : item.executionRequestId != null
      ? tr('approvals.i18n.submitted','Seerr request submitted: #{id}',{id:item.executionRequestId})
      : tr('approvals.i18n.uncertain','Outcome unknown. Check Seerr before taking further action.');
     row.append(state);
    } else if (item.status === 'approved') {
     const state = document.createElement('p');
     state.textContent = tr('approvals.i18n.notExecuted','Approved — no action executed.');
     row.append(state);
    }
    const t = item.input?.target;
    if (item.status === 'approved' && item.executionAttemptedAt == null &&
        item.executionRequestId == null && item.input.kind === 'seerr_request' &&
        t?.source === 'tmdb' &&
        ['movie','series'].includes(t.mediaType) && Number.isSafeInteger(t.externalId) &&
        t.externalId > 0 && Number.isFinite(item.createdAt) &&
        Number.isFinite(item.decidedAt) && Number.isFinite(item.expiresAt) &&
        item.decidedAt >= item.createdAt && item.decidedAt <= item.expiresAt &&
        item.expiresAt > Date.now()/1000) {
     const button = document.createElement('button'); button.type='button';
     button.textContent=tr('approvals.i18n.executeSeerr','Prepare Seerr request');
     button.addEventListener('click',async()=>{
      if (!valid() || decisionPending || decisionUncertain || button.disabled) return;
      button.disabled=true;
      try {
       const check=await request('/api/approvals/'+encodeURIComponent(item.id)+'/preflight-seerr');
       if (!valid() || decisionPending || decisionUncertain) return;
       if (check.proposalId!==item.id || check.readyForHumanConfirmation!==true ||
           check.humanSessionRequired!==true || check.gatewayExecutionAllowed!==false ||
           check.reviewPhase!=='approved_not_executed' || check.target?.source!==t.source ||
           check.target?.mediaType!==t.mediaType || check.target?.externalId!==t.externalId) {
        feedback.textContent=tr('approvals.i18n.notExecutable','Cette proposition ne peut pas être exécutée.');
        return;
       }
       await previewApprovedMedia(item,feedback,valid);
      } catch (error) {
       if (valid()) feedback.textContent=error.message;
      } finally {
       if (valid()) button.disabled=false;
      }
     });
     row.append(button);
    }
    if (item.status === 'approved' && item.executionAttemptedAt == null &&
        item.executionRequestId == null && ['film_add','series_add'].includes(item.input.kind)) {
     const button = document.createElement('button'); button.type='button';
     button.textContent=tr('approvals.i18n.inspectArr','Vérifier dans Radarr/Sonarr (lecture seule)');
     let checkRevision=0;
     button.addEventListener('click',async()=>{
      if (!valid() || decisionPending || decisionUncertain || button.disabled) return;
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
          if (!valid() || decisionPending || decisionUncertain || validate.disabled || !choices.isConnected) return;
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
          if (!valid() || decisionPending || decisionUncertain || !choices.isConnected || !verified || execute.hidden) return;
          const intent=verified;
          if (!confirm(tr('approvals.i18n.arrConfirm','Ajouter {title} dans {root} avec le profil {profile}, sans recherche immédiate ?',{
           title:intent.verifiedTitle,root:intent.rootName,profile:intent.profileName
          }))) return;
          decisionPending=true;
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
    if (item.status === 'pending') {
     const actions = document.createElement('div'); actions.className = 'vision-actions';
     for (const [status,label] of [['approved',tr('approvals.i18n.approve','Approuver')],['refused',tr('approvals.i18n.refuse','Refuser')],['cancelled',tr('approvals.i18n.cancel','Annuler')]]) {
      const button = document.createElement('button'); button.type='button'; button.textContent=label;
      button.addEventListener('click', async () => {
       if (!valid() || decisionPending || decisionUncertain || !confirm(tr('approvals.i18n.confirm','{action} cette proposition ? Aucune action ne sera exécutée.',{action:label}))) return;
       decisionPending=true;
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
    target.append(row);
   }
   if (items.length > 100 && !(selectedId && !found)) feedback.textContent += tr('approvals.i18n.more',' · 100 affichées');
   if (selectedId && found) el('approval-selected')?.focus();
   decisionUncertain=false;
   return true;
  } catch (error) { if (valid()) feedback.textContent=error.message; return false; }
 }

 document.addEventListener?.('vision:language',()=>{if(isAuthenticated()&&!decisionPending)void loadApprovals();});
 document.addEventListener?.('vision:approval-executed',loadApprovals);
 el('approval-refresh')?.addEventListener('click', loadApprovals);
 return {clearApprovals,loadApprovals};
}
