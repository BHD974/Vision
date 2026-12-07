import {translate as tr,currentLocale} from './i18n.js';
import { apiFetch } from '../api.js';

// The Human Approval Center records decisions only; it never triggers the proposed action.
export function createApprovals(isAuthenticated) {
 const el = id => document.getElementById(id);
 let generation = 0, approvalRevision = 0, decisionPending = false;
 const current = token => isAuthenticated() && generation === token;
 async function request(path, options={}) {
  const response = await apiFetch(path, {credentials:'same-origin',cache:'no-store',...options});
  const data = await response.json().catch(() => ({}));
  if (!response.ok) throw Error(data.error || tr('approvals.i18n.unavailable','Centre d’approbation inaccessible'));
  return data;
 }
 function clearApprovals() {
  generation++; approvalRevision++; decisionPending=false;
  el('approval-list')?.replaceChildren();
  if (el('approval-feedback')) el('approval-feedback').textContent = '';
 }
 async function loadApprovals() {
  if (!isAuthenticated() || decisionPending || !el('approval-list')) return;
  const g = generation, revision = ++approvalRevision;
  const valid = () => current(g) && revision === approvalRevision;
  const target = el('approval-list'), feedback = el('approval-feedback');
  const labels = {pending:tr('security.ui.0',"En attente"),approved:tr('security.ui.1',"Approuvée"),refused:tr('security.ui.2',"Refusée"),expired:tr('security.ui.3',"Expirée"),cancelled:tr('security.ui.4',"Annulée")};
  try {
   const data = await request('/api/approvals');
   if (!valid()) return;
   const items = Array.isArray(data.proposals) ? data.proposals : [];
   target.replaceChildren();
   feedback.textContent = items.length ? tr('approvals.i18n.count','{count} proposition(s)',{count:items.length}) : tr('approvals.i18n.none','Aucune proposition.');
   const ordered = [...items.filter(x=>x.status==='pending'), ...items.filter(x=>x.status!=='pending')];
   for (const item of ordered.slice(0, 100)) {
    const row = document.createElement('div'); row.className = 'vision-form';
    const title = document.createElement('strong'); title.textContent = item.input.title;
    row.append(title);
    for (const value of [labels[item.status] || tr('security.ui.5',"État inconnu"), tr('approvals.i18n.origin','Origine : {value}',{value:item.origin}), tr('approvals.i18n.created','Création : {value}',{value:Number.isFinite(item.created_at)?new Date(item.created_at*1000).toLocaleString(currentLocale()):tr('security.ui.6',"Date inconnue")}), tr('approvals.i18n.expires','Expiration : {value}',{value:Number.isFinite(item.expires_at)?new Date(item.expires_at*1000).toLocaleString(currentLocale()):tr('security.ui.6',"Date inconnue")}), tr('approvals.i18n.justification','Justification : {value}',{value:item.input.justification}), tr('approvals.i18n.consequences','Conséquences : {value}',{value:item.input.consequences})]) {
     const p = document.createElement('p'); p.textContent = value; row.append(p);
    }
    if (item.status === 'pending') {
     const actions = document.createElement('div'); actions.className = 'vision-actions';
     for (const [status,label] of [['approved',tr('approvals.i18n.approve','Approuver')],['refused',tr('approvals.i18n.refuse','Refuser')],['cancelled',tr('approvals.i18n.cancel','Annuler')]]) {
      const button = document.createElement('button'); button.type='button'; button.textContent=label;
      button.addEventListener('click', async () => {
       if (!valid() || decisionPending || !confirm(tr('approvals.i18n.confirm','{action} cette proposition ? Aucune action ne sera exécutée.',{action:label}))) return;
       decisionPending=true;
       for (const child of actions.children) child.disabled=true;
       try {
        await request('/api/approvals/'+encodeURIComponent(item.id)+'/decision', {method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({status})});
        if (current(g)) { decisionPending=false; await loadApprovals(); }
       } catch (error) {
        if (current(g)) decisionPending=false;
        if (valid()) { feedback.textContent=error.message; for (const child of actions.children) child.disabled=false; }
       }
      });
      actions.append(button);
     }
     row.append(actions);
    }
    target.append(row);
   }
   if (ordered.length > 100) feedback.textContent += tr('approvals.i18n.more',' · 100 affichées');
  } catch (error) { if (valid()) feedback.textContent=error.message; }
 }

 document.addEventListener?.('vision:language',()=>{if(isAuthenticated()&&!decisionPending)void loadApprovals();});
 el('approval-refresh')?.addEventListener('click', loadApprovals);
 return {clearApprovals,loadApprovals};
}
