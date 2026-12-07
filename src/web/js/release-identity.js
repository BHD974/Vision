const releaseTextEncoder=new TextEncoder();
const validReleaseText=value=>typeof value==='string'&&value.trim().length>0&&releaseTextEncoder.encode(value).length<=1024;
const validReleaseId=value=>Number.isSafeInteger(value)&&value>0;
const validGrabIdentity=(guid,indexerId)=>validReleaseText(guid)&&validReleaseId(indexerId);
const validProwlarrIdentity=release=>validGrabIdentity(release.guid,release.indexerId)&&validReleaseText(release.title)&&validReleaseId(release.size);
function confirmedRelease(guid,indexerId,title,indexer,counterpart=false){
 return {guid,indexer_id:indexerId,confirm:true,selection:{
  title:typeof title==='string'?title:null,indexer:typeof indexer==='string'?indexer:null,counterpart
 }};
}
function prowlarrVerification(release){
 const {guid,indexerId,title,size,indexer}=release;
 return {guid,indexer_id:indexerId,title,size,indexer:typeof indexer==='string'?indexer:null};
}

export { validReleaseText, validReleaseId, validGrabIdentity, validProwlarrIdentity, confirmedRelease, prowlarrVerification };
