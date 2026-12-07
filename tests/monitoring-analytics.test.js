const {test}=require('node:test');
const assert=require('node:assert/strict');

test('archived daily analytics preserve source counts and audiobook separation',async()=>{
 const {analyticsSummary}=await import('../src/web/js/monitoring-analytics.js');
 const rows=[
  {date:'2026-12-01',source:'plex',kind:'movies',count:2},
  {date:'2026-12-01',source:'quven',kind:'movies',count:1},
  {date:'2026-12-01',source:'plex',kind:'audiobooks',count:3},
  {date:'2026-12-02',source:'quven',kind:'music',count:4},
  {date:'2026-12-02',source:'unknown',kind:'music',count:99},
  {date:'2026-12-02',source:'plex',kind:'music',count:-1},
  {date:'2026-99-99',source:'plex',kind:'music',count:5}
 ];
 const summary=analyticsSummary(rows);
 assert.deepEqual(summary.sources,{plex:5,quven:5});
 assert.equal(summary.types.audiobooks,3);
 assert.equal(summary.types.music,4);
 assert.equal(summary.days.length,2);
 assert.equal(summary.days[0].counts.movies,3);
 assert.equal(summary.days[0].counts.audiobooks,3);
 assert.equal(summary.days[1].counts.music,4);
});

test('Analytics panel is the second Monitoring section and remains independently hideable',()=>{
 const html=require('node:fs').readFileSync('src/dashboard.html','utf8');
 assert.match(html,/data-vision-module="active-playback"[^]*?<\/section><section class="panel monitoring-analytics-panel" data-vision-module="analytics-charts" data-integration="plex,quven">/);
 assert.match(html,/id="analytics-source"/);
 assert.match(html,/id="analytics-days"/);
 assert.match(html,/couverture historique non exhaustive/i);
});

test('hour and weekday buckets use UTC and preserve categories',async()=>{
 const {analyticsBuckets}=await import('../src/web/js/monitoring-analytics.js');
 const rows=[
  {date:'2026-12-07',hour:22,source:'plex',kind:'movies',count:3},
  {date:'2026-12-07',hour:22,source:'quven',kind:'audiobooks',count:2},
  {date:'2026-12-06',hour:0,source:'plex',kind:'music',count:4},
  {date:'2026-12-07',hour:24,source:'plex',kind:'movies',count:99}
 ];
 const {hours,weekdays}=analyticsBuckets(rows);
 assert.equal(hours[22].movies,3);
 assert.equal(hours[22].audiobooks,2);
 assert.equal(weekdays[0].movies,3);
 assert.equal(weekdays[6].music,4);
 assert.equal(hours[0].music,4);
});

test('technical samples preserve unknown bandwidth and source isolation',async()=>{
 const {technicalSamples,graphValue}=await import('../src/web/js/monitoring-analytics.js');
 const rows=technicalSamples([{time:1,plex:{bandwidthKbps:2500,sessions:2},quven:{bandwidthKbps:999}},
  {time:2,plex:{bandwidthKbps:null}},{time:3,plex:{bandwidthKbps:0}},{time:4}], 'plex');
 assert.equal(graphValue(rows[0],'plex','bandwidthMbps'),2.5);
 assert.equal(graphValue(rows[1],'plex','bandwidthMbps'),null);
 assert.equal(graphValue(rows[2],'plex','bandwidthMbps'),0);
 assert.equal(graphValue(rows[3],'plex','bandwidthMbps'),null);
 assert.equal(graphValue(rows[0],'quven','bandwidthMbps'),null);
});

test('console analytics reports archive contract without exporting identities',async()=>{
 const {analyticsReport}=await import('../src/web/js/console.js');
 const result=await analyticsReport(async path=>path.includes('/analytics?')?
  {schemaVersion:1,days:7,source:'all',availableSources:['plex'],items:[{source:'plex',kind:'movies',hour:3,count:1}],rankings:{users:[{label:'Private user'}]}}:
  {items:[],intervalSeconds:60},new AbortController().signal);
 assert.deepEqual(result.checks.map(x=>x.status),['PASS','PASS','WARN']);
 assert.equal(JSON.stringify(result).includes('Private user'),false);
});

test('timeline groups observed days by calendar month and year',async()=>{
 const {analyticsSummary,groupAnalyticsTimeline}=await import('../src/web/js/monitoring-analytics.js');
 const {days}=analyticsSummary(['2025-12-31','2026-01-01','2026-01-03','2026-03-01'].map(date=>({date,source:'plex',kind:'movies',count:1})));
 assert.equal(groupAnalyticsTimeline(days,'day'),days);
 const values=groups=>groups.map(({date,counts})=>[date,counts.movies]);
 assert.deepEqual(values(groupAnalyticsTimeline(days,'month')),[['2025-12',1],['2026-01',2],['2026-03',1]]);
 assert.deepEqual(values(groupAnalyticsTimeline(days,'year')),[['2025',1],['2026',3]]);
});

test('interactive timeline selects the displayed aggregate through pointer and keyboard',async t=>{
 const {analyticsSummary,drawAnalyticsTimeline}=await import('../src/web/js/monitoring-analytics.js');
 const readout={textContent:'',setAttribute(){}};
 const globals={document:{createElement:()=>readout},window:{devicePixelRatio:1},getComputedStyle:()=>({getPropertyValue:()=>''})};
 for(const [name,value] of Object.entries(globals)){
  const descriptor=Object.getOwnPropertyDescriptor(globalThis,name);
  Object.defineProperty(globalThis,name,{value,configurable:true});
  t.after(()=>descriptor?Object.defineProperty(globalThis,name,descriptor):delete globalThis[name]);
 }
 const context={setTransform(){},clearRect(){},beginPath(){},moveTo(){},lineTo(){},stroke(){},fillText(){},arc(){},fill(){}};
 const canvas={
  clientWidth:500,getContext:()=>context,getBoundingClientRect:()=>({left:0,width:500}),
  after:node=>assert.equal(node,readout)
 };
 const {days}=analyticsSummary([
  {date:'2026-01-03',source:'plex',kind:'movies',count:2},
  {date:'2026-01-07',source:'plex',kind:'movies',count:3},
  {date:'2026-03-20',source:'quven',kind:'movies',count:4}
 ]);
 const kinds=new Set(['movies']);
 drawAnalyticsTimeline(canvas,days,kinds,'month');
 canvas.onfocus();
 assert.equal(readout.textContent,'2026-01 · Films 5');
 canvas.onkeydown({key:'ArrowRight',preventDefault(){}});
 assert.equal(readout.textContent,'2026-03 · Films 4');
 canvas.onpointermove({clientX:42,pointerType:'mouse'});
 assert.equal(readout.textContent,'2026-01 · Films 5');
 canvas.onpointerdown({clientX:488,pointerType:'touch'});
 assert.equal(readout.textContent,'2026-03 · Films 4');
 drawAnalyticsTimeline(canvas,[],kinds);
 assert.equal(canvas.tabIndex,-1);
 assert.equal(canvas.onkeydown,null);
 assert.equal(readout.textContent,'');
});

test('technical axes label count metrics with integers and keep fractional bandwidth',async()=>{
 const {technicalAxis}=await import('../src/web/js/monitoring-analytics.js');
 assert.deepEqual(technicalAxis(1,true),[0,1]);
 assert.deepEqual(technicalAxis(7,true),[0,2,4,6,8]);
 assert.deepEqual(technicalAxis(1.5,false),[0,0.5,1,1.5]);
});
