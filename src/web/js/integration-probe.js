import { apiFetch } from '../api.js';
import { setRefreshLoading } from './dom.js';
import {translate as tr,currentLocale} from './i18n.js';

export function createIntegrationProbe(isAuthenticated){
 const names=['radarr','sonarr','prowlarr','plex','quven','tdarr','rdt','seerr','lidarr'];
 const el=id=>document.getElementById(id);
 let generation=0, integrationProbeCompleted=false, lastResults=null, lastTest=null;
 const probeStatus=code=>{
  const [key,label]=({connected:['connected','Connecté'],unconfigured:['unconfigured','Non configuré'],unavailable:['disconnected','Indisponible']}[code]||['unknown','État inconnu']);
  return tr('probe.'+key,label);
 };
 const showResults=()=>{
  if(!lastResults)return;
  for(const name of names)el('dash-service-'+name).textContent=probeStatus(lastResults[name]);
  el('dash-integrations-status').textContent=tr('probe.lastTest','Dernier test : '+lastTest.toLocaleTimeString(currentLocale()),{time:lastTest.toLocaleTimeString(currentLocale())});
 };
 function clearIntegrationProbe(){
  generation++;
  integrationProbeCompleted=false;
  lastResults=null;lastTest=null;
  setRefreshLoading(el('dash-integrations-refresh'),false);
  el('dash-integrations-status').textContent='';
  for(const name of names)el('dash-service-'+name).textContent=tr('probe.unknown','État inconnu');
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
  status.textContent=tr('probe.checking','Vérification…');
  for(const name of names)el('dash-service-'+name).textContent=tr('probe.testing','Test en cours…');
  try{
   const res=await apiFetch('/api/dashboard/integrations',{credentials:'same-origin',cache:'no-store'});
   if(!current())return;
   if(!res.ok)throw Error(tr('probe.unavailable','Vérification indisponible'));
   const data=await res.json();
   if(!current())return;
   lastResults=Object.fromEntries(names.map(name=>[name,data.services?.find(s=>s.name===name)?.status]));
   lastTest=new Date();
   showResults();
  }catch{
   if(!current())return;
   integrationProbeCompleted=false;
   lastResults=null;lastTest=null;
   for(const name of names)el('dash-service-'+name).textContent=tr('probe.unknown','État inconnu');
   status.textContent=tr('probe.unavailable','Vérification indisponible');
  }finally{if(current())setRefreshLoading(button,false);}
 }
 document.addEventListener('vision:language',()=>{if(isAuthenticated())showResults();});
 el('dash-integrations-refresh').addEventListener('click',probeDashboardIntegrations);
 return {setDashboardService,probeDashboardIntegrations,clearIntegrationProbe};
}
