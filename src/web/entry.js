import { mountLanguageSettings } from '/web/js/language-settings.js';
import { createApprovals } from '/web/js/approvals.js';
import { mountModuleVisibility, serverInterfacePreference } from '/web/js/module-visibility.js';
import { createAccount } from '/web/js/account.js';
import { mountThemeStudio } from '/web/js/theme-studio.js';
import { mountJarvisInstructions } from '/web/js/jarvis-instructions.js';
import { mountGateway } from '/web/js/gateway.js';
import { mountWebIntelligence } from '/web/js/web-intelligence.js';
import { createConsole } from '/web/js/console.js';
import { createDashboard } from '/web/js/dashboard.js';
import { createIntelligence } from '/web/js/intelligence.js';
import { createDiscovery } from '/web/js/discovery.js';
import { movieCodecCategory } from '/web/js/quality.js';
import { createMonitoring } from '/web/js/monitoring.js';
import { createPlex } from '/web/js/plex.js';
import { createJellyfin } from '/web/js/jellyfin.js';
import { createTdarr } from '/web/js/tdarr.js';
import { createGotify } from '/web/js/gotify.js';
import { createStorage } from '/web/js/storage.js';
import { createDoctor } from '/web/js/media-doctor.js';
import { createDownloads } from '/web/js/downloads.js';
import { createRdt } from '/web/js/rdt.js';
import { createPortainer } from '/web/js/portainer.js';
import { createQuven } from '/web/js/quven.js';
import { createSeerr } from '/web/js/seerr.js';
import { createLidarr } from '/web/js/lidarr.js';
import { createDeezer } from '/web/js/deezer.js';
import { createIntegrationSettings } from '/web/js/integration-settings.js';
import { createIntegrationProbe } from '/web/js/integration-probe.js';
import { createRadarrObjectives } from '/web/js/radarr-objectives.js';
import { createRadarrLibrary } from '/web/js/radarr-library.js';
import { createRadarrDetails } from '/web/js/radarr-details.js';
import { createSonarrObjectives } from '/web/js/sonarr-objectives.js';
import { openReleasePanel, closeReleasePanel } from '/web/js/release-panel.js';
import { createSonarrLibrary } from '/web/js/sonarr-library.js';
import { createTabRefresh } from '/web/js/tab-refresh.js';
import { enhanceRefreshButtons } from '/web/js/dom.js';
import { mountServiceArtwork } from '/web/js/service-artwork.js';
import { mountIntegrationDialogs } from '/web/js/integration-dialogs.js';

