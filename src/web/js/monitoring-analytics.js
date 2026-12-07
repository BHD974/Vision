import {monitoringHistory} from './dom.js';
export function graphValue(sample,source,metric){
 const sources=source==='all'?['plex','quven']:[source];
 const values=sources.map(s=>sample[s]?.[metric]);
 return values.every(v=>Number.isFinite(v)&&v>=0)?values.reduce((a,b)=>a+b,0):null;
}
export function drawGraph(canvas,samples,source,metric,hours,stride){
 const ctx=canvas.getContext('2d');
 if(!ctx)return;
 const w=canvas.width,h=canvas.height;
 ctx.clearRect(0,0,w,h);
 const end=Date.now()/1000,start=end-hours*3600;
 const points=samples.filter(s=>Number.isFinite(s.time)&&s.time>=start&&s.time<=end).map(s=>({time:s.time,value:graphValue(s,source,metric)})).sort((a,b)=>a.time-b.time);
 const known=points.filter(p=>p.value!==null);
 if(!known.length){ctx.fillStyle='#b9acc8';ctx.fillText('Aucune observation disponible',20,30);return;}
 const max=Math.max(1,...known.map(p=>p.value));
 const left=45,right=w-12,top=16,bottom=h-28;
 ctx.font='11px system-ui';ctx.lineWidth=1;
 for(let i=0;i<=4;i++){
  const y=bottom-(bottom-top)*i/4;
  ctx.strokeStyle='#39264d';ctx.beginPath();ctx.moveTo(left,y);ctx.lineTo(right,y);ctx.stroke();
  ctx.fillStyle='#b9acc8';ctx.fillText(Number((max*i/4).toPrecision(3)).toString(),4,y+3);
 }
 ctx.fillStyle='#b9acc8';
 ctx.fillText(new Date(start*1000).toLocaleString('fr-FR',hours>48?{day:'numeric',month:'short',year:'2-digit'}:{hour:'2-digit',minute:'2-digit'}),left,h-7);
 ctx.fillText('Maintenant',w-75,h-7);
 const segments=[];let segment=[],previous=null;
 for(const p of points){
  if(p.value===null||previous!==null&&p.time-previous>Math.max(90,stride*1.5)){
   if(segment.length)segments.push(segment);segment=[];previous=null;
  }
  if(p.value===null)continue;
  segment.push({x:left+(p.time-start)/(end-start)*(right-left),y:bottom-p.value/max*(bottom-top)});
  previous=p.time;
 }
 if(segment.length)segments.push(segment);
 const gradient=ctx.createLinearGradient(0,top,0,bottom);
 gradient.addColorStop(0,'#b54df680');gradient.addColorStop(1,'#8b2de508');
 for(const line of segments){
  if(line.length>1){
   ctx.beginPath();ctx.moveTo(line[0].x,bottom);
   for(const p of line)ctx.lineTo(p.x,p.y);
   ctx.lineTo(line.at(-1).x,bottom);ctx.closePath();ctx.fillStyle=gradient;ctx.fill();
   ctx.beginPath();ctx.moveTo(line[0].x,line[0].y);
   for(const p of line.slice(1))ctx.lineTo(p.x,p.y);
   ctx.strokeStyle='#d17aff';ctx.lineWidth=2;ctx.stroke();
  }
  ctx.fillStyle='#e8b8ff';
  for(const p of line)ctx.fillRect(p.x-1,p.y-1,2,2);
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
