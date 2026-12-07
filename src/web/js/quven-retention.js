const PAGE_SIZE=100;
const UUID=/^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$/i;
const validTime=value=>{
 if(typeof value!=='string')return null;
 const n=Date.parse(value),now=Date.now();
 return Number.isFinite(n)&&n>0&&n<=now?Math.floor(n/1000):null;
};

/** Validates catalogue pagination before rendering or advancing the cursor. */
export function validQuvenPage(data,page,type){
 const kind=type==='movie'?'Movie':type==='show'?'Show':null;
 return Boolean(kind&&data&&Array.isArray(data.items)&&data.items.length<=PAGE_SIZE&&
  data.page===page&&data.pageSize===PAGE_SIZE&&
  Number.isSafeInteger(data.totalCount)&&data.totalCount>=0&&
  data.totalCount>=(page-1)*PAGE_SIZE+data.items.length&&
  data.items.every(x=>x&&x.kind===kind&&UUID.test(x.mediaId)&&
   typeof x.title==='string'&&Number.isSafeInteger(x.fileCount)&&x.fileCount>=0));
}

/** Positive Quven playback evidence only, scoped to native IDs from the same server. */
export function quvenPlaybackEvidence(item,type,history){
 if(!UUID.test(item?.mediaId)||!Array.isArray(history?.items))return {watched:false,last:null};
 const events=history.items.filter(event=>type==='movie'?
  event?.kind==='Movie'&&event.mediaId===item.mediaId:
  event?.kind==='Episode'&&event.series?.seriesId===item.mediaId);
 const dates=events.map(event=>validTime(event.endedUtc)).filter(x=>x!==null);
 return {watched:events.length>0,last:dates.length?Math.max(...dates):null};
}

/** Builds Quven-only observations without asserting full history coverage or physical overlap. */
export function quvenRows(data,type,sourceTitle,history){
 if(!validQuvenPage(data,data?.page,type))return [];
 return data.items.map(item=>{
  const evidence=quvenPlaybackEvidence(item,type,history);
  const bytes=Number.isSafeInteger(item.sizeBytes)&&item.sizeBytes>=0?item.sizeBytes:null;
  return {id:item.mediaId,origin:'quven',title:item.title.slice(0,250),type,
   sourceTitle:String(sourceTitle).slice(0,250),watchStatus:evidence.watched?'observed':'unknown',
   progress:'unknown',total:null,viewed:null,addedAt:validTime(item.addedUtc),
   catalogLastViewed:evidence.last,storageKey:'quven:'+item.mediaId,size:bytes,
   tmdbId:item.tmdbId??null,imdbId:item.imdbId??null,tvdbId:item.tvdbId??null};
 });
}

/** Catalogue identity is type-scoped; conflicting identifiers veto a match. */
export function catalogueMatch(plexIds, candidate, type){
 if(!['movie','show'].includes(type)||!Array.isArray(plexIds)||!candidate)return false;
 let matched=false;
 for(const [field,prefix] of [['tmdbId','tmdb'],['imdbId','imdb'],['tvdbId','tvdb']]){
  const value=candidate[field];
  if(prefix==='imdb'?typeof value!=='string'||!/^tt[0-9]+$/.test(value):
   !Number.isSafeInteger(value)||value<=0)continue;
  const known=[...new Set(plexIds.filter(id=>typeof id==='string'&&id.startsWith(prefix+'://')))];
  if(!known.length)continue;
  if(known.length!==1||known[0]!==prefix+'://'+value)return false;
  matched=true;
 }
 return matched;
}

/** Cross-server evidence is positive only; ambiguous native identities are rejected. */
export function crossQuvenEvidence(plexIds,type,history){
 const matches=new Map(),conflicts=new Set();
 for(const event of Array.isArray(history?.items)?history.items:[]){
  const candidate=type==='movie'&&event?.kind==='Movie'?event:
   type==='show'&&event?.kind==='Episode'?event.series:null;
  const id=type==='movie'?candidate?.mediaId:candidate?.seriesId;
  if(!UUID.test(id))continue;
  if(!catalogueMatch(plexIds,candidate,type)){
   if(Array.isArray(plexIds)&&[['tmdbId','tmdb'],['imdbId','imdb'],['tvdbId','tvdb']].some(([field,prefix])=>candidate[field]!=null&&plexIds.some(x=>typeof x==='string'&&x.startsWith(prefix+'://')&&x!==prefix+'://'+candidate[field])))conflicts.add(id);
   continue;
  }
  const last=validTime(event.endedUtc);
  matches.set(id,Math.max(matches.get(id)??0,last??0));
 }
 if(matches.size!==1||[...matches.keys()].some(id=>conflicts.has(id)))return {watched:false,last:null};
 return {watched:true,last:[...matches.values()][0]||null};
}

/** Offset pagination: retain evidence without claiming a stable history snapshot. */
export function quvenHistoryNext(history){
 if(!Array.isArray(history?.items)||history.limit!==50||!Number.isSafeInteger(history.offset)||history.offset<0||history.offset%50!==0||!Number.isSafeInteger(history.totalCount))return null;
 const next=history.offset+50;
 return next<history.totalCount&&next<=10000000?next:null;
}
export function extendQuvenHistory(history,page){
 const next=quvenHistoryNext(history);
 if(next===null||page?.offset!==next||page.limit!==50||!Array.isArray(page.items)||page.items.length>50||!Number.isSafeInteger(page.totalCount)||page.totalCount<next+page.items.length)throw Error('Historique Quven incohérent');
 // No event ID is exposed: retain rows rather than collapse distinct profile plays.
 return {...page,items:[...history.items,...page.items]};
}

/** Merge only reciprocal unique catalogue matches; never infer shared physical files. */
export function consolidateCatalogue(rows){
 const plex=rows.filter(x=>x.origin!=='quven'),quven=rows.filter(x=>x.origin==='quven');
 const matches=p=>quven.filter(q=>p.type===q.type&&catalogueMatch(p.externalIds,q,p.type));
 const used=new Set();
 const result=plex.map(p=>{
  const candidates=matches(p);
  if(candidates.length!==1)return p;
  const q=candidates[0];
  if(plex.filter(x=>x.type===q.type&&catalogueMatch(x.externalIds,q,x.type)).length!==1)return p;
  used.add(q);
  return {...p,sourceTitle:p.sourceTitle+' + '+q.sourceTitle,
   quvenObserved:p.quvenObserved||q.watchStatus==='observed',
   watchStatus:p.watchStatus==='observed'||q.watchStatus==='observed'?'observed':p.watchStatus,
   lastViewed:Math.max(p.lastViewed??0,q.lastViewed??0)||null};
 });
 return [...result,...quven.filter(q=>!used.has(q))];
}
