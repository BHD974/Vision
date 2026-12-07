/** Reveal only explicitly enabled, successfully loaded local service artwork. */
export function mountServiceArtwork(root=document){
 for(const image of root.querySelectorAll('.dash-service-title img[hidden]')){
  const enabled=image.hasAttribute('src');
  image.loading='eager';
  const show=()=>{
   if(enabled&&image.naturalWidth>0)image.hidden=false;
  };
  const hide=()=>{image.hidden=true;};
  image.addEventListener('load',show);
  image.addEventListener('error',hide);
  if(enabled&&image.complete)show();
 }
}
