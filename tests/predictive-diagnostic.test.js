import test from 'node:test';
import assert from 'node:assert/strict';
import { safePredictiveDiagnostic } from '../src/web/js/predictive-diagnostic.js';

test('export contains only safe aggregated fields, never arbitrary server secrets',()=>{
 const unsafe={source:'plex',coverage:'sufficient',pressure:'review',samples:97,
  spanHours:96,observedPeakSessions:3,observedPeakBandwidthKbps:5000,transcodePercent:70,
  apiKey:'PRIVATE_TOKEN',server:'192.168.50.10',viewer:'Someone',mediaTitle:'PRIVATE_MOVIE',
  items:[{title:'PRIVATE_MOVIE'}]};
 const output=safePredictiveDiagnostic({sources:[unsafe,{source:'quven',coverage:'stale',pressure:'unknown'}],
  password:'SUPER_SECRET',token:'SUPER_SECRET',rawItems:[{title:'PRIVATE_MOVIE'}]});
 const raw=JSON.stringify(output);
 for(const secret of ['PRIVATE_TOKEN','SUPER_SECRET','PRIVATE_MOVIE','Someone','192.168.50.10'])
  assert.equal(raw.includes(secret),false,secret);
 assert.equal(output.sources.length,2);
 assert.equal(output.queues.length,2);
 assert.equal(output.storage.length,2);
 assert.equal(output.tdarr.latestStaged,null);
 assert.equal(output.storage[0].latestBytes,null);
 assert.equal(output.queues[0].coverage,'unknown');
 assert.equal(output.sources[0].samples,97);
 assert.equal(output.sources[0].pressure,'review');
 assert.equal(output.sources[1].coverage,'stale');
 assert.equal(output.readOnly,true);
});
test('malformed and unsupported values are explicit unknown, never healthy zeros',()=>{
 const output=safePredictiveDiagnostic({sources:[{source:'plex',coverage:'confirmed',pressure:'healthy',
   samples:'100',transcodePercent:200,observedPeakSessions:-1}]});
 assert.equal(output.sources[0].coverage,'unknown');
 assert.equal(output.sources[0].pressure,'unknown');
 assert.equal(output.sources[0].samples,null);
 assert.equal(output.sources[0].transcodePercent,null);
 assert.equal(output.sources[0].observedPeakSessions,null);
 assert.equal(output.sources[1].samples,null);
});

test('storage and Tdarr diagnostics reject injected titles, servers, keys and paths',()=>{
 const output=safePredictiveDiagnostic({
  storage:[{source:'radarr',coverage:'sufficient',snapshots:8,spanDays:7,
   latestBytes:123456,observedDeltaBytes:-1200,observedDailyDeltaBytes:-170,
   direction:'decrease_observed',apiKey:'STORAGE_SECRET',serverUrl:'http://PRIVATE_HOST',
   movies:[{title:'PRIVATE_TITLE'}]}],
  queues:[{source:'sonarr',coverage:'sufficient',samples:97,spanHours:96,
   latestQueued:3,peakQueued:9,downloadId:'PRIVATE_HASH'}],
  tdarr:{coverage:'sufficient',pressure:'review',samples:97,spanHours:96,
   latestStaged:21,peakStaged:33,workerName:'PRIVATE_WORKER',token:'PRIVATE_TDARR_KEY'},
  sources:[{source:'plex',coverage:'stale',viewer:'PRIVATE_USER'}]
 });
 const serialized=JSON.stringify(output);
 for(const secret of ['STORAGE_SECRET','PRIVATE_HOST','PRIVATE_TITLE','PRIVATE_HASH',
  'PRIVATE_WORKER','PRIVATE_TDARR_KEY','PRIVATE_USER']){
  assert.equal(serialized.includes(secret),false,secret);
 }
 assert.equal(output.storage[0].observedDeltaBytes,-1200);
 assert.equal(output.queues[1].latestQueued,3);
 assert.equal(output.tdarr.latestStaged,21);
 assert.equal(output.sources[0].coverage,'stale');
});
test('incomplete storage cannot export arbitrary previous size observations',()=>{
 const output=safePredictiveDiagnostic({storage:[
  {source:'radarr',coverage:'insufficient',latestBytes:888888,
   observedDeltaBytes:777777,observedDailyDeltaBytes:666666,direction:'growth_observed'}
 ]});
 assert.equal(output.storage[0].latestBytes,null);
 assert.equal(output.storage[0].observedDeltaBytes,null);
 assert.equal(output.storage[0].direction,'unknown');
});

test('ambiguous sources and unsupported pressure remain unknown',()=>{
 const output=safePredictiveDiagnostic({sources:[{source:'plex',coverage:'sufficient',pressure:'review'},{source:'plex',coverage:'sufficient',pressure:'no_observed_signal'}],queues:[{source:'radarr',coverage:'stale',pressure:'no_observed_signal'}],tdarr:{coverage:'insufficient',pressure:'review'}});
 assert.equal(output.sources[0].coverage,'unknown');
 assert.equal(output.sources[0].pressure,'unknown');
 assert.equal(output.queues[0].pressure,'unknown');
 assert.equal(output.tdarr.pressure,'unknown');
});
