import {translate as tr,currentLocale} from './i18n.js';
import {monitoringHistory} from './dom.js';
export function graphValue(sample,source,metric){
 const sources=source==='all'?['plex','quven']:[source];
 const values=sources.map(s=>sample[s]?.[metric]);
 return values.every(v=>Number.isFinite(v)&&v>=0)?values.reduce((a,b)=>a+b,0):null;
}
const chartReadouts=new WeakMap();

function chartReadout(chart){
 let output=chartReadouts.get(chart);
 if(!output){
  output=document.createElement('p');
  output.className='muted';
  output.setAttribute('aria-live','polite');
  chart.after(output);
  chartReadouts.set(chart,output);
 }
 output.textContent='';
 return output;
}

function inspectTimeline(canvas,positions,describe,maximumDistance=Infinity){
 const output=chartReadout(canvas);
 canvas.tabIndex=positions.length?0:-1;
 if(!positions.length){
  canvas.onpointermove=canvas.onpointerdown=canvas.onfocus=canvas.onkeydown=null;
  return;
 }
 let selected=0;
 const select=index=>{
  selected=Math.max(0,Math.min(index,positions.length-1));
  const description=describe(selected);
  if(output.textContent!==description)output.textContent=description;
 };
 const inspectPointer=event=>{
  const bounds=canvas.getBoundingClientRect();
  const fraction=(event.clientX-bounds.left)/bounds.width;
  let low=0,high=positions.length-1;
  while(low<high){
   const middle=Math.floor((low+high)/2);
   if(fraction>(positions[middle]+positions[middle+1])/2)low=middle+1;
   else high=middle;
  }
  if(Math.abs(fraction-positions[low])>maximumDistance){
   output.textContent=tr('graph.noObservation','Aucune observation à cette date.');
   return;
  }
  select(low);
 };
 canvas.onpointermove=event=>{if(event.pointerType!=='touch')inspectPointer(event);};
 canvas.onpointerdown=inspectPointer;
 canvas.onfocus=()=>select(selected);
 canvas.onkeydown=event=>{
  const target={ArrowLeft:selected-1,ArrowRight:selected+1,Home:0,End:positions.length-1}[event.key];
  if(!Number.isInteger(target))return;
  event.preventDefault();
  select(target);
 };
 output.textContent=tr('graph.instructions','Survolez ou touchez le graphique. Au clavier, utilisez les flèches.');
}

export function technicalAxis(max,whole){
 const target=max/4;
 const power=10**Math.floor(Math.log10(target||1));
 const scale=[1,2,2.5,5,10].find(step=>step*power>=target)*power;
 const step=whole?Math.max(1,Math.ceil(scale)):scale;
 return Array.from({length:Math.max(1,Math.ceil(max/step))+1},(_,i)=>i*step);
}

const TECHNICAL_COLORS={sessions:'#be86f5',transcodes:'#68c6e7',bandwidthMbps:'#edb377',bandwidthKbps:'#edb377'};

