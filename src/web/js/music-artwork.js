/** Only artist + album identities can receive a catalogue artwork fallback. */
export function musicArtworkIdentity(item) {
 const kind=String(item?.type||'').toLowerCase();
 if(!['track','album'].includes(kind))return null;
 const artist=typeof item.artist==='string'?item.artist.trim():'';
 const album=typeof item.album==='string'?item.album.trim():'';
 return artist&&album&&artist.length<=150&&album.length<=150?{artist,album}:null;
}
async function lookupMusicArtworkResult(item,read) {
 const identity=musicArtworkIdentity(item);
 if(!identity)return {image:null,reason:'ineligible'};
 try {
  const path='/api/deezer/album-artwork?'+new URLSearchParams(identity);
  const response=await read(path);
  const reason=response?.matchReason;
  if(response?.matched===true && response.source==='deezer' && typeof response.imageUrl==='string')
   return {image:response.imageUrl,reason:'matched'};
  if(['conflicting_covers','invalid_cover','no_exact_match'].includes(reason))
   return {image:null,reason};
  return {image:null,reason:'missing'};
 }catch{return {image:null,reason:'request_error'};}
}
export async function lookupMusicArtwork(item,read) {
 return (await lookupMusicArtworkResult(item,read)).image;
}
export async function fillMusicArtwork(items,read,max=8) {
 const pending=new Map();
 for(const item of items) {
  if(item.posterId||!musicArtworkIdentity(item))continue;
  const {artist,album}=musicArtworkIdentity(item);
  const key=JSON.stringify([artist.toLowerCase(),album.toLowerCase()]);
  if(!pending.has(key)&&pending.size<max)pending.set(key,lookupMusicArtwork(item,read));
 }
 const resolved=new Map(await Promise.all([...pending].map(async ([key,p])=>[key,await p])));
 for(const item of items) {
  if(item.posterId)continue;
  const identity=musicArtworkIdentity(item);
  if(!identity)continue;
  const image=resolved.get(JSON.stringify([identity.artist.toLowerCase(),identity.album.toLowerCase()]));
  if(image)item.posterUrl=image;
 }
 return items;
}
/** Bounded, deduplicated artwork requests with retryable negative caching. */
export function createMusicArtworkLoader(read,max=128,now=Date.now) {
 const cache=new Map();
 const queue=[];
 const concurrency=3, positiveTtl=1800000, negativeTtl=60000;
 const stats={lookups:0,matched:0,missing:0,cacheHits:0,queued:0,ineligible:0,capacityRejected:0,requestErrors:0,ambiguous:0,invalidCover:0,noExactMatch:0};
 const storageKey='vision.artwork.observations.v1';
 const persistedKeys=['lookups','matched','missing','cacheHits','ineligible','capacityRejected','requestErrors','ambiguous','invalidCover','noExactMatch'];
 try{
  const saved=JSON.parse(globalThis.sessionStorage?.getItem(storageKey)||'null');
  if(saved&&Number.isFinite(saved.at)&&now()-saved.at>=0&&now()-saved.at<3600000)
   for(const key of persistedKeys)if(Number.isSafeInteger(saved[key])&&saved[key]>=0)stats[key]=saved[key];
 }catch{ /* Storage may be disabled. */ }
 function persist(){
  try{
   const snapshot=Object.fromEntries(persistedKeys.map(key=>[key,stats[key]]));
   globalThis.sessionStorage?.setItem(storageKey,JSON.stringify({...snapshot,at:now()}));
  }catch{ /* Diagnostics must not interrupt playback monitoring. */ }
 }
 let active=0, generation=0;
 function drain(){
  while(active<concurrency&&queue.length){
   const job=queue.shift();
   const jobGeneration=generation;
   stats.queued--;
   active++;
   stats.lookups++;
   void lookupMusicArtworkResult(job.item,read).then(({image,reason})=>{
    if(jobGeneration!==generation){job.resolve(null);return;}
    job.entry.until=now()+(image?positiveTtl:negativeTtl);
    if(image)stats.matched++;else stats.missing++;
    if(reason==='request_error')stats.requestErrors++;
    if(reason==='conflicting_covers')stats.ambiguous++;
    if(reason==='invalid_cover')stats.invalidCover++;
    if(reason==='no_exact_match')stats.noExactMatch++;
    persist();
    job.resolve(image);
   }).finally(()=>{active--;drain();});
  }
 }
 const load=item=>{
  const identity=musicArtworkIdentity(item);
  if(!identity){stats.ineligible++;persist();return Promise.resolve(null);}
  const key=JSON.stringify([identity.artist.toLowerCase(),identity.album.toLowerCase()]);
  const existing=cache.get(key);
  if(existing&&existing.until>now()){
   stats.cacheHits++;persist();
   return existing.promise;
  }
  if(existing)cache.delete(key);
  if(cache.size>=max){
   const settled=[...cache].find(([,entry])=>Number.isFinite(entry.until));
   if(!settled){stats.capacityRejected++;persist();return Promise.resolve(null);}
   cache.delete(settled[0]);
  }
  const entry={until:Infinity,promise:null};
  entry.promise=new Promise(resolve=>{
   queue.push({item:{type:item.type,...identity},entry,resolve});
   stats.queued++;
  });
  cache.set(key,entry);
  drain();
  return entry.promise;
 };
 load.clear=()=>{
  generation++;
  cache.clear();
  for(const job of queue.splice(0))job.resolve(null);
  Object.assign(stats,{lookups:0,matched:0,missing:0,cacheHits:0,queued:0,ineligible:0,capacityRejected:0,requestErrors:0,ambiguous:0,invalidCover:0,noExactMatch:0});
  persist();
 };
 // Aggregate counts only: no media identity, titles, service URLs or tokens.
 load.diagnostics=()=>({schemaVersion:1,mode:'local-observation',readOnly:true,
  scope:'current_browser_session',aggregateRetentionSeconds:3600,capacity:max,concurrency,
  cacheEntries:cache.size,activeLookups:active,queuedLookups:stats.queued,
  attempts:stats.lookups,matched:stats.matched,missing:stats.missing,cacheHits:stats.cacheHits,ineligible:stats.ineligible,capacityRejected:stats.capacityRejected,requestErrors:stats.requestErrors,ambiguous:stats.ambiguous,invalidCover:stats.invalidCover,noExactMatch:stats.noExactMatch});
 return load;
}