function mountSidebarOptions(){
 const menu=document.querySelector('aside .links');
 const links=Array.from(menu.querySelectorAll('a.nav'));
 const defaults=links.map(link=>link.getAttribute('href'));
 const byId=new Map(links.map(link=>[link.getAttribute('href'),link]));
 const key='arrmanager.sidebar.options.v1';
 let brand='logo',order=[...defaults];
 const target=document.getElementById('sidebar-order-options');
 const status=document.getElementById('sidebar-options-status');
 const reset=document.getElementById('sidebar-options-reset');
 const brandInputs=document.querySelectorAll('input[name="sidebar-brand"]');
 const preference=serverInterfacePreference('sidebar',key,status,normalize,update,apply);
 function normalize(saved){
  const order=Array.isArray(saved?.order)?[...new Set(saved.order.filter(id=>byId.has(id)))]:[];
  order.push(...defaults.filter(id=>!order.includes(id)));
  return {brand:saved?.brand==='name'?'name':'logo',order};
 }
 function update(saved){({brand,order}=saved);}
 function apply(){
  document.getElementById('sidebar-brand-logo').hidden=brand!=='logo';
  document.getElementById('sidebar-brand-name').hidden=brand!=='name';
  reset.disabled=!preference.editable();
  brandInputs.forEach(input=>{input.checked=input.value===brand;input.disabled=reset.disabled;});
  for(const id of order)menu.append(byId.get(id));
  target.replaceChildren();
  order.forEach((id,index)=>{
   const row=document.createElement('div');row.className='vision-actions';
   const label=document.createElement('span');label.textContent=byId.get(id).lastElementChild.textContent;
   row.append(label);
   for(const [delta,caption] of [[-1,'Monter'],[1,'Descendre']]){
    const button=document.createElement('button');button.type='button';
    button.textContent=delta<0?'↑':'↓';button.setAttribute('aria-label',caption+' '+label.textContent);
    button.disabled=reset.disabled||index+delta<0||index+delta>=order.length;
    button.addEventListener('click',()=>{
     const next=[...order];
     [next[index],next[index+delta]]=[next[index+delta],next[index]];
     void preference.save({brand,order:next});
    });row.append(button);
   }
   target.append(row);
  });
 }
 brandInputs.forEach(input=>input.addEventListener('change',()=>{
  if(input.checked)void preference.save({brand:input.value,order});
 }));
 reset.addEventListener('click',()=>void preference.save({brand:'logo',order:defaults}));
 apply();
 return preference.load;
}
const loadSidebarOptions=mountSidebarOptions();
const languageSettings=mountLanguageSettings();
const loadModuleVisibility=mountModuleVisibility();
const refreshThemeAssets=mountThemeStudio();
const gateway=mountGateway();
const jarvisInstructions=mountJarvisInstructions();
const webIntelligence=mountWebIntelligence();
const consoleVision=createConsole(()=>isAuthenticated());
enhanceRefreshButtons();
mountServiceArtwork();
const closeIntegrationDialogs=mountIntegrationDialogs();
window.addEventListener('hashchange',closeIntegrationDialogs);
const logo=document.querySelector('.logo img');
if(logo){
 const fallback=logo.previousElementSibling;
 const showLogo=()=>{logo.hidden=false;if(fallback)fallback.hidden=true;};
 const showFallback=()=>{logo.hidden=true;if(fallback)fallback.hidden=false;};
 logo.addEventListener('load',showLogo);
 logo.addEventListener('error',showFallback);
 if(logo.complete){if(logo.naturalWidth>0)showLogo();else showFallback();}
}