export function drawGraph(canvas,samples,source,metric,hours,stride,height=190){
 const ctx=canvas.getContext('2d');
 if(!ctx)return;
 const w=Math.max(230,Math.round(canvas.clientWidth||480)),h=height;
 const ratio=Math.max(1,window.devicePixelRatio||1);
 canvas.width=Math.round(w*ratio);canvas.height=Math.round(h*ratio);
 ctx.setTransform(ratio,0,0,ratio,0,0);
 const theme=getComputedStyle(canvas);
 const grid=theme.getPropertyValue('--cosmic-border').trim()||'#49375a';
 const muted=theme.getPropertyValue('--cosmic-muted').trim()||'#bbaecf';
 const color=TECHNICAL_COLORS[metric]||TECHNICAL_COLORS.sessions;
 const end=Date.now()/1000,start=end-hours*3600;
 const points=samples.filter(s=>Number.isFinite(s.time)&&s.time>=start&&s.time<=end).map(s=>({time:s.time,value:graphValue(s,source,metric)})).sort((a,b)=>a.time-b.time);
 const known=points.filter(p=>p.value!==null);
 ctx.font='11px system-ui';ctx.fillStyle=muted;
 if(!known.length){inspectTimeline(canvas,[]);ctx.fillText('Aucune observation disponible',16,29);return;}
 const whole=metric==='sessions'||metric==='transcodes';
 const ticks=technicalAxis(Math.max(whole?1:0.1,...known.map(p=>p.value)),whole);
 const max=ticks.at(-1),left=40,right=w-12,top=13,bottom=h-28;
 const xAt=time=>left+(time-start)/(end-start)*(right-left);
 const format=new Intl.NumberFormat(currentLocale(),{maximumFractionDigits:2});
 for(const tick of ticks){
  const y=bottom-(bottom-top)*tick/max;
  ctx.strokeStyle=grid;ctx.beginPath();ctx.moveTo(left,y);ctx.lineTo(right,y);ctx.stroke();
  ctx.fillText(format.format(tick),3,y+3);
 }
 const dateFormat=new Intl.DateTimeFormat(currentLocale(),hours>48?{day:'numeric',month:'short'}:{hour:'2-digit',minute:'2-digit'});
 const divisions=w>=380?4:2;
 for(let i=0;i<=divisions;i++){
  const time=start+(end-start)*i/divisions;
  ctx.textAlign=i===0?'left':i===divisions?'right':'center';
  ctx.fillText(i===divisions?'Maintenant':dateFormat.format(time*1000),xAt(time),h-8);
 }
 ctx.textAlign='left';
 const metricLabel={sessions:tr('graph.sessions','Sessions'),transcodes:tr('graph.transcodes','Transcodages'),bandwidthMbps:tr('graph.bandwidth','Débit'),bandwidthKbps:tr('graph.bandwidth','Débit')}[metric]||metric;
 const unit={bandwidthMbps:' Mbit/s',bandwidthKbps:' kbit/s'}[metric]||'';
 const gap=Math.max(90,stride*1.5);
 inspectTimeline(canvas,known.map(p=>xAt(p.time)/w),i=>{
  const point=known[i];
  return new Date(point.time*1000).toLocaleString(currentLocale())+' · '+metricLabel+' '+format.format(point.value)+unit;
 },Math.max(5,gap/(end-start)*(right-left))/w);
 const segments=[];let segment=[],previous=null;
 for(const p of points){
  if(p.value===null||previous!==null&&p.time-previous>gap){
   if(segment.length)segments.push(segment);segment=[];
  }
  if(p.value===null)continue;
  segment.push({x:xAt(p.time),y:bottom-p.value/max*(bottom-top)});
  previous=p.time;
 }
 if(segment.length)segments.push(segment);
 ctx.fillStyle=grid;ctx.globalAlpha=0.25;
 let boundary=left;
 for(const line of segments){
  const first=line[0].x;
  if(first-boundary>2)ctx.fillRect(boundary,top,first-boundary,bottom-top);
  boundary=line.at(-1).x;
 }
 if(right-boundary>2)ctx.fillRect(boundary,top,right-boundary,bottom-top);
 ctx.globalAlpha=1;
 const gradient=ctx.createLinearGradient(0,top,0,bottom);
 gradient.addColorStop(0,color+'48');gradient.addColorStop(1,color+'08');
 for(const line of segments){
  const first=line[0];
  if(line.length===1){ctx.fillStyle=color;ctx.fillRect(first.x-1,first.y-1,2,2);continue;}
  ctx.beginPath();ctx.moveTo(first.x,bottom);
  for(const p of line)ctx.lineTo(p.x,p.y);
  ctx.lineTo(line.at(-1).x,bottom);ctx.closePath();ctx.fillStyle=gradient;ctx.fill();
  ctx.beginPath();ctx.moveTo(first.x,first.y);
  for(const p of line.slice(1))ctx.lineTo(p.x,p.y);
  ctx.strokeStyle=color;ctx.lineWidth=1.5;ctx.stroke();
 }
}
export function recentRankings(results){
 const media=new Map(),users=new Map();
 const add=(map,key,label,source,poster,musicArtwork=null)=>{
  const row=map.get(key)||{label,source,poster,musicArtwork,count:0};
  row.count++;
  if(!row.poster&&poster)row.poster=poster;
  if(!row.musicArtwork?.artist&&musicArtwork?.artist)row.musicArtwork=musicArtwork;
  map.set(key,row);
 };
 for(const result of results){
  for(const item of result.items||[]){
   const source=result.source;
   const id=item.mediaId;
   const row=monitoringHistory(source,item);
   if((typeof id==='string'&&id.trim())||Number.isSafeInteger(id)&&id>0)
    add(media,JSON.stringify([source,id]),row.title,source,row.poster,row.musicArtwork);
   if(source==='plex'&&Number.isSafeInteger(item.accountId)&&item.accountId>=0&&row.user)
    add(users,JSON.stringify([source,item.accountId]),row.user,source,null);
   if(source==='quven'&&typeof item.viewer?.id==='string'&&item.viewer.id.trim()&&row.user)
    add(users,JSON.stringify([source,item.viewer.id]),row.user,source,null);
  }
 }
 const sorted=map=>[...map.values()].sort((a,b)=>b.count-a.count||a.label.localeCompare(b.label)).slice(0,10);
 return {media:sorted(media),users:sorted(users)};
}
export const RANKING_LIMIT=5;
const MEDIA_KINDS={
 movie:'movies',film:'movies',movies:'movies',
 episode:'shows',show:'shows',series:'shows',tvshow:'shows',tvshows:'shows',
 track:'music',artist:'music',album:'music',music:'music',song:'music'
};
/** Groups native playback events without merging source-specific media identities. */
export function mediaKindRankings(results){
 const groups={movies:new Map(),shows:new Map(),music:new Map()};
 for(const result of results){
  if(!Array.isArray(result.items))continue;
  for(const item of result.items){
   if(!item||typeof item!=='object')continue;
   const type=result.source==='plex'?item.type:item.kind;
   const category=typeof type==='string'&&Object.hasOwn(MEDIA_KINDS,type.toLowerCase())
    ?MEDIA_KINDS[type.toLowerCase()]:null;
   if(!category)continue;
   const rawId=item.mediaId;
   if(!(typeof rawId==='string'&&rawId.trim()||Number.isSafeInteger(rawId)&&rawId>0))continue;
   const entry=monitoringHistory(result.source,item);
   const seriesName=result.source==='quven'?(item.series?.title??item.seriesTitle):item.series;
   const series=category==='shows'&&typeof seriesName==='string'&&seriesName.trim()
    ?seriesName.trim():null;
   const parent=result.source==='quven'?item.series?.seriesId:item.posterId;
   const key=JSON.stringify([result.source,series?'series': 'media',series?(parent||series):rawId]);
   const map=groups[category];
   const old=map.get(key);
   if(old){
    old.count++;
    if(!old.poster&&entry.poster)old.poster=entry.poster;
    if(!old.musicArtwork?.artist&&entry.musicArtwork?.artist)old.musicArtwork=entry.musicArtwork;
    continue;
   }
   map.set(key,{label:series||entry.title,source:result.source,poster:entry.poster,musicArtwork:entry.musicArtwork,count:1});
  }
 }
 const sorted=map=>[...map.values()].sort((a,b)=>b.count-a.count||a.label.localeCompare(b.label)).slice(0,RANKING_LIMIT);
 return Object.fromEntries(Object.entries(groups).map(([name,map])=>[name,sorted(map)]));
}
export function historyBreakdown(results){
 const counts=new Map();
 for(const result of results){
  for(const item of result.items||[]){
   const type=result.source==='plex'?item.type:item.kind;
   const label=typeof type==='string'&&type.trim()?type:'inconnu';
   const key=JSON.stringify([result.source,label]);
   const row=counts.get(key)||{source:result.source,label,count:0};
   row.count++;counts.set(key,row);
  }
 }
 return [...counts.values()].sort((a,b)=>b.count-a.count);
}
export function peakHours(samples,source,hours,now=Date.now()/1000){
 const buckets=Array.from({length:24},(_,hour)=>({hour,total:0,count:0}));
 for(const s of samples){
  if(!Number.isFinite(s.time)||s.time<now-hours*3600||s.time>now)continue;
  const value=graphValue(s,source,'sessions');
  if(value===null)continue;
  const b=buckets[new Date(s.time*1000).getHours()];
  b.total+=value;b.count++;
 }
 return buckets.map(b=>({hour:b.hour,count:b.count,average:b.count?b.total/b.count:null}));
}

