import { apiFetch } from '../api.js';
import { setRefreshLoading } from './dom.js';

export function createIntegrationProbe(isAuthenticated){
 const names=['radarr','sonarr','prowlarr','plex','quven','tdarr','rdt','seerr','lidarr'];
 const el=id=>document.getElementById(id);
 let generation=0, integrationProbeCompleted=false;
 function clearIntegrationProbe(){
  generation++;
  integrationProbeCompleted=false;
  setRefreshLoading(el('dash-integrations-refresh'),false);
  el('dash-integrations-status').textContent='';
  for(const name of names)el('dash-service-'+name).textContent='État inconnu';
 }
 function setDashboardService(service,status){
  if(!isAuthenticated()||integrationProbeCompleted)return;
  const node=el('dash-service-'+service);
  if(node)node.textContent=status;
 }
 async function probeDashboardIntegrations(){
  if(!isAuthenticated())return;
  const button=el('dash-integrations-refresh'),status=el('dash-integrations-status');
  if(button.disabled)return;
  const g=generation, current=()=>isAuthenticated()&&g===generation;
  setRefreshLoading(button,true);
  integrationProbeCompleted=true;
  status.textContent='Vérification…';
  for(const name of names)el('dash-service-'+name).textContent='Test en cours…';
  try{
   const res=await apiFetch('/api/dashboard/integrations',{credentials:'same-origin',cache:'no-store'});
   if(!current())return;
   if(!res.ok)throw Error('Vérification indisponible');
   const data=await res.json();
   if(!current())return;
   for(const name of names){
    const service=data.services?.find(s=>s.name===name);
    el('dash-service-'+name).textContent=service?.status==='connected'?'Connecté':service?.status==='unconfigured'?'Non configuré':service?.status==='unavailable'?'Indisponible':'État inconnu';
   }
   status.textContent='Dernier test : '+new Date().toLocaleTimeString('fr-FR');
  }catch{
   if(!current())return;
   integrationProbeCompleted=false;
   for(const name of names)el('dash-service-'+name).textContent='État inconnu';
   status.textContent='Vérification indisponible';
  }finally{if(current())setRefreshLoading(button,false);}
 }
 el('dash-integrations-refresh').addEventListener('click',probeDashboardIntegrations);
 return {setDashboardService,probeDashboardIntegrations,clearIntegrationProbe};
}
