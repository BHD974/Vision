import {validQuvenPage} from './quven-retention.js';
/** Storage metrics from distinct services must never be added together. */
export function storageSources(radarr,quven,tdarr) {
 const sourceBytes = value => Number.isSafeInteger(value) && value >= 0 ? value : null;
 const radarrBytes = sourceBytes(radarr?.storage?.completeBytes);
 const quvenBytes = sourceBytes(quven?.totalStorageBytes);
 const metrics = Array.isArray(tdarr)?tdarr:Array.isArray(tdarr?.metrics)?tdarr.metrics:null;
 const metric = metrics?.find(v=>v?.id==='totals.spaceSaved') || null;
 const history = metric?.status==='ok' && Number.isFinite(metric.value)
  && metric.value>=0 ? {value:metric.value,unit:typeof metric.unit==='string'?metric.unit:null} : null;
 return {
  combinedBytes:null,
  sources:{
   radarr:{knownBytes:sourceBytes(radarr?.storage?.knownBytes),completeBytes:radarrBytes,
    complete:radarrBytes!==null},
   quven:{reportedBytes:quvenBytes,reportedFiles:sourceBytes(quven?.fileCount),
    coverage:'serveur Quven — total déclaré, sans détail de fichiers'},
   tdarr:{historicalSavings:history,estimatedFutureSavings:null,
    coverage:'historique Tdarr — jamais une prévision'}
  },
  physicalDiskBytes:null,
  duplicatePhysicalFiles:null
 };
}

/** Bounded catalogue review; logical sizes are never physical savings. */
export function quvenStorageReview(pages){
 const unique=new Map();
 for(const {data,type} of pages){
  if(!validQuvenPage(data,data?.page,type))continue;
  for(const item of data.items){
   const key=type+':'+item.mediaId,bytes=Number.isSafeInteger(item.sizeBytes)&&item.sizeBytes>=0?item.sizeBytes:null;
   const previous=unique.get(key);
   if(previous){if(previous.bytes!==bytes)previous.bytes=null;continue;}
   const date=typeof item.addedUtc==='string'?Date.parse(item.addedUtc):NaN;
   unique.set(key,{id:item.mediaId,title:item.title.slice(0,250),type,bytes,
    tmdbId:Number.isSafeInteger(item.tmdbId)&&item.tmdbId>0?item.tmdbId:null,
    addedAt:Number.isFinite(date)&&date>0&&date<=Date.now()?date:null});
  }
 }
 const rows=[...unique.values()],known=rows.filter(x=>x.bytes!==null);
 const sum=known.reduce((n,x)=>n+x.bytes,0);
 return {count:rows.length,unknown:rows.length-known.length,knownBytes:known.length&&Number.isSafeInteger(sum)?sum:null,
  recent:rows.filter(x=>x.addedAt!==null).sort((a,b)=>b.addedAt-a.addedAt).slice(0,10),
  largest:known.filter(x=>x.bytes>0).sort((a,b)=>b.bytes-a.bytes).slice(0,10),physicalBytes:null};
}
const MAX_LIBRARIES=12, MAX_PAGES=60, MAX_PAGES_PER_LIBRARY=10;
const UUID=/^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$/i;
const classifyFailure=error=>{
 const message=String(error?.message??'').toLowerCase();
 return /permission|autorisation|interdit|forbidden|non autoris|cl[eé].*refus|acc[eè]s.*refus|403|401/.test(message)?
  'permission':/invalide|incohérent|invalid|schema|format|json/.test(message)?
  'invalid_response':'unavailable';
};
/** Distinguishes empty, partial, permission and unreachable catalogue inventories. */
export async function scanQuvenStorage(read,active,{pageBudget=MAX_PAGES}={}){
 if(!active())return null;
 let libraries;
 try{libraries=await read('/api/quven/libraries');}
 catch(error){
  if(!active())return null;
  const reason=classifyFailure(error);
  const failures={permission:0,invalid_response:0,unavailable:0};
  failures[reason]=1;
  return {...quvenStorageReview([]),state:reason==='permission'?'permission':'unavailable',
   partial:false,failures,errors:1,libraries:0,pages:0};
 }
 if(!active())return null;
 if(!Array.isArray(libraries?.items))throw Error('Bibliothèques Quven indisponibles');
 const targets=[];
 let skipped=0;
 for(const lib of libraries.items){
  const kind=String(lib?.kind??'').toLowerCase();
  const type=/movie|film/.test(kind)?'movie':/show|series|tv/.test(kind)?'show':null;
  if(!type)continue;
  if(!UUID.test(lib.id)){skipped++;continue;}
  targets.push({id:lib.id,type,page:1});
 }
 const queue=targets.slice(0,MAX_LIBRARIES),pages=[],visited=new Set(),failures={permission:0,invalid_response:0,unavailable:0};
 let partial=targets.length>MAX_LIBRARIES||skipped>0,errors=0,attempts=0;
 const budget=Number.isSafeInteger(pageBudget)?Math.max(1,Math.min(MAX_PAGES,pageBudget)):MAX_PAGES;
 while(queue.length&&attempts<budget){
  if(!active())return null;
  const target=queue.shift();attempts++;
  try{
   const data=await read('/api/quven/items/'+target.id+'/'+target.type+'/'+target.page);
   if(!active())return null;
   if(!validQuvenPage(data,target.page,target.type))throw Error('Inventaire invalide');
   pages.push({data,type:target.type});visited.add(target.id);
   if(target.page*100<data.totalCount){
    if(target.page<MAX_PAGES_PER_LIBRARY)queue.push({...target,page:target.page+1});
    else partial=true;
   }
  }catch(error){
   if(!active())return null;
   failures[classifyFailure(error)]++;
   errors++;partial=true;
  }
 }
 const review=quvenStorageReview(pages);
 const state=pages.length===0&&errors>0?
  (failures.permission>0&&failures.unavailable===0&&failures.invalid_response===0?'permission':'unavailable'):
  pages.length===0&&targets.length===0&&skipped===0?'empty':
  pages.length===0?'partial':
  partial||errors>0||queue.length>0?'partial':
  review.count===0?'empty':'complete';
 return {...review,state,partial:state==='partial',failures,errors,
  libraries:visited.size,pages:pages.length};
}