export const ANALYTICS_KINDS=Object.freeze([
 {key:'movies',label:'Films',color:'#bb84f5'},
 {key:'shows',label:'Séries',color:'#58bdea'},
 {key:'music',label:'Musique',color:'#eca85c'},
 {key:'audiobooks',label:'Livres audio',color:'#e57fa9'},
 {key:'other',label:'Autres',color:'#9fa9bc'}
]);
/** Groups locally archived events by UTC day without interpreting them as unique plays. */
export function analyticsSummary(items){
 const days=new Map(),types=Object.fromEntries(ANALYTICS_KINDS.map(x=>[x.key,0]));
 const sources={plex:0,quven:0};
 for(const item of Array.isArray(items)?items:[]){
  if(!item||!/^\d{4}-\d{2}-\d{2}$/.test(item.date)||!Object.hasOwn(sources,item.source)||
   !Object.hasOwn(types,item.kind)||!Number.isSafeInteger(item.count)||item.count<0)continue;
  const parsedDate=Date.parse(item.date+'T00:00:00Z');
  if(!Number.isFinite(parsedDate)||new Date(parsedDate).toISOString().slice(0,10)!==item.date)continue;
  const row=days.get(item.date)||{date:item.date,counts:Object.fromEntries(ANALYTICS_KINDS.map(x=>[x.key,0]))};
  row.counts[item.kind]+=item.count;types[item.kind]+=item.count;sources[item.source]+=item.count;
  days.set(item.date,row);
 }
 return {days:[...days.values()].sort((a,b)=>a.date.localeCompare(b.date)),types,sources};
}
export function groupAnalyticsTimeline(days,period){
 const length=period==='year'?4:period==='month'?7:10;
 if(length===10)return days;
 const groups=new Map();
 for(const day of days){
  const date=day.date.slice(0,length);
  if(!groups.has(date))groups.set(date,{date,counts:Object.fromEntries(ANALYTICS_KINDS.map(kind=>[kind.key,0]))});
  const group=groups.get(date);
  for(const kind of ANALYTICS_KINDS)group.counts[kind.key]+=day.counts[kind.key];
 }
 return [...groups.values()];
}

