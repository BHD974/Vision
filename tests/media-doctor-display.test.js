const {test}=require('node:test');
const assert=require('node:assert/strict');
const {readFileSync}=require('node:fs');

test('Media Doctor projects only recognized observations',async()=>{
 const {doctorRows,doctorSummary}=await import('../src/web/js/media-doctor.js');
 assert.deepEqual(doctorRows(null,'radarr'),[]);
 const input={scanned:3,totalFindings:2,incomplete:true,findings:[
  {kind:'zero_size',severity:'warning',mediaId:7,title:'Film'},
  {kind:'unknown_codec',severity:'information',mediaId:8},
  {kind:'forged',severity:'warning',title:'Unsafe label'}]};
 const rows=doctorRows(input,'radarr');
 assert.equal(rows.length,2);
 assert.equal(rows[0].title,'Film');
 assert.equal(rows[0].detail,'Taille déclarée : 0 octet');
 assert.equal(rows[1].title,'Média 8');
 assert.deepEqual(doctorSummary(input),{scanned:3,total:2,shown:3,incomplete:true,limited:false});
 assert.equal(doctorSummary({scanned:0,totalFindings:0,findings:[]}).total,0);
 assert.equal(doctorSummary({scanned:-1,totalFindings:0}),null);
});

test('Media Doctor requires manual scanning and private page navigation',()=>{
 const html=readFileSync('src/dashboard.html','utf8');
 const entry=readFileSync('src/web/entry.js','utf8');
 const account=readFileSync('src/web/js/account.js','utf8');
 const doctor=readFileSync('src/web/js/media-doctor.js','utf8');
 const app=readFileSync('src/app.rs','utf8');
 assert.match(html,/href="#doctor"/);
 assert.match(html,/data-page="doctor"/);
 for(const id of ['doctor-refresh','doctor-status','doctor-summary','doctor-findings','doctor-source','doctor-severity','doctor-kind','doctor-more'])assert.match(html,new RegExp('id="'+id+'"'));
 assert.match(entry,/createDoctor\(isAuthenticated\)/);
 assert.match(account,/doctor:'Media Doctor'/);
 assert.match(app,/\/web\/js\/media-doctor\.js/);
 assert.match(doctor,/button\.addEventListener\('click',analyzeDoctor\)/);
 assert.doesNotMatch(entry,/analyzeDoctor\(/);
 assert.doesNotMatch(doctor,/innerHTML|outerHTML|insertAdjacentHTML|\.post\(/);
});

test('Capped detail lists do not suppress aggregate categories or claim empty filters are complete',()=>{
 const js=readFileSync('src/web/js/media-doctor.js','utf8');
 assert.match(js,/Object\.keys\(results\[source\]\?\.byKind\|\|\{\}\)/);
 assert.match(js,/Aucun détail disponible pour ce filtre/);
 assert.match(js,/selected\.some\(name=>errors\?\.\[name\]/);
 assert.match(js,/available\.some\(name=>doctorSummary\(results\[name\]\)\.incomplete\)/);
 assert.match(js,/bySeverity\?\.warning\?\?0/);
 assert.match(js,/bySeverity\?\.information\?\?0/);
});

test('Media Doctor aggregates real categories beyond capped details',async()=>{
 const {doctorTotals}=await import('../src/web/js/media-doctor.js');
 const totals=doctorTotals({
  radarr:{scanned:6660,totalFindings:266,findings:[],bySeverity:{information:266,warning:0},byKind:{unknown_resolution:266}},
  sonarr:{scanned:91202,totalFindings:4115,findings:[{kind:'unknown_resolution',severity:'information'}],bySeverity:{information:4115,warning:0},byKind:{unknown_resolution:4100,unknown_codec:15},incomplete:false}
 });
 assert.deepEqual(totals,{warning:0,information:4381,byKind:{unknown_codec:15,unknown_resolution:4366},limited:true,incomplete:false});
 assert.deepEqual(doctorTotals({radarr:null,sonarr:null}),{warning:0,information:0,byKind:{},limited:false,incomplete:false});
});

test('Media Doctor has dedicated compact findings without blank poster slots',()=>{
 const html=readFileSync('src/dashboard.html','utf8');
 const js=readFileSync('src/web/js/media-doctor.js','utf8');
 const css=readFileSync('src/dashboard.css','utf8');
 assert.match(html,/id="doctor-overview"/);
 assert.match(js,/function findingRow\(item\)/);
 assert.doesNotMatch(js,/historyRow\(/);
 assert.match(js,/\.sort\(\(a,b\)=>/);
 assert.match(css,/#doctor-findings \.doctor-row/);
 assert.doesNotMatch(js,/innerHTML|outerHTML|insertAdjacentHTML/);
});

test('Sonarr diagnostic displays truthful per-series coverage only when available',async()=>{
 const {doctorSeriesCoverage}=await import('../src/web/js/media-doctor.js');
 assert.deepEqual(doctorSeriesCoverage({seriesScanned:94,seriesTotal:100}),{scanned:94,total:100});
 assert.deepEqual(doctorSeriesCoverage({seriesScanned:0,seriesTotal:0}),{scanned:0,total:0});
 assert.equal(doctorSeriesCoverage({seriesScanned:105,seriesTotal:100}),null);
 assert.equal(doctorSeriesCoverage({seriesScanned:-1,seriesTotal:100}),null);
 assert.equal(doctorSeriesCoverage({seriesScanned:0}),null);
 assert.equal(doctorSeriesCoverage(null),null);
 const js=readFileSync('src/web/js/media-doctor.js','utf8');
 assert.match(js,/doctorSeriesCoverage\(payload\)/);
 assert.match(js,/séries parcourues/);
});

test('Empty filtered result never claims absent findings when summaries are bounded',async()=>{
 const {doctorEmptyFilter}=await import('../src/web/js/media-doctor.js');
 const results={
  radarr:{scanned:9,totalFindings:8,findings:[{kind:'unknown_codec',severity:'information'}],
   byKind:{unknown_codec:7,zero_size:1},bySeverity:{information:7,warning:1}},
  sonarr:{scanned:0,totalFindings:0,findings:[],incomplete:true,byKind:{},bySeverity:{}}
 };
 assert.match(doctorEmptyFilter(results,'radarr','warning','zero_size'),/limitée ou partielle/);
 assert.match(doctorEmptyFilter(results,'sonarr','all','all'),/limitée ou partielle/);
 assert.equal(doctorEmptyFilter({radarr:null},'radarr','all','all'), 'Aucune analyse effectuée.');
 assert.match(doctorEmptyFilter({radarr:null},'radarr','all','all',{radarr:'unavailable'}),/indisponibles/);
 assert.equal(doctorEmptyFilter({radarr:{scanned:2,totalFindings:0,findings:[],byKind:{},bySeverity:{}}},'radarr','all','all'),'Aucune anomalie dans ce filtre.');
 assert.match(doctorEmptyFilter({radarr:{scanned:2,totalFindings:1,byKind:{zero_size:1},bySeverity:{warning:1}}},'radarr','warning','zero_size'),/limitée ou partielle/);
 assert.match(doctorEmptyFilter({radarr:{scanned:2,totalFindings:1,findings:null,byKind:{zero_size:1},bySeverity:{warning:1}}},'radarr','warning','zero_size'),/limitée ou partielle/);

});

test('Incomplete or missing diagnostic source cannot be presented as clean',async()=>{
 const {doctorEmptyFilter}=await import('../src/web/js/media-doctor.js');
 const clean={scanned:100,totalFindings:0,findings:[],byKind:{},bySeverity:{warning:0,information:0}};
 assert.match(doctorEmptyFilter({radarr:clean,sonarr:null},'all','all','all'),/limitée ou partielle/);
 assert.equal(doctorEmptyFilter({radarr:clean,sonarr:null},'radarr','all','all'),'Aucune anomalie dans ce filtre.');
 assert.match(doctorEmptyFilter({radarr:clean},'all','all','all',{sonarr:'unavailable'}),/limitée ou partielle/);
 assert.match(doctorEmptyFilter({radarr:clean},'radarr','information','unknown_codec'),/limitée ou partielle/);
 assert.match(doctorEmptyFilter({radarr:{...clean,totalFindings:1,findings:[{kind:'unknown_codec',severity:'information'}],byKind:{unknown_codec:1},bySeverity:{information:1}}},'radarr','warning','unknown_codec'),/limitée ou partielle/);
});

test('No zero-result summary is shown before any source finishes scanning',()=>{
 const js=readFileSync('src/web/js/media-doctor.js','utf8');
 assert.match(js,/const hasResult=Object\.values\(results\)\.some\(payload=>doctorSummary\(payload\)\)/);
 assert.match(js,/if\(hasResult\)\{/);
 assert.match(js,/overview\.replaceChildren\(\)/);
});


test('Plex watch observations never treat absent counters as proof of never watched',async()=>{
 const {plexWatchObservation}=await import('../src/web/js/media-doctor.js');
 const media=[{parts:[{size:5_000_000_000}]}];
 const missing=plexWatchObservation({id:'3',type:'movie',title:'Film',media});
 assert.equal(missing.kind,'unknown_counter');
 assert.equal(missing.size,5_000_000_000);
 assert.equal(plexWatchObservation({id:'3',type:'movie',viewCount:2,media}),null);
 assert.equal(plexWatchObservation({id:'3',type:'movie',viewCount:0,media}).kind,'zero_declared');
 assert.equal(plexWatchObservation({id:'3',type:'movie',viewCount:0,media:[...media,...media]}).size,null);
 assert.equal(plexWatchObservation({id:'3',type:'show',viewCount:0}),null);
 assert.equal(plexWatchObservation({id:'../../bad',type:'movie',viewCount:0}),null);
 assert.equal(plexWatchObservation(null),null);
});
test('Plex watch audit requires a separate explicit click and has bounded coverage',()=>{
 const html=readFileSync('src/dashboard.html','utf8');
 const js=readFileSync('src/web/js/media-doctor.js','utf8');
 for(const id of ['doctor-watch-refresh','doctor-watch-status','doctor-watch-summary','doctor-watch-list','doctor-watch-more'])
  assert.match(html,new RegExp('id="'+id+'"'));
 assert.match(js,/watchButton.addEventListener\('click',scanWatch\)/);
 assert.match(js,/WATCH_MAX_PAGES=40/);
 assert.match(js,/couverture incomplète/);
 assert.match(js,/Aucune suppression/);
 assert.doesNotMatch(js,/innerHTML|outerHTML|insertAdjacentHTML/);
});