const account=createAccount({onAuthenticated:loadAuthenticated,onUnauthenticated:()=>{gateway?.clear();jarvisInstructions.clear();webIntelligence?.clear();consoleVision.clear();closeIntegrationDialogs();clearMonitoring();clearRadarrLibrary();clearSonarrLibrary();clearMovieDetails();closeReleasePanel();clearIntegrationProbe();clearIntegrationSettings();clearPlexPrivateData();clearJellyfinPrivateData();clearWhisparrPrivateData();clearQuvenPrivateData();clearSeerrPrivateData();clearLidarrPrivateData();clearDeezerPrivateData();clearTdarrPrivateData();clearGotifyPrivateData();clearApprovals();clearRdtPrivateData();clearQbittorrentPrivateData();clearDownloadStationPrivateData();clearTransmissionPrivateData();portainer.clear();clearDownloads();clearStorage();clearDoctor();clearDashboardActivity();clearIntelligence();clearDiscovery();tabRefresh.reset();}});
const isAuthenticated=account.isAuthenticated;
const portainer=createPortainer(isAuthenticated);
const {startMonitoring,clearMonitoring}=createMonitoring(isAuthenticated);
const {setDashboardService,probeDashboardIntegrations,clearIntegrationProbe}=createIntegrationProbe(isAuthenticated);
const {effectiveMovieGroups,assessMovie,loadLibraryObjectives,refreshLibraryGoalRoots,loadMovieObjectives,movieObjectivesEditor,loadQualityObjectives,readObjectives}=createRadarrObjectives(()=>({adminAuthenticated:isAuthenticated(),...readRadarrLibrary()}),()=>renderLibrary(),()=>{renderDashboard();refreshIntelligenceMetadata();});
const {clearRadarrLibrary,renderLibrary,loadRadarrMovies,readRadarrLibrary}=createRadarrLibrary(isAuthenticated,assessMovie,refreshLibraryGoalRoots,(...args)=>showMovieDetails(...args),()=>{renderDashboard();renderDownloads();refreshIntelligenceMetadata();},setDashboardService);
const {showMovieDetails,clearMovieDetails}=createRadarrDetails(openReleasePanel,effectiveMovieGroups,assessMovie,movieObjectivesEditor,isAuthenticated);
const {sonarrObjectiveState,loadSonarrGlobalObjectives,sonarrObjectiveEditor}=createSonarrObjectives(isAuthenticated);
const {clearSonarrLibrary,loadSonarrSeries,readSonarrLibrary}=createSonarrLibrary(isAuthenticated,sonarrObjectiveState,sonarrObjectiveEditor,()=>{renderDashboard();renderDownloads();refreshIntelligenceMetadata();},setDashboardService);
const {clearPlexPrivateData,loadPlexStats,loadPlexSessions,loadPlexHistory,loadPlexOverview,loadPlexSettingsStatus}=createPlex(isAuthenticated);
const {clearJellyfinPrivateData,loadJellyfinSettingsStatus}=createJellyfin(isAuthenticated);
const {clearJellyfinPrivateData:clearWhisparrPrivateData,loadJellyfinSettingsStatus:loadWhisparrSettingsStatus}=createJellyfin(isAuthenticated,'whisparr');
const {clearTdarrPrivateData,loadTdarrSettingsStatus,refreshTdarr}=createTdarr(isAuthenticated);
const {clearGotifyPrivateData,loadGotifySettingsStatus,loadPreferences,loadDeliveryStatus}=createGotify(isAuthenticated);
const {clearApprovals,loadApprovals}=createApprovals(isAuthenticated,(...args)=>previewApprovedMedia(...args));
const {clearStorage,loadStorage}=createStorage(isAuthenticated,effectiveMovieGroups);
const {clearDoctor,analyzeDoctor}=createDoctor(isAuthenticated);
const {clearDownloads,loadDownloadsIfVisible,renderDownloads}=createDownloads(isAuthenticated,()=>({...readRadarrLibrary(),...readSonarrLibrary()}));
const {clearRdtPrivateData,loadRdtSettingsStatus}=createRdt(isAuthenticated);
const {clearRdtPrivateData:clearQbittorrentPrivateData,loadRdtSettingsStatus:loadQbittorrentSettingsStatus}=createRdt(isAuthenticated,'qbittorrent','qBittorrent');
const {clearRdtPrivateData:clearTransmissionPrivateData,loadRdtSettingsStatus:loadTransmissionSettingsStatus}=createRdt(isAuthenticated,'transmission','Transmission');
const {clearRdtPrivateData:clearDownloadStationPrivateData,loadRdtSettingsStatus:loadDownloadStationSettingsStatus}=createRdt(isAuthenticated,'download-station','Download Station');
const {clearQuvenPrivateData,loadQuvenOverview,loadQuvenSessions,loadQuvenHistory,loadQuvenSettingsStatus}=createQuven(isAuthenticated);
const {clearSeerrPrivateData,loadSeerrSettingsStatus,loadSeerrRequests,previewDiscoveryMedia,previewApprovedMedia}=createSeerr(isAuthenticated,setDashboardService,intent=>onMediaSubmitted(intent));
const {clearLidarrPrivateData,loadLidarrSettingsStatus,previewDiscoveryArtist}=createLidarr(isAuthenticated,setDashboardService);
const {clearDeezerPrivateData,loadDeezerSettingsStatus}=createDeezer(isAuthenticated);
const {clearIntegrationSettings,loadRadarrSettingsStatus,loadSonarrSettingsStatus,loadProwlarrSettingsStatus,loadSpecialHotfolderSettings}=createIntegrationSettings(()=>({adminAuthenticated:isAuthenticated(),...readRadarrLibrary(),...readSonarrLibrary()}),()=>({}),setDashboardService);
const {loadIntelligence,clearIntelligence,refreshIntelligenceMetadata}=createIntelligence(isAuthenticated,()=>readRadarrLibrary().libraryMovies,()=>readSonarrLibrary().sonarrSeries,assessMovie);
const {loadDiscovery,clearDiscovery,onMediaSubmitted}=createDiscovery(isAuthenticated,previewDiscoveryMedia,previewDiscoveryArtist);
const {loadDashboardActivity,renderDashboard,clearDashboardActivity}=createDashboard(()=>({adminAuthenticated:isAuthenticated(),...readRadarrLibrary(),...readSonarrLibrary(),...readObjectives()}),assessMovie,movieCodecCategory);