/** Draws responsive UTC time series, preserving distinct categories and missing-archive caveats. */
export function drawAnalyticsTimeline(canvas,days,visibleKinds,period='day'){
 const ctx=canvas.getContext('2d');if(!ctx)return;
 const width=Math.max(300,Math.round(canvas.clientWidth||850)),height=260;
 const ratio=Math.max(1,window.devicePixelRatio||1);
 canvas.width=Math.round(width*ratio);canvas.height=Math.round(height*ratio);
 ctx.setTransform(ratio,0,0,ratio,0,0);ctx.clearRect(0,0,width,height);
 const theme=getComputedStyle(canvas);
 const grid=theme.getPropertyValue('--cosmic-border').trim()||'#49375a';
 const muted=theme.getPropertyValue('--cosmic-muted').trim()||'#bbaecf';
 const left=42,right=width-12,top=18,bottom=height-35;
 ctx.font='11px system-ui';ctx.lineWidth=1;
 const visible=ANALYTICS_KINDS.filter(x=>visibleKinds.has(x.key));
 days=groupAnalyticsTimeline(days,period);
 const max=Math.max(1,...days.flatMap(day=>visible.map(k=>day.counts[k.key])));
 for(let i=0;i<5;i++){
  const y=bottom-(bottom-top)*i/4;
  ctx.strokeStyle=grid;ctx.beginPath();ctx.moveTo(left,y);ctx.lineTo(right,y);ctx.stroke();
  ctx.fillStyle=muted;ctx.fillText(String(Math.round(max*i/4)),3,y+3);
 }
 if(!days.length){inspectTimeline(canvas,[]);ctx.fillStyle=muted;ctx.fillText(tr('graph.empty','Aucun événement archivé pour cette période'),left+8,top+35);return;}
 const dates=days.map(({date})=>{
  const [year,month]=date.split('-').map(Number);
  if(period==='year')return year;
  if(period==='month')return year*12+month;
  return Date.parse(date+'T00:00:00Z')/86400000;
 });
 const span=dates.at(-1)-dates[0];
 const xAt=i=>span===0?(left+right)/2:left+(right-left)*(dates[i]-dates[0])/span;
 inspectTimeline(canvas,visible.length?days.map((_,i)=>xAt(i)/width):[],i=>
  [days[i].date,...visible.map(k=>k.label+' '+days[i].counts[k.key])].join(' · '));
 for(const kind of visible){
  ctx.beginPath();let started=false;
  days.forEach((day,i)=>{
   const x=xAt(i),y=bottom-day.counts[kind.key]/max*(bottom-top);
   if(!started||dates[i]-dates[i-1]>1){ctx.moveTo(x,y);started=true;}else ctx.lineTo(x,y);
  });
  ctx.strokeStyle=kind.color;ctx.lineWidth=2;ctx.stroke();
  days.forEach((day,i)=>{
   ctx.beginPath();ctx.arc(xAt(i),bottom-day.counts[kind.key]/max*(bottom-top),2.5,0,Math.PI*2);
   ctx.fillStyle=kind.color;ctx.fill();
  });
 }
 for(let i=0;i<Math.min(days.length,5);i++){
  const n=Math.round(i*(days.length-1)/Math.max(1,Math.min(days.length,5)-1));
  ctx.fillStyle=muted;ctx.fillText(period==='day'?days[n].date.slice(5):days[n].date,Math.max(left,xAt(n)-16),height-12);
 }
}

