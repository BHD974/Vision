import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { intelligenceModel, qualityObservations, playbackObservations } from '../src/web/js/intelligence.js';
test('unconfigured integrations never appear healthy',()=>{
 const result=intelligenceModel({sources:{radarr:'confirmed'},findings:[],totalFindings:0});
 assert.equal(result.incomplete,true);
 assert.ok(result.coverage.some(s=>s.label==='Quven'&&s.state==='non inspectée'));
});
test('bounded presentation preserves observations and omissions',()=>{
 const findings=Array.from({length:50},(_,id)=>({code:'radarr_zero_size',confidence:'high',availability:'confirmed',severity:'warning',evidence:[{source:'radarr',nativeId:id+1}]}));
 const result=intelligenceModel({sources:{radarr:'confirmed'},findings,totalFindings:80,omittedFindings:30,incomplete:true});
 assert.equal(result.entries.length,10);assert.equal(result.hidden,40);
 assert.equal(result.total,80);assert.equal(result.omitted,30);
});
test('malformed summary never masquerades as healthy',()=>{
 const result=intelligenceModel({sources:null,findings:null,totalFindings:-5,incomplete:null});
 assert.equal(result.incomplete,true);assert.equal(result.total,0);
 assert.ok(result.coverage.every(item=>item.state==='non inspectée'));
});
test('a false complete flag cannot hide missing integration evidence',()=>{
 const result=intelligenceModel({sources:{radarr:'confirmed'},findings:[],totalFindings:0,omittedFindings:0,incomplete:false});
 assert.equal(result.incomplete,true);
});
test('invalid finding entries cannot crash rendering or masquerade as confirmed',()=>{
 const findings=[null,5,'hostile',{code:'radarr_zero_size',confidence:'high',availability:'confirmed',severity:'warning',evidence:[{source:'radarr',nativeId:12}]}];
 const result=intelligenceModel({sources:{},findings,totalFindings:4,omittedFindings:0,incomplete:false});
 assert.equal(result.entries.length,1);
 assert.equal(result.omitted,3);
 assert.equal(result.total,4);
 assert.equal(result.incomplete,true);
});

test('an incomplete report keeps bad or partial sources visible',()=>{
 const result=intelligenceModel({
  sources:{radarr:'unavailable',sonarr:'partial'},
  findings:[],totalFindings:0,omittedFindings:0,incomplete:false
 });
 assert.equal(result.incomplete,true);
 assert.ok(result.coverage.some(item=>item.label==='Radarr'&&item.state==='indisponible'));
 assert.ok(result.coverage.some(item=>item.label==='Sonarr'&&item.state==='partielle'));
});

test('unknown codes and hostile proof types are omitted',()=>{
 const findings=[
  {code:'unlisted_code',confidence:'high',evidence:[]},
  {code:'radarr_zero_size',confidence:'high',evidence:null},
  {code:'radarr_zero_size',confidence:'high',evidence:[null]},
  {code:'radarr_zero_size',confidence:'limited',availability:'confirmed',severity:'information',evidence:[{source:'radarr',nativeId:15}]}
 ];
 const result=intelligenceModel({
  sources:{radarr:'confirmed'},findings,totalFindings:4,omittedFindings:0,incomplete:false
 });
 assert.equal(result.entries.length,1);
 assert.equal(result.entries[0].code,'radarr_zero_size');
 assert.equal(result.omitted,3);
 assert.equal(result.incomplete,true);
});

test('contradictory report counters never imply complete evidence',()=>{
 const sources={radarr:'confirmed',sonarr:'confirmed',plex:'confirmed',quven:'confirmed',
  tdarr:'confirmed',rdt:'confirmed',media_doctor:'confirmed',storage_optimizer:'confirmed'};
 const finding={code:'radarr_zero_size',confidence:'high',availability:'confirmed',severity:'warning',evidence:[{source:'radarr',nativeId:7}]};
 const report=intelligenceModel({sources,findings:[finding],totalFindings:1,
  omittedFindings:7,incomplete:false});
 assert.equal(report.total,1);
 assert.equal(report.incomplete,true);
});
test('missing and oversized evidence are excluded',()=>{
 const item={code:'radarr_zero_size',confidence:'high',availability:'confirmed',severity:'warning'};
 const findings=[{...item,evidence:[]},{...item,evidence:Array.from({length:9},(_,id)=>({
  source:'radarr',nativeId:id+1
 }))}];
 const report=intelligenceModel({sources:{},findings,totalFindings:2,omittedFindings:0});
 assert.equal(report.entries.length,0);
 assert.equal(report.omitted,2);
 assert.equal(report.incomplete,true);
});

