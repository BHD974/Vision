import {apiFetch} from '../api.js';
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

const MAX_SNAPSHOT_ROWS=128;
const MAX_SNAPSHOT_CHARS=1048576;
function capacity(total,free,unit){
 if(!Number.isSafeInteger(total)||total<=0||!Number.isSafeInteger(free)||free<0||free>total)return null;
 return {total,free,unit};
}
function flag(value){return typeof value==='boolean'?value:null;}
function shareCapacity(share){
 const data=share?.additional?.volume_status;
 const size=capacity(data?.totalspace,data?.freespace,'B');
 return size&&{...size,readOnlyVolume:flag(data.readonly)};
}
function poolCapacity(pool){
 const size=capacity(pool?.size,pool?.free,'B');
 const healthy=flag(pool?.healthy),warning=flag(pool?.warning);
 if(!size&&healthy===null&&warning===null)return null;
 return {...(size||{total:null,free:null,unit:'B'}),healthy,warning};
}
function arrayCapacity(array){
 const data=array?.capacity?.kilobytes;
 const integer=value=>typeof value==='string'&&/^(0|[1-9]\d{0,15})$/.test(value)?Number(value):null;
 return capacity(integer(data?.total),integer(data?.free),'kB');
}
/** Projects an explicitly selected response format in memory without disclosing raw fields. */
export function nasSnapshot(source,raw){
 const report={items:[],coverage:'unavailable',live:false,permissionsVerified:false,automaticAction:false};
 if(typeof raw!=='string'||raw.length>MAX_SNAPSHOT_CHARS)return report;
 let input;
 try{input=JSON.parse(raw);}catch{return report;}
 if(!input||typeof input!=='object'||input.error!=null||input.errors!=null)return report;
 let rows,project,expected;
 if(source==='dsm'&&input.success===true){
  rows=input.data?.shares;expected=input.data?.total;project=shareCapacity;
 }else if(source==='truenas'&&(input.jsonrpc===undefined||input.jsonrpc==='2.0')){
  rows=input.result;project=poolCapacity;
 }else if(source==='unraid'){
  rows=[input.data?.array];project=arrayCapacity;
 }
 if(!Array.isArray(rows)||!rows.length)return report;
 for(const [index,row] of rows.slice(0,MAX_SNAPSHOT_ROWS).entries()){
  const data=project(row);
  if(data)report.items.push({ordinal:index+1,...data});
 }
 if(report.items.length){
  const partial=report.items.length!==rows.length||report.items.some(row=>row.total===null)||
   (source==='dsm'&&expected!==rows.length);
  report.coverage=partial?'partial':'providedRows';
 }
 return report;
}

/** Read one consented snapshot, returning only validated observations. */
export async function readDsmCapacity(signal,stored=false){
 const response=await apiFetch(stored?'/api/storage/dsm/configured-capacity':'/api/storage/dsm/capacity',{
  method:'POST',signal,cache:'no-store',headers:{'Content-Type':'application/json'},
  body:JSON.stringify(stored?{consent:true}:{useDownloadStationAccount:true})
 });
 if(response.status===409)return {state:'busy'};
 if(!response.ok)return {state:'unavailable'};
 const result=await response.json();
 const state=result?.state;
 if(['unsupported','denied','notConfigured','changed','unavailable','logoutFailed'].includes(state))return {state};
 const observedAt=result?.observedAt;
 if(state!=='measured'||!Number.isSafeInteger(observedAt)||observedAt<=0||!Number.isFinite(new Date(observedAt*1000).getTime()))return {state:'unknown'};
 const report=nasSnapshot('dsm',JSON.stringify({success:true,data:result.data}));
 if(!report.items.length)return {state:'unknown'};
 return {...report,state,observedAt,live:true};
}

/** Performs an explicit Unraid read and returns only projected measurements. */
export function readUnraidCapacity(url,apiKey,signal,stored=false){
 return readArrayCapacity('unraid',url,apiKey,signal,stored);
}

/** Only the saved connection is eligible for a TrueNAS capacity read. */
export function readTrueNasCapacity(signal){
 return readArrayCapacity('truenas',null,null,signal,true);
}

async function readArrayCapacity(source,url,apiKey,signal,stored){
 const path=stored?'/api/storage/'+source+'/configured-capacity':'/api/storage/unraid/capacity';
 const response=await apiFetch(path,{
  method:'POST',signal,cache:'no-store',headers:{'Content-Type':'application/json'},
  body:JSON.stringify(stored?{consent:true}:{url,apiKey,consent:true})
 });
 if(!response.ok)return {state:'unavailable'};
 const result=await response.json();
 if(['denied','unsupported','unavailable','notConfigured','changed'].includes(result?.state))return {state:result.state};
 const observedAt=result?.observedAt;
 if(result?.state!=='measured'||!Number.isSafeInteger(observedAt)||observedAt<=0||!Number.isFinite(new Date(observedAt*1000).getTime()))return {state:'unknown'};
 const report=nasSnapshot(source,JSON.stringify(source==='truenas'?{result:result.data}:{data:result.data}));
 return report.items.length?{...report,state:'measured',observedAt,live:true}:{state:'unknown'};
}

/** Implementation coverage, never proof of a connected or authorized NAS. */
export function nasCapabilities(){
 return [
  {platform:'Synology DSM',mode:'manualRead',preview:true},
  {platform:'Unraid',mode:'manualRead',preview:true},
  {platform:'TrueNAS',mode:'manualRead',preview:true},
  {platform:'FreeNAS',mode:'unsupported',preview:false},
  {platform:'ZimaOS',mode:'unsupported',preview:false},
  {platform:'OMV / Linux',mode:'unsupported',preview:false}
 ].map(row=>({...row,connected:null,permissionsVerified:false,smart:null,automaticAction:false}));
}
