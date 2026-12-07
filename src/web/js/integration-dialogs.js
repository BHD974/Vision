import {translate as tr} from './i18n.js';
/** Turn an existing integration details panel into an accessible modal editor. */
export function mountIntegrationDialogs(root=document){
 const dialogs=[];
 for(const panel of root.querySelectorAll('.integration-disclosure')){
  if(panel.dataset.dialogMounted==='true')continue;
  const content=panel.querySelector('.integration-content');
  const summary=panel.querySelector('summary');
  if(!content||!summary)continue;
  const sourceHeading=summary.querySelector('h3');
  const dialog=document.createElement('dialog');
  dialog.className='integration-dialog';
  dialog.id=(sourceHeading?.id||`integration-${dialogs.length+1}`)+'-dialog';
  const heading=document.createElement('h3');
  heading.id=dialog.id+'-title';
  dialog.setAttribute('aria-labelledby',heading.id);
  const close=document.createElement('button');
  close.type='button';
  close.className='integration-dialog-close';
  close.addEventListener('click',()=>dialog.close());
  dialog.addEventListener('click',event=>{
   if(event.target!==dialog)return;
   const bounds=dialog.getBoundingClientRect();
   const outside=event.clientX<bounds.left||event.clientX>bounds.right||
    event.clientY<bounds.top||event.clientY>bounds.bottom;
   if(outside)dialog.close();
  });
  const edit=document.createElement('button');
  edit.type='button';
  edit.className='integration-edit';
  edit.setAttribute('aria-haspopup','dialog');
  edit.setAttribute('aria-controls',dialog.id);
  dialog.addEventListener('close',()=>{
   if(!dialog.dataset.skipFocusReturn&&edit.isConnected&&edit.getClientRects().length)edit.focus();
   delete dialog.dataset.skipFocusReturn;
  });
  // Keep the live controls in one place to preserve their listeners and IDs.
  dialog.append(heading,content,close);
  // Replace the collapsed disclosure with a static heading and a visible edit action.
  const card=document.createElement('div');
  card.className=panel.className;
  card.dataset.dialogMounted='true';
  const cardHeading=document.createElement('div');
  cardHeading.className='integration-heading';
  while(summary.firstChild)cardHeading.append(summary.firstChild);
  card.append(cardHeading,edit);
  panel.replaceWith(card);
  card.after(dialog);
  function updateLabels(){
   const headingText=sourceHeading?.textContent?.trim()||tr('common.configure','Configurer');
   heading.textContent=headingText;
   edit.textContent=tr('common.configure','Configurer');
   close.textContent=tr('common.close','Fermer');
   edit.setAttribute('aria-label',edit.textContent+' · '+headingText);
   close.setAttribute('aria-label',close.textContent+' · '+headingText);
  }
  updateLabels();
  document.addEventListener('vision:language',updateLabels);
  dialogs.push(dialog);
  edit.addEventListener('click',()=>{
   for(const other of dialogs)if(other!==dialog&&other.open){
    other.dataset.skipFocusReturn='true';
    other.close();
   }
   if(!dialog.open)dialog.showModal();
  });
 }
 return ()=>{
  for(const dialog of dialogs)if(dialog.open){
   dialog.dataset.skipFocusReturn='true';
   dialog.close();
  }
 };
}