test('missing observation metadata never implies verified evidence',()=>{
 const findings=[
  {code:'radarr_zero_size',confidence:'high',evidence:[{source:'radarr',nativeId:1}]},
  {code:'radarr_zero_size',confidence:'high',availability:'confirmed',
   severity:'warning',evidence:[{source:'radarr',nativeId:2}]}
 ];
 const model=intelligenceModel({sources:{radarr:'confirmed'},findings,totalFindings:2,
  omittedFindings:0,incomplete:false});
 assert.equal(model.entries.length,1);
 assert.equal(model.omitted,1);
 assert.equal(model.incomplete,true);
});
test('contradictory source states cannot produce complete findings',()=>{
 const sources={radarr:'unavailable',sonarr:'confirmed',plex:'confirmed',quven:'confirmed',
  tdarr:'confirmed',rdt:'confirmed',media_doctor:'confirmed',storage_optimizer:'confirmed'};
 const findings=[{code:'radarr_zero_size',confidence:'high',availability:'confirmed',
  severity:'warning',evidence:[{source:'radarr',nativeId:3}]}];
 const model=intelligenceModel({sources,findings,totalFindings:1,
  omittedFindings:0,incomplete:false});
 assert.equal(model.entries.length,1);
 assert.equal(model.incomplete,true);
});

test('unverified finding never yields a complete report',()=>{
 const sources=Object.fromEntries(['radarr','sonarr','plex','quven','tdarr','rdt',
  'media_doctor','storage_optimizer'].map(source=>[source,'confirmed']));
 const findings=[{code:'radarr_zero_size',availability:'confirmed',
  severity:'warning',confidence:'unverified',evidence:[{source:'radarr',nativeId:42}]}];
 const result=intelligenceModel({sources,findings,totalFindings:1,
  omittedFindings:0,incomplete:false});
 assert.equal(result.entries.length,1);
 assert.equal(result.incomplete,true);
});

test('overstated diagnostic totals cannot appear complete',()=>{
 const sources=Object.fromEntries(['radarr','sonarr','plex','quven','tdarr','rdt',
  'media_doctor','storage_optimizer'].map(source=>[source,'confirmed']));
 const result=intelligenceModel({sources,findings:[],totalFindings:9,
  omittedFindings:0,incomplete:false});
 assert.equal(result.total,9);
 assert.equal(result.incomplete,true);
});

test('Mind Stone uses the shared poster sanitizer, not untrusted direct image URLs',()=>{
 const code=readFileSync(new URL('../src/web/js/intelligence.js',import.meta.url),'utf8');
 assert.match(code,/historyRow\(title,detail,media\.poster\)/);
 assert.doesNotMatch(code,/img\.src=movie\.poster/);
 assert.match(code,/const availableMovies=readMovies\(\)/);
});

test('Sonarr filters and progressive display retain global evidence counts',()=>{
 const findings=Array.from({length:24},(_,i)=>({code:'sonarr_large_series',kind:'opportunity',
  confidence:'limited',availability:'confirmed',severity:'information',
  evidence:[{source:'sonarr',nativeId:i+1}]}));
 const report={sources:{sonarr:'confirmed'},findings,totalFindings:24,omittedFindings:0,incomplete:true};
 const first=intelligenceModel(report,{source:'sonarr',kind:'opportunity'});
 assert.equal(first.entries.length,10);assert.equal(first.hidden,14);assert.equal(first.total,24);
 const next=intelligenceModel(report,{source:'sonarr',kind:'opportunity',limit:20});
 assert.equal(next.entries.length,20);assert.equal(next.hidden,4);
 const other=intelligenceModel(report,{source:'radarr'});
 assert.equal(other.filteredCount,0);assert.equal(other.total,24);
});
test('Mind Stone filtering controls and Sonarr poster data are connected',()=>{
 const html=readFileSync(new URL('../src/dashboard.html',import.meta.url),'utf8');
 const code=readFileSync(new URL('../src/web/js/intelligence.js',import.meta.url),'utf8');
 for(const id of ['intelligence-source-filter','intelligence-kind-filter','intelligence-more']){
  assert.ok(html.includes('id="'+id+'"'));
  assert.ok(code.includes("getElementById('"+id+"')"));
 }
 assert.match(code,/const availableSeries=readSeries\(\)/);
 assert.match(code,/historyRow\(title,detail,media\.poster\)/);
});

