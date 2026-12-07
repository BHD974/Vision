import { apiFetch } from '../api.js';

export function createRdt(isAuthenticated) {
 const el = id => document.getElementById(id);
 let generation = 0, settingsRequest = 0;
 const current = g => isAuthenticated() && generation === g;
 async function read(path, options = {}) {
  const response = await apiFetch(path, {credentials:'same-origin',cache:'no-store',...options});
  const data = await response.json().catch(() => ({}));
  if (!response.ok) throw Error(data.error || 'RDT-Client indisponible');
  return data;
 }
 function clearRdtPrivateData() {
  ++generation; ++settingsRequest;
  for (const id of ['rdt-url','rdt-user','rdt-password']) el(id).value = '';
  el('rdt-feedback').textContent = '';
  el('rdt-test').disabled = false;
  el('rdt-save').disabled = false;
 }
 async function loadRdtSettingsStatus() {
  if (!isAuthenticated() || el('rdt-save').disabled) return;
  const g = generation, request = ++settingsRequest;
  try {
   const data = await read('/api/settings/rdt');
   if (!current(g) || request !== settingsRequest) return;
   el('rdt-url').value = data.url || '';
   el('rdt-feedback').textContent = data.configured
    ? 'RDT-Client configuré. Identifiants conservés côté serveur.'
    : 'RDT-Client non configuré.';
  } catch {
   if (current(g) && request === settingsRequest) el('rdt-feedback').textContent = 'Configuration RDT-Client indisponible.';
  }
 }
 async function submit(save) {
  if (!isAuthenticated() || el('rdt-save').disabled) return;
  const g = generation;
  const url = el('rdt-url').value.trim();
  const username = el('rdt-user').value.trim();
  const password = el('rdt-password').value;
  if (!url || !username || !password) {
   el('rdt-feedback').textContent = 'Renseigne l’adresse, l’identifiant et le mot de passe.';
   return;
  }
  ++settingsRequest;
  el('rdt-password').value = '';
  el('rdt-test').disabled = true;
  el('rdt-save').disabled = true;
  el('rdt-feedback').textContent = 'Vérification en cours…';
  try {
   const data = await read('/api/settings/rdt' + (save ? '' : '/test'), {
    method:'POST',
    headers:{'Content-Type':'application/json'},
    body:JSON.stringify({url,username,password}),
   });
   if (!current(g)) return;
   el('rdt-feedback').textContent = data.saved
    ? 'RDT-Client enregistré et chiffré. Aucun téléchargement déclenché.'
    : 'Connexion réussie · ' + data.count.toLocaleString('fr-FR') + ' transferts accessibles.';
   // The submitted URL is already displayed; do not race a redundant status read.
  } catch (error) {
   if (current(g)) el('rdt-feedback').textContent = error.message;
  } finally {
   if (current(g)) {
    el('rdt-test').disabled = false;
    el('rdt-save').disabled = false;
   }
  }
 }
 el('rdt-test').addEventListener('click', () => submit(false));
 el('rdt-save').addEventListener('click', () => submit(true));
 return { clearRdtPrivateData, loadRdtSettingsStatus };
}