/** Summarizes observed archive events by UTC hour and Monday-first weekday. */
export function analyticsBuckets(items){
 const buckets=n=>Array.from({length:n},()=>Object.fromEntries(ANALYTICS_KINDS.map(k=>[k.key,0])));
 const hours=buckets(24),weekdays=buckets(7);
 for(const item of Array.isArray(items)?items:[]){
  if(!item||!Object.hasOwn(hours[0],item.kind)||!['plex','quven'].includes(item.source)||
   !Number.isSafeInteger(item.count)||item.count<0||!Number.isInteger(item.hour)||item.hour<0||item.hour>23)continue;
  const date=new Date(item.date+'T00:00:00Z');
  if(!Number.isFinite(date.getTime())||date.toISOString().slice(0,10)!==item.date)continue;
  hours[item.hour][item.kind]+=item.count;
  weekdays[(date.getUTCDay()+6)%7][item.kind]+=item.count;
 }
 return {hours,weekdays};
}
/** Draws stacked event counts, with native accessible labels on each bar. */
export function renderAnalyticsBars(container,buckets,labels,visible){
 const kinds=ANALYTICS_KINDS.filter(k=>visible.has(k.key));
 const output=chartReadout(container);
 const totals=buckets.map(b=>kinds.reduce((sum,k)=>sum+b[k.key],0));
 const max=Math.max(1,...totals);
 container.replaceChildren(...buckets.map((bucket,i)=>{
  const row=document.createElement('div'),label=document.createElement('span'),track=document.createElement('div');
  row.className='analytics-bar-row';label.textContent=labels[i];track.className='analytics-bar-track';
  track.setAttribute('role','img');
  track.setAttribute('aria-label',labels[i]+' : '+kinds.map(k=>k.label+' '+bucket[k.key]).join(', '));
  const description=[labels[i],...kinds.map(k=>k.label+' '+bucket[k.key])].join(' · ');
  track.title=description;
  row.tabIndex=0;
  const show=()=>{if(output.textContent!==description)output.textContent=description;};
  row.addEventListener('focus',show);
  row.addEventListener('pointerenter',show);
  row.addEventListener('click',show);
  for(const kind of kinds){
   const segment=document.createElement('span');segment.style.width=(bucket[kind.key]/max*100)+'%';
   segment.style.backgroundColor=kind.color;track.append(segment);
  }
  const value=document.createElement('span');value.textContent=String(totals[i]);row.append(label,track,value);return row;
 }));
}

/** Converts only observed bandwidth values to decimal Mbit/s, preserving unknowns. */
export function technicalSamples(items,source){
 if(!['plex','quven'].includes(source))return [];
 return (Array.isArray(items)?items:[]).filter(s=>s&&Number.isFinite(s.time)).map(s=>{
  const data=s[source],bandwidth=data?.bandwidthKbps;
  return {time:s.time,[source]:data?{...data,bandwidthMbps:Number.isFinite(bandwidth)&&bandwidth>=0?bandwidth/1000:null}:null};
 });
}

/** Renders source-specific top-ten rankings without exposing archive identity keys. */
export function renderAnalyticsRankings(container,items){
 const rows=(Array.isArray(items)?items:[]).filter(x=>x&&['plex','quven'].includes(x.source)&&typeof x.label==='string'&&Number.isSafeInteger(x.count)&&x.count>0);
 const max=Math.max(1,...rows.map(x=>x.count));
 container.replaceChildren(...['plex','quven'].flatMap(source=>{
  const selected=rows.filter(x=>x.source===source).slice(0,10);
  if(!selected.length)return [];
  const heading=document.createElement('h4');heading.textContent=source==='plex'?'Plex':'Quven';
  return [heading,...selected.map(x=>{
   const row=document.createElement('article'),label=document.createElement('strong'),meta=document.createElement('small');
   const track=document.createElement('div'),fill=document.createElement('div');
   label.textContent=x.label;meta.textContent=tr('graph.events',x.count+' événements',{count:x.count.toLocaleString(currentLocale())});
   track.className='monitoring-analytics-track';fill.className='monitoring-analytics-fill';
   fill.style.width=(x.count/max*100)+'%';track.append(fill);row.append(label,meta,track);return row;
  })];
 }));
 if(!rows.length)container.textContent=tr('graph.noIdentity','Aucune identité documentée pour cette sélection');
}