test('quality observations reuse effective goals and distinguish unknown from missing',()=>{
 const movies=[{id:1,hasFile:true},{id:2,hasFile:true},{id:3,hasFile:false},{id:4,hasFile:true},{id:4,hasFile:true}];
 const result=qualityObservations(movies,m=>m.id===1?{status:'upgrade',missing:['2160p'],unknown:['IMAX']}:{status:'unknown',missing:[],unknown:['DV']});
 assert.deepEqual(result.map(x=>x.id),[1,2]);
 assert.deepEqual(result[0].missing,['2160p']);assert.deepEqual(result[1].missing,[]);
 assert.deepEqual(result[1].unknown,['DV']);
});

test('Tdarr coverage remains independent of Radarr AV1 evidence',()=>{
 const report={sources:{radarr:'confirmed',tdarr:'partial'},findings:[{code:'radarr_codec_review_candidate',kind:'opportunity',severity:'information',confidence:'limited',availability:'confirmed',evidence:[{source:'radarr',nativeId:1}]}],totalFindings:1,omittedFindings:0,incomplete:true};
 const model=intelligenceModel(report);assert.equal(model.entries.length,1);assert.equal(model.coverage.find(x=>x.label==='Tdarr').state,'partielle');assert.equal(model.incomplete,true);
});

test('playback observations distinguish unknown modes, stale data and zero sessions',()=>{
 const now=100000;
 const result=playbackObservations({items:[{time:now-60,plex:{sessions:2,transcodes:1,bandwidthKbps:4000},quven:{sessions:0,transcodes:0}},{time:now-120,plex:{sessions:3,transcodes:null}},{time:now-90000,plex:{sessions:99,transcodes:99}}]},now);
 assert.equal(result[0].ratio,50);assert.equal(result[0].known,1);assert.equal(result[0].samples,2);
 assert.equal(result[0].peak,4000);assert.equal(result[1].ratio,null);
 assert.equal(playbackObservations(null,now)[0].stale,true);
});

test('priority ranks confirmed warnings first and never promotes contradictory evidence',()=>{
 const base={code:'radarr_zero_size',kind:'anomaly',confidence:'high',availability:'confirmed',severity:'warning'};
 const findings=[{...base,evidence:[{source:'sonarr',nativeId:1}]},{...base,kind:'opportunity',severity:'information',confidence:'limited',evidence:[{source:'radarr',nativeId:2}]},{...base,evidence:[{source:'radarr',nativeId:3}]}];
 const report={sources:{radarr:'confirmed',sonarr:'partial'},findings,totalFindings:3,omittedFindings:0};
 assert.deepEqual(intelligenceModel(report).entries.map(x=>x.priority),['high','review','verify']);
 assert.equal(intelligenceModel(report,{priority:'verify'}).entries[0].evidence[0].nativeId,1);
 assert.equal(intelligenceModel(report,{priority:'verify'}).total,3);
});

test('failed refresh discards stale report and aborts outstanding requests',()=>{
 const code=readFileSync(new URL('../src/web/js/intelligence.js',import.meta.url),'utf8');
 assert.match(code,/current\.abort\(\);lastSuccess=0;lastReport=null;lastPlayback=null/);
});

test('quality observations are withheld when Radarr is not verified',()=>{
 const code=readFileSync(new URL('../src/web/js/intelligence.js',import.meta.url),'utf8');
 assert.match(code,/radarrVerified\?qualityObservations\(availableMovies,assessMovie\):\[\]/);
});

test('prototype names are not recognized as integration coverage',()=>{
 const result=intelligenceModel({sources:{radarr:'constructor',sonarr:'__proto__'},findings:[],totalFindings:0,omittedFindings:0,incomplete:false});
 assert.equal(result.incomplete,true);
 assert.ok(result.coverage.every(item=>item.state==='non inspectée'));
});
