const {test}=require('node:test');
const assert=require('node:assert/strict');
const {bindNasMonitoring,nasMonitoringSummary}=require('../src/web/js/integration-settings.js');

test('monitoring dialog requires local status and explicit activation; late replies are discarded',async t=>{
 const nodes=new Map();
 const element=id=>{
  if(!nodes.has(id))nodes.set(id,{id,events:{},value:'',checked:false,disabled:false,textContent:'',open:true,
   addEventListener(name,fn){this.events[name]=fn;}});
  return nodes.get(id);
 };
 const previous={document:global.document,fetch:global.fetch,confirm:global.confirm};
 t.after(()=>Object.assign(global,previous));
 global.document={getElementById:element,querySelector:()=>element('open')};
 let authenticated=true,allow=false,resolve;
 const requests=[];
 global.confirm=()=>allow;
 const response={intervalSeconds:900,alerts:{enabled:false,thresholdPercent:10},dsm:{enabled:false,state:'disabled'},unraid:{enabled:false,state:'disabled'},truenas:{enabled:false,state:'disabled'}};
 global.fetch=async(path,options)=>{
  requests.push({path,options});
  if(requests.length===3)return new Promise(r=>resolve=r);
  return Response.json(response);
 };
 const clear=bindNasMonitoring(()=>authenticated);
 const node=name=>element('nas-monitor-'+name);
 assert.equal(node('save').disabled,true);
 await node('save').events.click();
 assert.equal(requests.length,0);
 await node('refresh').events.click();
 assert.equal(requests[0].options.method,undefined);
 assert.equal(node('save').disabled,false);
 node('dsm').checked=true;
 await node('save').events.click();
 assert.equal(requests.length,1);
 allow=true;
 await node('save').events.click();
 assert.deepEqual(JSON.parse(requests[1].options.body),{dsm:true,unraid:false,truenas:false,intervalSeconds:900,alerts:{enabled:false,thresholdPercent:10}});
 node('alerts').checked=true;node('threshold').value='100';
 await node('save').events.click();
 assert.equal(requests.length,2);
 node('threshold').value='25';allow=false;
 await node('save').events.click();
 assert.equal(requests.length,2);
 const late=node('refresh').events.click();
 authenticated=false;clear();
 assert.equal(requests[2].options.signal.aborted,true);
 resolve(Response.json({...response,dsm:{enabled:true,state:'scheduled'}}));
 await late;
 assert.equal(node('dsm').checked,false);
 assert.equal(node('save').disabled,true);
 assert.equal(node('dsm-status').textContent,'');
 assert.ok(requests.every(r=>r.path==='/api/settings/nas/monitoring'));
});

test('NAS monitoring summaries show observed capacity, not private fields or invented totals',()=>{
 const share={name:'private',additional:{volume_status:{totalspace:100,freespace:0,readonly:true}}};
 const slot={enabled:true,state:'scheduled',report:{state:'measured',observedAt:1700000000,data:{total:3,shares:[share,share]}}};
 const summary=nasMonitoringSummary('dsm',slot);
 assert.match(summary,/0 \/ 100 B/);
 assert.match(summary,/Couverture partielle/);
 assert.doesNotMatch(summary,/private|200 B/);
 assert.match(nasMonitoringSummary('dsm',{enabled:false,state:'connectionChanged',report:slot.report}),/réactivation requise/);
 assert.doesNotMatch(nasMonitoringSummary('dsm',{...slot,report:{state:'busy'}}),/100 B/);
});

test('TrueNAS scheduled summaries expose only capacity',()=>{
 const slot={enabled:true,state:'scheduled',report:{state:'measured',observedAt:100,data:[{size:100,free:25,name:'private-pool'}]}};
 const summary=nasMonitoringSummary('truenas',slot);
 assert.match(summary,/TrueNAS/);
 assert.match(summary,/100 B/);
 assert.doesNotMatch(summary,/private-pool/);
});