const integrationRefreshTasks={
 plexSettings:loadPlexSettingsStatus,jellyfinSettings:loadJellyfinSettingsStatus,whisparrSettings:loadWhisparrSettingsStatus,tdarrSettings:loadTdarrSettingsStatus,
 gotifySettings:loadGotifySettingsStatus,preferences:loadPreferences,
 deliveries:loadDeliveryStatus,rdtSettings:loadRdtSettingsStatus,qbittorrentSettings:loadQbittorrentSettingsStatus,downloadStationSettings:loadDownloadStationSettingsStatus,portainerSettings:portainer.loadSettings,transmissionSettings:loadTransmissionSettingsStatus,
 quvenSettings:loadQuvenSettingsStatus,seerrSettings:loadSeerrSettingsStatus,lidarrSettings:loadLidarrSettingsStatus,deezerSettings:loadDeezerSettingsStatus,prowlarrSettings:loadProwlarrSettingsStatus,
 specialSettings:loadSpecialHotfolderSettings,sonarrSettings:loadSonarrSettingsStatus,
 radarrSettings:loadRadarrSettingsStatus
};
const tabRefresh=createTabRefresh(isAuthenticated,{
 dashboard:{probe:probeDashboardIntegrations,radarr:loadRadarrMovies,sonarr:loadSonarrSeries,intelligence:loadIntelligence},
 bibliotheque:{radarr:loadRadarrMovies},
 series:{sonarr:loadSonarrSeries},
 storage:{storage:loadStorage},
 doctor:{doctor:analyzeDoctor},
 libraries:{plex:loadPlexOverview,quven:loadQuvenOverview},
 historique:{plexHistory:()=>loadPlexHistory(0),quvenHistory:()=>loadQuvenHistory(0),activity:loadDashboardActivity},
 downloads:{radarr:loadRadarrMovies,sonarr:loadSonarrSeries},
 demandes:{seerrRequests:loadSeerrRequests},
 discovery:{discovery:loadDiscovery},
 approbations:{approvals:loadApprovals},
 musique:{lidarrSettings:loadLidarrSettingsStatus},
 monitoring:{plexStats:loadPlexStats,tdarr:refreshTdarr,portainer:portainer.refresh},
 parametres:integrationRefreshTasks,
 integrations:integrationRefreshTasks,
 jarvis:{instructions:jarvisInstructions.refresh},
 notifications:{preferences:loadPreferences,deliveries:loadDeliveryStatus}
},{
 cooldownMs:30000,
 cooldowns:{
  radarr:300000,sonarr:300000,storage:300000,doctor:300000,
  plexSettings:300000,jellyfinSettings:300000,whisparrSettings:300000,tdarrSettings:300000,gotifySettings:300000,
  preferences:300000,rdtSettings:300000,quvenSettings:300000,
  prowlarrSettings:300000,specialSettings:300000,seerrSettings:300000,lidarrSettings:300000,deezerSettings:300000,
  sonarrSettings:300000,radarrSettings:300000
 }
});
function refreshActivePage(){
 if(!isAuthenticated())return;
 tabRefresh.open(location.hash);
}
window.addEventListener('hashchange',refreshActivePage);
window.addEventListener('popstate',()=>{if(isAuthenticated()&&location.hash==='#approbations')void loadApprovals();});
function refreshInterfacePreferences(){
 void loadSidebarOptions();
 void loadModuleVisibility?.();
}
window.addEventListener('focus',()=>{if(isAuthenticated())refreshInterfacePreferences();});
function loadAuthenticated(){
 void languageSettings.load();
 refreshInterfacePreferences();
 if(location.hash==='#jarvis'){void gateway?.refresh();void webIntelligence?.refresh();}
 void refreshThemeAssets();
 startMonitoring();loadDownloadsIfVisible();
 loadQualityObjectives();loadSonarrGlobalObjectives();loadMovieObjectives();loadLibraryObjectives();
 refreshActivePage();
}
account.start();
